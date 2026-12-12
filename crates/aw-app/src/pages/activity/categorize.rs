//! Port of upstream `util/classes.ts` category matching and coloring.

use regex::Regex;
use rune::Color;

use crate::theme::rgb;

#[derive(Clone, Debug)]
pub struct ClassRule {
    pub name: Vec<String>,
    pub regex: Option<Regex>,
    /// Upstream `rule.priority ?? rule.weight` when it is an integer.
    pub priority: Option<i64>,
    pub select_keys: Vec<String>,
    pub color: Option<Color>,
    pub score: Option<f64>,
    pub depth: usize,
}

fn hex_color(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    let hex = if hex.len() == 3 {
        hex.chars().map(|c| format!("{c}{c}")).collect::<String>()
    } else {
        hex.to_string()
    };
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(rgb(r, g, b))
}

fn default_classes_json() -> serde_json::Value {
    serde_json::json!([
        {"name":["Work"],"rule":{"type":"regex","regex":"Google Docs|Google Sheets|libreoffice|ReText|TextEdit|^Pages$|Obsidian"},"data":{"color":"#4ADE80","score":10}},
        {"name":["Work","Programming"],"rule":{"type":"regex","regex":"GitHub|Stack Overflow|BitBucket|Gitlab|vim|Spyder|^kate$|Ghidra|Scite|iTerm|Visual Studio Code"}},
        {"name":["Work","Programming","ActivityWatch"],"rule":{"type":"regex","regex":"ActivityWatch|aw-","ignore_case":true}},
        {"name":["Work","Image"],"rule":{"type":"regex","regex":"GIMP|Inkscape"}},
        {"name":["Work","Video"],"rule":{"type":"regex","regex":"Kdenlive"}},
        {"name":["Work","Audio"],"rule":{"type":"regex","regex":"Audacity"}},
        {"name":["Work","3D"],"rule":{"type":"regex","regex":"Blender"}},
        {"name":["Media"],"rule":{"type":"none"},"data":{"color":"#F87171"}},
        {"name":["Media","Games"],"rule":{"type":"regex","regex":"Minecraft|RimWorld"},"data":{"color":"#FB923C"}},
        {"name":["Media","Video"],"rule":{"type":"regex","regex":"YouTube|Plex|VLC"},"data":{"color":"#F87171"}},
        {"name":["Media","Social Media"],"rule":{"type":"regex","regex":"reddit|Facebook|Twitter|Instagram|devRant|LinkedIn|Hacker News","ignore_case":true},"data":{"color":"#FACC15"}},
        {"name":["Media","Music"],"rule":{"type":"regex","regex":"Spotify|Deezer|Amazon Music","ignore_case":true},"data":{"color":"#A3E635"}},
        {"name":["Comms"],"rule":{"type":"none"},"data":{"color":"#67E8F9"}},
        {"name":["Comms","IM"],"rule":{"type":"regex","regex":"Messenger|Telegram|Signal|WhatsApp|Rambox|Slack|Riot|Element|Discord|Nheko|NeoChat|Mattermost|^Texts$"}},
        {"name":["Comms","Email"],"rule":{"type":"regex","regex":"Gmail|Thunderbird|mutt|alpine|Superhuman"}},
        {"name":["Uncategorized"],"rule":{"type":null},"data":{"color":"#CCC"}}
    ])
}

pub(crate) fn migrated_default_color<'a>(name: &[String], color: &'a str) -> &'a str {
    let replacement = match (name.join(">").as_str(), color.to_ascii_uppercase().as_str()) {
        ("Work", "#0F0") => Some("#4ADE80"),
        ("Media", "#F33") => Some("#F87171"),
        ("Media>Games", "#F80") => Some("#FB923C"),
        ("Media>Video", "#F33") => Some("#F87171"),
        ("Media>Social Media", "#FCC400") => Some("#FACC15"),
        ("Media>Music", "#A8FC00") => Some("#A3E635"),
        ("Comms", "#9FF") => Some("#67E8F9"),
        _ => None,
    };
    replacement.unwrap_or(color)
}

fn integer_json(value: &serde_json::Value) -> Option<i64> {
    if let Some(integer) = value.as_i64() {
        return Some(integer);
    }
    let number = value.as_f64()?;
    (number.is_finite()
        && number.fract() == 0.0
        && number >= i64::MIN as f64
        && number <= i64::MAX as f64)
        .then_some(number as i64)
}

fn explicit_rule_priority(rule: Option<&serde_json::Value>) -> Option<i64> {
    let rule = rule?;
    // JavaScript `priority ?? weight` falls back on both absent and explicit null,
    // but a present non-integer priority suppresses the legacy weight.
    let explicit = match rule.get("priority") {
        None | Some(serde_json::Value::Null) => rule.get("weight")?,
        Some(value) => value,
    };
    integer_json(explicit)
}

fn normalized_select_keys(rule: Option<&serde_json::Value>) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(values) = rule
        .and_then(|rule| rule.get("select_keys"))
        .and_then(serde_json::Value::as_array)
    {
        for key in values.iter().filter_map(serde_json::Value::as_str) {
            if !key.is_empty() && !keys.iter().any(|existing| existing == key) {
                keys.push(key.to_string());
            }
        }
    }
    keys
}

fn category_name_key(name: &[String]) -> String {
    serde_json::to_string(name).unwrap_or_default()
}

fn category_entry_name(value: &serde_json::Value) -> Option<Vec<String>> {
    match value.get("name") {
        Some(serde_json::Value::Array(parts)) => {
            let name = parts
                .iter()
                .filter_map(|part| part.as_str().map(str::to_string))
                .collect::<Vec<_>>();
            (!name.is_empty()).then_some(name)
        }
        Some(serde_json::Value::String(part)) => Some(vec![part.clone()]),
        _ => None,
    }
}

/// Effective category entries mirroring upstream `loadCategories` +
/// `mergeCategorySets` for the desktop shell (which has no embedder presets):
/// stored active sets replace the legacy flat list, the first active set is
/// primary, first occurrence wins by exact path, and primary tombstones hide
/// secondary categories. Without sets, the legacy list is authoritative even
/// when explicitly empty; only a missing list uses install defaults.
pub(crate) fn effective_category_entries(settings: &serde_json::Value) -> Vec<serde_json::Value> {
    if let Some(sets) = settings
        .get("category_sets")
        .and_then(serde_json::Value::as_array)
        .filter(|sets| !sets.is_empty())
    {
        let mut active_ids = settings
            .get("active_set_ids")
            .and_then(serde_json::Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if active_ids.is_empty() {
            if let Some(id) = sets[0].get("id").and_then(serde_json::Value::as_str) {
                active_ids.push(id.to_string());
            }
        }
        let mut ordered = Vec::new();
        for id in active_ids {
            if let Some(set) = sets
                .iter()
                .find(|set| set.get("id").and_then(serde_json::Value::as_str) == Some(&id))
            {
                ordered.push(set);
            }
        }
        if ordered.is_empty() {
            ordered.push(&sets[0]);
        }
        let hidden = ordered[0]
            .get("tombstones")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|name| name.as_str().map(str::to_string))
                    .collect::<std::collections::HashSet<_>>()
            })
            .unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let mut merged = Vec::new();
        for (index, set) in ordered.iter().enumerate() {
            let empty = Vec::new();
            let categories = set
                .get("categories")
                .and_then(serde_json::Value::as_array)
                .unwrap_or(&empty);
            for category in categories {
                let Some(name) = category_entry_name(category) else {
                    continue;
                };
                let key = category_name_key(&name);
                if !seen.contains(&key) && (index == 0 || !hidden.contains(&key)) {
                    seen.insert(key);
                    merged.push(category.clone());
                }
            }
        }
        return merged;
    }

    if let Some(classes) = settings
        .get("classes")
        .and_then(serde_json::Value::as_array)
    {
        return classes.clone();
    }
    default_classes_json()
        .as_array()
        .expect("default classes array")
        .clone()
}

/// Parse the `classes` array from server settings into matchable rules,
/// mirroring upstream `loadClasses()` + `createMissingParents()` depth logic.
/// Like the web settings store, a missing key means the built-in defaults;
/// an explicitly stored empty array remains an intentional empty taxonomy.
pub fn load_classes(settings: &serde_json::Value) -> Vec<ClassRule> {
    let mut classes = Vec::new();
    for entry in effective_category_entries(settings) {
        let Some(name) = category_entry_name(&entry) else {
            continue;
        };
        let rule = entry.get("rule");
        // Blank regex is treated as "no rule", same as aw-core categorize().
        let pattern = rule
            .and_then(|r| r.get("regex"))
            .and_then(|v| v.as_str())
            .filter(|p| !p.is_empty());
        let regex = pattern.and_then(|pattern| {
            let ignore_case = rule
                .and_then(|r| r.get("ignore_case"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            // Upstream compiles with the 'm' flag so ^/$ match line-wise.
            let source = if ignore_case {
                format!("(?im){pattern}")
            } else {
                format!("(?m){pattern}")
            };
            Regex::new(&source).ok()
        });
        let priority = explicit_rule_priority(rule);
        let select_keys = normalized_select_keys(rule);
        let color = entry
            .get("data")
            .and_then(|data| data.get("color"))
            .and_then(|v| v.as_str())
            .map(|color| migrated_default_color(&name, color))
            .and_then(hex_color);
        let score = entry
            .get("data")
            .and_then(|data| data.get("score"))
            .and_then(|v| v.as_f64());
        let depth = name.len();
        classes.push(ClassRule {
            name,
            regex,
            priority,
            select_keys,
            color,
            score,
            depth,
        });
    }
    // Upstream runs stored classes through createMissingParents before use.
    // Synthetic parents carry no rule or data of their own; they exist so
    // nearest-parent color and score inheritance has a node to land on.
    let mut index = 0;
    while index < classes.len() {
        let name = classes[index].name.clone();
        for depth in 1..name.len() {
            let prefix = name[..depth].to_vec();
            if !classes.iter().any(|class| class.name == prefix) {
                classes.push(ClassRule {
                    depth: prefix.len(),
                    name: prefix,
                    regex: None,
                    priority: None,
                    select_keys: Vec::new(),
                    color: None,
                    score: None,
                });
            }
        }
        index += 1;
    }
    classes
}

fn rank(rule: &ClassRule) -> i64 {
    // Upstream `categoryRank`: an explicit integer replaces the depth rank
    // outright (`priority ?? weight`, otherwise `name.length * 10`).
    rule.priority.unwrap_or(rule.depth as i64 * 10)
}

/// Match a full event against the classes, returning the winning category
/// path. Mirrors upstream `classifyEvents`: absent `select_keys` mean the
/// canonical app/title keys, while a present normalized list restricts the
/// match to those exact event-data keys. Keys are tested individually.
pub fn categorize_event(classes: &[ClassRule], event: &aw_models::Event) -> Vec<String> {
    const CLASSIFY_KEYS: [&str; 2] = ["app", "title"];
    let mut best: Option<&ClassRule> = None;
    for class in classes {
        let Some(regex) = &class.regex else { continue };
        let matches = if class.select_keys.is_empty() {
            CLASSIFY_KEYS.iter().any(|key| {
                event
                    .data
                    .get(*key)
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| regex.is_match(value))
            })
        } else {
            class.select_keys.iter().any(|key| {
                event
                    .data
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| regex.is_match(value))
            })
        };
        if matches && best.is_none_or(|current| rank(class) > rank(current)) {
            best = Some(class);
        }
    }
    best.map(|c| c.name.clone())
        .unwrap_or_else(|| vec!["Uncategorized".into()])
}

/// Port of upstream `matchString`: a rule with normalized `select_keys`
/// tests those keys on the supplied event; otherwise it tests the combined
/// categorization string directly. Returns the highest-ranked matching path.
pub fn match_string(
    classes: &[ClassRule],
    subject: &str,
    event: Option<&aw_models::Event>,
) -> Option<Vec<String>> {
    let mut best: Option<&ClassRule> = None;
    for class in classes {
        let Some(regex) = &class.regex else { continue };
        let matches = if !class.select_keys.is_empty() && event.is_some() {
            let event = event.expect("checked is_some");
            class.select_keys.iter().any(|key| {
                event
                    .data
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| regex.is_match(value))
            })
        } else {
            regex.is_match(subject)
        };
        if matches && best.is_none_or(|current| rank(class) > rank(current)) {
            best = Some(class);
        }
    }
    best.map(|class| class.name.clone())
}

/// Match a window event's app/title against the classes. This convenience
/// keeps the canonical two-key event shape used by Activity's local fallback.
pub fn categorize(classes: &[ClassRule], app: &str, title: &str) -> Vec<String> {
    let event = aw_models::Event::new(
        chrono::DateTime::<chrono::Utc>::from_timestamp(0, 0).unwrap(),
        chrono::Duration::seconds(1),
        serde_json::json!({"app": app, "title": title})
            .as_object()
            .unwrap()
            .clone(),
    );
    categorize_event(classes, &event)
}

/// Category score lookup mirroring upstream `get_category_score`: an unset
/// score inherits from the nearest parent, with zero as the neutral default.
pub fn score_for_category(classes: &[ClassRule], path: &[String]) -> f64 {
    for depth in (1..=path.len()).rev() {
        let prefix = &path[..depth];
        if let Some(class) = classes.iter().find(|c| c.name == prefix) {
            if let Some(score) = class.score {
                return score;
            }
        }
    }
    0.0
}

pub fn color_for_category(classes: &[ClassRule], path: &[String], uncategorized: Color) -> Color {
    for depth in (1..=path.len()).rev() {
        let prefix = &path[..depth];
        if let Some(class) = classes.iter().find(|c| c.name == prefix) {
            if let Some(color) = class.color {
                return color;
            }
        }
    }
    uncategorized
}

/// Display label for one stored category path segment. Stored category names
/// remain English because they are rule identity; upstream translates only the
/// install-default segments at read-only presentation boundaries.
pub fn category_segment_label(locale: &str, segment: &str) -> String {
    let key = match segment {
        "Audio" => Some("categoryNames.audio"),
        "Comms" => Some("categoryNames.comms"),
        "Email" => Some("categoryNames.email"),
        "Games" => Some("categoryNames.games"),
        "IM" => Some("categoryNames.im"),
        "Image" => Some("categoryNames.image"),
        "Media" => Some("categoryNames.media"),
        "Music" => Some("categoryNames.music"),
        "Programming" => Some("categoryNames.programming"),
        "Social Media" => Some("categoryNames.socialMedia"),
        "Uncategorized" => Some("common.uncategorized"),
        "Video" => Some("categoryNames.video"),
        "Work" => Some("categoryNames.work"),
        _ => None,
    };
    key.map(|key| crate::i18n::tr(locale, key).to_string())
        .unwrap_or_else(|| segment.to_string())
}

pub fn category_path_label(locale: &str, path: &[String]) -> String {
    path.iter()
        .map(|segment| category_segment_label(locale, segment))
        .collect::<Vec<_>>()
        .join(" > ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_legacy_default_colors_migrate_and_missing_parents_inherit() {
        let settings = serde_json::json!({"classes": [
            {"name":["Work","Programming","Custom"],"rule":{"type":"regex","regex":"Custom"},"data":{}},
            {"name":["Comms"],"rule":{"type":"none"},"data":{"color":"#9FF"}}
        ]});
        let classes = load_classes(&settings);
        assert!(
            classes
                .iter()
                .any(|class| class.name == ["Work", "Programming"])
        );
        assert!(classes.iter().any(|class| class.name == ["Work"]));
        assert_eq!(
            color_for_category(&classes, &["Comms".into()], rgb(0xcc, 0xcc, 0xcc)),
            rgb(0x67, 0xe8, 0xf9)
        );
    }

    #[test]
    fn missing_server_classes_use_upstream_default_categories() {
        let classes = load_classes(&serde_json::json!({}));
        assert_eq!(
            categorize(&classes, "Slack", "#engineering"),
            vec!["Comms".to_string(), "IM".to_string()]
        );
        assert_eq!(
            color_for_category(
                &classes,
                &["Comms".into(), "IM".into()],
                rgb(0xcc, 0xcc, 0xcc),
            ),
            rgb(0x67, 0xe8, 0xf9)
        );
        assert_eq!(
            score_for_category(&classes, &["Work".into(), "Programming".into()]),
            10.0
        );
    }

    fn event_with_data(data: serde_json::Value) -> aw_models::Event {
        aw_models::Event::new(
            chrono::DateTime::<chrono::Utc>::from_timestamp(0, 0).unwrap(),
            chrono::Duration::seconds(1),
            data.as_object().unwrap().clone(),
        )
    }

    #[test]
    fn upstream_category_rank_is_explicit_integer_or_depth_times_ten() {
        let settings = serde_json::json!({"classes": [
            {"name":["Root"],"rule":{"type":"regex","regex":"code","priority":1}},
            {"name":["A","B","C","D","Deep"],"rule":{"type":"regex","regex":"code"}}
        ]});
        let classes = load_classes(&settings);
        let event = event_with_data(serde_json::json!({"app":"code","title":""}));
        assert_eq!(
            categorize_event(&classes, &event),
            vec!["A", "B", "C", "D", "Deep"]
        );

        let settings = serde_json::json!({"classes": [
            {"name":["Root"],"rule":{"type":"regex","regex":"code","priority":100}},
            {"name":["A","B","C","D","Deep"],"rule":{"type":"regex","regex":"code"}}
        ]});
        let classes = load_classes(&settings);
        assert_eq!(categorize_event(&classes, &event), vec!["Root"]);
    }

    #[test]
    fn upstream_select_keys_limit_matches_to_those_event_data_keys() {
        let settings = serde_json::json!({"classes": [
            {"name":["Editor"],"rule":{"type":"regex","regex":"main.rs","select_keys":["title"]}},
            {"name":["Terminal"],"rule":{"type":"regex","regex":"main.rs","select_keys":["app"]}}
        ]});
        let classes = load_classes(&settings);
        let title_only = event_with_data(serde_json::json!({"app":"shell","title":"main.rs"}));
        assert_eq!(categorize_event(&classes, &title_only), vec!["Editor"]);
        let app_only = event_with_data(serde_json::json!({"app":"main.rs","title":"shell"}));
        assert_eq!(categorize_event(&classes, &app_only), vec!["Terminal"]);
    }

    #[test]
    fn upstream_default_classify_keys_test_app_and_title_individually() {
        let settings = serde_json::json!({"classes": [
            {"name":["Boundary"],"rule":{"type":"regex","regex":"foo\nbar"}}
        ]});
        let classes = load_classes(&settings);
        let event = event_with_data(serde_json::json!({"app":"foo","title":"bar"}));
        assert_eq!(categorize_event(&classes, &event), vec!["Uncategorized"]);

        let settings = serde_json::json!({"classes": [
            {"name":["Title"],"rule":{"type":"regex","regex":"^bar$"}}
        ]});
        let classes = load_classes(&settings);
        assert_eq!(categorize_event(&classes, &event), vec!["Title"]);
    }

    #[test]
    fn upstream_match_string_uses_combined_subject_unless_select_keys_exist() {
        let settings = serde_json::json!({"classes": [
            {"name":["Boundary"],"rule":{"type":"regex","regex":"foo\nbar"}}
        ]});
        let classes = load_classes(&settings);
        let event = event_with_data(serde_json::json!({"app":"foo","title":"bar"}));
        assert_eq!(
            match_string(&classes, "foo\nbar", Some(&event)),
            Some(vec!["Boundary".into()])
        );

        let settings = serde_json::json!({"classes": [
            {"name":["TitleOnly"],"rule":{"type":"regex","regex":"foo\nbar","select_keys":["title"]}}
        ]});
        let classes = load_classes(&settings);
        assert_eq!(match_string(&classes, "foo\nbar", Some(&event)), None);
        let titled = event_with_data(serde_json::json!({"app":"foo","title":"x foo\nbar y"}));
        assert_eq!(
            match_string(&classes, "foo\nbar", Some(&titled)),
            Some(vec!["TitleOnly".into()])
        );
    }

    #[test]
    fn upstream_null_priority_falls_back_to_legacy_weight() {
        let settings = serde_json::json!({"classes": [
            {"name":["Weighted"],"rule":{"type":"regex","regex":"code","priority":null,"weight":100}},
            {"name":["A","B","C","D","Deep"],"rule":{"type":"regex","regex":"code"}}
        ]});
        let classes = load_classes(&settings);
        let event = event_with_data(serde_json::json!({"app":"code","title":""}));
        assert_eq!(categorize_event(&classes, &event), vec!["Weighted"]);
    }

    #[test]
    fn active_category_sets_replace_legacy_classes_and_honor_tombstones() {
        let settings = serde_json::json!({
            "classes": [{"name":["Legacy"],"rule":{"type":"regex","regex":"code"}}],
            "active_set_ids": ["primary", "secondary"],
            "category_sets": [
                {"id":"primary","tombstones":["[\"Hidden\"]"],"categories":[
                    {"name":["Primary"],"rule":{"type":"regex","regex":"code","priority":100}}
                ]},
                {"id":"secondary","categories":[
                    {"name":["Hidden"],"rule":{"type":"regex","regex":"code","priority":200}},
                    {"name":["Secondary"],"rule":{"type":"regex","regex":"code","priority":90}}
                ]}
            ]
        });
        let classes = load_classes(&settings);
        let event = event_with_data(serde_json::json!({"app":"code","title":""}));
        assert_eq!(categorize_event(&classes, &event), vec!["Primary"]);
        assert!(!classes.iter().any(|class| class.name == ["Legacy"]));
        assert!(!classes.iter().any(|class| class.name == ["Hidden"]));
    }

    #[test]
    fn uncategorized_color_can_be_customized_like_any_upstream_category() {
        let settings = serde_json::json!({"classes": [
            {"name":["Uncategorized"],"rule":{"type":"none"},"data":{"color":"#123456"}}
        ]});
        let classes = load_classes(&settings);
        assert_eq!(
            color_for_category(&classes, &["Uncategorized".into()], rgb(0xcc, 0xcc, 0xcc)),
            rgb(0x12, 0x34, 0x56)
        );
    }

    #[test]
    fn category_labels_translate_defaults_without_rewriting_custom_names() {
        assert_eq!(category_segment_label("de", "Work"), "Arbeit");
        assert_eq!(
            category_path_label("de", &["Work".into(), "Programming".into()]),
            "Arbeit > Programmierung"
        );
        assert_eq!(category_segment_label("de", "Custom"), "Custom");
        assert_eq!(category_segment_label("en", "Social Media"), "Social Media");
    }
}
