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

/// Parse the `classes` array from server settings into matchable rules,
/// mirroring upstream `loadClasses()` + `createMissingParents()` depth logic.
pub fn load_classes(settings: &serde_json::Value) -> Vec<ClassRule> {
    let mut classes = Vec::new();
    let Some(entries) = settings.get("classes").and_then(|v| v.as_array()) else {
        return classes;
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
