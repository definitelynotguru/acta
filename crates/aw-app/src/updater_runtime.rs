//! Production HTTP and minisign implementations for the updater core.
//!
//! These adapters are intentionally small: all update policy stays in
//! `updater.rs`, while this module owns only network transfer and the
//! cryptographic verification boundary.

use base64::Engine as _;
use std::io::Read;

use crate::updater::{
    FetchOutcome, MinisignPublicKey, SignatureVerificationFailure, SignatureVerifier,
    TransportFailure, UpdateTransport, verify_signed_version_shape,
};

/// Blocking HTTPS transport matching the synchronous shell threading model.
/// The caller is responsible for running it on a background thread.
pub struct ReqwestUpdateTransport {
    client: reqwest::blocking::Client,
}

impl ReqwestUpdateTransport {
    pub fn new() -> Result<Self, String> {
        reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map(|client| Self { client })
            .map_err(|err| err.to_string())
    }

    fn failure(url: &str, err: impl std::fmt::Display) -> TransportFailure {
        TransportFailure {
            url: url.to_string(),
            message: err.to_string(),
        }
    }
}

impl UpdateTransport for ReqwestUpdateTransport {
    fn fetch(&self, url: &str) -> Result<FetchOutcome, TransportFailure> {
        let response = self
            .client
            .get(url)
            .send()
            .map_err(|err| Self::failure(url, err))?;
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(FetchOutcome::NoContent);
        }
        let response = response
            .error_for_status()
            .map_err(|err| Self::failure(url, err))?;
        let bytes = response.bytes().map_err(|err| Self::failure(url, err))?;
        Ok(FetchOutcome::Manifest(bytes.to_vec()))
    }

    fn download(
        &self,
        url: &str,
        progress: &mut dyn FnMut(usize, Option<u64>),
    ) -> Result<Vec<u8>, TransportFailure> {
        let response = self
            .client
            .get(url)
            .send()
            .map_err(|err| Self::failure(url, err))?
            .error_for_status()
            .map_err(|err| Self::failure(url, err))?;
        let total = response.content_length();
        let mut response = response;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let read = response
                .read(&mut chunk)
                .map_err(|err| Self::failure(url, err))?;
            if read == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..read]);
            progress(read, total);
        }
        Ok(bytes)
    }
}

/// Tauri-compatible minisign verifier backed by the same `minisign-verify`
/// implementation used by tauri-plugin-updater 2.11.0.
pub struct MinisignVerifier {
    encoded_public_key_envelope: String,
}

impl MinisignVerifier {
    pub fn new(encoded_public_key_envelope: impl Into<String>) -> Self {
        Self {
            encoded_public_key_envelope: encoded_public_key_envelope.into(),
        }
    }

    fn decode_key(&self) -> Result<minisign_verify::PublicKey, String> {
        let encoded = self.encoded_public_key_envelope.trim();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|err| format!("invalid base64 public key envelope: {err}"))?;
        let text = String::from_utf8(decoded)
            .map_err(|_| "public key envelope is not valid UTF-8".to_string())?;
        minisign_verify::PublicKey::decode(&text)
            .map_err(|err| format!("invalid minisign public key: {err}"))
    }
}

impl SignatureVerifier for MinisignVerifier {
    fn verify(
        &self,
        _public_key: &MinisignPublicKey,
        signature: &str,
        artifact: &[u8],
        announced_version: &str,
        require_signed_version: bool,
    ) -> Result<(), SignatureVerificationFailure> {
        let fail = |err: String| SignatureVerificationFailure(err);
        let public_key = self.decode_key().map_err(fail)?;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(signature.trim())
            .map_err(|err| fail(format!("invalid base64 artifact signature: {err}")))?;
        let signature_text = String::from_utf8(decoded)
            .map_err(|_| fail("artifact signature is not valid UTF-8".into()))?;
        let signature = minisign_verify::Signature::decode(&signature_text)
            .map_err(|err| fail(format!("invalid minisign artifact signature: {err}")))?;
        public_key
            .verify(artifact, &signature, true)
            .map_err(|err| fail(format!("artifact signature verification failed: {err}")))?;
        verify_signed_version_shape(
            signature.trusted_comment(),
            announced_version,
            require_signed_version,
        )
        .map_err(|err| fail(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW_PUBLIC_KEY: &str = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    const SIGNATURE_TEXT: &str = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1633700835\tfile:test\tprehashed\nwLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==";

    fn encoded_key_envelope() -> String {
        let text = format!("untrusted comment: test key\n{RAW_PUBLIC_KEY}");
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    fn encoded_signature() -> String {
        base64::engine::general_purpose::STANDARD.encode(SIGNATURE_TEXT)
    }

    #[test]
    fn verifier_accepts_reference_minisign_signature() {
        let verifier = MinisignVerifier::new(encoded_key_envelope());
        let parsed = MinisignPublicKey {
            key_id: [0; 8],
            key_bytes: [0; 32],
        };
        verifier
            .verify(&parsed, &encoded_signature(), b"test", "0.1.0", false)
            .expect("reference minisign signature verifies");
    }

    #[test]
    fn verifier_rejects_modified_artifact() {
        let verifier = MinisignVerifier::new(encoded_key_envelope());
        let parsed = MinisignPublicKey {
            key_id: [0; 8],
            key_bytes: [0; 32],
        };
        assert!(
            verifier
                .verify(&parsed, &encoded_signature(), b"changed", "0.1.0", false)
                .is_err()
        );
    }
}
