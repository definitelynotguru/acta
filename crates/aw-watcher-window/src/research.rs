use serde_json::{Map, Value};

// Known browser applications (lowercase), copied from research_filter.py.
const BROWSER_APPS: &[&str] = &[
    "chrome",
    "google chrome",
    "google chrome canary",
    "google-chrome",
    "google-chrome-beta",
    "google-chrome-unstable",
    "chromium",
    "chromium-browser",
    "chromium.exe",
    "brave browser",
    "brave",
    "brave-browser",
    "arc",
    "arc browser",
    "firefox",
    "firefox developer edition",
    "firefox-esr",
    "firefox nightly",
    "zen",
    "zen browser",
    "librewolf",
    "waterfox",
    "floorp",
    "safari",
    "edge",
    "microsoft edge",
    "microsoft-edge",
    "microsoft-edge-beta",
    "microsoft-edge-dev",
    "opera",
    "vivaldi",
    "vivaldi.exe",
    "chrome.exe",
    "brave.exe",
    "firefox.exe",
    "msedge.exe",
    "opera.exe",
];

pub fn is_browser(app: &str) -> bool {
    BROWSER_APPS.contains(&app.trim().to_lowercase().as_str())
}

/// Return the category of the longest pattern contained in `haystack`.
/// Ties resolve to the first entry in configuration order.
pub fn longest_match(haystack: &str, category_map: &[(String, String)]) -> Option<String> {
    let haystack = haystack.to_lowercase();
    let mut best_category = None;
    let mut best_len = 0usize;
    for (pattern, category) in category_map {
        let pattern_lower = pattern.to_lowercase();
        let pattern_len = pattern_lower.chars().count();
        if !pattern_lower.is_empty()
            && haystack.contains(&pattern_lower)
            && (best_category.is_none() || pattern_len > best_len)
        {
            best_category = Some(category.clone());
            best_len = pattern_len;
        }
    }
    best_category
}

/// Classify a browser window, preferring URL over title exactly as the Python
/// research filter does. Returns lowercase `excluded` when nothing matches.
pub fn classify_title(title: &str, category_map: &[(String, String)], url: &str) -> String {
    if !url.is_empty() {
        if let Some(category) = longest_match(url, category_map) {
            return category;
        }
    }
    longest_match(title, category_map).unwrap_or_else(|| "excluded".to_string())
}

/// Case-insensitive exact lookup of an app in the non-browser category map.
pub fn classify_app(app: &str, app_category_map: &[(String, String)]) -> String {
    let app_lower = app.trim().to_lowercase();
    for (map_app, category) in app_category_map {
        if map_app.trim().to_lowercase() == app_lower {
            return category.clone();
        }
    }
    "Excluded".to_string()
}

fn string_field(window: &Map<String, Value>, key: &str) -> String {
    window
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Apply the Research Edition transform. URLs are always stripped; incognito
/// metadata is preserved when present. Never mutates the input event.
pub fn transform(
    window: &Map<String, Value>,
    category_map: Option<&[(String, String)]>,
    app_category_map: Option<&[(String, String)]>,
) -> Map<String, Value> {
    let Some(category_map) = category_map else {
        return window.clone();
    };

    let app = string_field(window, "app");
    let mut result = Map::new();
    if is_browser(&app) {
        let title = string_field(window, "title");
        let url = string_field(window, "url");
        let category = classify_title(&title, category_map, &url);
        result.insert("app".into(), Value::String(app));
        result.insert("title".into(), Value::String(category));
    } else {
        // An empty app map is treated as not provided, preserving legacy behavior:
        // raw app name retained, title/URL dropped entirely.
        let mapped = app_category_map
            .filter(|map| !map.is_empty())
            .map(|map| classify_app(&app, map))
            .unwrap_or(app);
        result.insert("app".into(), Value::String(mapped));
    }
    if let Some(incognito) = window.get("incognito") {
        result.insert("incognito".into(), incognito.clone());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn map(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    #[test]
    fn browser_detection_is_case_and_whitespace_insensitive() {
        assert!(is_browser(" Google Chrome "));
        assert!(is_browser("FIREFOX"));
        assert!(!is_browser("Terminal"));
    }

    #[test]
    fn longest_pattern_wins_over_generic_prefix() {
        let categories = map(&[("google.com", "Search"), ("docs.google.com", "Work")]);
        assert_eq!(
            classify_title(
                "Google Docs",
                &categories,
                "https://docs.google.com/document"
            ),
            "Work"
        );
    }

    #[test]
    fn url_is_preferred_but_title_is_fallback() {
        let categories = map(&[("example.com", "Example"), ("title-hit", "Title")]);
        assert_eq!(
            classify_title("title-hit", &categories, "https://example.com"),
            "Example"
        );
        assert_eq!(
            classify_title("title-hit", &categories, "https://unrelated.test"),
            "Title"
        );
    }

    #[test]
    fn unmatched_browser_title_is_lowercase_excluded() {
        let categories = map(&[]);
        assert_eq!(classify_title("anything", &categories, ""), "excluded");
    }

    #[test]
    fn browser_transform_strips_url_and_preserves_incognito() {
        let categories = map(&[("example.com", "Example")]);
        let window = object(json!({
            "app": "Google Chrome",
            "title": "Example",
            "url": "https://example.com/private",
            "incognito": true
        }));
        let result = transform(&window, Some(&categories), None);
        assert_eq!(
            result,
            object(json!({
                "app": "Google Chrome",
                "title": "Example",
                "incognito": true
            }))
        );
    }

    #[test]
    fn nonbrowser_with_app_map_replaces_app_identity_and_drops_title() {
        let categories = map(&[("example.com", "Example")]);
        let app_categories = map(&[("microsoft outlook", "Communication")]);
        let window = object(json!({
            "app": "Microsoft Outlook",
            "title": "Inbox — secret",
            "url": "mailbox://private"
        }));
        let result = transform(&window, Some(&categories), Some(&app_categories));
        assert_eq!(result, object(json!({"app": "Communication"})));
    }

    #[test]
    fn unmapped_nonbrowser_is_capital_excluded() {
        let app_categories = map(&[("Terminal", "Work")]);
        assert_eq!(classify_app("Slack", &app_categories), "Excluded");
    }

    #[test]
    fn empty_nonbrowser_app_map_preserves_legacy_app_name() {
        let categories = map(&[]);
        let empty = map(&[]);
        let window = object(json!({"app": "Terminal", "title": "secret"}));
        assert_eq!(
            transform(&window, Some(&categories), Some(&empty)),
            object(json!({"app": "Terminal"}))
        );
    }

    #[test]
    fn none_category_map_is_noop() {
        let window = object(json!({"app": "Terminal", "title": "secret"}));
        assert_eq!(transform(&window, None, None), window);
    }
}
