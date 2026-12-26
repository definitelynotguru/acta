//! Activity dashboard view definitions and view-store operations.
//!
//! This is the Rust/Rune counterpart of upstream `src/stores/views.ts`: views
//! are ordinary JSON persisted in the server-side `views` setting, the four
//! desktop views below are the install defaults, and edit mode mutates a draft
//! copy until Save writes the whole array back.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewElement {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<Value>,
}

impl ViewElement {
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            size: None,
            props: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub elements: Vec<ViewElement>,
}

fn default_view(id: &str, name: &str, kinds: &[&str]) -> View {
    View {
        id: id.into(),
        name: name.into(),
        elements: kinds
            .iter()
            .map(|kind| ViewElement {
                kind: (*kind).into(),
                size: Some(3),
                props: None,
            })
            .collect(),
    }
}

/// Desktop default views: Summary leads with the full-width activity chart and
/// ranked ledgers, while the remaining upstream views keep their composition.
/// Persisted user views are loaded verbatim and never rewritten by this list.
pub fn default_views() -> Vec<View> {
    vec![
        default_view(
            "summary",
            "Summary",
            &[
                "timeline_barchart",
                "top_apps",
                "top_categories",
                "top_titles",
                "category_tree",
                "category_sunburst",
            ],
        ),
        default_view("window", "Window", &["top_apps", "top_titles"]),
        default_view(
            "browser",
            "Browser",
            &["top_domains", "top_urls", "top_browser_titles"],
        ),
        default_view(
            "editor",
            "Editor",
            &[
                "top_editor_files",
                "top_editor_projects",
                "top_editor_languages",
            ],
        ),
    ]
}

/// Load the server-persisted `views` setting. Absence means first-run install
/// defaults; an explicitly empty array is meaningful (the user saved no views)
/// and is preserved.
pub fn load_views(settings: &Value) -> Vec<View> {
    let Some(raw) = settings.get("views") else {
        return default_views();
    };
    if raw.is_null() {
        return default_views();
    }
    serde_json::from_value::<Vec<View>>(raw.clone()).unwrap_or_else(|_| default_views())
}

pub fn views_to_value(views: &[View]) -> Value {
    serde_json::to_value(views).unwrap_or(Value::Array(Vec::new()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewResolution {
    Found(usize),
    Empty,
    Missing(String),
}

/// Resolve the route's view id exactly like upstream ActivityView: absent and
/// `default` both mean the first view, while any other unknown id is missing
/// rather than silently falling back to the wrong view.
pub fn resolve_view(views: &[View], requested: Option<&str>) -> ViewResolution {
    match requested.filter(|id| !id.is_empty()) {
        None | Some("default") => views
            .first()
            .map(|_| ViewResolution::Found(0))
            .unwrap_or(ViewResolution::Empty),
        Some(id) => views
            .iter()
            .position(|view| view.id == id)
            .map(ViewResolution::Found)
            .unwrap_or_else(|| ViewResolution::Missing(id.to_string())),
    }
}

pub fn validate_new_view(locale: &str, views: &[View], id: &str, name: &str) -> Result<(), String> {
    let mut errors = Vec::new();
    if views.iter().any(|view| view.id == id) {
        errors.push(crate::i18n::tr(locale, "activity.errIdNotUnique"));
    }
    if id.is_empty() {
        errors.push(crate::i18n::tr(locale, "activity.errMissingId"));
    }
    if name.is_empty() {
        errors.push(crate::i18n::tr(locale, "activity.errMissingName"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(crate::i18n::interpolate(
            crate::i18n::tr(locale, "activity.invalidForm"),
            &[("errors", &errors.join(", "))],
        ))
    }
}

pub fn add_view(
    locale: &str,
    views: &mut Vec<View>,
    id: String,
    name: String,
) -> Result<(), String> {
    validate_new_view(locale, views, &id, &name)?;
    views.push(View {
        id,
        name,
        elements: Vec::new(),
    });
    Ok(())
}

pub fn remove_view(views: &mut Vec<View>, view_id: &str) -> bool {
    let Some(index) = views.iter().position(|view| view.id == view_id) else {
        return false;
    };
    views.remove(index);
    true
}

pub fn edit_element(
    views: &mut [View],
    view_id: &str,
    element_index: usize,
    kind: String,
    props: Option<Value>,
) -> bool {
    let Some(view) = views.iter_mut().find(|view| view.id == view_id) else {
        return false;
    };
    let Some(element) = view.elements.get_mut(element_index) else {
        return false;
    };
    element.kind = kind;
    element.props = props;
    true
}

pub fn add_visualization(views: &mut Vec<View>, view_id: &str, kind: &str) -> bool {
    let Some(view) = views.iter_mut().find(|view| view.id == view_id) else {
        return false;
    };
    view.elements.push(ViewElement::new(kind));
    true
}

pub fn remove_visualization(views: &mut Vec<View>, view_id: &str, element_index: usize) -> bool {
    let Some(view) = views.iter_mut().find(|view| view.id == view_id) else {
        return false;
    };
    if element_index >= view.elements.len() {
        return false;
    }
    view.elements.remove(element_index);
    true
}

/// Ordering-control counterpart of upstream's vuedraggable row. Out-of-range
/// and boundary moves are no-ops, so controls can be disabled but never corrupt
/// the draft.
pub fn move_visualization_to(
    views: &mut Vec<View>,
    view_id: &str,
    element_index: usize,
    target_index: usize,
) -> bool {
    let Some(view) = views.iter_mut().find(|view| view.id == view_id) else {
        return false;
    };
    if element_index >= view.elements.len() || target_index >= view.elements.len() {
        return false;
    }
    let element = view.elements.remove(element_index);
    view.elements.insert(target_index, element);
    true
}

pub fn move_visualization(
    views: &mut Vec<View>,
    view_id: &str,
    element_index: usize,
    delta: isize,
) -> bool {
    let Some(view) = views.iter_mut().find(|view| view.id == view_id) else {
        return false;
    };
    if element_index >= view.elements.len() {
        return false;
    }
    let target = match element_index.checked_add_signed(delta) {
        Some(target) if target < view.elements.len() => target,
        _ => return false,
    };
    view.elements.swap(element_index, target);
    true
}

pub const VISUALIZATION_TYPES: &[&str] = &[
    "top_apps",
    "top_titles",
    "top_bundle_ids",
    "top_domains",
    "top_urls",
    "top_browser_titles",
    "top_categories",
    "category_tree",
    "category_sunburst",
    "top_editor_files",
    "top_editor_languages",
    "top_editor_projects",
    "timeline_barchart",
    "sunburst_clock",
    "custom_vis",
    "vis_timeline",
    "score",
    "top_stopwatches",
    "top_bucket_data",
];

/// Default view ids keep their stored English names for identity and custom
/// edits, but the stock names render in the active locale when unmodified.
pub fn display_view_name(locale: &str, view: &View) -> String {
    let key = match (view.id.as_str(), view.name.as_str()) {
        ("summary", "Summary") => Some("activity.viewSummary"),
        ("window", "Window") => Some("activity.viewWindow"),
        ("browser", "Browser") => Some("activity.viewBrowser"),
        ("editor", "Editor") => Some("activity.viewEditor"),
        _ => None,
    };
    key.map(|key| crate::i18n::tr(locale, key).to_string())
        .unwrap_or_else(|| view.name.clone())
}

pub fn visualization_title(locale: &str, kind: &str) -> &'static str {
    let key = match kind {
        "top_apps" => "visualizations.topApps",
        "top_titles" => "visualizations.topTitles",
        "top_bundle_ids" => "ui.visualizations.bundleIds",
        "top_domains" => "visualizations.topDomains",
        "top_urls" => "visualizations.topUrls",
        "top_browser_titles" => "visualizations.topBrowserTitles",
        "top_editor_files" => "visualizations.topEditorFiles",
        "top_editor_languages" => "visualizations.topEditorLanguages",
        "top_editor_projects" => "visualizations.topEditorProjects",
        "top_categories" => "visualizations.topCategories",
        "category_tree" => "visualizations.categoryTree",
        "category_sunburst" => "visualizations.categorySunburst",
        "timeline_barchart" => "visualizations.timelineBarchart",
        "sunburst_clock" => "visualizations.sunburstClock",
        "custom_vis" => "visualizations.customVis",
        "vis_timeline" => "visualizations.dailyTimeline",
        "score" => "visualizations.score",
        "top_stopwatches" => "visualizations.topStopwatches",
        "top_bucket_data" => "visualizations.topBucketData",
        // Unknown stored types have no upstream visualization-title key.
        _ => return "Unknown visualization",
    };
    crate::i18n::tr(locale, key)
}

pub fn is_large(kind: &str) -> bool {
    matches!(
        kind,
        "sunburst_clock" | "vis_timeline" | "timeline_barchart" | "top_titles"
    )
}

pub fn prop_string<'a>(element: &'a ViewElement, key: &str) -> Option<&'a str> {
    element
        .props
        .as_ref()
        .and_then(|props| props.get(key))
        .and_then(Value::as_str)
}

pub fn set_prop(element: &mut ViewElement, key: &str, value: Value) {
    let props = element
        .props
        .get_or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !props.is_object() {
        *props = Value::Object(serde_json::Map::new());
    }
    props[key] = value;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn desktop_defaults_lead_with_full_width_activity_chart() {
        let views = default_views();
        assert_eq!(
            views
                .iter()
                .map(|view| view.id.as_str())
                .collect::<Vec<_>>(),
            vec!["summary", "window", "browser", "editor"]
        );
        assert_eq!(
            views[0]
                .elements
                .iter()
                .map(|element| element.kind.as_str())
                .collect::<Vec<_>>(),
            vec![
                "timeline_barchart",
                "top_apps",
                "top_categories",
                "top_titles",
                "category_tree",
                "category_sunburst"
            ]
        );
        assert!(
            views
                .iter()
                .all(|view| view.elements.iter().all(|element| element.size == Some(3)))
        );
    }

    #[test]
    fn stock_view_names_localize_while_custom_names_stay_verbatim() {
        let views = default_views();
        assert_eq!(display_view_name("de", &views[0]), "Zusammenfassung");
        assert_eq!(display_view_name("de", &views[1]), "Fenster");
        assert_eq!(display_view_name("en", &views[0]), "Summary");
        let mut custom = views[0].clone();
        custom.name = "My morning".into();
        assert_eq!(display_view_name("de", &custom), "My morning");
        let mut renamed_window = views[1].clone();
        renamed_window.name = "Work windows".into();
        assert_eq!(display_view_name("de", &renamed_window), "Work windows");
    }

    #[test]
    fn missing_setting_uses_defaults_but_saved_empty_list_stays_empty() {
        assert_eq!(load_views(&json!({})).len(), 4);
        assert!(load_views(&json!({"views": []})).is_empty());
    }

    #[test]
    fn persisted_views_round_trip_with_props() {
        let mut views = default_views();
        let mut element = ViewElement::new("custom_vis");
        set_prop(&mut element, "visname", json!("aw-watcher-test"));
        set_prop(&mut element, "title", json!("Test"));
        views[0].elements.push(element);
        let encoded = views_to_value(&views);
        assert_eq!(load_views(&json!({"views": encoded})), views);
    }

    #[test]
    fn stale_view_ids_are_missing_not_defaulted() {
        let views = default_views();
        assert_eq!(resolve_view(&views, None), ViewResolution::Found(0));
        assert_eq!(
            resolve_view(&views, Some("default")),
            ViewResolution::Found(0)
        );
        assert_eq!(
            resolve_view(&views, Some("category")),
            ViewResolution::Missing("category".into())
        );
    }

    #[test]
    fn new_view_validation_matches_upstream_checks() {
        let views = default_views();
        assert_eq!(
            validate_new_view("en", &views, "summary", "x").unwrap_err(),
            "Invalid form input: ID is not unique"
        );
        assert_eq!(
            validate_new_view("en", &views, "", "").unwrap_err(),
            "Invalid form input: Missing ID, Missing name"
        );
        assert_eq!(
            validate_new_view("en", &views, "", "x").unwrap_err(),
            "Invalid form input: Missing ID"
        );
        assert_eq!(
            validate_new_view("en", &views, "x", "").unwrap_err(),
            "Invalid form input: Missing name"
        );
        assert!(validate_new_view("en", &views, "x", "X").is_ok());
    }

    #[test]
    fn move_visualization_to_inserts_at_arbitrary_draft_position() {
        let mut views = vec![View {
            id: "summary".into(),
            name: "Summary".into(),
            elements: ["a", "b", "c", "d"]
                .into_iter()
                .map(ViewElement::new)
                .collect(),
        }];

        assert!(move_visualization_to(&mut views, "summary", 0, 2));
        let order = views[0]
            .elements
            .iter()
            .map(|element| element.kind.as_str())
            .collect::<Vec<_>>();
        assert_eq!(order, vec!["b", "c", "a", "d"]);
    }
}
