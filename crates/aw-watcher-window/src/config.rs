use std::path::PathBuf;

#[cfg(test)]
pub const DEFAULT_CONFIG: &str = r#"[aw-watcher-window]
exclude_title = false
exclude_titles = []
exclude_apps = []
poll_time = 1.0
strategy_macos = "swift"
"#;

const COMMENTED_DEFAULT_CONFIG: &str = r#"[aw-watcher-window]
#exclude_title = false
#exclude_titles = []
#exclude_apps = []
#poll_time = 1.0
#strategy_macos = "swift"
"#;

#[derive(Debug, Clone, PartialEq)]
pub enum TomlValue {
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<TomlValue>),
    Table(Vec<(String, TomlValue)>),
}

impl TomlValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            TomlValue::String(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawPrivacyRule {
    pub fields: Vec<(String, TomlValue)>,
}

impl RawPrivacyRule {
    pub fn get(&self, key: &str) -> Option<&TomlValue> {
        self.fields
            .iter()
            .find_map(|(name, value)| (name == key).then_some(value))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileConfig {
    pub exclude_title: bool,
    pub exclude_titles: Vec<String>,
    pub exclude_apps: Vec<String>,
    pub poll_time: f64,
    pub strategy_macos: String,
    pub research_enabled: bool,
    pub research_category_map: Vec<(String, String)>,
    pub research_app_category_map: Vec<(String, String)>,
    pub privacy_filter_rules: Vec<RawPrivacyRule>,
}

impl Default for FileConfig {
    fn default() -> Self {
        Self {
            exclude_title: false,
            exclude_titles: Vec::new(),
            exclude_apps: Vec::new(),
            poll_time: 1.0,
            strategy_macos: "swift".to_string(),
            research_enabled: false,
            research_category_map: Vec::new(),
            research_app_category_map: Vec::new(),
            privacy_filter_rules: Vec::new(),
        }
    }
}

/// Path matching aw-core's `get_config_dir("aw-watcher-window")` plus
/// `aw-watcher-window.toml` (`platformdirs.user_config_dir("activitywatch")`).
pub fn config_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)?
        .join("activitywatch")
        .join("activitywatch");
    #[cfg(target_os = "macos")]
    let root = std::env::var_os("HOME")
        .map(PathBuf::from)?
        .join("Library")
        .join("Application Support")
        .join("activitywatch");
    #[cfg(all(unix, not(target_os = "macos")))]
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?
        .join("activitywatch");
    Some(
        root.join("aw-watcher-window")
            .join("aw-watcher-window.toml"),
    )
}

pub fn load_config() -> Result<FileConfig, String> {
    let Some(path) = config_path() else {
        return Ok(FileConfig::default());
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // aw-core writes the template on first run. Its template comments the keys,
            // so the effective configuration remains the compiled-in defaults.
            if let Some(parent) = path.parent() {
                if let Err(err) = std::fs::create_dir_all(parent) {
                    eprintln!(
                        "failed to create config directory {}: {err}",
                        parent.display()
                    );
                } else if let Err(err) = std::fs::write(&path, COMMENTED_DEFAULT_CONFIG) {
                    eprintln!("failed to write default config {}: {err}", path.display());
                }
            }
            return Ok(FileConfig::default());
        }
        Err(err) => return Err(format!("failed to read {}: {err}", path.display())),
    };
    parse_config(&raw)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Other,
    Main,
    ResearchCategoryMap,
    ResearchAppCategoryMap,
    PrivacyTable,
}

pub fn parse_config(raw: &str) -> Result<FileConfig, String> {
    let mut config = FileConfig::default();
    let mut section = Section::Other;
    let mut current_privacy_rule: Option<usize> = None;

    for (line_number, line) in logical_lines(raw) {
        if line.is_empty() {
            continue;
        }
        let location = || format!("line {}", line_number);

        if line.starts_with("[[") && line.ends_with("]]") {
            let name = line[2..line.len() - 2].trim();
            if name == "aw-watcher-window.privacy_filter" {
                config
                    .privacy_filter_rules
                    .push(RawPrivacyRule { fields: Vec::new() });
                current_privacy_rule = Some(config.privacy_filter_rules.len() - 1);
                section = Section::PrivacyTable;
            } else {
                section = Section::Other;
                current_privacy_rule = None;
            }
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            section = match name {
                "aw-watcher-window" => Section::Main,
                "aw-watcher-window.research_category_map" => Section::ResearchCategoryMap,
                "aw-watcher-window.research_app_category_map" => Section::ResearchAppCategoryMap,
                "aw-watcher-window.privacy_filter" => {
                    // Python tolerates the common mistake of writing one rule as a
                    // plain table by treating it as a one-element list.
                    if config.privacy_filter_rules.is_empty() {
                        config
                            .privacy_filter_rules
                            .push(RawPrivacyRule { fields: Vec::new() });
                    }
                    current_privacy_rule = Some(0);
                    Section::PrivacyTable
                }
                _ => Section::Other,
            };
            if section != Section::PrivacyTable {
                current_privacy_rule = None;
            }
            continue;
        }

        let (key_raw, value_raw) = split_key_value(&line)
            .ok_or_else(|| format!("{}: expected key = value", location()))?;
        let key = parse_key(key_raw).map_err(|err| format!("{}: {err}", location()))?;
        let value = parse_value(value_raw).map_err(|err| format!("{}: {err}", location()))?;

        match section {
            Section::Main => apply_main_value(&mut config, &key, value)
                .map_err(|err| format!("{}: {err}", location()))?,
            Section::ResearchCategoryMap => {
                let category = value.as_str().ok_or_else(|| {
                    format!("{}: research categories must be strings", location())
                })?;
                upsert(&mut config.research_category_map, key, category.to_string());
            }
            Section::ResearchAppCategoryMap => {
                let category = value.as_str().ok_or_else(|| {
                    format!("{}: research app categories must be strings", location())
                })?;
                upsert(
                    &mut config.research_app_category_map,
                    key,
                    category.to_string(),
                );
            }
            Section::PrivacyTable => {
                let index = current_privacy_rule.ok_or("privacy_filter parser state missing")?;
                let rule = &mut config.privacy_filter_rules[index];
                if let Some((_, existing)) = rule.fields.iter_mut().find(|(name, _)| *name == key) {
                    *existing = value;
                } else {
                    rule.fields.push((key, value));
                }
            }
            Section::Other => {}
        }
    }

    Ok(config)
}

fn apply_main_value(config: &mut FileConfig, key: &str, value: TomlValue) -> Result<(), String> {
    match key {
        "exclude_title" => {
            config.exclude_title = match value {
                TomlValue::Bool(value) => value,
                _ => return Err("exclude_title must be a boolean".into()),
            };
        }
        "exclude_titles" => config.exclude_titles = string_list(value, "exclude_titles")?,
        "exclude_apps" => config.exclude_apps = string_list(value, "exclude_apps")?,
        "poll_time" => {
            config.poll_time = match value {
                TomlValue::Number(value) if value.is_finite() && value >= 0.0 => value,
                TomlValue::Number(_) => {
                    return Err("poll_time must be a non-negative finite number".into());
                }
                _ => return Err("poll_time must be a number".into()),
            };
        }
        "strategy_macos" => {
            config.strategy_macos = match value {
                TomlValue::String(value) => value,
                _ => return Err("strategy_macos must be a string".into()),
            };
        }
        "research_enabled" => {
            config.research_enabled = match value {
                TomlValue::Bool(value) => value,
                _ => return Err("research_enabled must be a boolean".into()),
            };
        }
        "research_category_map" => {
            config.research_category_map = string_map(value, "research_category_map")?;
        }
        "research_app_category_map" => {
            config.research_app_category_map = string_map(value, "research_app_category_map")?;
        }
        "privacy_filter" => privacy_inline_value(config, value)?,
        _ => {}
    }
    Ok(())
}

fn privacy_inline_value(config: &mut FileConfig, value: TomlValue) -> Result<(), String> {
    match value {
        TomlValue::Table(fields) => {
            config.privacy_filter_rules.push(RawPrivacyRule { fields });
        }
        TomlValue::Array(values) => {
            for value in values {
                match value {
                    TomlValue::Table(fields) => {
                        config.privacy_filter_rules.push(RawPrivacyRule { fields });
                    }
                    _ => return Err("privacy_filter entries must be tables".into()),
                }
            }
        }
        _ => return Err("privacy_filter must be a table or array of tables".into()),
    }
    Ok(())
}

fn string_map(value: TomlValue, name: &str) -> Result<Vec<(String, String)>, String> {
    match value {
        TomlValue::Table(fields) => fields
            .into_iter()
            .map(|(key, value)| match value {
                TomlValue::String(value) => Ok((key, value)),
                _ => Err(format!("{name} values must be strings")),
            })
            .collect(),
        _ => Err(format!("{name} must be a table")),
    }
}

fn string_list(value: TomlValue, name: &str) -> Result<Vec<String>, String> {
    match value {
        TomlValue::String(value) => Ok(vec![value]),
        TomlValue::Array(values) => values
            .into_iter()
            .map(|value| match value {
                TomlValue::String(value) => Ok(value),
                _ => Err(format!("{name} must be a string or a list of strings")),
            })
            .collect(),
        _ => Err(format!("{name} must be a string or a list of strings")),
    }
}

fn upsert(map: &mut Vec<(String, String)>, key: String, value: String) {
    if let Some((_, existing)) = map.iter_mut().find(|(name, _)| *name == key) {
        *existing = value;
    } else {
        map.push((key, value));
    }
}

/// Join multiline arrays and inline tables into logical lines. This is not a
/// complete TOML lexer, but it covers the common hand-written configuration
/// shapes accepted by upstream's TOML parser.
fn logical_lines(raw: &str) -> Vec<(usize, String)> {
    let mut output = Vec::new();
    let mut pending = String::new();
    let mut pending_line = 0usize;
    let mut depth = 0isize;

    for (index, original) in raw.lines().enumerate() {
        let line_number = index + 1;
        let stripped = strip_comment(original).trim();
        if stripped.is_empty() && pending.is_empty() {
            continue;
        }
        if pending.is_empty() {
            pending_line = line_number;
            pending.push_str(stripped);
        } else {
            if !stripped.is_empty() {
                pending.push(' ');
                pending.push_str(stripped);
            }
        }
        depth += bracket_delta(stripped);
        if depth <= 0 {
            output.push((pending_line, pending.trim().to_string()));
            pending.clear();
            depth = 0;
        }
    }
    if !pending.trim().is_empty() {
        output.push((pending_line, pending.trim().to_string()));
    }
    output
}

fn bracket_delta(line: &str) -> isize {
    let mut delta = 0isize;
    let mut in_basic = false;
    let mut in_literal = false;
    let mut escaped = false;
    for ch in line.chars() {
        if in_basic {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_basic = false;
            }
            continue;
        }
        if in_literal {
            if ch == '\'' {
                in_literal = false;
            }
            continue;
        }
        match ch {
            '"' => in_basic = true,
            '\'' => in_literal = true,
            '[' | '{' => delta += 1,
            ']' | '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

fn strip_comment(line: &str) -> &str {
    let mut in_basic = false;
    let mut in_literal = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if in_basic {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_basic = false;
            }
        } else if in_literal {
            if ch == '\'' {
                in_literal = false;
            }
        } else if ch == '"' {
            in_basic = true;
        } else if ch == '\'' {
            in_literal = true;
        } else if ch == '#' {
            return &line[..index];
        }
    }
    line
}

fn split_key_value(line: &str) -> Option<(&str, &str)> {
    split_top_level(line, '=').map(|(key, value)| (key.trim(), value.trim()))
}

fn split_top_level(input: &str, delimiter: char) -> Option<(&str, &str)> {
    let mut in_basic = false;
    let mut in_literal = false;
    let mut escaped = false;
    let mut depth = 0usize;
    for (index, ch) in input.char_indices() {
        if in_basic {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_basic = false;
            }
            continue;
        }
        if in_literal {
            if ch == '\'' {
                in_literal = false;
            }
            continue;
        }
        match ch {
            '"' => in_basic = true,
            '\'' => in_literal = true,
            '[' | '{' => depth += 1,
            ']' | '}' => depth = depth.saturating_sub(1),
            _ if ch == delimiter && depth == 0 => {
                return Some((&input[..index], &input[index + ch.len_utf8()..]));
            }
            _ => {}
        }
    }
    None
}

fn split_list(input: &str) -> Result<Vec<&str>, String> {
    let mut result = Vec::new();
    let mut start = 0usize;
    let mut in_basic = false;
    let mut in_literal = false;
    let mut escaped = false;
    let mut depth = 0usize;
    for (index, ch) in input.char_indices() {
        if in_basic {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_basic = false;
            }
            continue;
        }
        if in_literal {
            if ch == '\'' {
                in_literal = false;
            }
            continue;
        }
        match ch {
            '"' => in_basic = true,
            '\'' => in_literal = true,
            '[' | '{' => depth += 1,
            ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                result.push(input[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    result.push(input[start..].trim());
    if result.len() == 1 && result[0].is_empty() {
        result.clear();
    } else if result.last().is_some_and(|entry| entry.is_empty()) {
        // TOML permits a trailing comma in arrays and inline tables.
        result.pop();
    }
    Ok(result)
}

fn parse_key(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.starts_with('"') || raw.starts_with('\'') {
        parse_value(raw).and_then(|value| match value {
            TomlValue::String(value) => Ok(value),
            _ => Err("invalid quoted key".into()),
        })
    } else if raw.is_empty() {
        Err("empty key".into())
    } else {
        Ok(raw.to_string())
    }
}

fn parse_value(raw: &str) -> Result<TomlValue, String> {
    let raw = raw.trim();
    if raw.starts_with('"') {
        parse_basic_string(raw).map(TomlValue::String)
    } else if raw.starts_with('\'') {
        parse_literal_string(raw).map(TomlValue::String)
    } else if raw.starts_with('[') {
        if !raw.ends_with(']') {
            return Err("unterminated array".into());
        }
        split_list(&raw[1..raw.len() - 1])?
            .into_iter()
            .map(parse_value)
            .collect::<Result<Vec<_>, _>>()
            .map(TomlValue::Array)
    } else if raw.starts_with('{') {
        if !raw.ends_with('}') {
            return Err("unterminated inline table".into());
        }
        let mut fields = Vec::new();
        for entry in split_list(&raw[1..raw.len() - 1])? {
            let (key, value) = split_key_value(entry).ok_or("invalid inline table entry")?;
            fields.push((parse_key(key)?, parse_value(value)?));
        }
        Ok(TomlValue::Table(fields))
    } else if raw == "true" {
        Ok(TomlValue::Bool(true))
    } else if raw == "false" {
        Ok(TomlValue::Bool(false))
    } else {
        raw.replace('_', "")
            .parse::<f64>()
            .map(TomlValue::Number)
            .map_err(|_| format!("unsupported TOML value: {raw}"))
    }
}

fn parse_basic_string(raw: &str) -> Result<String, String> {
    if !raw.ends_with('"') || raw.len() < 2 {
        return Err("unterminated string".into());
    }
    let body = &raw[1..raw.len() - 1];
    let mut output = String::new();
    let mut chars = body.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            output.push(ch);
            continue;
        }
        let escaped = chars.next().ok_or("unterminated escape")?;
        match escaped {
            'b' => output.push('\u{0008}'),
            't' => output.push('\t'),
            'n' => output.push('\n'),
            'f' => output.push('\u{000c}'),
            'r' => output.push('\r'),
            '"' => output.push('"'),
            '\\' => output.push('\\'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                let code = u32::from_str_radix(&hex, 16).map_err(|_| "invalid unicode escape")?;
                output.push(char::from_u32(code).ok_or("invalid unicode scalar")?);
            }
            'U' => {
                let hex: String = chars.by_ref().take(8).collect();
                let code = u32::from_str_radix(&hex, 16).map_err(|_| "invalid unicode escape")?;
                output.push(char::from_u32(code).ok_or("invalid unicode scalar")?);
            }
            _ => return Err(format!("unsupported escape \\{escaped}")),
        }
    }
    Ok(output)
}

fn parse_literal_string(raw: &str) -> Result<String, String> {
    if !raw.ends_with('\'') || raw.len() < 2 {
        return Err("unterminated literal string".into());
    }
    Ok(raw[1..raw.len() - 1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_end_user_options() {
        let config = parse_config(DEFAULT_CONFIG).unwrap();
        assert_eq!(config, FileConfig::default());
    }

    #[test]
    fn parses_exclusion_lists_and_comments() {
        let config = parse_config(
            r#"[aw-watcher-window]
exclude_title = true
exclude_titles = ["secret", "bank\\.com"] # comment
exclude_apps = "1Password"
poll_time = 2.5
strategy_macos = "jxa"
"#,
        )
        .unwrap();
        assert!(config.exclude_title);
        assert_eq!(config.exclude_titles, ["secret", "bank\\.com"]);
        assert_eq!(config.exclude_apps, ["1Password"]);
        assert_eq!(config.poll_time, 2.5);
        assert_eq!(config.strategy_macos, "jxa");
    }

    #[test]
    fn parses_research_maps_with_quoted_keys_in_order() {
        let config = parse_config(
            r#"[aw-watcher-window]
research_enabled = true
[aw-watcher-window.research_category_map]
"google.com" = "Search"
"docs.google.com" = "Work"
[aw-watcher-window.research_app_category_map]
"Microsoft Outlook" = "Communication"
"#,
        )
        .unwrap();
        assert!(config.research_enabled);
        assert_eq!(
            config.research_category_map,
            [
                ("google.com".to_string(), "Search".to_string()),
                ("docs.google.com".to_string(), "Work".to_string())
            ]
        );
        assert_eq!(
            config.research_app_category_map,
            [("Microsoft Outlook".to_string(), "Communication".to_string())]
        );
    }

    #[test]
    fn parses_array_of_privacy_tables() {
        let config = parse_config(
            r#"[aw-watcher-window]
[[aw-watcher-window.privacy_filter]]
pattern = "(?i)incognito"
action = "drop"
[[aw-watcher-window.privacy_filter]]
pattern = "bank"
field = "title"
replacement = "REDACTED"
"#,
        )
        .unwrap();
        assert_eq!(config.privacy_filter_rules.len(), 2);
        assert_eq!(
            config.privacy_filter_rules[0]
                .get("pattern")
                .and_then(TomlValue::as_str),
            Some("(?i)incognito")
        );
        assert_eq!(
            config.privacy_filter_rules[1]
                .get("replacement")
                .and_then(TomlValue::as_str),
            Some("REDACTED")
        );
    }

    #[test]
    fn accepts_single_privacy_table_and_inline_tables() {
        let single = parse_config(
            r#"[aw-watcher-window.privacy_filter]
pattern = "secret"
"#,
        )
        .unwrap();
        assert_eq!(single.privacy_filter_rules.len(), 1);

        let inline = parse_config(
            r#"[aw-watcher-window]
privacy_filter = [{ pattern = "one" }, { pattern = "two", action = "drop" }]
"#,
        )
        .unwrap();
        assert_eq!(inline.privacy_filter_rules.len(), 2);
    }

    #[test]
    fn parses_multiline_arrays() {
        let config = parse_config(
            r#"[aw-watcher-window]
exclude_titles = [
  "secret", # a comment
  "bank",
]
"#,
        )
        .unwrap();
        assert_eq!(config.exclude_titles, ["secret", "bank"]);
    }

    #[test]
    fn rejects_non_string_exclusion_list_entries() {
        assert!(parse_config("[aw-watcher-window]\nexclude_titles = [\"ok\", 1]\n").is_err());
    }
}
