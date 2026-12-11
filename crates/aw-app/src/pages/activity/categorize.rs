//! Port of upstream `util/classes.ts` category matching and coloring.

use regex::Regex;
use rune::Color;

use crate::theme::rgb;

#[derive(Clone, Debug)]
pub struct ClassRule {
    pub name: Vec<String>,
    pub regex: Option<Regex>,
    pub priority: i64,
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

fn migrated_default_color<'a>(name: &[String], color: &'a str) -> &'a str {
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

/// Parse the `classes` array from server settings into matchable rules,
/// mirroring upstream `loadClasses()` + `createMissingParents()` depth logic.
/// Like the web settings store, a missing key means the built-in defaults;
/// an explicitly stored empty array remains an intentional empty taxonomy.
pub fn load_classes(settings: &serde_json::Value) -> Vec<ClassRule> {
    let mut classes = Vec::new();
    let fallback;
    let entries = if let Some(entries) = settings.get("classes").and_then(|v| v.as_array()) {
        entries
    } else {
        fallback = default_classes_json();
        fallback.as_array().expect("default classes array")
    };
    for entry in entries {
        let name: Vec<String> = match entry.get("name") {
            Some(serde_json::Value::Array(parts)) => parts
                .iter()
                .filter_map(|p| p.as_str().map(str::to_string))
                .collect(),
            Some(serde_json::Value::String(single)) => vec![single.clone()],
            _ => continue,
        };
        if name.is_empty() {
            continue;
        }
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
        let priority = rule
            .and_then(|r| r.get("priority"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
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
                    priority: 0,
                    color: None,
                    score: None,
                });
            }
        }
        index += 1;
    }
    classes
}

fn rank(rule: &ClassRule) -> (i64, usize) {
    // Explicit priority wins, otherwise deepest category wins.
    (rule.priority, rule.depth)
}

/// Match a window event's app/title against the classes, returning the
/// winning category path. Mirrors upstream `classifyEvents` with the default
/// `CLASSIFY_KEYS` of `['app', 'title']`.
pub fn categorize(classes: &[ClassRule], app: &str, title: &str) -> Vec<String> {
    let mut best: Option<&ClassRule> = None;
    for class in classes {
        let Some(regex) = &class.regex else { continue };
        if !(regex.is_match(app) || regex.is_match(title)) {
            continue;
        }
        best = match best {
            Some(current) if rank(current) >= rank(class) => Some(current),
            _ => Some(class),
        };
    }
    best.map(|c| c.name.clone())
        .unwrap_or_else(|| vec!["Uncategorized".into()])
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
    if path.first().map(String::as_str) == Some("Uncategorized") {
        return uncategorized;
    }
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
