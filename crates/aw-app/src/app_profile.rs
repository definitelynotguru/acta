//! Named-instance profile resolution shared by shell config, data, logs and
//! spawned modules. This is the same contract as aw-tauri/aw-server-rust:
//! lowercase alphanumeric plus `-`/`_`, max 32 chars, `--testing` aliases the
//! `testing` profile, and `AW_PROFILE` is exported to child modules.

pub const DEFAULT_PROFILE: &str = "default";
pub const TESTING_PROFILE: &str = "testing";
pub const ENV_VAR: &str = "AW_PROFILE";

pub fn validate_profile(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("profile name must not be empty".into());
    }
    if name.len() > 32 {
        return Err(format!(
            "profile name too long ({} chars, max 32)",
            name.len()
        ));
    }
    let first = name.chars().next().expect("non-empty profile");
    if !first.is_ascii_alphabetic() {
        return Err(format!(
            "profile name must start with a letter, got '{first}'"
        ));
    }
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() && c != '-' && c != '_' {
            return Err(format!("invalid character '{c}' in profile name"));
        }
    }
    if name != name.to_lowercase() {
        return Err("profile name must be lowercase".into());
    }
    Ok(())
}

pub fn resolve_profile(cli_profile: Option<&str>, testing: bool) -> Result<String, String> {
    resolve_profile_from(
        cli_profile,
        testing,
        std::env::var(ENV_VAR).ok().filter(|s| !s.is_empty()),
    )
}

fn resolve_profile_from(
    cli_profile: Option<&str>,
    testing: bool,
    env_profile: Option<String>,
) -> Result<String, String> {
    if let Some(name) = cli_profile {
        validate_profile(name)?;
        if testing && name != TESTING_PROFILE {
            return Err(format!(
                "--testing conflicts with --profile {name}: --testing is an alias for --profile {TESTING_PROFILE}"
            ));
        }
        return Ok(name.to_string());
    }
    if testing {
        return Ok(TESTING_PROFILE.to_string());
    }
    match env_profile {
        Some(name) => {
            validate_profile(&name)?;
            Ok(name)
        }
        None => Ok(DEFAULT_PROFILE.to_string()),
    }
}

/// Publish the profile before any worker threads exist. Rust 2024 marks
/// environment mutation unsafe because concurrent mutation is unsound; callers
/// must use this only during single-threaded process startup.
#[allow(unsafe_code)]
pub fn export_profile(profile: &str) {
    unsafe {
        if is_default(profile) {
            // Upstream deliberately leaves the default profile unset: aw-core treats
            // any non-empty value, including "default", as a directory suffix.
            std::env::remove_var(ENV_VAR);
        } else {
            std::env::set_var(ENV_VAR, profile);
        }
    }
}

pub fn is_testing(profile: &str) -> bool {
    profile == TESTING_PROFILE
}

pub fn is_default(profile: &str) -> bool {
    profile == DEFAULT_PROFILE
}

pub fn single_instance_id(profile: &str) -> String {
    if is_default(profile) {
        "net.activitywatch.app".to_string()
    } else {
        format!("net.activitywatch.app.{profile}")
    }
}

/// aw-tauri's config/log app root: default and testing intentionally share the
/// legacy `activitywatch` root; named profiles get a sibling root.
/// Profile currently exported (or `"default"` if unset/invalid).
pub fn current_profile() -> String {
    match std::env::var(ENV_VAR) {
        Ok(name) if validate_profile(&name).is_ok() => name,
        _ => DEFAULT_PROFILE.to_string(),
    }
}

pub fn appname_for(profile: &str) -> String {
    if is_default(profile) || is_testing(profile) {
        "activitywatch".to_string()
    } else {
        format!("activitywatch-{profile}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_profile_precedence_and_testing_alias() {
        assert_eq!(resolve_profile_from(None, false, None).unwrap(), "default");
        assert_eq!(resolve_profile_from(None, true, None).unwrap(), "testing");
        assert_eq!(
            resolve_profile_from(Some("research"), false, Some("testing".into())).unwrap(),
            "research"
        );
        assert!(resolve_profile_from(Some("research"), true, None).is_err());
    }

    #[test]
    fn validates_profile_as_path_safe_lowercase() {
        assert!(validate_profile("research-1_a").is_ok());
        assert!(validate_profile("Research").is_err());
        assert!(validate_profile("1research").is_err());
        assert!(validate_profile("bad/name").is_err());
        assert!(validate_profile(&"a".repeat(33)).is_err());
    }

    #[test]
    fn default_and_testing_keep_legacy_app_root() {
        assert_eq!(appname_for("default"), "activitywatch");
        assert_eq!(appname_for("testing"), "activitywatch");
        assert_eq!(appname_for("research"), "activitywatch-research");
        assert_eq!(single_instance_id("default"), "net.activitywatch.app");
        assert_eq!(
            single_instance_id("testing"),
            "net.activitywatch.app.testing"
        );
    }

    #[test]
    fn default_profile_unsets_env_while_named_profile_sets_it() {
        // This test mutates process-wide state, but tests in this binary run in one
        // process only for pure profile logic and do not depend on AW_PROFILE.
        export_profile("research");
        assert_eq!(std::env::var(ENV_VAR).as_deref(), Ok("research"));
        export_profile("default");
        assert!(std::env::var(ENV_VAR).is_err());
    }
}
