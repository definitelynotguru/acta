use crate::theme::awtype as type_;
use regex::Regex;
use rune::tok::TextStyle;
use rune::{Color, El, col, el, row, text};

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
        let width = 340.0 * (item.seconds / max) as f32;
        let fill = color_for_key(settings, &item.key, index, t);
        list = list.child(
            el().w_full()
                .h(46.0)
                .clip_x()
                .child(
                    el().w(width)
                        .h(46.0)
                        .radius(5.0)
                        .fill(fill)
                        .absolute(0.0, 0.0),
                )
                .child(
                    text(item.key.clone())
                        .font(TextStyle::new(14.0, 400.0).lh(21.0))
                        .color(rgb(51, 51, 51))
                        .absolute(5.0, 4.0),
                )
                .child(
                    text(format_duration(item.seconds))
                        .font(TextStyle::new(11.0, 400.0).lh(13.0))
                        .color(rgb(68, 68, 68))
                        .absolute(5.0, 26.0),
                ),
        );
    }
    list.child(show_more_button(t))
}

fn show_more_button(t: AwTheme) -> El {
    text("⌄ Show more")
        .font(type_::label())
        .color(t.text)
        .h(30.0)
        .min_w(105.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .border(1.0, rgb(108, 117, 125))
        .self_start()
}

pub fn two_column(left: El, right: El) -> El {
    row()
        .w_full()
        .items_start()
        .gap(32.0)
        .child(left.w(340.0))
        .child(right.w(340.0))
}

pub fn three_column(first: El, second: El, third: El) -> El {
    row()
        .w_full()
        .items_start()
        .gap(32.0)
        .child(first.w(340.0))
        .child(second.w(340.0))
        .child(third.w(340.0))
}
