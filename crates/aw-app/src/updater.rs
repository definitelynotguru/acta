//! Standalone ActivityWatch updater core, modeled on aw-tauri's Tauri updater.
//!
//! This module deliberately contains no UI, process replacement, installer
//! execution, or restart side effects. It models the upstream metadata,
//! policy, download progress, verification, and install/restart decisions so
//! the central shell can wire those decisions to Rune UI and platform-specific
//! installer code in one place.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

/// Standard updater feed compiled into upstream aw-tauri releases.
pub const STANDARD_ENDPOINT: &str =
    "https://github.com/ActivityWatch/activitywatch/releases/latest/download/latest.json";
/// Research builds use a separate branch feed and a separate signing key.
pub const RESEARCH_ENDPOINT: &str = "https://raw.githubusercontent.com/ActivityWatch/activitywatch/research-updates/latest-research.json";
/// Standard minisign public key checked into upstream aw-tauri tauri.conf.json.
pub const STANDARD_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IERDOEZGQzlEN0NERDlGQjAKUldTd245MThuZnlQM0Q1Z0JuT0RZU0JEVUxlT0x5TGc0Q09YbVZadHFwRllsRDFRMFJ2eTFtUEYK";
pub const DISABLE_ENV_VAR: &str = "AW_DISABLE_AUTO_UPDATE";

/// Tauri updater release metadata. It supports both upstream shapes: the
/// static format with a `platforms` object, and the dynamic/server format where
/// the endpoint has already resolved the artifact and returns top-level
/// `url`/`signature` fields.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateManifest {
    #[serde(alias = "name")]
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platforms: Option<BTreeMap<String, PlatformRelease>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

impl UpdateManifest {
    pub fn from_json(bytes: &[u8]) -> Result<Self, UpdateError> {
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|err| UpdateError::InvalidManifest(err.to_string()))?;
        if manifest.platforms.is_none() && (manifest.url.is_none() || manifest.signature.is_none())
        {
            return Err(UpdateError::InvalidManifest(
                "dynamic updater response requires both url and signature".into(),
            ));
        }
        if let Some(pub_date) = manifest.pub_date.as_deref() {
            chrono::DateTime::parse_from_rfc3339(pub_date).map_err(|err| {
                UpdateError::InvalidManifest(format!("invalid value for `pub_date`: {err}"))
            })?;
        }
        if let Some(platforms) = &manifest.platforms {
            for (key, release) in platforms {
                url::Url::parse(&release.url).map_err(|err| {
                    UpdateError::InvalidManifest(format!("invalid url for platform {key}: {err}"))
                })?;
            }
        } else if let Some(dynamic_url) = &manifest.url {
            url::Url::parse(dynamic_url).map_err(|err| {
                UpdateError::InvalidManifest(format!("invalid dynamic url: {err}"))
            })?;
        }
        Ok(manifest)
    }

    fn dynamic_release(&self) -> Option<PlatformRelease> {
        if self.platforms.is_some() {
            return None;
        }
        Some(PlatformRelease {
            url: self.url.clone()?,
            signature: self.signature.clone()?,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlatformRelease {
    pub signature: String,
    pub url: String,
}

/// Minimal SemVer implementation for updater ordering. Build metadata is
/// parsed but ignored for precedence, as required by SemVer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Vec<PrereleasePart>,
    pub build: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrereleasePart {
    // Semver numeric identifiers have no u64 bound. Keep the digits and use
    // the crate-compatible length-then-ASCII comparison instead of parsing.
    Numeric(String),
    Text(String),
}

impl Version {
    pub fn parse(input: &str) -> Result<Self, UpdateError> {
        let input = input.strip_prefix('v').unwrap_or(input);
        let (without_build, build) = match input.split_once('+') {
            Some((head, build)) => (head, Some(build)),
            None => (input, None),
        };
        let (core, prerelease) = match without_build.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (without_build, None),
        };
        let mut components = core.split('.');
        let major = parse_number_component(components.next(), input)?;
        let minor = parse_number_component(components.next(), input)?;
        let patch = parse_number_component(components.next(), input)?;
        if components.next().is_some() {
            return Err(UpdateError::InvalidVersion(input.to_string()));
        }
        let prerelease = match prerelease {
            None => Vec::new(),
            Some("") => return Err(UpdateError::InvalidVersion(input.to_string())),
            Some(prerelease) => prerelease
                .split('.')
                .map(|part| {
                    if part.is_empty() {
                        return Err(UpdateError::InvalidVersion(input.to_string()));
                    }
                    if part.bytes().all(|b| b.is_ascii_digit()) {
                        if part.len() > 1 && part.starts_with('0') {
                            return Err(UpdateError::InvalidVersion(input.to_string()));
                        }
                        Ok(PrereleasePart::Numeric(part.to_string()))
                    } else {
                        if !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                            return Err(UpdateError::InvalidVersion(input.to_string()));
                        }
                        Ok(PrereleasePart::Text(part.to_string()))
                    }
                })
                .collect::<Result<Vec<_>, _>>()?,
        };
        let build = match build {
            None => Vec::new(),
            Some("") => return Err(UpdateError::InvalidVersion(input.to_string())),
            Some(build) => {
                let parts = build.split('.').collect::<Vec<_>>();
                if parts.iter().any(|part| {
                    part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }) {
                    return Err(UpdateError::InvalidVersion(input.to_string()));
                }
                parts.into_iter().map(str::to_string).collect()
            }
        };
        Ok(Self {
            major,
            minor,
            patch,
            prerelease,
            build,
        })
    }

    pub fn compare_precedence(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| compare_prerelease(&self.prerelease, &other.prerelease))
    }

    /// Ordering used by the Rust `semver` crate's derived `Ord`, which Tauri
    /// uses for `release.version > current_version`. Unlike strict SemVer
    /// precedence, this orders build metadata lexicographically after the
    /// prerelease tie-break. AW release feeds normally use prerelease dev
    /// labels rather than `+build`, but the behavior is modeled exactly.
    pub fn compare_update_order(&self, other: &Self) -> Ordering {
        self.compare_precedence(other)
            .then_with(|| self.build.join(".").cmp(&other.build.join(".")))
    }
}

fn parse_number_component(part: Option<&str>, input: &str) -> Result<u64, UpdateError> {
    let Some(part) = part else {
        return Err(UpdateError::InvalidVersion(input.to_string()));
    };
    if part.is_empty()
        || !part.bytes().all(|b| b.is_ascii_digit())
        || (part.len() > 1 && part.starts_with('0'))
    {
        return Err(UpdateError::InvalidVersion(input.to_string()));
    }
    part.parse::<u64>()
        .map_err(|_| UpdateError::InvalidVersion(input.to_string()))
}

fn compare_prerelease(left: &[PrereleasePart], right: &[PrereleasePart]) -> Ordering {
    match (left.is_empty(), right.is_empty()) {
        (true, true) => return Ordering::Equal,
        // A release sorts after every prerelease of the same numeric version.
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        (false, false) => {}
    }
    for (l, r) in left.iter().zip(right.iter()) {
        let ordering = match (l, r) {
            (PrereleasePart::Numeric(a), PrereleasePart::Numeric(b)) => {
                a.len().cmp(&b.len()).then_with(|| a.cmp(b))
            }
            (PrereleasePart::Numeric(_), PrereleasePart::Text(_)) => Ordering::Less,
            (PrereleasePart::Text(_), PrereleasePart::Numeric(_)) => Ordering::Greater,
            (PrereleasePart::Text(a), PrereleasePart::Text(b)) => a.cmp(b),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    left.len().cmp(&right.len())
}

/// Operating-system artifact family. Linux package suffixes are part of
/// Tauri's updater platform key (`linux-x86_64-deb`, `linux-x86_64-rpm`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ArtifactFamily {
    MacosApp,
    LinuxAppImage,
    LinuxDeb,
    LinuxRpm,
    WindowsNsis,
    WindowsMsi,
    Portable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformTarget {
    pub os: &'static str,
    pub arch: &'static str,
    pub family: ArtifactFamily,
}

impl ArtifactFamily {
    /// Tauri's `{{bundle_type}}` name. `Portable` models an unknown bundle type.
    pub fn installer_name(self) -> Option<&'static str> {
        match self {
            Self::MacosApp => Some("app"),
            Self::LinuxAppImage => Some("appimage"),
            Self::LinuxDeb => Some("deb"),
            Self::LinuxRpm => Some("rpm"),
            Self::WindowsNsis => Some("nsis"),
            Self::WindowsMsi => Some("msi"),
            Self::Portable => None,
        }
    }

    pub fn endpoint_bundle_type(self) -> &'static str {
        self.installer_name().unwrap_or("unknown")
    }
}

/// Detect the artifact family without ever mistaking a development binary for
/// a self-updatable installation. Packagers can pass an explicit bundle type
/// when the executable layout alone is ambiguous (notably Windows NSIS/MSI).
pub fn artifact_family_for(
    os: &str,
    executable: &std::path::Path,
    appimage_env: Option<&str>,
    explicit_bundle_type: Option<&str>,
) -> ArtifactFamily {
    if let Some(bundle_type) = explicit_bundle_type {
        return match bundle_type.to_ascii_lowercase().as_str() {
            "app" | "macos" | "macos-app" => ArtifactFamily::MacosApp,
            "appimage" => ArtifactFamily::LinuxAppImage,
            "deb" => ArtifactFamily::LinuxDeb,
            "rpm" => ArtifactFamily::LinuxRpm,
            "nsis" => ArtifactFamily::WindowsNsis,
            "msi" => ArtifactFamily::WindowsMsi,
            _ => ArtifactFamily::Portable,
        };
    }
    if os == "macos" {
        let is_app_bundle = executable
            .components()
            .any(|component| component.as_os_str().to_string_lossy().ends_with(".app"));
        if is_app_bundle {
            return ArtifactFamily::MacosApp;
        }
    }
    if os == "linux" {
        let appimage = appimage_env.is_some_and(|value| !value.is_empty())
            || executable
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".AppImage"));
        if appimage {
            return ArtifactFamily::LinuxAppImage;
        }
    }
    ArtifactFamily::Portable
}

pub fn self_update_support_for_family(family: ArtifactFamily) -> SelfUpdateSupport {
    match family {
        ArtifactFamily::Portable => SelfUpdateSupport::UnsupportedPortable,
        _ => SelfUpdateSupport::SupportedInstaller,
    }
}

pub fn current_target_family() -> ArtifactFamily {
    let os = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    };
    let executable = std::env::current_exe().unwrap_or_default();
    artifact_family_for(
        os,
        &executable,
        std::env::var("APPIMAGE").ok().as_deref(),
        option_env!("ACTA_UPDATE_BUNDLE_TYPE"),
    )
}

pub fn current_platform_target() -> PlatformTarget {
    PlatformTarget::current(current_target_family())
}

impl PlatformTarget {
    pub fn current(family: ArtifactFamily) -> Self {
        let os = if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            "unknown"
        };
        let arch = if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else if cfg!(target_arch = "x86_64") {
            "x86_64"
        } else if cfg!(target_arch = "x86") {
            "i686"
        } else if cfg!(target_arch = "arm") {
            "armv7"
        } else if cfg!(target_arch = "riscv64") {
            "riscv64"
        } else {
            "unknown"
        };
        Self { os, arch, family }
    }

    pub fn base_key(&self) -> String {
        format!("{}-{}", self.os, self.arch)
    }

    /// Preferred installer-specific key. Tauri tries this key first, then the
    /// base `{os}-{arch}` key as a compatibility fallback.
    pub fn updater_key(&self) -> String {
        let base = self.base_key();
        match self.family.installer_name() {
            Some(installer) => format!("{base}-{installer}"),
            None => base,
        }
    }

    pub fn candidate_keys(&self) -> Vec<String> {
        let base = self.base_key();
        let preferred = self.updater_key();
        if preferred == base {
            vec![base]
        } else {
            vec![preferred, base]
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdaterConfig {
    pub current_version: String,
    pub endpoints: Vec<String>,
    /// Base64-encoded minisign public-key file, exactly as embedded in
    /// tauri.conf.json by upstream aw-tauri.
    pub public_key: String,
    pub auto_download: bool,
    pub target: PlatformTarget,
    /// Informational only: upstream `--testing` does not disable updates.
    pub testing_profile: bool,
    pub self_update: SelfUpdateSupport,
    /// Tauri's `requireSignedVersion` flag. Upstream defaults to false, but
    /// cached/restored metadata is treated as if it were true.
    pub require_signed_version: bool,
    /// Tauri's `allowDowngrades` flag. Upstream defaults to false; when true a
    /// different older version is also treated as an update.
    pub allow_downgrades: bool,
}

/// Acta's own release feed. This is intentionally separate from upstream
/// ActivityWatch's feed: installing upstream artifacts would replace Acta with
/// a different application. The signing public key is compile-time packaging
/// configuration; until a release key exists the updater disables itself.
pub const ACTA_STANDARD_ENDPOINT: &str =
    "https://github.com/definitelynotguru/acta/releases/latest/download/latest.json";

impl UpdaterConfig {
    pub fn acta(current_version: String, auto_download: bool) -> Self {
        let target = current_platform_target();
        let endpoints = option_env!("ACTA_UPDATE_ENDPOINTS")
            .map(|value| {
                value
                    .split(';')
                    .map(str::trim)
                    .filter(|endpoint| !endpoint.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .filter(|endpoints| !endpoints.is_empty())
            .unwrap_or_else(|| vec![ACTA_STANDARD_ENDPOINT.to_string()]);
        Self {
            current_version,
            endpoints,
            public_key: option_env!("ACTA_UPDATE_PUBLIC_KEY")
                .unwrap_or_default()
                .to_string(),
            auto_download,
            target,
            testing_profile: false,
            self_update: self_update_support_for_family(target.family),
            require_signed_version: false,
            allow_downgrades: false,
        }
    }

    pub fn standard(current_version: String, target: PlatformTarget, auto_download: bool) -> Self {
        Self {
            current_version,
            endpoints: vec![STANDARD_ENDPOINT.to_string()],
            public_key: STANDARD_PUBLIC_KEY.to_string(),
            auto_download,
            target,
            testing_profile: false,
            self_update: SelfUpdateSupport::SupportedInstaller,
            require_signed_version: false,
            allow_downgrades: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfUpdateSupport {
    /// A packaged artifact can replace or reinstall the running installation.
    SupportedInstaller,
    /// Development, portable, or otherwise unpackaged execution cannot safely
    /// self-update even if an update exists.
    UnsupportedPortable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateDisabledReason {
    EnvVar,
    NoEndpoints,
    NoPublicKey,
    SelfUpdateUnsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Eligibility {
    Ready,
    Disabled(UpdateDisabledReason),
}

/// Upstream truthy values for AW_DISABLE_AUTO_UPDATE: 1, true, yes, on.
pub fn env_value_disables_updates(value: Option<&str>) -> bool {
    value
        .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

pub fn updates_disabled_via_env() -> bool {
    env_value_disables_updates(std::env::var(DISABLE_ENV_VAR).ok().as_deref())
}

pub fn eligibility(config: &UpdaterConfig, env_value: Option<&str>) -> Eligibility {
    if env_value_disables_updates(env_value) {
        return Eligibility::Disabled(UpdateDisabledReason::EnvVar);
    }
    if config.endpoints.is_empty() {
        return Eligibility::Disabled(UpdateDisabledReason::NoEndpoints);
    }
    if config.public_key.trim().is_empty() {
        return Eligibility::Disabled(UpdateDisabledReason::NoPublicKey);
    }
    if config.self_update == SelfUpdateSupport::UnsupportedPortable {
        return Eligibility::Disabled(UpdateDisabledReason::SelfUpdateUnsupported);
    }
    Eligibility::Ready
}

pub fn render_endpoint(template: &str, config: &UpdaterConfig) -> String {
    // Tauri percent-encodes `+` in SemVer build metadata before substitution;
    // all other characters accepted by our Version parser are already safe in
    // both paths and query strings.
    let encoded_version = config.current_version.replace('+', "%2B");
    let bundle_type = config.target.family.endpoint_bundle_type();
    template
        .replace("%7B%7Bcurrent_version%7D%7D", &encoded_version)
        .replace("%7B%7Btarget%7D%7D", config.target.os)
        .replace("%7B%7Barch%7D%7D", config.target.arch)
        .replace("%7B%7Bbundle_type%7D%7D", bundle_type)
        .replace("{{current_version}}", &encoded_version)
        .replace("{{target}}", config.target.os)
        .replace("{{arch}}", config.target.arch)
        .replace("{{bundle_type}}", bundle_type)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOffer {
    pub version: Version,
    pub version_text: String,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub platform_key: String,
    pub release: PlatformRelease,
}

impl UpdateOffer {
    /// Exact upstream prompt body used when `updates.auto_download = false`.
    pub fn prompt_body(&self) -> String {
        format!(
            "Version {} is available.\n\nDownload and install this update?\n\nRelease notes:\n{}",
            self.version_text,
            self.notes
                .as_deref()
                .unwrap_or("No release notes available.")
        )
    }

    /// Exact upstream notification body used for automatic downloads.
    pub fn automatic_download_notification(&self) -> String {
        format!(
            "Downloading update v{}… You will be asked to restart when it is ready.",
            self.version_text
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateAvailability {
    Ready(UpdateOffer),
    UpToDate,
    Disabled(UpdateDisabledReason),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    /// Upstream sends a notification, starts the download, and never restarts
    /// without a later explicit user action.
    AutomaticDownload { notification_body: String },
    /// Upstream shows an info dialog with Download / Not Now buttons.
    PromptUser {
        title: &'static str,
        body: String,
        download_button: &'static str,
        decline_button: &'static str,
    },
}

pub fn action_for_offer(offer: &UpdateOffer, auto_download: bool) -> UpdateAction {
    if auto_download {
        UpdateAction::AutomaticDownload {
            notification_body: offer.automatic_download_notification(),
        }
    } else {
        UpdateAction::PromptUser {
            title: "Update Available",
            body: offer.prompt_body(),
            download_button: "Download",
            decline_button: "Not Now",
        }
    }
}

/// Select the platform entry exactly as Tauri does: dynamic responses are
/// already resolved by the server; static manifests prefer
/// `{os}-{arch}-{bundle_type}` and then fall back to `{os}-{arch}`.
pub fn select_release(
    manifest: &UpdateManifest,
    target: &PlatformTarget,
) -> Result<(String, PlatformRelease), UpdateError> {
    if let Some(dynamic) = manifest.dynamic_release() {
        return Ok(("dynamic".to_string(), dynamic));
    }
    let platforms = manifest.platforms.as_ref().ok_or_else(|| {
        UpdateError::InvalidManifest(
            "updater response has neither platforms nor url/signature".into(),
        )
    })?;
    let candidates = target.candidate_keys();
    for key in &candidates {
        if let Some(release) = platforms.get(key) {
            return Ok((key.clone(), release.clone()));
        }
    }
    Err(UpdateError::MissingPlatform {
        key: candidates.join(" or "),
        available: platforms.keys().cloned().collect(),
    })
}

pub fn evaluate_manifest(
    config: &UpdaterConfig,
    manifest: &UpdateManifest,
) -> Result<UpdateAvailability, UpdateError> {
    let current = Version::parse(&config.current_version)?;
    let remote = Version::parse(&manifest.version)?;
    let should_update = if config.allow_downgrades {
        remote != current
    } else {
        remote.compare_update_order(&current) == Ordering::Greater
    };
    if !should_update {
        return Ok(UpdateAvailability::UpToDate);
    }
    let (platform_key, release) = select_release(manifest, &config.target)?;
    Ok(UpdateAvailability::Ready(UpdateOffer {
        version: remote,
        version_text: manifest.version.clone(),
        notes: manifest.notes.clone(),
        pub_date: manifest.pub_date.clone(),
        platform_key,
        release,
    }))
}

/// Release metadata fetch result. Tauri treats HTTP 204 as an explicit
/// "no update" answer rather than as a malformed manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchOutcome {
    Manifest(Vec<u8>),
    NoContent,
}

/// Dependency-light transport seam. Production wiring can implement this over
/// reqwest/ureq/async channels; tests use fixtures. `download` must invoke the
/// progress callback once per received chunk.
pub trait UpdateTransport {
    fn fetch(&self, url: &str) -> Result<FetchOutcome, TransportFailure>;
    fn download(
        &self,
        url: &str,
        progress: &mut dyn FnMut(usize, Option<u64>),
    ) -> Result<Vec<u8>, TransportFailure>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportFailure {
    pub url: String,
    pub message: String,
}

pub fn check_for_update<T: UpdateTransport>(
    config: &UpdaterConfig,
    transport: &T,
    env_value: Option<&str>,
) -> Result<UpdateAvailability, UpdateError> {
    match eligibility(config, env_value) {
        Eligibility::Ready => {}
        Eligibility::Disabled(reason) => return Ok(UpdateAvailability::Disabled(reason)),
    }
    Version::parse(&config.current_version)?;
    let mut failures = Vec::new();
    for endpoint in &config.endpoints {
        let url = render_endpoint(endpoint, config);
        match transport.fetch(&url) {
            Ok(FetchOutcome::NoContent) => return Ok(UpdateAvailability::UpToDate),
            Ok(FetchOutcome::Manifest(bytes)) => match UpdateManifest::from_json(&bytes) {
                Ok(manifest) => return evaluate_manifest(config, &manifest),
                Err(err) => failures.push(TransportFailure {
                    url: url.clone(),
                    message: err.to_string(),
                }),
            },
            Err(err) => failures.push(err),
        }
    }
    Err(UpdateError::AllEndpointsFailed(failures))
}

/// Exact public-key envelope validation used by upstream release tooling:
/// base64 text containing two lines, a minisign untrusted comment, and a
/// 42-byte `Ed` packet whose final 32 bytes are the Ed25519 public key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinisignPublicKey {
    pub key_id: [u8; 8],
    pub key_bytes: [u8; 32],
}

impl MinisignPublicKey {
    pub fn parse_tauri_pubkey(encoded: &str) -> Result<Self, UpdateError> {
        let decoded = base64_decode(encoded.trim())
            .map_err(|_| UpdateError::InvalidPublicKey("not valid base64".into()))?;
        let text = String::from_utf8(decoded)
            .map_err(|_| UpdateError::InvalidPublicKey("not ASCII key envelope".into()))?;
        let lines = text.lines().collect::<Vec<_>>();
        if lines.len() != 2 || !lines[0].starts_with("untrusted comment: ") {
            return Err(UpdateError::InvalidPublicKey(
                "invalid public key envelope".into(),
            ));
        }
        let packet = base64_decode(lines[1].trim())
            .map_err(|_| UpdateError::InvalidPublicKey("invalid public key packet".into()))?;
        if packet.len() != 42
            || packet.first().copied() != Some(b'E')
            || packet.get(1).copied() != Some(b'd')
        {
            return Err(UpdateError::InvalidPublicKey(
                "invalid minisign public key packet".into(),
            ));
        }
        // Minisign stores the key number little-endian in the packet while the
        // public-key comment displays it most-significant byte first.
        let mut key_id = [0u8; 8];
        key_id.copy_from_slice(&packet[2..10]);
        key_id.reverse();
        let mut key_bytes = [0u8; 32];
        key_bytes.copy_from_slice(&packet[10..42]);
        Ok(Self { key_id, key_bytes })
    }

    pub fn key_id_hex(&self) -> String {
        self.key_id.iter().map(|b| format!("{b:02x}")).collect()
    }
}

fn base64_decode(input: &str) -> Result<Vec<u8>, ()> {
    if input.is_empty() || input.len() % 4 != 0 {
        return Err(());
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let bytes = input.as_bytes();
    for (chunk_index, chunk) in bytes.chunks_exact(4).enumerate() {
        let is_last_chunk = (chunk_index + 1) * 4 == bytes.len();
        let mut values = [0u8; 4];
        let mut padding = 0usize;
        for (index, byte) in chunk.iter().copied().enumerate() {
            if byte == b'=' {
                if index < 2 {
                    return Err(());
                }
                padding += 1;
                values[index] = 0;
            } else {
                if padding > 0 {
                    return Err(());
                }
                values[index] = base64_value(byte).ok_or(())?;
            }
        }
        if padding > 2 || (padding > 0 && !is_last_chunk) {
            return Err(());
        }
        let n = ((values[0] as u32) << 18)
            | ((values[1] as u32) << 12)
            | ((values[2] as u32) << 6)
            | values[3] as u32;
        out.push((n >> 16) as u8);
        if padding < 2 {
            out.push((n >> 8) as u8);
        }
        if padding < 1 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Verification seam. The production implementation must be Tauri-compatible
/// minisign/Ed25519 verification. Keeping this as a trait makes the trust
/// boundary explicit and allows fixture tests without adding a cryptographic
/// dependency to this module.
pub trait SignatureVerifier {
    /// Verify artifact bytes with Tauri's minisign format, then validate the
    /// signed trusted comment against `announced_version` when
    /// `require_signed_version` is set. Implementations must not trust the
    /// comment until minisign verification has succeeded.
    fn verify(
        &self,
        public_key: &MinisignPublicKey,
        signature: &str,
        artifact: &[u8],
        announced_version: &str,
        require_signed_version: bool,
    ) -> Result<(), SignatureVerificationFailure>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureVerificationFailure(pub String);

pub fn parse_public_key(config: &UpdaterConfig) -> Result<MinisignPublicKey, UpdateError> {
    MinisignPublicKey::parse_tauri_pubkey(&config.public_key)
}

pub fn verify_downloaded_artifact<V: SignatureVerifier>(
    config: &UpdaterConfig,
    offer: &UpdateOffer,
    artifact: &[u8],
    verifier: &V,
) -> Result<(), UpdateError> {
    if offer.release.signature.trim().is_empty() {
        return Err(UpdateError::MissingSignature);
    }
    let key = parse_public_key(config)?;
    verifier
        .verify(
            &key,
            &offer.release.signature,
            artifact,
            &offer.version_text,
            config.require_signed_version,
        )
        .map_err(|err| UpdateError::SignatureVerificationFailed(err.0))
}

/// Reads the signed `version` field from Tauri's tab-separated trusted comment.
pub fn signed_version_from_trusted_comment(trusted_comment: &str) -> Option<&str> {
    trusted_comment
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
}

/// Pure signed-version comparison rule used after cryptographic verification:
/// compare as semver when both sides parse (with optional leading `v` removed),
/// otherwise compare the original strings literally.
pub fn signed_version_matches(signed_version: &str, announced_version: &str) -> bool {
    match (
        Version::parse(signed_version.trim_start_matches('v')),
        Version::parse(announced_version.trim_start_matches('v')),
    ) {
        (Ok(signed), Ok(announced)) => signed == announced,
        _ => signed_version == announced_version,
    }
}

pub fn verify_signed_version_shape(
    trusted_comment: &str,
    announced_version: &str,
    require_signed_version: bool,
) -> Result<(), UpdateError> {
    let Some(signed) = signed_version_from_trusted_comment(trusted_comment) else {
        return if require_signed_version {
            Err(UpdateError::MissingSignedVersion)
        } else {
            Ok(())
        };
    };
    if signed_version_matches(signed, announced_version) {
        Ok(())
    } else {
        Err(UpdateError::SignedVersionMismatch {
            signed: signed.to_string(),
            announced: announced_version.to_string(),
        })
    }
}

pub struct VerifiedDownload {
    pub bytes: Vec<u8>,
    pub install_plan: InstallPlan,
}

/// Download one offer, report upstream-shaped progress, verify its signature,
/// and return a non-executing install plan. This function intentionally stops
/// before replacement/installer execution; central integration owns those side
/// effects and the eventual explicit restart request.
pub fn download_and_verify_offer<T: UpdateTransport, V: SignatureVerifier>(
    config: &UpdaterConfig,
    offer: &UpdateOffer,
    transport: &T,
    verifier: &V,
    on_progress: &mut dyn FnMut(ProgressUpdate),
) -> Result<VerifiedDownload, UpdateError> {
    let mut tracker = ProgressTracker::default();
    let bytes = transport
        .download(&offer.release.url, &mut |chunk_length, total_length| {
            on_progress(tracker.on_chunk(chunk_length, total_length));
        })
        .map_err(UpdateError::TransportFailed)?;
    verify_downloaded_artifact(config, offer, &bytes, verifier)?;
    let install_plan = install_plan_for_offer(offer)?;
    Ok(VerifiedDownload {
        bytes,
        install_plan,
    })
}

/// Mirrors upstream chunk accounting: logs in nondecreasing 10% buckets, UI in
/// 1% buckets, and unknown-size status no more often than roughly 256 KiB.
#[derive(Clone, Debug, Default)]
pub struct ProgressTracker {
    downloaded: u64,
    last_logged_bucket: Option<u64>,
    last_ui_bucket: Option<u64>,
    last_status_bytes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgressUpdate {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<f64>,
    pub should_log: bool,
    pub should_update_ui: bool,
    pub unknown_size_status: bool,
}

impl ProgressTracker {
    pub fn on_chunk(&mut self, chunk_length: usize, total_length: Option<u64>) -> ProgressUpdate {
        self.downloaded += chunk_length as u64;
        let mut update = ProgressUpdate {
            downloaded: self.downloaded,
            total: total_length,
            percent: None,
            should_log: false,
            should_update_ui: false,
            unknown_size_status: false,
        };
        if let Some(total) = total_length {
            if total > 0 {
                let percent = (self.downloaded as f64 / total as f64) * 100.0;
                update.percent = Some(percent);
                let log_bucket = (percent as u64).min(100) / 10 * 10;
                if self.last_logged_bucket.is_none_or(|last| log_bucket > last) {
                    self.last_logged_bucket = Some(log_bucket);
                    update.should_log = true;
                }
                let ui_bucket = (percent as u64).min(100);
                if self.last_ui_bucket.is_none_or(|last| ui_bucket > last) {
                    self.last_ui_bucket = Some(ui_bucket);
                    update.should_update_ui = true;
                }
            }
        } else {
            let first = self.downloaded == chunk_length as u64;
            if first || self.downloaded.saturating_sub(self.last_status_bytes) >= 256 * 1024 {
                self.last_status_bytes = self.downloaded;
                update.should_update_ui = true;
                update.unknown_size_status = true;
            }
        }
        update
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtifactKind {
    MacosAppTarGz,
    LinuxAppImage,
    LinuxDeb,
    LinuxRpm,
    WindowsNsisZip,
    WindowsMsiZip,
    Unknown,
}

pub fn artifact_kind_from_url(url: &str) -> ArtifactKind {
    let lower = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    if lower.ends_with(".app.tar.gz") {
        ArtifactKind::MacosAppTarGz
    } else if lower.ends_with(".appimage") || lower.ends_with(".appimage.tar.gz") {
        ArtifactKind::LinuxAppImage
    } else if lower.ends_with(".deb") {
        ArtifactKind::LinuxDeb
    } else if lower.ends_with(".rpm") {
        ArtifactKind::LinuxRpm
    } else if lower.ends_with(".nsis.zip") || lower.ends_with(".exe") {
        ArtifactKind::WindowsNsisZip
    } else if lower.ends_with(".msi.zip") || lower.ends_with(".msi") {
        ArtifactKind::WindowsMsiZip
    } else {
        ArtifactKind::Unknown
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallPlan {
    pub artifact_kind: ArtifactKind,
    pub method: InstallMethod,
    pub platform_behavior: PlatformInstallBehavior,
    /// aw-tauri's UI contract: even after installation it waits for the
    /// explicit "Restart Now" action. `Tx::relaunch`/`AppHandle::relaunch` is
    /// the central Rune counterpart, but this module never invokes it.
    pub explicit_user_restart_required: bool,
    /// This core never restarts the process itself. On Windows, however,
    /// Tauri's plugin default is for the installer to restart the app after
    /// the installer is launched; see `platform_behavior` for that platform
    /// caveat instead of treating this flag as a universal upstream guarantee.
    pub automatic_restart_allowed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsUpdateInstallMode {
    BasicUi,
    Quiet,
    Passive,
}

impl WindowsUpdateInstallMode {
    pub fn msiexec_args(self) -> &'static [&'static str] {
        match self {
            Self::BasicUi => &["/qb+"],
            Self::Quiet => &["/quiet"],
            Self::Passive => &["/passive"],
        }
    }

    pub fn nsis_args(self) -> &'static [&'static str] {
        match self {
            Self::Passive => &["/P"],
            Self::Quiet => &["/S"],
            Self::BasicUi => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformInstallBehavior {
    /// macOS `.app.tar.gz`: extract beside the app, atomically swap where the
    /// filesystem supports it, restore the prior bundle on failure, and use an
    /// administrator-privilege fallback when ownership requires it.
    MacosBundleReplacement,
    /// Linux AppImage: replace the running AppImage path with backup/restore;
    /// `.AppImage.tar.gz` first extracts the contained AppImage.
    AppImageReplacement,
    /// Linux deb: validate bytes as deb, write a temporary package, then try
    /// `pkexec dpkg -i`, graphical sudo through zenity/kdialog, and terminal sudo.
    DebPackageInstall,
    /// Linux rpm: same privilege chain with `rpm -U` after rpm validation.
    RpmPackageInstall,
    /// Windows installer: extract MSI/NSIS payload, invoke it with the mode
    /// shown, and exit the current process after ShellExecute succeeds. Tauri's
    /// plugin default is restart_after_install=true; upstream aw-tauri's custom
    /// progress UI assumes a manual restart, so central integration must verify
    /// the real Windows behavior before promising either copy.
    WindowsInstaller {
        mode: WindowsUpdateInstallMode,
        exits_process: bool,
        restart_after_install_default: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallMethod {
    ReplaceMacosAppBundle,
    ReplaceAppImage,
    RunNsisInstaller,
    RunMsiInstaller,
    SystemPackageManager,
    ManualOnly,
}

pub fn install_plan_for_offer(offer: &UpdateOffer) -> Result<InstallPlan, UpdateError> {
    let kind = artifact_kind_from_url(&offer.release.url);
    let (method, platform_behavior) = match kind {
        ArtifactKind::MacosAppTarGz => (
            InstallMethod::ReplaceMacosAppBundle,
            PlatformInstallBehavior::MacosBundleReplacement,
        ),
        ArtifactKind::LinuxAppImage => (
            InstallMethod::ReplaceAppImage,
            PlatformInstallBehavior::AppImageReplacement,
        ),
        ArtifactKind::WindowsNsisZip => (
            InstallMethod::RunNsisInstaller,
            PlatformInstallBehavior::WindowsInstaller {
                mode: WindowsUpdateInstallMode::Passive,
                exits_process: true,
                restart_after_install_default: true,
            },
        ),
        ArtifactKind::WindowsMsiZip => (
            InstallMethod::RunMsiInstaller,
            PlatformInstallBehavior::WindowsInstaller {
                mode: WindowsUpdateInstallMode::Passive,
                exits_process: true,
                restart_after_install_default: true,
            },
        ),
        ArtifactKind::LinuxDeb => (
            InstallMethod::SystemPackageManager,
            PlatformInstallBehavior::DebPackageInstall,
        ),
        ArtifactKind::LinuxRpm => (
            InstallMethod::SystemPackageManager,
            PlatformInstallBehavior::RpmPackageInstall,
        ),
        ArtifactKind::Unknown => {
            return Err(UpdateError::UnsupportedArtifact(offer.release.url.clone()));
        }
    };
    Ok(InstallPlan {
        artifact_kind: kind,
        method,
        platform_behavior,
        explicit_user_restart_required: true,
        automatic_restart_allowed: false,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostInstallDecision {
    /// Progress window exists: show Restart Now / Later controls.
    ShowReadyInProgressUi,
    /// Progress window could not be created: use upstream fallback confirmation.
    ShowFallbackRestartPrompt { body: String, title: &'static str },
}

pub fn post_install_decision(version: &str, progress_ui_available: bool) -> PostInstallDecision {
    if progress_ui_available {
        PostInstallDecision::ShowReadyInProgressUi
    } else {
        PostInstallDecision::ShowFallbackRestartPrompt {
            body: format!(
                "Update v{version} has been installed.\n\nRestart ActivityWatch now to apply it?"
            ),
            title: "Update Ready",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    InvalidManifest(String),
    InvalidVersion(String),
    MissingPlatform { key: String, available: Vec<String> },
    AllEndpointsFailed(Vec<TransportFailure>),
    InvalidPublicKey(String),
    MissingSignature,
    MissingSignedVersion,
    SignedVersionMismatch { signed: String, announced: String },
    SignatureVerificationFailed(String),
    TransportFailed(TransportFailure),
    UnsupportedArtifact(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidManifest(err) => write!(f, "invalid updater manifest: {err}"),
            Self::InvalidVersion(version) => write!(f, "invalid updater version: {version}"),
            Self::MissingPlatform { key, available } => write!(
                f,
                "updater manifest has no artifact for {key} (available: {})",
                available.join(", ")
            ),
            Self::AllEndpointsFailed(failures) => write!(
                f,
                "all updater endpoints failed: {}",
                failures
                    .iter()
                    .map(|failure| format!("{} ({})", failure.url, failure.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            Self::InvalidPublicKey(err) => write!(f, "invalid updater public key: {err}"),
            Self::MissingSignature => write!(f, "updater artifact has no signature"),
            Self::MissingSignedVersion => {
                write!(f, "updater signature does not carry a signed version")
            }
            Self::SignedVersionMismatch { signed, announced } => write!(
                f,
                "updater artifact was signed for version {signed}, not announced version {announced}"
            ),
            Self::SignatureVerificationFailed(err) => {
                write!(f, "updater signature verification failed: {err}")
            }
            Self::TransportFailed(err) => {
                write!(
                    f,
                    "updater artifact download failed from {}: {}",
                    err.url, err.message
                )
            }
            Self::UnsupportedArtifact(url) => write!(f, "unsupported updater artifact: {url}"),
        }
    }
}

impl std::error::Error for UpdateError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn config(version: &str) -> UpdaterConfig {
        UpdaterConfig {
            current_version: version.into(),
            endpoints: vec!["https://example.test/{{target}}/{{arch}}/{{current_version}}".into()],
            public_key: valid_public_key(),
            auto_download: true,
            target: PlatformTarget {
                os: "darwin",
                arch: "aarch64",
                family: ArtifactFamily::MacosApp,
            },
            testing_profile: false,
            self_update: SelfUpdateSupport::SupportedInstaller,
            require_signed_version: false,
            allow_downgrades: false,
        }
    }

    fn valid_public_key() -> String {
        // The upstream checked-in key from aw-tauri tauri.conf.json.
        "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IERDOEZGQzlEN0NERDlGQjAKUldTd245MThuZnlQM0Q1Z0JuT0RZU0JEVUxlT0x5TGc0Q09YbVZadHFwRllsRDFRMFJ2eTFtUEYK".into()
    }

    fn manifest(version: &str) -> UpdateManifest {
        UpdateManifest {
            version: version.into(),
            notes: Some("notes".into()),
            pub_date: Some("2025-01-01T00:00:00Z".into()),
            platforms: Some(BTreeMap::from([(
                "darwin-aarch64".into(),
                PlatformRelease {
                    signature: "sig".into(),
                    url: "https://example.test/activitywatch.app.tar.gz".into(),
                },
            )])),
            url: None,
            signature: None,
        }
    }

    fn dynamic_manifest(version: &str) -> UpdateManifest {
        UpdateManifest {
            version: version.into(),
            notes: Some("dynamic notes".into()),
            pub_date: None,
            platforms: None,
            url: Some("https://example.test/resolved/activitywatch.app.tar.gz".into()),
            signature: Some("dynamic-sig".into()),
        }
    }

    #[test]
    fn semver_precedence_matches_release_prerelease_rules() {
        assert!(
            Version::parse("0.14.0")
                .unwrap()
                .compare_precedence(&Version::parse("0.14.0-beta.5").unwrap())
                == Ordering::Greater
        );
        assert!(
            Version::parse("0.14.0-beta.5")
                .unwrap()
                .compare_precedence(&Version::parse("0.14.0-beta.10").unwrap())
                == Ordering::Less
        );
        assert!(
            Version::parse("0.14.0-alpha.1")
                .unwrap()
                .compare_precedence(&Version::parse("0.14.0-beta.1").unwrap())
                == Ordering::Less
        );
        assert!(
            Version::parse("0.14.0+build.1")
                .unwrap()
                .compare_precedence(&Version::parse("0.14.0+build.2").unwrap())
                == Ordering::Equal
        );
        assert!(
            Version::parse("0.14.0-99999999999999999999999999")
                .unwrap()
                .compare_precedence(&Version::parse("0.14.0-100000000000000000000000000").unwrap())
                == Ordering::Less
        );
    }

    #[test]
    fn rejects_non_semver_versions() {
        for version in ["0.14", "00.14.0", "0.14.0b01", "", "1.2.3-"] {
            assert!(Version::parse(version).is_err(), "{version}");
        }
    }

    #[test]
    fn env_values_match_upstream_truthy_set() {
        for value in ["1", "true", "TRUE", "yes", "on"] {
            assert!(env_value_disables_updates(Some(value)));
        }
        for value in ["0", "false", "no", "off", ""] {
            assert!(!env_value_disables_updates(Some(value)));
        }
        assert!(!env_value_disables_updates(None));
    }

    #[test]
    fn testing_profile_does_not_disable_update_checks() {
        let mut cfg = config("0.14.0");
        cfg.testing_profile = true;
        assert_eq!(eligibility(&cfg, None), Eligibility::Ready);
    }

    #[test]
    fn missing_endpoint_key_or_portable_build_disable_self_update() {
        let mut cfg = config("0.14.0");
        cfg.endpoints.clear();
        assert_eq!(
            eligibility(&cfg, None),
            Eligibility::Disabled(UpdateDisabledReason::NoEndpoints)
        );
        let mut cfg = config("0.14.0");
        cfg.public_key.clear();
        assert_eq!(
            eligibility(&cfg, None),
            Eligibility::Disabled(UpdateDisabledReason::NoPublicKey)
        );
        let mut cfg = config("0.14.0");
        cfg.self_update = SelfUpdateSupport::UnsupportedPortable;
        assert_eq!(
            eligibility(&cfg, None),
            Eligibility::Disabled(UpdateDisabledReason::SelfUpdateUnsupported)
        );
    }

    #[test]
    fn manifest_evaluation_selects_exact_platform_and_requires_newer_version() {
        let cfg = config("0.14.0");
        let newer = manifest("0.14.1");
        let availability = evaluate_manifest(&cfg, &newer).unwrap();
        let UpdateAvailability::Ready(offer) = availability else {
            panic!("expected update");
        };
        assert_eq!(offer.platform_key, "darwin-aarch64");
        assert_eq!(
            offer.prompt_body(),
            "Version 0.14.1 is available.\n\nDownload and install this update?\n\nRelease notes:\nnotes"
        );
        assert_eq!(
            evaluate_manifest(&cfg, &manifest("0.14.0")).unwrap(),
            UpdateAvailability::UpToDate
        );
        assert_eq!(
            evaluate_manifest(&cfg, &manifest("0.13.9")).unwrap(),
            UpdateAvailability::UpToDate
        );
    }

    #[test]
    fn static_manifest_prefers_installer_key_then_falls_back_to_base_key() {
        let cfg = config("0.14.0");
        assert_eq!(cfg.target.updater_key(), "darwin-aarch64-app");
        assert_eq!(
            cfg.target.candidate_keys(),
            vec![
                "darwin-aarch64-app".to_string(),
                "darwin-aarch64".to_string()
            ]
        );

        let mut both = manifest("0.14.1");
        let platforms = both.platforms.as_mut().unwrap();
        platforms.insert(
            "darwin-aarch64-app".into(),
            PlatformRelease {
                signature: "preferred-sig".into(),
                url: "https://example.test/preferred.app.tar.gz".into(),
            },
        );
        let (key, release) = select_release(&both, &cfg.target).unwrap();
        assert_eq!(key, "darwin-aarch64-app");
        assert_eq!(release.signature, "preferred-sig");

        let (key, release) = select_release(&manifest("0.14.1"), &cfg.target).unwrap();
        assert_eq!(key, "darwin-aarch64");
        assert_eq!(release.signature, "sig");
    }

    #[test]
    fn dynamic_manifest_is_already_platform_resolved() {
        let cfg = config("0.14.0");
        let UpdateAvailability::Ready(offer) =
            evaluate_manifest(&cfg, &dynamic_manifest("0.14.1")).unwrap()
        else {
            panic!("expected update");
        };
        assert_eq!(offer.platform_key, "dynamic");
        assert_eq!(offer.release.signature, "dynamic-sig");
        assert!(offer.release.url.contains("/resolved/"));
    }

    #[test]
    fn manifest_json_accepts_name_alias_and_rejects_incomplete_dynamic_shape() {
        let aliased = br#"{"name":"0.14.1","url":"https://example.test/a","signature":"s"}"#;
        assert_eq!(
            UpdateManifest::from_json(aliased).unwrap().version,
            "0.14.1"
        );
        let incomplete = br#"{"version":"0.14.1","url":"https://example.test/a"}"#;
        assert!(UpdateManifest::from_json(incomplete).is_err());
    }

    #[test]
    fn manifest_json_rejects_invalid_pub_date_and_artifact_urls() {
        let bad_date = br#"{"version":"0.14.1","pub_date":"yesterday","url":"https://example.test/a","signature":"s"}"#;
        assert!(UpdateManifest::from_json(bad_date).is_err());
        let bad_dynamic_url = br#"{"version":"0.14.1","url":"not a url","signature":"s"}"#;
        assert!(UpdateManifest::from_json(bad_dynamic_url).is_err());
        let bad_platform_url = br#"{"version":"0.14.1","platforms":{"linux-x86_64-appimage":{"url":"not a url","signature":"s"}}}"#;
        assert!(UpdateManifest::from_json(bad_platform_url).is_err());
    }

    #[test]
    fn allow_downgrades_models_tauri_opt_in() {
        let mut cfg = config("0.14.1");
        assert_eq!(
            evaluate_manifest(&cfg, &manifest("0.14.0")).unwrap(),
            UpdateAvailability::UpToDate
        );
        cfg.allow_downgrades = true;
        assert!(matches!(
            evaluate_manifest(&cfg, &manifest("0.14.0")).unwrap(),
            UpdateAvailability::Ready(_)
        ));
    }

    #[test]
    fn build_metadata_uses_rust_semver_derived_order_like_tauri() {
        let cfg = config("0.14.0+build.1");
        assert!(matches!(
            evaluate_manifest(&cfg, &manifest("0.14.0+build.2")).unwrap(),
            UpdateAvailability::Ready(_)
        ));
        assert_eq!(
            evaluate_manifest(&cfg, &manifest("0.14.0+build.1")).unwrap(),
            UpdateAvailability::UpToDate
        );
    }

    #[test]
    fn signed_version_shape_matches_tauri_rules() {
        let trusted = "timestamp:1700000000\tfile:app.tar.gz\tversion:v0.14.1";
        assert_eq!(
            signed_version_from_trusted_comment(trusted),
            Some("v0.14.1")
        );
        assert!(signed_version_matches("v0.14.1", "0.14.1"));
        assert!(verify_signed_version_shape(trusted, "0.14.1", true).is_ok());
        assert!(verify_signed_version_shape("timestamp:1", "0.14.1", false).is_ok());
        assert_eq!(
            verify_signed_version_shape("timestamp:1", "0.14.1", true),
            Err(UpdateError::MissingSignedVersion)
        );
        assert!(matches!(
            verify_signed_version_shape(trusted, "0.14.2", true),
            Err(UpdateError::SignedVersionMismatch { .. })
        ));
    }

    #[test]
    fn linux_deb_and_rpm_have_distinct_platform_keys() {
        let deb = PlatformTarget {
            os: "linux",
            arch: "x86_64",
            family: ArtifactFamily::LinuxDeb,
        };
        let rpm = PlatformTarget {
            os: "linux",
            arch: "x86_64",
            family: ArtifactFamily::LinuxRpm,
        };
        assert_eq!(deb.updater_key(), "linux-x86_64-deb");
        assert_eq!(rpm.updater_key(), "linux-x86_64-rpm");
    }

    #[test]
    fn endpoint_templates_are_interpolated_like_tauri() {
        assert_eq!(
            render_endpoint(&config("0.14.0").endpoints[0], &config("0.14.0")),
            "https://example.test/darwin/aarch64/0.14.0"
        );
        let mut cfg = config("0.14.0+build.1");
        cfg.endpoints = vec![
            "https://example.test/{{target}}/{{arch}}/{{bundle_type}}/{{current_version}}".into(),
        ];
        assert_eq!(
            render_endpoint(&cfg.endpoints[0], &cfg),
            "https://example.test/darwin/aarch64/app/0.14.0%2Bbuild.1"
        );
    }

    struct FixtureTransport {
        manifest: Vec<u8>,
        requested: RefCell<Vec<String>>,
    }

    impl UpdateTransport for FixtureTransport {
        fn fetch(&self, url: &str) -> Result<FetchOutcome, TransportFailure> {
            self.requested.borrow_mut().push(url.to_string());
            Ok(FetchOutcome::Manifest(self.manifest.clone()))
        }

        fn download(
            &self,
            _url: &str,
            progress: &mut dyn FnMut(usize, Option<u64>),
        ) -> Result<Vec<u8>, TransportFailure> {
            progress(3, Some(6));
            progress(3, Some(6));
            Ok(b"bytes".to_vec())
        }
    }

    #[test]
    fn transport_fixture_checks_manifest_once() {
        let transport = FixtureTransport {
            manifest: serde_json::to_vec(&manifest("0.14.1")).unwrap(),
            requested: RefCell::new(Vec::new()),
        };
        let outcome = check_for_update(&config("0.14.0"), &transport, None).unwrap();
        assert!(matches!(outcome, UpdateAvailability::Ready(_)));
        assert_eq!(
            transport.requested.borrow().as_slice(),
            ["https://example.test/darwin/aarch64/0.14.0"]
        );
    }

    struct SequenceTransport {
        outcomes: RefCell<Vec<FetchOutcome>>,
        requested: RefCell<Vec<String>>,
    }

    impl UpdateTransport for SequenceTransport {
        fn fetch(&self, url: &str) -> Result<FetchOutcome, TransportFailure> {
            self.requested.borrow_mut().push(url.to_string());
            let mut outcomes = self.outcomes.borrow_mut();
            if outcomes.is_empty() {
                return Err(TransportFailure {
                    url: url.to_string(),
                    message: "no fixture outcome".into(),
                });
            }
            Ok(outcomes.remove(0))
        }

        fn download(
            &self,
            url: &str,
            _progress: &mut dyn FnMut(usize, Option<u64>),
        ) -> Result<Vec<u8>, TransportFailure> {
            Err(TransportFailure {
                url: url.to_string(),
                message: "unexpected download".into(),
            })
        }
    }

    #[test]
    fn invalid_endpoint_manifest_falls_through_to_next_endpoint() {
        let mut cfg = config("0.14.0");
        cfg.endpoints = vec![
            "https://one.test/latest.json".into(),
            "https://two.test/latest.json".into(),
        ];
        let transport = SequenceTransport {
            outcomes: RefCell::new(vec![
                FetchOutcome::Manifest(b"not json".to_vec()),
                FetchOutcome::Manifest(serde_json::to_vec(&manifest("0.14.1")).unwrap()),
            ]),
            requested: RefCell::new(Vec::new()),
        };
        assert!(matches!(
            check_for_update(&cfg, &transport, None).unwrap(),
            UpdateAvailability::Ready(_)
        ));
        assert_eq!(
            transport.requested.borrow().as_slice(),
            [
                "https://one.test/latest.json",
                "https://two.test/latest.json"
            ]
        );
    }

    #[test]
    fn no_content_endpoint_means_up_to_date_without_trying_later_endpoints() {
        let mut cfg = config("0.14.0");
        cfg.endpoints = vec![
            "https://one.test/latest.json".into(),
            "https://two.test/latest.json".into(),
        ];
        let transport = SequenceTransport {
            outcomes: RefCell::new(vec![FetchOutcome::NoContent]),
            requested: RefCell::new(Vec::new()),
        };
        assert_eq!(
            check_for_update(&cfg, &transport, None).unwrap(),
            UpdateAvailability::UpToDate
        );
        assert_eq!(
            transport.requested.borrow().as_slice(),
            ["https://one.test/latest.json"]
        );
    }

    #[test]
    fn upstream_public_key_envelope_parses() {
        let key = MinisignPublicKey::parse_tauri_pubkey(&valid_public_key()).unwrap();
        assert_eq!(key.key_id_hex(), "dc8ffc9d7cdd9fb0");
        assert_ne!(key.key_bytes, [0u8; 32]);
        assert!(MinisignPublicKey::parse_tauri_pubkey("bad").is_err());
    }

    struct CaptureVerifier {
        called: RefCell<bool>,
    }

    impl SignatureVerifier for CaptureVerifier {
        fn verify(
            &self,
            public_key: &MinisignPublicKey,
            signature: &str,
            artifact: &[u8],
            announced_version: &str,
            require_signed_version: bool,
        ) -> Result<(), SignatureVerificationFailure> {
            self.called.replace(true);
            assert_eq!(public_key.key_id_hex(), "dc8ffc9d7cdd9fb0");
            assert_eq!(signature, "sig");
            assert_eq!(artifact, b"bytes");
            assert_eq!(announced_version, "0.14.1");
            assert!(!require_signed_version);
            Ok(())
        }
    }

    #[test]
    fn verification_shape_uses_parsed_public_key_manifest_signature_and_bytes() {
        let cfg = config("0.14.0");
        let UpdateAvailability::Ready(offer) =
            evaluate_manifest(&cfg, &manifest("0.14.1")).unwrap()
        else {
            panic!("expected offer");
        };
        let verifier = CaptureVerifier {
            called: RefCell::new(false),
        };
        verify_downloaded_artifact(&cfg, &offer, b"bytes", &verifier).unwrap();
        assert!(*verifier.called.borrow());
    }

    #[test]
    fn download_pipeline_reports_progress_verifies_and_plans_without_installing() {
        let cfg = config("0.14.0");
        let UpdateAvailability::Ready(offer) =
            evaluate_manifest(&cfg, &manifest("0.14.1")).unwrap()
        else {
            panic!("expected offer");
        };
        let transport = FixtureTransport {
            manifest: Vec::new(),
            requested: RefCell::new(Vec::new()),
        };
        let verifier = CaptureVerifier {
            called: RefCell::new(false),
        };
        let progress_events = RefCell::new(Vec::new());
        let downloaded =
            download_and_verify_offer(&cfg, &offer, &transport, &verifier, &mut |update| {
                progress_events.borrow_mut().push(update)
            })
            .unwrap();
        assert_eq!(downloaded.bytes, b"bytes");
        assert_eq!(
            downloaded.install_plan.method,
            InstallMethod::ReplaceMacosAppBundle
        );
        assert_eq!(progress_events.borrow().len(), 2);
        assert!(*verifier.called.borrow());
    }

    #[test]
    fn progress_matches_upstream_log_ui_throttling() {
        let mut tracker = ProgressTracker::default();
        let first = tracker.on_chunk(50, Some(1000));
        assert!(first.should_log);
        assert!(first.should_update_ui);
        assert_eq!(first.percent, Some(5.0));
        let second = tracker.on_chunk(40, Some(1000));
        assert!(!second.should_log);
        assert!(second.should_update_ui);
        let third = tracker.on_chunk(10, Some(1000));
        assert!(third.should_log); // crosses into the 10% bucket
    }

    #[test]
    fn unknown_total_progress_uses_256kib_status_threshold() {
        let mut tracker = ProgressTracker::default();
        assert!(tracker.on_chunk(1, None).unknown_size_status);
        assert!(!tracker.on_chunk(100, None).unknown_size_status);
        assert!(tracker.on_chunk(256 * 1024, None).unknown_size_status);
    }

    #[test]
    fn acta_config_uses_acta_feed_and_disables_unsigned_portable_builds() {
        let cfg = UpdaterConfig::acta("0.1.0".into(), true);
        assert_eq!(cfg.endpoints, [ACTA_STANDARD_ENDPOINT]);
        assert!(cfg.public_key.is_empty());
        assert!(matches!(
            eligibility(&cfg, None),
            Eligibility::Disabled(UpdateDisabledReason::NoPublicKey)
                | Eligibility::Disabled(UpdateDisabledReason::SelfUpdateUnsupported)
        ));
    }

    #[test]
    fn artifact_family_detection_distinguishes_bundle_types() {
        assert_eq!(
            artifact_family_for(
                "macos",
                std::path::Path::new("/Applications/Acta.app/Contents/MacOS/aw-app"),
                None,
                None,
            ),
            ArtifactFamily::MacosApp
        );
        assert_eq!(
            artifact_family_for(
                "linux",
                std::path::Path::new("/home/u/Acta.AppImage"),
                Some("/home/u/Acta.AppImage"),
                None,
            ),
            ArtifactFamily::LinuxAppImage
        );
        assert_eq!(
            artifact_family_for(
                "linux",
                std::path::Path::new("/usr/bin/aw-app"),
                None,
                Some("deb")
            ),
            ArtifactFamily::LinuxDeb
        );
        assert_eq!(
            artifact_family_for(
                "windows",
                std::path::Path::new("C:/Program Files/Acta/aw-app.exe"),
                None,
                Some("nsis"),
            ),
            ArtifactFamily::WindowsNsis
        );
        assert_eq!(
            artifact_family_for("macos", std::path::Path::new("/tmp/aw-app"), None, None),
            ArtifactFamily::Portable
        );
    }

    #[test]
    fn portable_family_disables_self_update_support() {
        assert_eq!(
            self_update_support_for_family(ArtifactFamily::Portable),
            SelfUpdateSupport::UnsupportedPortable
        );
        assert_eq!(
            self_update_support_for_family(ArtifactFamily::MacosApp),
            SelfUpdateSupport::SupportedInstaller
        );
    }

    #[test]
    fn install_plan_models_no_automatic_restart() {
        let cfg = config("0.14.0");
        let UpdateAvailability::Ready(offer) =
            evaluate_manifest(&cfg, &manifest("0.14.1")).unwrap()
        else {
            panic!("expected offer");
        };
        let plan = install_plan_for_offer(&offer).unwrap();
        assert_eq!(plan.method, InstallMethod::ReplaceMacosAppBundle);
        assert!(plan.explicit_user_restart_required);
        assert!(!plan.automatic_restart_allowed);
        assert_eq!(
            post_install_decision("0.14.1", false),
            PostInstallDecision::ShowFallbackRestartPrompt {
                body:
                    "Update v0.14.1 has been installed.\n\nRestart ActivityWatch now to apply it?"
                        .into(),
                title: "Update Ready",
            }
        );
    }
}
