//! Platform login-item registration for the Rust shell.
//!
//! This module intentionally implements the operating-system entries itself
//! instead of depending on Tauri.  The file formats and detection rules follow
//! aw-tauri's `autostart.rs`, `autostart_entry.rs`, and
//! `docs/autostart-detection-spec.md`: user-level entries are authoritative,
//! externally managed entries are detected without being overwritten, and the
//! configured command-line arguments are preserved verbatim.
//!
//! The public functions use the real user machine.  All parsing/rendering and
//! state detection is split into pure or path-injected helpers so tests only
//! write in temporary directories.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Application identity used by upstream ActivityWatch login entries.
///
/// Keeping this spelling is deliberate: existing upstream installs use
/// `aw-tauri.desktop`, `aw-tauri.plist`, and a same-named Windows Run value.
/// Detecting and refreshing those entries is part of migration parity.
const DEFAULT_APP_NAME: &str = "aw-tauri";
#[cfg(any(target_os = "linux", test))]
const LEGACY_AW_QT_NAME: &str = "aw-qt";

/// Rich autostart state from the upstream detection specification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AutostartState {
    /// This shell's user-level entry exists and is active.
    OwnEnabled,
    /// This shell's user-level entry exists but is disabled in place.
    OwnDisabled,
    /// This shell's entry exists, but points at a different ActivityWatch
    /// executable (for example a moved AppImage or development binary).
    OwnMismatched {
        /// Executable recorded in the entry.
        registered: String,
        /// Executable this process would write now.
        expected: String,
    },
    /// An installer, package, systemd unit, systemwide file, or manual user
    /// entry already manages ActivityWatch.  The app must not create a second
    /// entry in this state.
    ExternalManaged {
        /// Human-readable source description.
        source: String,
    },
    /// No usable entry was found.
    Off,
}

/// A redacted, structured snapshot suitable for the shell UI.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutostartStatus {
    /// Whether login startup is currently active.
    pub enabled: bool,
    /// Ownership and enablement classification.
    pub state: AutostartState,
    /// User-level entry path, where the platform exposes one.
    pub entry_path: Option<PathBuf>,
    /// Executable recorded by the detected entry, if readable.
    pub executable: Option<String>,
    /// Arguments recorded by the detected entry, if readable.
    pub arguments: Vec<String>,
    /// Non-secret explanations for legacy, mismatched, external, or unsupported
    /// states.  Paths may be shown because users need them to repair entries;
    /// entry contents and command output are never copied here verbatim.
    pub diagnostics: Vec<String>,
}

impl AutostartStatus {
    fn off(diagnostics: Vec<String>) -> Self {
        Self {
            enabled: false,
            state: AutostartState::Off,
            entry_path: None,
            executable: None,
            arguments: Vec::new(),
            diagnostics,
        }
    }
}

/// Whether ActivityWatch is currently active as a login item.
pub fn is_enabled() -> Result<bool, String> {
    autostart_status().map(|status| status.enabled)
}

/// Enable ActivityWatch at login.
///
/// On Linux this writes only the user-level XDG entry.  On macOS this writes
/// the per-user LaunchAgent and asks launchd to bootstrap it.  On Windows it
/// writes the per-user Run registry value.  If an external enabled entry is
/// detected first, this returns an error rather than creating a duplicate.
pub fn enable() -> Result<(), String> {
    enable_with_config(&AutostartConfig::detect())
}

/// Disable ActivityWatch at login.
///
/// Only the entry owned by this application identity is removed.  External
/// installer/package entries are left untouched and reported as an error so
/// callers do not pretend they can control them.
pub fn disable() -> Result<(), String> {
    disable_with_config(&AutostartConfig::detect())
}

/// Read the current operating-system autostart state.
pub fn autostart_status() -> Result<AutostartStatus, String> {
    status_with_config(&AutostartConfig::detect())
}

/// Read only the explanatory diagnostics from [`autostart_status`].
pub fn autostart_diagnostics() -> Result<Vec<String>, String> {
    autostart_status().map(|status| status.diagnostics)
}

/// Environment-dependent settings.  Keeping this private preserves the small
/// public seam while tests in this module can inject every machine-dependent
/// path and disable process execution.
#[derive(Clone, Debug)]
struct AutostartConfig {
    app_name: String,
    home: PathBuf,
    executable: PathBuf,
    arguments: Vec<String>,
    #[allow(dead_code)]
    xdg_config_home: Option<PathBuf>,
    #[allow(dead_code)]
    xdg_config_dirs: Vec<PathBuf>,
    #[cfg(any(target_os = "linux", test))]
    check_systemd: bool,
    macos_include_system_launchagents: bool,
    #[cfg(any(target_os = "macos", test))]
    check_macos_login_items: bool,
    run_launchctl: bool,
}

impl AutostartConfig {
    fn detect() -> Self {
        let home = env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("USERPROFILE")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let executable = expected_registered_path();
        let arguments = configured_arguments();
        Self {
            app_name: autostart_app_name(),
            home,
            executable,
            arguments,
            xdg_config_home: env::var_os("XDG_CONFIG_HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from),
            xdg_config_dirs: env::var_os("XDG_CONFIG_DIRS")
                .filter(|value| !value.is_empty())
                .map(|value| env::split_paths(&value).collect())
                .unwrap_or_else(|| vec![PathBuf::from("/etc/xdg")]),
            macos_include_system_launchagents: true,
            #[cfg(any(target_os = "linux", test))]
            check_systemd: true,
            #[cfg(any(target_os = "macos", test))]
            check_macos_login_items: true,
            run_launchctl: true,
        }
    }

    #[cfg(test)]
    fn test(home: PathBuf, executable: PathBuf) -> Self {
        Self {
            app_name: DEFAULT_APP_NAME.to_string(),
            home,
            executable,
            arguments: vec!["--profile".into(), "research".into()],
            xdg_config_home: None,
            xdg_config_dirs: Vec::new(),
            macos_include_system_launchagents: false,
            check_systemd: false,
            check_macos_login_items: false,
            run_launchctl: false,
        }
    }
}

/// Upstream profile validation: lowercase alphanumeric plus `-`/`_`, at most
/// 32 chars, starting with a letter.  Besides compatibility, this guarantees a
/// profile can never become path traversal in a plist/desktop filename.
fn valid_profile(profile: &str) -> bool {
    !profile.is_empty()
        && profile.len() <= 32
        && profile
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase())
        && profile
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

fn current_profile() -> String {
    env::var("AW_PROFILE")
        .ok()
        .filter(|profile| valid_profile(profile))
        .unwrap_or_else(|| "default".into())
}

fn autostart_app_name() -> String {
    let profile = current_profile();
    if profile == "default" {
        DEFAULT_APP_NAME.to_string()
    } else {
        format!("{DEFAULT_APP_NAME}-{profile}")
    }
}

/// Upstream preserves named profiles in login entries because macOS Login
/// Items silently drops extra arguments; a LaunchAgent's ProgramArguments does
/// not.  The default profile intentionally has no argument, matching upstream.
fn configured_arguments() -> Vec<String> {
    let profile = current_profile();
    if profile == "default" {
        Vec::new()
    } else {
        vec!["--profile".into(), profile]
    }
}

/// The executable path that should be registered.
///
/// On Linux an AppImage registers `$APPIMAGE`, not the transient executable in
/// the FUSE mount.  This is the only packaged-vs-development path distinction
/// upstream defines; otherwise the current executable is used verbatim.
fn expected_registered_path() -> PathBuf {
    #[cfg(target_os = "linux")]
    let appimage = env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    #[cfg(not(target_os = "linux"))]
    let appimage: Option<PathBuf> = None;

    expected_registered_path_with(appimage, current_executable_path())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_APP_NAME))
}

/// Resolve the running executable the way the upstream plugin does.  macOS
/// canonicalizes `current_exe` before writing it; Linux intentionally uses the
/// noncanonical executable unless `$APPIMAGE` wins above, because the AppImage
/// path is the stable packaged identity.
fn current_executable_path() -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    #[cfg(target_os = "macos")]
    return Some(executable.canonicalize().unwrap_or(executable));
    #[cfg(not(target_os = "macos"))]
    Some(executable)
}

fn expected_registered_path_with(
    appimage: Option<PathBuf>,
    current_exe: Option<PathBuf>,
) -> Option<PathBuf> {
    appimage.or(current_exe)
}

fn raw_status_with_config(config: &AutostartConfig) -> Result<AutostartStatus, String> {
    #[cfg(target_os = "macos")]
    return macos_status(config);
    #[cfg(target_os = "linux")]
    return linux_status(config);
    #[cfg(windows)]
    return windows_status(config);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = config;
        Ok(AutostartStatus::off(vec![
            "autostart is not implemented on this operating system".into(),
        ]))
    }
}

fn status_with_config(config: &AutostartConfig) -> Result<AutostartStatus, String> {
    let mut status = raw_status_with_config(config)?;
    status.arguments = redact_arguments(&status.arguments);
    Ok(status)
}

/// Redact common credential-carrying argument forms before user-controlled
/// entry contents cross the public UI boundary.  Detection and rewriting use
/// the raw parsed values internally; this transformation is only for display
/// and diagnostics.  It deliberately handles both `--token=value` and
/// `--token value` without treating ordinary profile/port arguments as secrets.
fn redact_arguments(arguments: &[String]) -> Vec<String> {
    fn sensitive_key(key: &str) -> bool {
        let key = key
            .trim_start_matches('-')
            .trim_end_matches(':')
            .to_ascii_lowercase();
        matches!(
            key.as_str(),
            "password"
                | "passwd"
                | "token"
                | "secret"
                | "api-key"
                | "apikey"
                | "auth"
                | "credential"
                | "credentials"
                | "access-key"
                | "client-secret"
        )
    }

    let mut redact_next = false;
    arguments
        .iter()
        .map(|argument| {
            if redact_next {
                redact_next = false;
                return "<redacted>".to_string();
            }
            if let Some((key, _value)) = argument.split_once('=') {
                if sensitive_key(key) {
                    return format!("{key}=<redacted>");
                }
            } else if sensitive_key(argument) {
                redact_next = true;
            }
            argument.clone()
        })
        .collect()
}

#[derive(Debug, Eq, PartialEq)]
enum EnableDecision {
    Write,
    Noop,
    Refuse(String),
}

fn enable_decision(status: &AutostartStatus) -> EnableDecision {
    // The upstream decision table makes an already-enabled own entry a no-op.
    // Besides avoiding needless writes, this prevents a macOS bootstrap refresh
    // from restarting a login item merely because the user clicked Enable twice.
    if status.state == AutostartState::OwnEnabled {
        return EnableDecision::Noop;
    }
    if matches!(status.state, AutostartState::ExternalManaged { .. }) {
        if status.enabled {
            // An enabled installer/package entry already satisfies the user's
            // requested state. Upstream's decision table treats Enable as a
            // no-op here; creating a second owned entry would start the app twice.
            return EnableDecision::Noop;
        }
        return EnableDecision::Refuse(format!(
            "autostart is externally managed ({}); refusing to create a duplicate entry",
            external_source(&status.state)
        ));
    }
    EnableDecision::Write
}

fn enable_with_config(config: &AutostartConfig) -> Result<(), String> {
    let status = status_with_config(config)?;
    match enable_decision(&status) {
        EnableDecision::Noop => return Ok(()),
        EnableDecision::Refuse(error) => return Err(error),
        EnableDecision::Write => {}
    }
    platform_enable(config)?;

    // As upstream does, do not trust a successful mutation call: read the OS
    // entry back so a silent no-op cannot be reported as success.
    let actual = status_with_config(config)?;
    if actual.enabled && actual.state == AutostartState::OwnEnabled {
        Ok(())
    } else {
        Err(format!(
            "autostart did not reach enabled state after writing (state: {:?})",
            actual.state
        ))
    }
}

fn platform_enable(config: &AutostartConfig) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos_enable(config);
    #[cfg(target_os = "linux")]
    return linux_enable(config);
    #[cfg(windows)]
    return windows_enable(config);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = config;
        Err("autostart is not implemented on this operating system".into())
    }
}

fn disable_with_config(config: &AutostartConfig) -> Result<(), String> {
    let status = status_with_config(config)?;
    if matches!(status.state, AutostartState::ExternalManaged { .. }) {
        return Err(format!(
            "autostart is externally managed ({}); remove it with that source",
            external_source(&status.state)
        ));
    }
    platform_disable(config)?;
    let actual = status_with_config(config)?;
    if matches!(
        actual.state,
        AutostartState::OwnEnabled
            | AutostartState::OwnDisabled
            | AutostartState::OwnMismatched { .. }
    ) {
        Err(format!(
            "own autostart entry is still present after removal (state: {:?})",
            actual.state
        ))
    } else {
        Ok(())
    }
}

fn platform_disable(config: &AutostartConfig) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos_disable(config);
    #[cfg(target_os = "linux")]
    return linux_disable(config);
    #[cfg(windows)]
    return windows_disable(config);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = config;
        Err("autostart is not implemented on this operating system".into())
    }
}

fn external_source(state: &AutostartState) -> &str {
    match state {
        AutostartState::ExternalManaged { source } => source,
        _ => "unknown",
    }
}

// ---------------------------------------------------------------------------
// Shared path/command helpers

fn executable_matches_path(executable: &str, expected: &Path) -> bool {
    let executable = Path::new(executable);
    if executable == expected {
        return true;
    }
    match (executable.canonicalize(), expected.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn is_activitywatch_executable(executable: &str) -> bool {
    let name = executable.rsplit(['/', '\\']).next().unwrap_or("");
    matches!(
        name,
        "aw-tauri"
            | "aw-tauri.exe"
            | "aw-app"
            | "aw-app.exe"
            | "activitywatch"
            | "activitywatch.exe"
            | "aw-qt"
            | "aw-qt.exe"
            | "aw"
            | "aw.exe"
            | "aw.AppImage"
    ) || (name.starts_with("aw-") && name.ends_with(".AppImage"))
}

#[cfg(any(target_os = "linux", test))]
fn is_entry_hidden(contents: &str) -> bool {
    contents
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case("hidden=true"))
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        // XML normalizes literal CR/CRLF in text; a numeric reference preserves it.
        .replace('\r', "&#13;")
}

fn xml_unescape(value: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos + 1..];
        let end = rest.find(';')?;
        let entity = &rest[..end];
        let decoded = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                let code = u32::from_str_radix(&entity[2..], 16).ok()?;
                char::from_u32(code)?
            }
            _ if entity.starts_with('#') => {
                let code = entity[1..].parse::<u32>().ok()?;
                char::from_u32(code)?
            }
            _ => return None,
        };
        out.push(decoded);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Resolve a symlink chain without requiring the final target to exist.  This
/// mirrors upstream `config_edit::write_atomic`: a symlinked user entry is
/// updated through its link instead of being replaced by an unrelated file.
fn resolve_symlinks(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    for _ in 0..40 {
        let is_link = fs::symlink_metadata(&current)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false);
        if !is_link {
            break;
        }
        match fs::read_link(&current) {
            Ok(link) if link.is_absolute() => current = link,
            Ok(link) => {
                current = current
                    .parent()
                    .map(|parent| parent.join(&link))
                    .unwrap_or(link);
            }
            Err(_) => break,
        }
    }
    current
}

/// Replace `path` atomically: write and flush a sibling temporary file, retain
/// permissions when replacing an existing file, then rename.  Failure never
/// leaves the temporary file behind.
fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    let target = resolve_symlinks(path);
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(
        ".{}.tmp-{}",
        target
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("autostart"),
        std::process::id()
    ));
    let result = (|| {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if let Ok(metadata) = fs::metadata(&target) {
            fs::set_permissions(&temporary, metadata.permissions())?;
        }
        fs::rename(&temporary, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

// ---------------------------------------------------------------------------
// macOS per-user LaunchAgent

#[cfg(any(target_os = "macos", test))]
fn macos_launchagents_dir_in(home: &Path) -> PathBuf {
    home.join("Library").join("LaunchAgents")
}

#[cfg(any(target_os = "macos", test))]
fn macos_entry_path_in(home: &Path, app_name: &str) -> PathBuf {
    macos_launchagents_dir_in(home).join(format!("{app_name}.plist"))
}

#[cfg(any(target_os = "macos", test))]
fn render_macos_plist(
    label: &str,
    executable: &Path,
    arguments: &[String],
) -> Result<String, String> {
    let executable = executable.to_str().ok_or_else(|| {
        "non-UTF-8 executable path cannot be represented in a launchd plist".to_string()
    })?;
    if label.is_empty() || label.contains(['<', '>', '&', '\n', '\r']) {
        return Err("invalid launchd label".into());
    }
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>",
    );
    out.push_str(&xml_escape(label));
    out.push_str(
        "</string>\n\
         \t<key>AssociatedBundleIdentifiers</key>\n\
         \t<array></array>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>",
    );
    out.push_str(&xml_escape(executable));
    out.push_str("</string>\n");
    for argument in arguments {
        if argument.contains('\0') {
            return Err("NUL is not valid in a launchd argument".into());
        }
        out.push_str("\t\t<string>");
        out.push_str(&xml_escape(argument));
        out.push_str("</string>\n");
    }
    out.push_str(
        "\t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         </dict>\n\
         </plist>\n",
    );
    Ok(out)
}

/// One XML tag significant to the tiny plist reader below.  Comments,
/// processing instructions, and doctype declarations are skipped so text that
/// merely looks like a plist key inside a comment can never become executable
/// state.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, Eq, PartialEq)]
struct PlistTag {
    name: String,
    start: usize,
    content_start: usize,
    end: bool,
}

#[cfg(any(target_os = "macos", test))]
fn next_plist_tag(contents: &str, mut position: usize) -> Option<PlistTag> {
    loop {
        let start = contents[position..].find('<')? + position;
        if contents[start..].starts_with("<!--") {
            position = contents[start + 4..].find("-->")? + start + 4 + 3;
            continue;
        }
        if contents[start..].starts_with("<?") {
            position = contents[start + 2..].find("?>")? + start + 2 + 2;
            continue;
        }
        if contents[start..].starts_with("<!") {
            let close = contents[start + 2..].find('>')? + start + 2;
            position = close + 1;
            continue;
        }

        let mut cursor = start + 1;
        let end = if contents.as_bytes().get(cursor) == Some(&b'/') {
            cursor += 1;
            true
        } else {
            false
        };
        let name_start = cursor;
        while cursor < contents.len()
            && !matches!(
                contents.as_bytes()[cursor],
                b'/' | b'>' | b' ' | b'\t' | b'\r' | b'\n'
            )
        {
            cursor += 1;
        }
        if cursor == name_start {
            return None;
        }
        let name = contents[name_start..cursor].to_string();

        // Tags in generated plists are simple, but scan attributes with quote
        // awareness anyway so a `>` inside an attribute cannot truncate a tag.
        let mut quote = None;
        let mut close = None;
        for (index, ch) in contents[cursor..].char_indices() {
            if let Some(expected) = quote {
                if ch == expected {
                    quote = None;
                }
            } else if matches!(ch, '"' | '\'') {
                quote = Some(ch);
            } else if ch == '>' {
                close = Some(cursor + index);
                break;
            }
        }
        let close = close?;
        return Some(PlistTag {
            name,
            start,
            content_start: close + 1,
            end,
        });
    }
}

/// Parse the ProgramArguments strings in the narrow plist shape launchd uses.
/// This is deliberately strict: nested markup, non-whitespace tokens in the
/// array, malformed entities, or a missing executable are all `None` rather
/// than a guessed command.
#[cfg(any(target_os = "macos", test))]
fn parse_macos_program_arguments(contents: &str) -> Option<Vec<String>> {
    #[derive(Eq, PartialEq)]
    enum Mode {
        FindKey,
        FindArray,
        InArray,
    }

    let mut mode = Mode::FindKey;
    let mut position = 0;
    let mut values = Vec::new();
    while let Some(tag) = next_plist_tag(contents, position) {
        let between = &contents[position..tag.start];
        if mode != Mode::FindKey && !between.trim().is_empty() {
            return None;
        }
        if tag.end {
            if mode == Mode::InArray && tag.name == "array" {
                return if values.is_empty() {
                    None
                } else {
                    Some(values)
                };
            }
            position = tag.content_start;
            continue;
        }
        match mode {
            Mode::FindKey if tag.name == "key" => {
                let close_start = contents[tag.content_start..].find("</key>")? + tag.content_start;
                let key = xml_unescape(&contents[tag.content_start..close_start])?;
                if key.trim() == "ProgramArguments" {
                    mode = Mode::FindArray;
                }
                position = close_start + "</key>".len();
            }
            Mode::FindArray if tag.name == "array" => {
                mode = Mode::InArray;
                position = tag.content_start;
            }
            Mode::InArray if tag.name == "string" => {
                let close_start =
                    contents[tag.content_start..].find("</string>")? + tag.content_start;
                values.push(xml_unescape(&contents[tag.content_start..close_start])?);
                position = close_start + "</string>".len();
            }
            Mode::FindKey => {
                position = tag.content_start;
            }
            _ => return None,
        }
    }
    None
}

#[cfg(any(target_os = "macos", test))]
fn macos_status_in(
    home: &Path,
    config: &AutostartConfig,
    include_system: bool,
) -> Result<AutostartStatus, String> {
    let entry_path = macos_entry_path_in(home, &config.app_name);
    let mut diagnostics = Vec::new();
    match fs::read_to_string(&entry_path) {
        Ok(contents) => {
            let arguments = parse_macos_program_arguments(&contents).unwrap_or_default();
            let executable = arguments.first().cloned();
            // Upstream treats a user LaunchAgent plist as active by presence;
            // launchd disable state is not represented inside this plist format.
            let enabled = true;
            let state = match executable.as_deref() {
                Some(registered) if executable_matches_path(registered, &config.executable) => {
                    AutostartState::OwnEnabled
                }
                Some(registered) if is_activitywatch_executable(registered) => {
                    diagnostics.push(
                        "user LaunchAgent points at a different ActivityWatch executable".into(),
                    );
                    // The OS registration is still active even when it needs a path repair.
                    AutostartState::OwnMismatched {
                        registered: registered.to_string(),
                        expected: config.executable.display().to_string(),
                    }
                }
                Some(_) => {
                    diagnostics.push(
                        "user LaunchAgent has the application name but an unrecognized executable"
                            .into(),
                    );
                    AutostartState::ExternalManaged {
                        source: "a user LaunchAgent".into(),
                    }
                }
                None => {
                    diagnostics.push("user LaunchAgent has no readable ProgramArguments".into());
                    AutostartState::ExternalManaged {
                        source: "an unreadable user LaunchAgent".into(),
                    }
                }
            };
            return Ok(AutostartStatus {
                enabled,
                state,
                entry_path: Some(entry_path),
                executable,
                arguments: arguments.into_iter().skip(1).collect(),
                diagnostics,
            });
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "failed to read user LaunchAgent {}: {error}",
                entry_path.display()
            ));
        }
    }

    if include_system {
        let system = Path::new("/Library/LaunchAgents").join(format!("{}.plist", config.app_name));
        if system.exists() {
            return Ok(AutostartStatus {
                enabled: true,
                state: AutostartState::ExternalManaged {
                    source: "a system-wide LaunchAgent".into(),
                },
                entry_path: Some(system),
                executable: None,
                arguments: Vec::new(),
                diagnostics: vec![
                    "system-wide LaunchAgents are detected read-only and are not modified".into(),
                ],
            });
        }
    }

    #[cfg(target_os = "macos")]
    if config.check_macos_login_items && macos_any_login_item_exists(config) {
        return Ok(AutostartStatus {
            enabled: true,
            state: AutostartState::ExternalManaged {
                source: "a macOS Login Item".into(),
            },
            entry_path: None,
            executable: None,
            arguments: Vec::new(),
            diagnostics: vec![
                "macOS Login Items are detected read-only so a duplicate LaunchAgent is not created"
                    .into(),
            ],
        });
    }
    Ok(AutostartStatus::off(diagnostics))
}

/// Candidate Login Item names.  Upstream AppleScript registration uses the
/// bundle basename (`ActivityWatch` for `ActivityWatch.app`) rather than the
/// package or executable basename, so include all three forms when they differ.
#[cfg(target_os = "macos")]
fn macos_login_item_names(config: &AutostartConfig) -> Vec<String> {
    let mut names = vec![config.app_name.clone()];
    if let Some(stem) = config.executable.file_stem().and_then(OsStr::to_str) {
        names.push(stem.to_string());
    }
    for ancestor in config.executable.ancestors() {
        let Some(name) = ancestor.file_name().and_then(OsStr::to_str) else {
            continue;
        };
        if let Some(bundle) = name.strip_suffix(".app") {
            names.push(bundle.to_string());
            break;
        }
    }
    names.sort();
    names.dedup();
    names
}

#[cfg(target_os = "macos")]
fn macos_login_item_exists(name: &str) -> bool {
    // Keep the name in argv rather than interpolating AppleScript source.  A
    // hostile or unusual executable/bundle name therefore cannot inject script.
    let script = r#"on run argv
tell application "System Events" to exists login item (item 1 of argv)
end run"#;
    let Ok(output) = std::process::Command::new("osascript")
        .args(["-e", script, "--", name])
        .output()
    else {
        return false;
    };
    output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "true"
}

#[cfg(target_os = "macos")]
fn macos_any_login_item_exists(config: &AutostartConfig) -> bool {
    macos_login_item_names(config)
        .iter()
        .any(|name| macos_login_item_exists(name))
}

#[cfg(target_os = "macos")]
fn macos_status(config: &AutostartConfig) -> Result<AutostartStatus, String> {
    macos_status_in(
        &config.home,
        config,
        config.macos_include_system_launchagents,
    )
}

#[cfg(any(target_os = "macos", test))]
fn macos_write_entry(config: &AutostartConfig) -> Result<PathBuf, String> {
    let path = macos_entry_path_in(&config.home, &config.app_name);
    // Repairing a moved install must behave like upstream's refresh path: only
    // the executable token changes; user/customized ProgramArguments suffixes
    // (including a named profile) survive verbatim.
    let existing_arguments = fs::read_to_string(&path)
        .ok()
        .and_then(|contents| parse_macos_program_arguments(&contents))
        .and_then(|arguments| {
            arguments
                .first()
                .is_some_and(|executable| is_activitywatch_executable(executable))
                .then(|| arguments.into_iter().skip(1).collect::<Vec<_>>())
        });
    let arguments = existing_arguments.as_ref().unwrap_or(&config.arguments);
    let plist = render_macos_plist(&config.app_name, &config.executable, arguments)?;
    write_atomic(&path, &plist)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    Ok(path)
}

#[cfg(target_os = "macos")]
fn macos_enable(config: &AutostartConfig) -> Result<(), String> {
    if !config.executable.is_absolute() {
        return Err(format!(
            "LaunchAgent executable path is not absolute: {}",
            config.executable.display()
        ));
    }
    if !config.executable.exists() {
        return Err(format!(
            "LaunchAgent executable path does not exist: {}",
            config.executable.display()
        ));
    }
    let path = macos_write_entry(config)?;
    if !config.run_launchctl {
        return Ok(());
    }
    // `bootstrap` is the modern replacement for deprecated `launchctl load`.
    // Remove a stale bootstrapped service first; bootout failure simply means it
    // was not loaded.  If bootstrap is unavailable on an old macOS version, fall
    // back to load -w so behavior remains correct there.
    if let Some(uid) = current_uid() {
        let target = format!("gui/{uid}");
        let plist = path.as_os_str();
        let _ = std::process::Command::new("launchctl")
            .args(["bootout", &target])
            .arg(plist)
            .output();
        let bootstrapped = std::process::Command::new("launchctl")
            .args(["bootstrap", &target])
            .arg(plist)
            .status()
            .is_ok_and(|status| status.success());
        // An already-bootstrapped service makes `bootstrap` return failure even
        // though the requested end state is correct; verify with `print` before
        // trying the legacy loader or reporting failure.
        let service_target = format!("{target}/{}", config.app_name);
        let present = bootstrapped
            || std::process::Command::new("launchctl")
                .args(["print", &service_target])
                .status()
                .is_ok_and(|status| status.success());
        if present {
            return Ok(());
        }
    }
    let loaded = std::process::Command::new("launchctl")
        .args(["load", "-w"])
        .arg(path.as_os_str())
        .status()
        .is_ok_and(|status| status.success());
    if loaded {
        Ok(())
    } else {
        Err("LaunchAgent was written but launchctl could not load/bootstrap it".into())
    }
}

#[cfg(target_os = "macos")]
fn current_uid() -> Option<String> {
    let output = std::process::Command::new("id").arg("-u").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let uid = String::from_utf8(output.stdout).ok()?;
    let uid = uid.trim();
    (!uid.is_empty() && uid.bytes().all(|byte| byte.is_ascii_digit())).then(|| uid.to_string())
}

#[cfg(target_os = "macos")]
fn macos_disable(config: &AutostartConfig) -> Result<(), String> {
    let path = macos_entry_path_in(&config.home, &config.app_name);
    if config.run_launchctl && path.exists() {
        let bootout_attempted = current_uid().map(|uid| {
            let target = format!("gui/{uid}");
            std::process::Command::new("launchctl")
                .args(["bootout", &target])
                .arg(path.as_os_str())
                .status()
                .is_ok_and(|status| status.success())
        });
        // bootout also reports failure when the agent simply was not loaded, so
        // legacy unload is harmless here and keeps pre-bootstrap macOS releases
        // covered.  Removal of the plist below is the durable login-state change.
        if bootout_attempted != Some(true) {
            let _ = std::process::Command::new("launchctl")
                .args(["unload", "-w"])
                .arg(path.as_os_str())
                .output();
        }
    }
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to remove {}: {error}", path.display())),
    }
}

// ---------------------------------------------------------------------------
// Linux XDG autostart desktop entry

#[cfg(any(target_os = "linux", test))]
fn xdg_config_home_in(config: &AutostartConfig) -> PathBuf {
    config
        .xdg_config_home
        .clone()
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| config.home.join(".config"))
}

#[cfg(any(target_os = "linux", test))]
fn linux_entry_path_in(config: &AutostartConfig) -> PathBuf {
    xdg_config_home_in(config)
        .join("autostart")
        .join(format!("{}.desktop", config.app_name))
}

/// Quote one token for the Exec command layer and then encode the resulting
/// string for the desktop-entry value layer.  This mirrors upstream
/// auto-launch's conservative quoting character set exactly, including its
/// support for newline/tab/carriage-return characters through desktop-string
/// escapes.  `%` is doubled because otherwise it is a field code.
#[cfg(any(target_os = "linux", test))]
fn desktop_quote_token(token: &str) -> Result<String, String> {
    if token.contains('\0') {
        return Err(
            "NUL-containing executable arguments are not supported in desktop entries".into(),
        );
    }
    let needs_quotes = token.is_empty()
        || token
            .chars()
            .any(|ch| " \t\n\r\"'\\><~|&;$*?#()`".contains(ch));
    if !needs_quotes {
        return Ok(token.replace('%', "%%"));
    }

    let mut escaped = String::from("\"");
    for ch in token.chars() {
        match ch {
            // One executable backslash is two backslashes at the Exec layer,
            // then each is doubled again at the desktop-string layer.
            '\\' => escaped.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                escaped.push_str("\\\\");
                escaped.push(ch);
            }
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            '\r' => escaped.push_str("\\r"),
            '%' => escaped.push_str("%%"),
            _ => escaped.push(ch),
        }
    }
    escaped.push('"');
    Ok(escaped)
}

#[cfg(any(target_os = "linux", test))]
fn render_linux_desktop_entry(
    app_name: &str,
    executable: &Path,
    arguments: &[String],
) -> Result<String, String> {
    let executable = executable.to_str().ok_or_else(|| {
        "non-UTF-8 executable path cannot be represented in a desktop entry".to_string()
    })?;
    if app_name.is_empty() || app_name.contains(['\n', '\r']) {
        return Err("invalid desktop entry application name".into());
    }
    let executable = desktop_quote_token(executable)?;
    let arguments = arguments
        .iter()
        .map(|argument| desktop_quote_token(argument))
        .collect::<Result<Vec<_>, _>>()?
        .join(" ");
    // Field order, comments, and even the separator space after Exec match
    // auto-launch's upstream XDG writer; desktop environments ignore the extra
    // whitespace when there are no arguments, and byte parity makes diffs and
    // migration detection much easier to reason about.
    Ok(format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName={}\nComment={} startup script\nExec={} {}\nStartupNotify=false\nTerminal=false",
        app_name, app_name, executable, arguments
    ))
}

#[cfg(any(target_os = "linux", test))]
fn desktop_decode_string(encoded: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = encoded.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        out.push(match chars.next()? {
            '\\' => '\\',
            's' => ' ',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            _ => return None,
        });
    }
    Some(out)
}

/// Parse the subset of Exec quoting needed for login entries.  It deliberately
/// rejects shell operators and field codes other than `%%`, rather than trying
/// to execute or guess at shell wrappers.
#[cfg(any(target_os = "linux", test))]
fn parse_desktop_exec(encoded: &str) -> Option<Vec<String>> {
    let decoded = desktop_decode_string(encoded)?;
    let chars: Vec<char> = decoded.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index == chars.len() {
            break;
        }
        let mut token = String::new();
        let mut quoted = false;
        let mut token_started = false;
        if chars[index] == '"' {
            quoted = true;
            token_started = true;
            index += 1;
        }
        let mut closed = !quoted;
        while index < chars.len() {
            let ch = chars[index];
            if quoted && ch == '"' {
                index += 1;
                closed = true;
                if index < chars.len() && !chars[index].is_whitespace() {
                    return None;
                }
                break;
            }
            if !quoted && ch.is_whitespace() {
                break;
            }
            if !quoted
                && matches!(
                    ch,
                    '"' | '\'' | '\\' | '$' | '`' | ';' | '&' | '|' | '<' | '>'
                )
            {
                return None;
            }
            index += 1;
            if quoted && ch == '\\' {
                if index == chars.len() {
                    return None;
                }
                let escaped = chars[index];
                if !matches!(escaped, '"' | '\\' | '$' | '`') {
                    return None;
                }
                token.push(escaped);
                index += 1;
                continue;
            }
            if ch == '%' {
                if index == chars.len() || chars[index] != '%' {
                    return None;
                }
                token.push('%');
                index += 1;
                continue;
            }
            token.push(ch);
        }
        if !closed || (!token_started && token.is_empty()) {
            return None;
        }
        tokens.push(token);
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
    }
    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

#[cfg(any(target_os = "linux", test))]
fn desktop_key_value<'a>(contents: &'a str, expected_key: &str) -> Option<&'a str> {
    contents.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == expected_key).then(|| value.trim())
    })
}

#[derive(Clone, Debug)]
#[cfg(any(target_os = "linux", test))]
struct LinuxEntryRead {
    hidden: bool,
    command: Option<Vec<String>>,
}

#[cfg(any(target_os = "linux", test))]
fn read_linux_entry(path: &Path) -> Option<LinuxEntryRead> {
    let contents = fs::read_to_string(path).ok()?;
    Some(LinuxEntryRead {
        hidden: is_entry_hidden(&contents),
        command: desktop_key_value(&contents, "Exec").and_then(parse_desktop_exec),
    })
}

#[cfg(any(target_os = "linux", test))]
fn classify_linux_command(
    command: Option<Vec<String>>,
    expected: &Path,
    source: &str,
    diagnostics: &mut Vec<String>,
) -> (AutostartState, Option<String>, Vec<String>, bool) {
    let Some(command) = command else {
        diagnostics.push(format!("{source} has no parseable Exec command"));
        return (
            AutostartState::ExternalManaged {
                source: format!("an unreadable {source}"),
            },
            None,
            Vec::new(),
            false,
        );
    };
    let executable = command[0].clone();
    let arguments = command.into_iter().skip(1).collect::<Vec<_>>();
    if executable_matches_path(&executable, expected) {
        return (
            AutostartState::OwnEnabled,
            Some(executable),
            arguments,
            true,
        );
    }
    if is_activitywatch_executable(&executable) {
        diagnostics.push(format!(
            "{source} points at a different ActivityWatch executable"
        ));
        return (
            AutostartState::OwnMismatched {
                registered: executable.clone(),
                expected: expected.display().to_string(),
            },
            Some(executable),
            arguments,
            true,
        );
    }
    diagnostics.push(format!(
        "{source} has the application name but an unrecognized executable"
    ));
    (
        AutostartState::ExternalManaged {
            source: format!("an external {source}"),
        },
        Some(executable),
        arguments,
        false,
    )
}

#[cfg(any(target_os = "linux", test))]
fn linux_status(config: &AutostartConfig) -> Result<AutostartStatus, String> {
    let entry_path = linux_entry_path_in(config);
    let mut diagnostics = Vec::new();
    if entry_path.exists() && !entry_path.is_file() {
        return Err(format!(
            "user XDG autostart path is not a readable file: {}",
            entry_path.display()
        ));
    }
    if entry_path.exists() && read_linux_entry(&entry_path).is_none() {
        return Err(format!(
            "failed to read user XDG autostart entry {}",
            entry_path.display()
        ));
    }
    if let Some(entry) = read_linux_entry(&entry_path) {
        let source = "user XDG autostart entry".to_string();
        let (mut state, executable, arguments, active_command) =
            classify_linux_command(entry.command, &config.executable, &source, &mut diagnostics);
        if entry.hidden {
            // XDG's user-level Hidden=true suppresses a same-named systemwide
            // entry.  This precedence rule is required by upstream's spec.
            state = if matches!(state, AutostartState::ExternalManaged { .. }) {
                state
            } else {
                AutostartState::OwnDisabled
            };
        }
        let enabled = !entry.hidden
            && active_command
            && matches!(
                state,
                AutostartState::OwnEnabled
                    | AutostartState::OwnMismatched { .. }
                    | AutostartState::ExternalManaged { .. }
            );
        return Ok(AutostartStatus {
            enabled,
            state,
            entry_path: Some(entry_path),
            executable,
            arguments,
            diagnostics,
        });
    }

    // A user-level legacy aw-qt entry is not owned by this shell, but it does
    // already start ActivityWatch.  Detect it before systemwide entries so the
    // app does not create a duplicate login action.
    let legacy_user_path = xdg_config_home_in(config)
        .join("autostart")
        .join(format!("{LEGACY_AW_QT_NAME}.desktop"));
    if let Some(entry) = read_linux_entry(&legacy_user_path) {
        let executable = entry
            .command
            .as_ref()
            .and_then(|command| command.first())
            .cloned();
        let arguments = entry
            .command
            .map(|mut command| {
                command.remove(0);
                command
            })
            .unwrap_or_default();
        let recognized = executable
            .as_deref()
            .is_some_and(is_activitywatch_executable);
        return Ok(AutostartStatus {
            enabled: !entry.hidden && recognized,
            state: AutostartState::ExternalManaged {
                source: "legacy aw-qt user entry".into(),
            },
            entry_path: Some(legacy_user_path),
            executable,
            arguments,
            diagnostics: vec![
                "legacy aw-qt entries are detected read-only and are not modified".into(),
            ],
        });
    }

    // Systemwide XDG entries are read-only hints.  Check the exact upstream
    // names rather than globbing arbitrary commands into ownership.
    let names = [config.app_name.clone(), LEGACY_AW_QT_NAME.to_string()];
    for base in config
        .xdg_config_dirs
        .iter()
        .filter(|base| base.is_absolute())
    {
        for name in &names {
            let path = base.join("autostart").join(format!("{name}.desktop"));
            let Some(entry) = read_linux_entry(&path) else {
                continue;
            };
            let source = if name == LEGACY_AW_QT_NAME {
                "legacy aw-qt system package".to_string()
            } else {
                "system-wide XDG package".to_string()
            };
            if entry.hidden {
                return Ok(AutostartStatus {
                    enabled: false,
                    state: AutostartState::ExternalManaged { source },
                    entry_path: Some(path),
                    executable: entry.command.as_ref().and_then(|c| c.first()).cloned(),
                    arguments: entry
                        .command
                        .map(|mut command| {
                            command.remove(0);
                            command
                        })
                        .unwrap_or_default(),
                    diagnostics: vec![
                        "system-wide XDG entry is disabled in place and is not modified".into(),
                    ],
                });
            }
            let executable = entry.command.as_ref().and_then(|c| c.first()).cloned();
            if executable
                .as_deref()
                .is_some_and(is_activitywatch_executable)
            {
                return Ok(AutostartStatus {
                    enabled: true,
                    state: AutostartState::ExternalManaged { source },
                    entry_path: Some(path),
                    executable: executable.clone(),
                    arguments: entry
                        .command
                        .map(|mut command| {
                            command.remove(0);
                            command
                        })
                        .unwrap_or_default(),
                    diagnostics: vec![
                        "system-wide XDG entries are detected read-only and are not modified"
                            .into(),
                    ],
                });
            }
        }
    }

    if config.check_systemd {
        for unit in [
            format!("{}.service", config.app_name),
            format!("{LEGACY_AW_QT_NAME}.service"),
            // This port's optional packaged user service uses the user-facing
            // ActivityWatch name rather than the legacy aw-tauri unit name.
            "activitywatch.service".to_string(),
            "aw-app.service".to_string(),
        ] {
            if linux_systemd_unit_enabled(&unit) {
                return Ok(AutostartStatus {
                    enabled: true,
                    state: AutostartState::ExternalManaged {
                        source: format!("systemd user unit {unit}"),
                    },
                    entry_path: None,
                    executable: None,
                    arguments: Vec::new(),
                    diagnostics: vec![
                        "systemd user units are detected read-only and are not modified".into(),
                    ],
                });
            }
        }
    }
    Ok(AutostartStatus::off(diagnostics))
}

/// Read-only systemd probe from upstream's detection specification.  Only
/// `enabled` and `enabled-runtime` count; missing systemctl, a user bus that
/// is unavailable, `disabled`, and `not-found` all mean no systemd entry.
#[cfg(any(target_os = "linux", test))]
fn linux_systemd_unit_enabled(unit: &str) -> bool {
    let Ok(output) = std::process::Command::new("systemctl")
        .args(["--user", "is-enabled", unit])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    matches!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "enabled" | "enabled-runtime"
    )
}

#[cfg(any(target_os = "linux", test))]
fn linux_write_entry(config: &AutostartConfig) -> Result<PathBuf, String> {
    let path = linux_entry_path_in(config);
    // Rewriting an existing ActivityWatch entry is a path repair as well as a
    // registration.  Preserve its argument suffix exactly as upstream's
    // autostart-entry refresh does; only a fresh or unreadable entry receives
    // this process's configured arguments.
    let existing_arguments = read_linux_entry(&path).and_then(|entry| {
        entry.command.and_then(|command| {
            command
                .first()
                .is_some_and(|executable| is_activitywatch_executable(executable))
                .then(|| command.into_iter().skip(1).collect::<Vec<_>>())
        })
    });
    let arguments = existing_arguments.as_ref().unwrap_or(&config.arguments);
    let contents = render_linux_desktop_entry(&config.app_name, &config.executable, arguments)?;
    write_atomic(&path, &contents)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    Ok(path)
}

#[cfg(target_os = "linux")]
fn linux_enable(config: &AutostartConfig) -> Result<(), String> {
    linux_write_entry(config).map(|_| ())
}

#[cfg(target_os = "linux")]
fn linux_disable(config: &AutostartConfig) -> Result<(), String> {
    let path = linux_entry_path_in(config);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to remove {}: {error}", path.display())),
    }
}

// ---------------------------------------------------------------------------
// Windows Run registry entry.  This is compile-safe on every platform because
// all process/registry mutation is behind cfg(windows); rendering and command
// parsing are pure and unit-tested here.

#[cfg(any(windows, test))]
fn windows_quote_argument(argument: &str) -> Result<String, String> {
    if argument.contains('\0') {
        return Err("startup arguments cannot contain NUL".into());
    }
    if !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
        return Ok(argument.to_string());
    }

    // Windows C runtime command-line quoting (also used by Rust's Command),
    // exactly as upstream auto-launch implements it.  This is not cmd.exe
    // escaping: `%PATH%`, `&`, `|`, `<`, `>`, and `^` remain literal registry
    // text because no shell interprets a Run value.
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for ch in argument.chars() {
        if ch == '\\' {
            backslashes += 1;
            continue;
        }
        let count = if ch == '"' {
            backslashes * 2 + 1
        } else {
            backslashes
        };
        out.extend(std::iter::repeat_n('\\', count));
        out.push(ch);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    Ok(out)
}

#[cfg(any(windows, test))]
fn render_windows_run_command(executable: &Path, arguments: &[String]) -> Result<String, String> {
    let executable = executable.to_str().ok_or_else(|| {
        "non-UTF-8 executable path cannot be represented in a Windows Run command".to_string()
    })?;
    // The executable is always quoted: upstream does this, and paths under
    // Program Files otherwise split at spaces.
    if executable.is_empty() || executable.contains(['"', '\0']) {
        return Err("executable path is empty or contains an embedded quote/NUL".into());
    }
    let mut command = format!("\"{executable}\"");
    for argument in arguments {
        command.push(' ');
        command.push_str(&windows_quote_argument(argument)?);
    }
    Ok(command)
}

/// Parse a Windows command line using the same C-runtime rules as the writer.
/// Quoted and unquoted fragments can concatenate within one token; an even
/// number of backslashes before a quote means half are literal and the quote
/// toggles quoting, while an odd number means the quote itself is literal.
#[cfg(any(windows, test))]
fn parse_windows_run_command(command: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = command.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index == chars.len() {
            break;
        }
        let mut token = String::new();
        let mut quoted = false;
        let mut token_started = false;
        while index < chars.len() {
            if chars[index].is_whitespace() && !quoted {
                break;
            }
            if chars[index] == '\\' {
                let slash_start = index;
                while index < chars.len() && chars[index] == '\\' {
                    index += 1;
                }
                let slash_count = index - slash_start;
                if index < chars.len() && chars[index] == '"' {
                    if slash_count % 2 == 0 {
                        token.extend(std::iter::repeat_n('\\', slash_count / 2));
                        quoted = !quoted;
                    } else {
                        token.extend(std::iter::repeat_n('\\', slash_count / 2));
                        token.push('"');
                    }
                    index += 1;
                    token_started = true;
                    continue;
                }
                token.extend(std::iter::repeat_n('\\', slash_count));
                token_started = true;
                continue;
            }
            if chars[index] == '"' {
                quoted = !quoted;
                index += 1;
                token_started = true;
                continue;
            }
            token.push(chars[index]);
            token_started = true;
            index += 1;
        }
        if quoted {
            return None;
        }
        // An empty quoted argument (`""`) is a real zero-length token and must
        // survive round-tripping; only a completely absent token is impossible
        // here because leading whitespace was consumed above.
        if !token_started && token.is_empty() {
            return None;
        }
        tokens.push(token);
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
    }
    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

/// Whether shell-link bytes appear to target an ActivityWatch-family executable.
///
/// This is intentionally a conservative scanner rather than a complete `.lnk`
/// parser: installer shortcuts store their target in ANSI and/or UTF-16LE link
/// data, and we only need to recognize the fixed upstream executable names to
/// avoid creating a duplicate Run entry.
#[cfg(any(windows, test))]
fn windows_shortcut_targets_activitywatch(bytes: &[u8]) -> bool {
    const NAMES: [&str; 5] = [
        "aw-app.exe",
        "aw-tauri.exe",
        "aw-qt.exe",
        "activitywatch.exe",
        "aw.exe",
    ];
    let ascii = String::from_utf8_lossy(bytes).to_lowercase();
    if NAMES.iter().any(|name| ascii.contains(name)) {
        return true;
    }
    // The target may begin at either byte alignment inside the binary shell
    // link format. Decode both alignments rather than depending on struct offsets.
    for offset in 0..2 {
        let units = bytes[offset..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        let unicode = String::from_utf16_lossy(&units).to_lowercase();
        if NAMES.iter().any(|name| unicode.contains(name)) {
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn windows_startup_shortcut(config: &AutostartConfig) -> Option<PathBuf> {
    // The installer shortcut belongs to the default profile only. A named
    // profile must neither treat it as its own entry nor remove it.
    if config.app_name != DEFAULT_APP_NAME {
        return None;
    }
    let mut roots = Vec::new();
    if let Some(appdata) = env::var_os("APPDATA").filter(|value| !value.is_empty()) {
        roots.push(PathBuf::from(appdata));
    }
    if let Some(programdata) = env::var_os("ProgramData").filter(|value| !value.is_empty()) {
        roots.push(PathBuf::from(programdata));
    }
    for root in roots {
        let directory = root
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup");
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            if windows_shortcut_targets_activitywatch(&bytes) {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(windows)]
const WINDOWS_RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const WINDOWS_STARTUP_APPROVED_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

#[cfg(windows)]
fn windows_reg_command() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = std::process::Command::new("reg");
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(windows)]
fn windows_query_value(key: &str, name: &str) -> Option<String> {
    let output = windows_reg_command()
        .args(["query", key, "/v", name])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.lines().find_map(|line| {
        let line = line.trim();
        if !line.starts_with(name) {
            return None;
        }
        line.split("REG_SZ")
            .nth(1)
            .map(str::trim)
            .map(str::to_string)
    })
}

/// StartupApproved's enablement encoding is the one upstream auto-launch
/// uses: an enabled value is at least eight bytes long and its last eight
/// bytes are zero.  Disabled values written by Task Manager carry nonzero
/// timestamp bytes in that tail.  Missing or short/unknown values are treated
/// as enabled rather than hiding an active Run entry from the user.
#[cfg(any(windows, test))]
fn windows_startup_approved_is_disabled(value: &[u8]) -> bool {
    value.len() >= 8 && !value.iter().rev().take(8).all(|byte| *byte == 0)
}

/// Pure Windows state classification.  The registry read is deliberately kept
/// outside this function so tests exercise the same ownership, mismatch, and
/// StartupApproved decisions without touching a real registry.
#[cfg(any(windows, test))]
fn windows_status_from_parts(
    command: Option<String>,
    startup_approved: Option<&[u8]>,
    installer_shortcut: Option<PathBuf>,
    config: &AutostartConfig,
) -> AutostartStatus {
    let Some(command) = command else {
        if let Some(path) = installer_shortcut {
            return AutostartStatus {
                enabled: true,
                state: AutostartState::ExternalManaged {
                    source: "the installer Startup folder shortcut".into(),
                },
                entry_path: Some(path),
                executable: None,
                arguments: Vec::new(),
                diagnostics: vec![
                    "the installer Startup shortcut is external; the app does not create a duplicate Run entry".into(),
                ],
            };
        }
        return AutostartStatus::off(Vec::new());
    };
    let parsed = parse_windows_run_command(&command);
    let executable = parsed.as_ref().and_then(|tokens| tokens.first()).cloned();
    let arguments = parsed
        .map(|mut tokens| {
            tokens.remove(0);
            tokens
        })
        .unwrap_or_default();
    let mut diagnostics = Vec::new();
    let startup_disabled = startup_approved
        .map(windows_startup_approved_is_disabled)
        .unwrap_or(false);
    let state = match executable.as_deref() {
        Some(registered) if executable_matches_path(registered, &config.executable) => {
            if startup_disabled {
                AutostartState::OwnDisabled
            } else {
                AutostartState::OwnEnabled
            }
        }
        Some(registered) if is_activitywatch_executable(registered) => {
            diagnostics
                .push("Windows Run value points at a different ActivityWatch executable".into());
            if startup_disabled {
                AutostartState::OwnDisabled
            } else {
                AutostartState::OwnMismatched {
                    registered: registered.into(),
                    expected: config.executable.display().to_string(),
                }
            }
        }
        _ => AutostartState::ExternalManaged {
            source: "a Windows Run registry entry".into(),
        },
    };
    let enabled = !startup_disabled
        && (matches!(
            state,
            AutostartState::OwnEnabled | AutostartState::OwnMismatched { .. }
        ) || matches!(state, AutostartState::ExternalManaged { .. }));
    AutostartStatus {
        enabled,
        state,
        entry_path: None,
        executable,
        arguments,
        diagnostics,
    }
}

#[cfg(windows)]
fn windows_startup_approved_value(name: &str) -> Option<Vec<u8>> {
    let output = windows_reg_command()
        .args(["query", WINDOWS_STARTUP_APPROVED_KEY, "/v", name])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let hex = stdout.lines().find_map(|line| {
        let line = line.trim();
        if !line.starts_with(name) {
            return None;
        }
        line.split("REG_BINARY").nth(1).map(str::trim)
    })?;
    // `reg query` renders REG_BINARY as hexadecimal without spaces on modern
    // Windows and with spaces in some localized/older output forms.
    let hex: String = hex.chars().filter(|ch| !ch.is_whitespace()).collect();
    let hex = hex
        .strip_prefix("0x")
        .or_else(|| hex.strip_prefix("0X"))
        .unwrap_or(&hex);
    if hex.len() % 2 != 0 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        (0..hex.len())
            .step_by(2)
            .filter_map(|index| u8::from_str_radix(&hex[index..index + 2], 16).ok())
            .collect(),
    )
}

#[cfg(windows)]
fn windows_status(config: &AutostartConfig) -> Result<AutostartStatus, String> {
    Ok(windows_status_from_parts(
        windows_query_value(WINDOWS_RUN_KEY, &config.app_name),
        windows_startup_approved_value(&config.app_name).as_deref(),
        windows_startup_shortcut(config),
        config,
    ))
}

#[cfg(windows)]
fn windows_enable(config: &AutostartConfig) -> Result<(), String> {
    let existing_arguments = windows_query_value(WINDOWS_RUN_KEY, &config.app_name)
        .and_then(|command| parse_windows_run_command(&command))
        .and_then(|command| {
            command
                .first()
                .is_some_and(|executable| is_activitywatch_executable(executable))
                .then(|| command.into_iter().skip(1).collect::<Vec<_>>())
        });
    let arguments = existing_arguments.as_ref().unwrap_or(&config.arguments);
    let command = render_windows_run_command(&config.executable, arguments)?;
    let status = windows_reg_command()
        .args([
            "add",
            WINDOWS_RUN_KEY,
            "/v",
            &config.app_name,
            "/t",
            "REG_SZ",
            "/d",
            &command,
            "/f",
        ])
        .status()
        .map_err(|error| format!("failed to run Windows registry tool: {error}"))?;
    if !status.success() {
        return Err("failed to write the Windows Run registry value".into());
    }

    // Rewriting Run is not enough after Task Manager has disabled the entry:
    // StartupApproved must be returned to upstream auto-launch's enabled,
    // zero-tail twelve-byte value as well.
    let approved = windows_reg_command()
        .args([
            "add",
            WINDOWS_STARTUP_APPROVED_KEY,
            "/v",
            &config.app_name,
            "/t",
            "REG_BINARY",
            "/d",
            "020000000000000000000000",
            "/f",
        ])
        .status()
        .map_err(|error| format!("failed to run Windows registry tool: {error}"))?;
    if approved.success() {
        Ok(())
    } else {
        Err("failed to re-enable the Windows StartupApproved registry value".into())
    }
}

#[cfg(windows)]
fn windows_disable(config: &AutostartConfig) -> Result<(), String> {
    let status = windows_reg_command()
        .args(["delete", WINDOWS_RUN_KEY, "/v", &config.app_name, "/f"])
        .status()
        .map_err(|error| format!("failed to run Windows registry tool: {error}"))?;
    if !(status.success() || windows_query_value(WINDOWS_RUN_KEY, &config.app_name).is_none()) {
        return Err("failed to delete the Windows Run registry value".into());
    }

    // StartupApproved is the companion state Windows writes for the same Run
    // value. Leaving it behind makes Task Manager show a dead entry after the
    // user turns Acta's own login item off.
    let approved = windows_reg_command()
        .args([
            "delete",
            WINDOWS_STARTUP_APPROVED_KEY,
            "/v",
            &config.app_name,
            "/f",
        ])
        .status()
        .map_err(|error| format!("failed to run Windows registry tool: {error}"))?;
    if approved.success() || windows_startup_approved_value(&config.app_name).is_none() {
        Ok(())
    } else {
        Err("failed to delete the Windows StartupApproved registry value".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> tempfile::TempDir {
        tempfile::tempdir().expect("temporary test directory")
    }

    #[test]
    fn profile_validation_rejects_path_traversal_and_upstream_invalid_forms() {
        assert!(valid_profile("research"));
        assert!(valid_profile("a-1_x"));
        assert!(!valid_profile("../x"));
        assert!(!valid_profile("research/../x"));
        assert!(!valid_profile("Research"));
        assert!(!valid_profile("1research"));
        assert!(!valid_profile(""));
        assert!(!valid_profile(&"a".repeat(33)));
    }

    #[test]
    fn appimage_is_the_packaged_path_instead_of_mount_executable() {
        assert_eq!(
            expected_registered_path_with(
                Some(PathBuf::from("/home/u/Applications/aw.AppImage")),
                Some(PathBuf::from("/tmp/.mount_aw123/aw-tauri")),
            ),
            Some(PathBuf::from("/home/u/Applications/aw.AppImage"))
        );
        assert_eq!(
            expected_registered_path_with(None, Some(PathBuf::from("/target/debug/aw-tauri"))),
            Some(PathBuf::from("/target/debug/aw-tauri"))
        );
    }

    #[test]
    fn plist_rendering_escapes_xml_and_preserves_arguments() {
        let plist = render_macos_plist(
            "aw-tauri-research",
            Path::new("/Applications/Activity Watch & Co.app/Contents/MacOS/aw-tauri"),
            &[
                "--profile".into(),
                "research".into(),
                "--label=one <two>".into(),
            ],
        )
        .unwrap();
        assert!(plist.contains("<key>RunAtLoad</key>\n\t<true/>"));
        assert!(plist.contains("Activity Watch &amp; Co.app"));
        assert!(plist.contains("<string>--label=one &lt;two&gt;</string>"));
        assert_eq!(
            parse_macos_program_arguments(&plist),
            Some(vec![
                "/Applications/Activity Watch & Co.app/Contents/MacOS/aw-tauri".into(),
                "--profile".into(),
                "research".into(),
                "--label=one <two>".into(),
            ])
        );
    }

    #[test]
    fn malformed_or_nested_plist_arguments_are_not_guessed() {
        assert_eq!(
            parse_macos_program_arguments("<key>ProgramArguments</key><array/>"),
            None
        );
        assert_eq!(
            parse_macos_program_arguments(
                "<key>ProgramArguments</key><array><string>/bad &amp path</string></array>"
            ),
            None
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_enable_and_disable_verify_state_using_only_injected_home() {
        let temp = tempdir();
        let executable = temp.path().join("aw-app");
        fs::write(&executable, "test executable placeholder").unwrap();
        let config = AutostartConfig::test(temp.path().to_path_buf(), executable);

        enable_with_config(&config).unwrap();
        let path = macos_entry_path_in(temp.path(), &config.app_name);
        assert!(path.exists());
        assert!(path.starts_with(temp.path()));

        disable_with_config(&config).unwrap();
        assert!(!path.exists());
        assert_eq!(
            status_with_config(&config).unwrap().state,
            AutostartState::Off
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_login_item_names_include_bundle_executable_and_entry_identity() {
        let temp = tempdir();
        let config = AutostartConfig::test(
            temp.path().to_path_buf(),
            PathBuf::from("/Applications/ActivityWatch.app/Contents/MacOS/aw-app"),
        );
        let names = macos_login_item_names(&config);
        assert!(names.contains(&"aw-tauri".to_string()));
        assert!(names.contains(&"aw-app".to_string()));
        assert!(names.contains(&"ActivityWatch".to_string()));
    }

    #[test]
    fn plist_parser_ignores_comment_shaped_program_arguments() {
        let plist = concat!(
            "<plist version=\"1.0\"><dict>",
            "<!-- <key>ProgramArguments</key><array><string>/bad/aw-tauri</string></array> -->",
            "<key>ProgramArguments</key>\n<array>\n<string>/real/aw-tauri</string>",
            "<string>--profile</string><string>research</string>\n</array>",
            "</dict></plist>"
        );
        assert_eq!(
            parse_macos_program_arguments(plist),
            Some(vec![
                "/real/aw-tauri".into(),
                "--profile".into(),
                "research".into()
            ])
        );
    }

    #[test]
    fn macos_status_reads_injected_home_and_preserves_configured_arguments() {
        let temp = tempdir();
        let executable = temp
            .path()
            .join("Activity Watch.app/Contents/MacOS/aw-tauri");
        let config = AutostartConfig::test(temp.path().to_path_buf(), executable.clone());
        let plist = render_macos_plist(&config.app_name, &executable, &config.arguments).unwrap();
        let path = macos_entry_path_in(temp.path(), &config.app_name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, plist).unwrap();

        let status = macos_status_in(temp.path(), &config, false).unwrap();
        assert_eq!(status.state, AutostartState::OwnEnabled);
        assert!(status.enabled);
        assert_eq!(status.arguments, vec!["--profile", "research"]);
    }

    #[test]
    fn macos_rewrite_preserves_existing_custom_argument_suffix() {
        let temp = tempdir();
        let executable = temp.path().join("new/aw-app");
        let config = AutostartConfig::test(temp.path().to_path_buf(), executable.clone());
        let path = macos_entry_path_in(temp.path(), &config.app_name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            render_macos_plist(
                &config.app_name,
                Path::new("/old/aw-tauri"),
                &["--mini".into(), "--label=one two".into()],
            )
            .unwrap(),
        )
        .unwrap();

        macos_write_entry(&config).unwrap();
        let arguments = parse_macos_program_arguments(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(arguments[0], executable.to_string_lossy());
        assert_eq!(arguments[1..], ["--mini", "--label=one two"]);
    }

    #[test]
    fn macos_status_reports_mismatched_legacy_path_as_registered_but_stale() {
        let temp = tempdir();
        let executable = temp.path().join("current/aw-tauri");
        let config = AutostartConfig::test(temp.path().to_path_buf(), executable);
        let plist = render_macos_plist(
            &config.app_name,
            Path::new("/old/aw-tauri"),
            &config.arguments,
        )
        .unwrap();
        let path = macos_entry_path_in(temp.path(), &config.app_name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, plist).unwrap();

        let status = macos_status_in(temp.path(), &config, false).unwrap();
        assert!(status.enabled);
        assert!(matches!(status.state, AutostartState::OwnMismatched { .. }));
        assert!(
            status
                .diagnostics
                .iter()
                .any(|line| line.contains("different"))
        );
    }

    #[test]
    fn desktop_rendering_roundtrips_paths_spaces_percent_and_arguments() {
        let rendered = render_linux_desktop_entry(
            "aw-tauri",
            Path::new("/opt/Activity Watch/aw 100%"),
            &[
                "--profile".into(),
                "research".into(),
                "--label=one two".into(),
            ],
        )
        .unwrap();
        let exec = desktop_key_value(&rendered, "Exec").unwrap();
        assert_eq!(
            parse_desktop_exec(exec),
            Some(vec![
                "/opt/Activity Watch/aw 100%".into(),
                "--profile".into(),
                "research".into(),
                "--label=one two".into(),
            ])
        );
        assert!(rendered.contains("Type=Application"));
        assert!(rendered.contains("StartupNotify=false"));
        assert!(rendered.contains("Comment=aw-tauri startup script"));
    }

    #[test]
    fn desktop_exec_roundtrips_empty_control_and_backslash_arguments() {
        let rendered = render_linux_desktop_entry(
            "aw-tauri",
            Path::new("/opt/aw-app"),
            &[
                "".into(),
                "line\nbreak\tand\rcarriage".into(),
                r"C:\style\backslash\".into(),
            ],
        )
        .unwrap();
        assert_eq!(
            parse_desktop_exec(desktop_key_value(&rendered, "Exec").unwrap()),
            Some(vec![
                "/opt/aw-app".into(),
                "".into(),
                "line\nbreak\tand\rcarriage".into(),
                r"C:\style\backslash\".into(),
            ])
        );
    }

    #[test]
    fn desktop_parser_rejects_shell_wrappers_and_unexpanded_field_codes() {
        let wrapper = parse_desktop_exec("/bin/sh -c /opt/aw").unwrap();
        assert!(!is_activitywatch_executable(&wrapper[0]));
        assert_eq!(parse_desktop_exec("/opt/aw %U"), None);
        assert_eq!(parse_desktop_exec("\"/opt/aw\"unterminated"), None);
    }

    #[test]
    fn linux_status_reads_user_entry_from_injected_config_home() {
        let temp = tempdir();
        let executable = temp.path().join("bin/aw-tauri");
        let mut config = AutostartConfig::test(temp.path().to_path_buf(), executable.clone());
        config.xdg_config_home = Some(temp.path().join("xdg"));
        let path = linux_write_entry(&config).unwrap();
        assert!(path.starts_with(temp.path()));
        let status = linux_status(&config).unwrap();
        assert_eq!(status.state, AutostartState::OwnEnabled);
        assert!(status.enabled);
        assert_eq!(status.arguments, vec!["--profile", "research"]);
    }

    #[test]
    fn linux_rewrite_preserves_existing_custom_argument_suffix() {
        let temp = tempdir();
        let executable = temp.path().join("new/aw-app");
        let mut config = AutostartConfig::test(temp.path().to_path_buf(), executable.clone());
        config.xdg_config_home = Some(temp.path().join("xdg"));
        let path = linux_entry_path_in(&config);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            render_linux_desktop_entry(
                "aw-tauri",
                Path::new("/old/aw-ActivityWatch.AppImage"),
                &["--mini".into(), "--label=one two".into()],
            )
            .unwrap(),
        )
        .unwrap();

        linux_write_entry(&config).unwrap();
        let contents = fs::read_to_string(path).unwrap();
        let command = parse_desktop_exec(desktop_key_value(&contents, "Exec").unwrap()).unwrap();
        assert_eq!(command[0], executable.to_string_lossy());
        assert_eq!(command[1..], ["--mini", "--label=one two"]);
    }

    #[test]
    fn linux_hidden_user_entry_is_disabled_and_suppresses_system_entry() {
        let temp = tempdir();
        let executable = temp.path().join("bin/aw-tauri");
        let mut config = AutostartConfig::test(temp.path().to_path_buf(), executable.clone());
        config.xdg_config_home = Some(temp.path().join("xdg"));
        let system = temp.path().join("system-xdg");
        config.xdg_config_dirs = vec![system.clone()];

        let user_path = linux_write_entry(&config).unwrap();
        let mut contents = fs::read_to_string(&user_path).unwrap();
        contents.push_str("\nHidden=true\n");
        fs::write(&user_path, contents).unwrap();

        let system_path = system.join("autostart/aw-tauri.desktop");
        fs::create_dir_all(system_path.parent().unwrap()).unwrap();
        fs::write(
            &system_path,
            render_linux_desktop_entry("aw-tauri", Path::new("/usr/bin/aw-tauri"), &[]).unwrap(),
        )
        .unwrap();

        let status = linux_status(&config).unwrap();
        assert_eq!(status.state, AutostartState::OwnDisabled);
        assert!(!status.enabled);
    }

    #[test]
    fn linux_status_detects_mismatched_moved_appimage() {
        let temp = tempdir();
        let executable = temp.path().join("new/aw-ActivityWatch.AppImage");
        let mut config = AutostartConfig::test(temp.path().to_path_buf(), executable.clone());
        config.xdg_config_home = Some(temp.path().join("xdg"));
        let path = linux_entry_path_in(&config);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            render_linux_desktop_entry(
                "aw-tauri",
                Path::new("/old/aw-ActivityWatch.AppImage"),
                &["--mini".into()],
            )
            .unwrap(),
        )
        .unwrap();
        let status = linux_status(&config).unwrap();
        assert!(status.enabled);
        assert_eq!(status.arguments, vec!["--mini"]);
        match status.state {
            AutostartState::OwnMismatched {
                registered,
                expected,
            } => {
                assert_eq!(registered, "/old/aw-ActivityWatch.AppImage");
                assert_eq!(expected, executable.display().to_string());
            }
            other => panic!("unexpected state: {other:?}"),
        }
    }

    #[test]
    fn linux_user_legacy_aw_qt_is_detected_before_system_entries() {
        let temp = tempdir();
        let executable = temp.path().join("bin/aw-app");
        let mut config = AutostartConfig::test(temp.path().to_path_buf(), executable);
        config.xdg_config_home = Some(temp.path().join("xdg"));
        let path = temp.path().join("xdg/autostart/aw-qt.desktop");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            render_linux_desktop_entry("aw-qt", Path::new("/usr/bin/aw-qt"), &[]).unwrap(),
        )
        .unwrap();

        let status = linux_status(&config).unwrap();
        assert!(status.enabled);
        assert_eq!(
            status.state,
            AutostartState::ExternalManaged {
                source: "legacy aw-qt user entry".into()
            }
        );
        assert_eq!(status.entry_path, Some(path));
    }

    #[test]
    fn linux_systemwide_legacy_aw_qt_is_external_read_only() {
        let temp = tempdir();
        let executable = temp.path().join("bin/aw-tauri");
        let mut config = AutostartConfig::test(temp.path().to_path_buf(), executable);
        config.xdg_config_home = Some(temp.path().join("xdg"));
        let system = temp.path().join("system-xdg");
        config.xdg_config_dirs = vec![system.clone()];
        let path = system.join("autostart/aw-qt.desktop");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            render_linux_desktop_entry("aw-qt", Path::new("/usr/bin/aw-qt"), &[]).unwrap(),
        )
        .unwrap();
        let status = linux_status(&config).unwrap();
        assert!(status.enabled);
        assert_eq!(
            status.state,
            AutostartState::ExternalManaged {
                source: "legacy aw-qt system package".into()
            }
        );
    }

    #[test]
    fn linux_enable_and_disable_use_only_injected_user_file() {
        let temp = tempdir();
        let executable = temp.path().join("bin/aw-tauri");
        let mut config = AutostartConfig::test(temp.path().to_path_buf(), executable);
        config.xdg_config_home = Some(temp.path().join("xdg"));
        let path = linux_write_entry(&config).unwrap();
        assert!(path.exists());
        fs::remove_file(&path).unwrap();
        assert!(!path.exists());
        assert_eq!(linux_status(&config).unwrap().state, AutostartState::Off);
    }

    #[test]
    fn windows_command_rendering_quotes_executable_and_preserves_arguments() {
        let command = render_windows_run_command(
            Path::new(r"C:\Program Files\ActivityWatch\aw-tauri.exe"),
            &[
                "--profile".into(),
                "research".into(),
                "--label=one two".into(),
            ],
        )
        .unwrap();
        assert_eq!(
            parse_windows_run_command(&command),
            Some(vec![
                r"C:\Program Files\ActivityWatch\aw-tauri.exe".into(),
                "--profile".into(),
                "research".into(),
                "--label=one two".into(),
            ])
        );
        assert!(command.starts_with("\"C:\\Program Files\\ActivityWatch\\aw-tauri.exe\""));
    }

    #[test]
    fn windows_command_rendering_matches_c_runtime_edge_cases() {
        for (input, expected) in [
            ("", r#""""#),
            ("two words", r#""two words""#),
            (r#"a"b"#, r#""a\"b""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r"C:\two words\", r#""C:\two words\\""#),
            ("%PATH%&|<>^", "%PATH%&|<>^"),
        ] {
            let command =
                render_windows_run_command(Path::new("app.exe"), &[input.into()]).unwrap();
            assert_eq!(command, format!("\"app.exe\" {expected}"));
            assert_eq!(
                parse_windows_run_command(&command),
                Some(vec!["app.exe".into(), input.into()])
            );
        }
        let command =
            render_windows_run_command(Path::new("app.exe"), &["".into(), "x".into(), "".into()])
                .unwrap();
        assert_eq!(command, r#""app.exe" "" x """#);
        assert_eq!(
            parse_windows_run_command(&command),
            Some(vec!["app.exe".into(), "".into(), "x".into(), "".into()])
        );
    }

    #[test]
    fn windows_command_renderer_rejects_nul_and_bad_executables() {
        assert!(render_windows_run_command(Path::new("C:\\aw.exe"), &["bad\0arg".into()]).is_err());
        assert!(render_windows_run_command(Path::new("C:\\bad\"aw.exe"), &[]).is_err());
    }

    #[test]
    fn windows_pure_state_detection_honors_startup_approved_and_ownership() {
        let temp = tempdir();
        let executable = PathBuf::from(r"C:\Program Files\ActivityWatch\aw-tauri.exe");
        let config = AutostartConfig::test(temp.path().to_path_buf(), executable.clone());
        let command = render_windows_run_command(&executable, &config.arguments).unwrap();

        let enabled = windows_status_from_parts(
            Some(command.clone()),
            Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            None,
            &config,
        );
        assert_eq!(enabled.state, AutostartState::OwnEnabled);
        assert!(enabled.enabled);
        assert_eq!(enabled.arguments, vec!["--profile", "research"]);

        let disabled = windows_status_from_parts(
            Some(command),
            Some(&[3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1]),
            None,
            &config,
        );
        assert_eq!(disabled.state, AutostartState::OwnDisabled);
        assert!(!disabled.enabled);

        let mismatch = windows_status_from_parts(
            Some(r#""C:\Old\aw-tauri.exe" --profile research"#.into()),
            None,
            None,
            &config,
        );
        assert!(matches!(
            mismatch.state,
            AutostartState::OwnMismatched { .. }
        ));

        let foreign = windows_status_from_parts(
            Some(r#""C:\Tools\other.exe" --profile research"#.into()),
            None,
            None,
            &config,
        );
        assert!(matches!(
            foreign.state,
            AutostartState::ExternalManaged { .. }
        ));
        assert_eq!(
            windows_status_from_parts(None, None, None, &config).state,
            AutostartState::Off
        );
    }

    #[test]
    fn windows_installer_shortcut_is_external_and_prevents_duplicate_registration() {
        let temp = tempdir();
        let executable = PathBuf::from(r"C:\Program Files\ActivityWatch\aw-app.exe");
        let config = AutostartConfig::test(temp.path().to_path_buf(), executable);
        let shortcut = temp.path().join("ActivityWatch.lnk");
        let status = windows_status_from_parts(None, None, Some(shortcut.clone()), &config);
        assert!(status.enabled);
        assert_eq!(
            status.state,
            AutostartState::ExternalManaged {
                source: "the installer Startup folder shortcut".into()
            }
        );
        assert_eq!(status.entry_path, Some(shortcut));
    }

    #[test]
    fn enable_decision_noops_for_enabled_own_or_external_entries() {
        let mut status = AutostartStatus::off(Vec::new());
        status.enabled = true;
        status.state = AutostartState::OwnEnabled;
        assert_eq!(enable_decision(&status), EnableDecision::Noop);

        status.state = AutostartState::ExternalManaged {
            source: "the installer Startup folder shortcut".into(),
        };
        assert_eq!(enable_decision(&status), EnableDecision::Noop);

        status.enabled = false;
        assert!(matches!(
            enable_decision(&status),
            EnableDecision::Refuse(_)
        ));
    }

    #[test]
    fn windows_shortcut_scanner_finds_ascii_and_utf16_activitywatch_targets() {
        assert!(windows_shortcut_targets_activitywatch(
            br"binary C:\Users\me\Programs\ActivityWatch\aw-app.exe tail"
        ));
        let utf16 = r"C:\Users\me\Programs\ActivityWatch\aw-tauri.exe"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let mut bytes = b"header".to_vec();
        bytes.extend(utf16);
        assert!(windows_shortcut_targets_activitywatch(&bytes));
        assert!(!windows_shortcut_targets_activitywatch(
            br"C:\Tools\other.exe"
        ));
    }

    #[test]
    fn public_argument_snapshot_redacts_common_secret_forms() {
        assert_eq!(
            redact_arguments(&[
                "--profile".into(),
                "research".into(),
                "--token=hunter2".into(),
                "--password".into(),
                "hunter2".into(),
                "--port".into(),
                "5700".into(),
            ]),
            vec![
                "--profile",
                "research",
                "--token=<redacted>",
                "--password",
                "<redacted>",
                "--port",
                "5700",
            ]
        );
    }

    #[test]
    fn xml_entities_round_trip_numeric_and_named_references() {
        assert_eq!(
            xml_unescape("&lt;a&amp;b&gt;&#13;&#x41;"),
            Some("<a&b>\rA".into())
        );
        assert_eq!(xml_unescape("&unknown;"), None);
    }
}
