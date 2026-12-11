use crate::privacy::{CompiledPrivacyRule, apply_privacy_filters};
use crate::research;
use fancy_regex::Regex;
use serde_json::{Map, Value};

/// Compile an exclusion pattern with Python `re.IGNORECASE` semantics. This is
/// deliberately shared by title and app exclusions on every platform, matching
/// upstream's attempt to make the same config behave identically everywhere.
pub fn compile_exclusion_pattern(pattern: &str) -> Result<Regex, fancy_regex::Error> {
    fancy_regex::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
}

/// fancy-regex reports match-time errors for a few constructs that Python `re`
/// evaluates as ordinary searches. Treat those as non-matches at the event
/// boundary rather than dropping the watcher loop.
fn regex_matches(pattern: &Regex, value: &str) -> bool {
    pattern.is_match(value).unwrap_or(false)
}

#[allow(clippy::too_many_arguments)]
pub fn transform_window(
    window: &Map<String, Value>,
    exclude_title: bool,
    exclude_titles: &[Regex],
    exclude_apps: &[Regex],
    research_enabled: bool,
    research_category_map: &[(String, String)],
    research_app_category_map: &[(String, String)],
    privacy_filter_rules: &[CompiledPrivacyRule],
) -> Option<Map<String, Value>> {
    // Privacy filter runs first — sensitive events never reach other transforms.
    let mut current = if privacy_filter_rules.is_empty() {
        window.clone()
    } else {
        apply_privacy_filters(window, privacy_filter_rules)?
    };

    // App exclusion is also a privacy guarantee and must run before research mode.
    let app = current
        .get("app")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if exclude_apps
        .iter()
        .any(|pattern| regex_matches(pattern, app))
    {
        return None;
    }

    if research_enabled {
        return Some(research::transform(
            &current,
            Some(research_category_map),
            Some(research_app_category_map),
        ));
    }

    let title = current
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if exclude_title
        || exclude_titles
            .iter()
            .any(|pattern| regex_matches(pattern, &title))
    {
        current.insert("title".into(), Value::String("excluded".into()));
    }
    Some(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{RawPrivacyRule, TomlValue};
    use crate::privacy::compile_privacy_rules;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn pattern(pattern: &str) -> Regex {
        compile_exclusion_pattern(pattern).unwrap()
    }

    fn window() -> Map<String, Value> {
        object(json!({"app": "Firefox", "title": "Example"}))
    }

    #[test]
    fn exclusion_regexes_are_case_insensitive() {
        assert!(regex_matches(&pattern("firefox"), "FireFox"));
    }

    #[test]
    fn python_style_lookaround_and_backreferences_are_supported() {
        assert!(regex_matches(&pattern("(?=fire)fire"), "firefox"));
        assert!(regex_matches(&pattern("(fire)\\1"), "firefire"));
    }

    #[test]
    fn exclude_apps_drops_before_research_transform() {
        let result = transform_window(
            &window(),
            false,
            &[],
            &[pattern("fire")],
            true,
            &[("example".into(), "Category".into())],
            &[],
            &[],
        );
        assert_eq!(result, None);
    }

    #[test]
    fn title_exclusion_replaces_only_title() {
        let result = transform_window(
            &window(),
            false,
            &[pattern("exam")],
            &[],
            false,
            &[],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(result["app"], json!("Firefox"));
        assert_eq!(result["title"], json!("excluded"));
    }

    #[test]
    fn exclude_title_flag_replaces_title() {
        let result = transform_window(&window(), true, &[], &[], false, &[], &[], &[]).unwrap();
        assert_eq!(result["title"], json!("excluded"));
    }

    #[test]
    fn privacy_drop_wins_before_app_and_research_transforms() {
        let raw = RawPrivacyRule {
            fields: vec![
                ("pattern".into(), TomlValue::String("Example".into())),
                ("action".into(), TomlValue::String("drop".into())),
            ],
        };
        let privacy = compile_privacy_rules(&[raw]);
        assert_eq!(
            transform_window(&window(), false, &[], &[], false, &[], &[], &privacy),
            None
        );
    }

    #[test]
    fn research_transform_happens_instead_of_normal_title_exclusion() {
        let categories = vec![("example".to_string(), "Study".to_string())];
        let result = transform_window(
            &object(json!({"app": "Firefox", "title": "Example"})),
            true,
            &[],
            &[],
            true,
            &categories,
            &[],
            &[],
        )
        .unwrap();
        // Research mode owns the title transform; exclude_title does not overwrite
        // the study category, exactly like upstream's early research return.
        assert_eq!(result["title"], json!("Study"));
    }
}
