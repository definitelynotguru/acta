use crate::config::{RawPrivacyRule, TomlValue};
use fancy_regex::Regex;
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyAction {
    Drop,
    Redact,
}

#[derive(Debug, Clone)]
pub struct CompiledPrivacyRule {
    pub pattern: Regex,
    pub field: String,
    pub action: PrivacyAction,
    pub replacement: String,
}

/// Validate and compile privacy-filter rules. Like the Python watcher, invalid
/// rules are skipped instead of making the whole filter fail open.
pub fn compile_privacy_rules(raw_rules: &[RawPrivacyRule]) -> Vec<CompiledPrivacyRule> {
    let mut compiled = Vec::new();
    for raw in raw_rules {
        let pattern_string = raw
            .get("pattern")
            .and_then(TomlValue::as_str)
            .unwrap_or_default();
        if pattern_string.is_empty() {
            eprintln!("privacy_filter rule missing 'pattern' — skipped");
            continue;
        }
        let pattern = match Regex::new(pattern_string) {
            Ok(pattern) => pattern,
            Err(err) => {
                eprintln!(
                    "privacy_filter: invalid regex {pattern_string:?} — {err} — rule skipped"
                );
                continue;
            }
        };

        let action_string = raw
            .get("action")
            .and_then(TomlValue::as_str)
            .unwrap_or("redact");
        let action = match action_string {
            "drop" => PrivacyAction::Drop,
            "redact" => PrivacyAction::Redact,
            other => {
                eprintln!(
                    "privacy_filter: unknown action {other:?} (expected 'drop' or 'redact') — rule skipped"
                );
                continue;
            }
        };

        let field = match raw.get("field") {
            None => "title",
            Some(value) => match value.as_str() {
                Some(value) if !value.is_empty() => value,
                _ => {
                    eprintln!("privacy_filter: 'field' must be a non-empty string — rule skipped");
                    continue;
                }
            },
        };

        let replacement = match raw.get("replacement") {
            None => "excluded",
            Some(value) => match value.as_str() {
                Some(value) => value,
                None => {
                    eprintln!("privacy_filter: 'replacement' must be a string — rule skipped");
                    continue;
                }
            },
        };
        compiled.push(CompiledPrivacyRule {
            pattern,
            field: field.to_string(),
            action,
            replacement: replacement.to_string(),
        });
    }
    compiled
}

/// Apply compiled rules, returning `None` when the event must be dropped. The
/// input event is never mutated, matching `apply_privacy_filters` upstream.
pub fn apply_privacy_filters(
    window: &Map<String, Value>,
    rules: &[CompiledPrivacyRule],
) -> Option<Map<String, Value>> {
    if rules.is_empty() {
        return Some(window.clone());
    }

    let mut result = window.clone();
    for rule in rules {
        let Some(Value::String(value)) = result.get(&rule.field) else {
            continue;
        };
        if rule.pattern.is_match(value).unwrap_or(false) {
            match rule.action {
                PrivacyAction::Drop => return None,
                PrivacyAction::Redact => {
                    result.insert(rule.field.clone(), Value::String(rule.replacement.clone()));
                }
            }
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RawPrivacyRule;
    use serde_json::json;

    fn raw(fields: &[(&str, &str)]) -> RawPrivacyRule {
        RawPrivacyRule {
            fields: fields
                .iter()
                .map(|(key, value)| ((*key).to_string(), TomlValue::String((*value).to_string())))
                .collect(),
        }
    }

    fn window(title: &str) -> Map<String, Value> {
        json!({"app": "Firefox", "title": title})
            .as_object()
            .unwrap()
            .clone()
    }

    #[test]
    fn redacts_matching_title_with_default_replacement() {
        let rules = compile_privacy_rules(&[raw(&[("pattern", "secret")])]);
        let filtered = apply_privacy_filters(&window("a secret title"), &rules).unwrap();
        assert_eq!(filtered["title"], json!("excluded"));
        assert_eq!(filtered["app"], json!("Firefox"));
    }

    #[test]
    fn drops_matching_event() {
        let rules = compile_privacy_rules(&[raw(&[("pattern", "secret"), ("action", "drop")])]);
        assert_eq!(apply_privacy_filters(&window("secret"), &rules), None);
    }

    #[test]
    fn matches_selected_field_and_uses_custom_replacement() {
        let rules = compile_privacy_rules(&[raw(&[
            ("pattern", "1Password"),
            ("field", "app"),
            ("replacement", "REDACTED"),
        ])]);
        let mut event = window("normal");
        event.insert("app".into(), json!("1Password"));
        let filtered = apply_privacy_filters(&event, &rules).unwrap();
        assert_eq!(filtered["app"], json!("REDACTED"));
        assert_eq!(filtered["title"], json!("normal"));
    }

    #[test]
    fn invalid_rules_are_skipped() {
        let invalid = RawPrivacyRule {
            fields: vec![("pattern".to_string(), TomlValue::String("(".to_string()))],
        };
        assert!(compile_privacy_rules(&[invalid]).is_empty());
    }

    #[test]
    fn non_string_field_and_replacement_rules_are_skipped() {
        for key in ["field", "replacement"] {
            let invalid = RawPrivacyRule {
                fields: vec![
                    (
                        "pattern".to_string(),
                        TomlValue::String("secret".to_string()),
                    ),
                    (key.to_string(), TomlValue::Number(123.0)),
                ],
            };
            assert!(compile_privacy_rules(&[invalid]).is_empty());
        }
    }

    #[test]
    fn does_not_match_non_string_fields() {
        let rules = compile_privacy_rules(&[raw(&[("pattern", "true"), ("field", "incognito")])]);
        let mut event = window("title");
        event.insert("incognito".into(), json!(true));
        assert_eq!(apply_privacy_filters(&event, &rules), Some(event));
    }
}
