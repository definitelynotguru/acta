#!/usr/bin/env python3
"""Tauri-compatible updater signing and envelope validation helpers.

The production signer is the official Tauri v2 CLI, pinned below. This module
never prints private-key material. It validates the public parts of the Tauri
minisign envelopes before an artifact is allowed into an updater manifest:

* public key: base64(text envelope containing a base64 ``Ed`` key packet);
* artifact signature: base64(text minisign envelope containing a 74-byte
  signature packet, trusted comment, and 64-byte global signature);
* when available, the signature key ID must match the configured public key;
* release validation requires the trusted ``version:`` field to match the
  manifest's Tauri/SemVer version.

The key-ID comparison is a release-integrity guard, not cryptographic proof.
Clients still verify the Ed25519 signature cryptographically with
minisign-verify before installing anything.
"""
from __future__ import annotations

import argparse
import base64
import binascii
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from typing import NamedTuple

PINNED_TAURI_CLI_VERSION = "2.13.0"
SCRIPT_DIR = Path(__file__).resolve().parent


class EnvelopeError(ValueError):
    pass


class PublicKeyShape(NamedTuple):
    key_id: bytes
    key_bytes: bytes


class SignatureShape(NamedTuple):
    key_id: bytes
    signature_algorithm: bytes
    trusted_comment: str
    prehashed: bool


def _b64decode(value: str, description: str) -> bytes:
    try:
        return base64.b64decode(value.strip(), validate=True)
    except (binascii.Error, ValueError) as exc:
        raise EnvelopeError(f"invalid base64 in {description}") from exc


def decode_public_key_envelope(encoded: str) -> PublicKeyShape:
    """Decode Tauri's base64-wrapped minisign public-key envelope."""
    outer = _b64decode(encoded, "public key envelope")
    try:
        lines = outer.decode("utf-8").splitlines()
    except UnicodeDecodeError as exc:
        raise EnvelopeError("public key envelope is not UTF-8") from exc
    if len(lines) != 2 or not lines[0].startswith("untrusted comment: "):
        raise EnvelopeError("public key envelope must contain an untrusted comment and key")
    packet = _b64decode(lines[1], "minisign public key packet")
    if len(packet) != 42 or packet[:2] != b"Ed":
        raise EnvelopeError("minisign public key packet must be a 42-byte Ed packet")
    return PublicKeyShape(key_id=packet[2:10], key_bytes=packet[10:42])


def decode_signature_envelope(encoded: str) -> SignatureShape:
    """Decode Tauri's base64-wrapped minisign artifact-signature envelope."""
    outer = _b64decode(encoded, "artifact signature envelope")
    try:
        lines = outer.decode("utf-8").splitlines()
    except UnicodeDecodeError as exc:
        raise EnvelopeError("artifact signature envelope is not UTF-8") from exc
    if len(lines) != 4:
        raise EnvelopeError("minisign artifact signature must contain exactly four lines")
    if not lines[0].startswith("untrusted comment: "):
        raise EnvelopeError("minisign artifact signature has no untrusted comment")
    packet = _b64decode(lines[1], "minisign artifact signature packet")
    if len(packet) != 74:
        raise EnvelopeError("minisign artifact signature packet must be 74 bytes")
    if packet[:2] not in (b"Ed", b"ED"):
        raise EnvelopeError("minisign artifact signature uses an unsupported algorithm")
    if not lines[2].startswith("trusted comment: "):
        raise EnvelopeError("minisign artifact signature has no trusted comment")
    global_signature = _b64decode(lines[3], "minisign artifact global signature")
    if len(global_signature) != 64:
        raise EnvelopeError("minisign artifact global signature must be 64 bytes")
    return SignatureShape(
        key_id=packet[2:10],
        signature_algorithm=packet[:2],
        trusted_comment=lines[2][len("trusted comment: ") :],
        prehashed=packet[:2] == b"ED",
    )


def signed_version(trusted_comment: str) -> str | None:
    for field in trusted_comment.split("\t"):
        if field.startswith("version:"):
            return field[len("version:") :]
    return None


def validate_signature(
    encoded: str,
    *,
    expected_version: str | None = None,
    public_key: str | None = None,
    require_signed_version: bool = False,
) -> SignatureShape:
    shape = decode_signature_envelope(encoded)
    version = signed_version(shape.trusted_comment)
    if expected_version is not None and version != expected_version:
        raise EnvelopeError(
            f"signed version {version!r} does not match expected version {expected_version!r}"
        )
    if require_signed_version and version is None:
        raise EnvelopeError("minisign trusted comment carries no signed version")
    if public_key:
        public_shape = decode_public_key_envelope(public_key)
        if shape.key_id != public_shape.key_id:
            raise EnvelopeError("artifact signature key ID does not match the updater public key")
    return shape


def _load_manifest_generator():
    path = SCRIPT_DIR / "generate_update_manifest.py"
    spec = importlib.util.spec_from_file_location("generate_update_manifest", path)
    if spec is None or spec.loader is None:
        raise EnvelopeError(f"cannot load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def app_version(version: str) -> str:
    """Convert an ActivityWatch-style version to the signed Tauri SemVer."""
    return _load_manifest_generator().tauri_version(version)


def configured_private_key() -> bool:
    return bool(
        os.environ.get("TAURI_SIGNING_PRIVATE_KEY", "").strip()
        or os.environ.get("TAURI_SIGNING_PRIVATE_KEY_PATH", "").strip()
    )


def signer_command(artifact: Path, version: str) -> list[str]:
    override = os.environ.get("ACTA_TAURI_SIGNER_BIN", "").strip()
    if override:
        prefix = [sys.executable, override] if override.lower().endswith(".py") else [override]
        return [*prefix, "signer", "sign", "--app-version", version, str(artifact)]
    npm = shutil.which("npm") or shutil.which("npm.cmd") or shutil.which("npm.exe")
    if not npm:
        raise EnvelopeError(
            "npm is required to run the pinned official Tauri signer; "
            "install Node.js or set ACTA_TAURI_SIGNER_BIN to a compatible tauri binary"
        )
    return [
        npm,
        "exec",
        "--yes",
        f"--package=@tauri-apps/cli@{PINNED_TAURI_CLI_VERSION}",
        "--",
        "tauri",
        "signer",
        "sign",
        "--app-version",
        version,
        str(artifact),
    ]


def sign_artifact(
    artifact: Path,
    version: str,
    *,
    public_key: str | None,
    require_public_key: bool = True,
) -> Path:
    if not artifact.is_file():
        raise EnvelopeError(f"artifact does not exist: {artifact}")
    if not configured_private_key():
        raise EnvelopeError(
            "TAURI_SIGNING_PRIVATE_KEY or TAURI_SIGNING_PRIVATE_KEY_PATH is required"
        )
    if require_public_key and not (public_key and public_key.strip()):
        raise EnvelopeError(
            "ACTA_UPDATE_PUBLIC_KEY is required when signing so the release key can be validated"
        )
    signed = app_version(version)
    command = signer_command(artifact, signed)
    result = subprocess.run(command, text=True, capture_output=True)
    if result.returncode != 0:
        # The Tauri signer does not print private keys, but this script still
        # forwards only stdout/stderr rather than ever inspecting key material.
        raise EnvelopeError(
            "Tauri signer failed with exit code "
            f"{result.returncode}:\n{result.stdout}{result.stderr}"
        )
    signature_path = artifact.with_name(artifact.name + ".sig")
    try:
        encoded = signature_path.read_text(encoding="utf-8").strip()
        validate_signature(
            encoded,
            expected_version=signed,
            public_key=public_key,
            require_signed_version=True,
        )
    except Exception:
        # A malformed signature must never survive into the release artifact
        # upload or manifest generation step.
        try:
            signature_path.unlink()
        except OSError:
            pass
        raise
    return signature_path


def validate_manifest(path: Path, *, public_key: str | None = None) -> list[str]:
    try:
        manifest = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise EnvelopeError(f"cannot read updater manifest {path}: {exc}") from exc
    version = manifest.get("version")
    platforms = manifest.get("platforms")
    if not isinstance(version, str) or not version:
        raise EnvelopeError("updater manifest has no nonempty version")
    if not isinstance(platforms, dict) or not platforms:
        raise EnvelopeError("updater manifest has no platforms")
    checked = []
    for platform, release in sorted(platforms.items()):
        if not isinstance(release, dict):
            raise EnvelopeError(f"platform {platform} is not an object")
        url = release.get("url")
        signature = release.get("signature")
        if not isinstance(url, str) or not url.startswith("https://"):
            raise EnvelopeError(f"platform {platform} has no HTTPS artifact URL")
        if not isinstance(signature, str) or not signature.strip():
            raise EnvelopeError(f"platform {platform} has no signature")
        validate_signature(
            signature,
            expected_version=version,
            public_key=public_key,
            require_signed_version=True,
        )
        checked.append(platform)
    return checked


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    sign_parser = subparsers.add_parser("sign", help="sign one updater artifact")
    sign_parser.add_argument("artifact", type=Path)
    sign_parser.add_argument("--version", required=True, help="ActivityWatch-style release version")
    sign_parser.add_argument(
        "--allow-missing-public-key",
        action="store_true",
        help="shape-check the signature without key-ID validation (local diagnostics only)",
    )

    key_parser = subparsers.add_parser(
        "validate-public-key", help="validate ACTA_UPDATE_PUBLIC_KEY's envelope"
    )
    key_parser.add_argument("--env", default="ACTA_UPDATE_PUBLIC_KEY")

    sig_parser = subparsers.add_parser("validate-signature", help="validate one .sig envelope")
    sig_parser.add_argument("signature", type=Path)
    sig_parser.add_argument("--version")
    sig_parser.add_argument("--require-signed-version", action="store_true")

    manifest_parser = subparsers.add_parser(
        "validate-manifest", help="validate every signature embedded in latest.json"
    )
    manifest_parser.add_argument("manifest", type=Path)

    args = parser.parse_args(argv)
    public_key = os.environ.get("ACTA_UPDATE_PUBLIC_KEY", "").strip()
    try:
        if args.command == "sign":
            signature = sign_artifact(
                args.artifact,
                args.version,
                public_key=public_key,
                require_public_key=not args.allow_missing_public_key,
            )
            print(f"signed updater artifact: {signature}")
        elif args.command == "validate-public-key":
            encoded = os.environ.get(args.env, "").strip()
            if not encoded:
                raise EnvelopeError(f"{args.env} is not set")
            shape = decode_public_key_envelope(encoded)
            print(f"valid updater public key envelope (key id {shape.key_id.hex()})")
        elif args.command == "validate-signature":
            encoded = args.signature.read_text(encoding="utf-8").strip()
            shape = validate_signature(
                encoded,
                expected_version=args.version,
                public_key=public_key or None,
                require_signed_version=args.require_signed_version,
            )
            print(
                "valid updater signature envelope "
                f"(key id {shape.key_id.hex()}, prehashed={str(shape.prehashed).lower()})"
            )
        elif args.command == "validate-manifest":
            platforms = validate_manifest(args.manifest, public_key=public_key or None)
            print(
                f"valid updater manifest signatures for platforms: {', '.join(platforms)}"
            )
    except EnvelopeError as exc:
        print(f"updater signing error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
