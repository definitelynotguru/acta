use regex::Regex;
use rune::tok::type_;
use rune::{Color, El, col, row, text};

use crate::model::{Usage, format_duration};
use crate::theme::{AwTheme, rgb};

fn hex_color(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(rgb(r, g, b))
}

pub fn color_for_key(settings: &serde_json::Value, key: &str, index: usize, t: AwTheme) -> Color {
    if let Some(classes) = settings.get("classes").and_then(|v| v.as_array()) {
        for class in classes {
            let pattern = class
                .get("rule")
                .and_then(|rule| rule.get("regex"))
                .and_then(|v| v.as_str());
            if let Some(pattern) = pattern
                && Regex::new(pattern).ok().is_some_and(|re| re.is_match(key))
            {
                if let Some(color) = class
                    .get("data")
                    .and_then(|data| data.get("color"))
                    .and_then(|v| v.as_str())
                    .and_then(hex_color)
                {
                    return color;
                }
            }
        }
    }
    if index % 4 == 2 {
        t.category_cyan
    } else {
        t.uncategorized
    }
}

pub fn top_usage(
    key: &'static str,
    usage: &[Usage],
    settings: &serde_json::Value,
    limit: usize,
    t: AwTheme,
) -> El {
    let max = usage.iter().map(|u| u.seconds).fold(0.0, f64::max).max(1.0);
    let mut list = col().key(key).w_full().gap(5.0);
    for (index, item) in usage.iter().take(limit).enumerate() {
        let width = 50.0 + 230.0 * (item.seconds / max) as f32;
        list = list.child(
            col()
                .w(width)
                .h(36.0)
                .px(8.0)
                .py(3.0)
                .radius(4.0)
                .fill(color_for_key(settings, &item.key, index, t))
                .child(
                    text(item.key.clone())
                        .font(type_::BODY)
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    text(format_duration(item.seconds))
                        .font(type_::LABEL)
                        .color(t.text),
                ),
        );
    }
    list.child(show_more_button(t))
}

fn show_more_button(t: AwTheme) -> El {
    text("⌄ Show more")
        .font(type_::LABEL)
        .color(t.text)
        .px(7.0)
        .py(3.0)
        .radius(4.0)
        .border(1.0, t.border)
        .self_start()
}

pub fn two_column(left: El, right: El) -> El {
    row()
        .w_full()
        .items_start()
        .gap(22.0)
        .child(left.w(330.0))
        .child(right.w(330.0))
}

pub fn three_column(first: El, second: El, third: El) -> El {
    row()
        .w_full()
        .items_start()
        .gap(22.0)
        .child(first.w(330.0))
        .child(second.w(300.0))
        .child(third.w(300.0))
}
