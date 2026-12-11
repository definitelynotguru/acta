use std::env;
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_CONFIG: &str = r#"[aw-watcher-afk]
timeout = 180
poll_time = 5

[aw-watcher-afk-testing]
timeout = 20
poll_time = 1"#;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// Seconds without input before the user is considered AFK.
    pub timeout: f64,
    /// Seconds between input polls.
    pub poll_time: f64,
}

impl Settings {
    pub fn defaults(testing: bool) -> Self {
        if testing {
            Self {
                timeout: 20.0,
                poll_time: 1.0,
            }
        } else {
            Self {
                timeout: 180.0,
                poll_time: 5.0,
            }
        }
    }

    /// Apply CLI overrides with the upstream `timeout or config[...]` truthiness:
    /// an explicit zero is ignored and falls back to the configured value.
    pub fn with_overrides(config: Self, timeout: Option<f64>, poll_time: Option<f64>) -> Self {
        let timeout = match timeout {
            Some(value) if value != 0.0 => value,
            _ => config.timeout,
        };
        let poll_time = match poll_time {
            Some(value) if value != 0.0 => value,
            _ => config.poll_time,
        };
        assert!(
            timeout >= poll_time,
            "timeout must be greater than or equal to poll_time"
        );
        Self { timeout, poll_time }
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..index],
            _ => {}
        }
    }
    line
}

fn parse_number(value: &str, section: &str, key: &str) -> Result<f64, String> {
    let trimmed = value.trim();
    // TOML permits underscores in decimal numbers. The watcher settings are
    // simple scalar values, so supporting them here covers normal user config.
    let normalized = trimmed.replace('_', "");
    normalized
        .parse::<f64>()
        .map_err(|_| format!("[{section}] {key} must be a number"))
}

/// Parse the watcher settings from the subset of TOML used by
/// `aw-watcher-afk.toml`: section headers plus scalar numeric assignments.
/// Unknown keys and sections are ignored, as they are by the Python watcher.
pub fn parse_config(raw: &str, testing: bool) -> Result<Settings, String> {
    let target_section = if testing {
        "aw-watcher-afk-testing"
    } else {
        "aw-watcher-afk"
    };
    let mut settings = Settings::defaults(testing);
    let mut section = String::new();

    for (line_index, original_line) in raw.lines().enumerate() {
        let line = strip_comment(original_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if !(line.ends_with(']') && line.len() >= 2) {
                return Err(format!("invalid section header on line {}", line_index + 1));
            }
            section = line[1..line.len() - 1].trim().to_string();
            if section.is_empty() {
                return Err(format!("empty section header on line {}", line_index + 1));
            }
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("expected key = value on line {}", line_index + 1));
        };
        let key = key.trim();
        if section == target_section {
            match key {
                "timeout" => settings.timeout = parse_number(value, &section, key)?,
                "poll_time" => settings.poll_time = parse_number(value, &section, key)?,
                _ => {}
            }
        }
    }

    Ok(settings)
}

fn activitywatch_appname() -> String {
    match env::var("AW_PROFILE") {
        Ok(profile) if !profile.is_empty() => format!("activitywatch-{profile}"),
        _ => "activitywatch".to_string(),
    }
}

/// The platformdirs-compatible config root used by aw-core. Profile support is
/// intentionally small here: the directory is isolated for AW_PROFILE, while
/// legacy shared-root testing migration remains a client/server concern.
pub fn config_root() -> Option<PathBuf> {
    let appname = activitywatch_appname();
    #[cfg(target_os = "windows")]
    {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|path| path.join(&appname).join(&appname))
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME").map(PathBuf::from).map(|path| {
            path.join("Library")
                .join("Application Support")
                .join(&appname)
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg_config) = env::var_os("XDG_CONFIG_HOME") {
            if !xdg_config.is_empty() {
                return Some(PathBuf::from(xdg_config).join(&appname));
            }
        }
        env::var_os("HOME")
            .map(PathBuf::from)
            .map(|path| path.join(".config").join(&appname))
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        None
    }
}

pub fn config_file_path() -> Option<PathBuf> {
    Some(
        config_root()?
            .join("aw-watcher-afk")
            .join("aw-watcher-afk.toml"),
    )
}

fn commented_default_config() -> String {
    DEFAULT_CONFIG
        .lines()
        .map(|line| {
            if line.trim().is_empty() || line.trim_start().starts_with('[') {
                line.to_string()
            } else {
                format!("#{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn load_or_create_config(testing: bool) -> Result<Settings, Box<dyn std::error::Error>> {
    let Some(path) = config_file_path() else {
        return Ok(Settings::defaults(testing));
    };
    match fs::read_to_string(&path) {
        Ok(raw) => parse_config(&raw, testing)
            .map_err(|err| format!("invalid {}: {err}", path.display()).into()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, commented_default_config())?;
            Ok(Settings::defaults(testing))
        }
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_upstream() {
        assert_eq!(
            Settings::defaults(false),
            Settings {
                timeout: 180.0,
                poll_time: 5.0
            }
        );
        assert_eq!(
            Settings::defaults(true),
            Settings {
                timeout: 20.0,
                poll_time: 1.0
            }
        );
    }

    #[test]
    fn parses_production_and_testing_sections_independently() {
        let raw = r#"
[aw-watcher-afk]
timeout = 240
poll_time = 2.5

[aw-watcher-afk-testing]
timeout = 30
poll_time = 0.5
"#;
        assert_eq!(
            parse_config(raw, false).unwrap(),
            Settings {
                timeout: 240.0,
                poll_time: 2.5
            }
        );
        assert_eq!(
            parse_config(raw, true).unwrap(),
            Settings {
                timeout: 30.0,
                poll_time: 0.5
            }
        );
    }

    #[test]
    fn missing_values_keep_section_defaults() {
        let raw = "[aw-watcher-afk]\ntimeout = 90 # shorter\n";
        assert_eq!(
            parse_config(raw, false).unwrap(),
            Settings {
                timeout: 90.0,
                poll_time: 5.0
            }
        );
    }

    #[test]
    fn explicit_zero_falls_back_like_python_truthiness() {
        let config = Settings {
            timeout: 180.0,
            poll_time: 5.0,
        };
        assert_eq!(
            Settings::with_overrides(config, Some(0.0), Some(0.0)),
            config
        );
        assert_eq!(
            Settings::with_overrides(config, Some(10.0), Some(1.0)),
            Settings {
                timeout: 10.0,
                poll_time: 1.0
            }
        );
    }

    #[test]
    fn invalid_target_values_are_errors() {
        assert!(parse_config("[aw-watcher-afk]\ntimeout = \"soon\"\n", false).is_err());
        assert!(parse_config("[aw-watcher-afk]\ntimeout\n", false).is_err());
        assert!(parse_config("[aw-watcher-afk\n timeout = 1\n", false).is_err());
    }

    #[test]
    fn default_file_is_written_with_commented_keys() {
        let commented = commented_default_config();
        assert!(commented.contains("[aw-watcher-afk]\n#timeout = 180\n#poll_time = 5"));
        assert!(commented.contains("[aw-watcher-afk-testing]\n#timeout = 20\n#poll_time = 1"));
    }
}
