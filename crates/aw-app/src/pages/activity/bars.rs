//! Port of `visualizations/summary.ts` — colored proportional bars with the
//! name and duration inside, plus Show more / Show less controls.

use crate::theme::awtype as type_;
use rune::tok::TextStyle;
use rune::{Color, Cursor, El, Tx, col, el, icon, row, text};

use super::{ANGLE_DOUBLE_DOWN_ICON, ANGLE_DOUBLE_UP_ICON};
use crate::AppState;
use crate::model::{Usage, format_duration};
use crate::theme::AwTheme;

const SUMMARY_NAME: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0);
const SUMMARY_DURATION: TextStyle = TextStyle::new(11.0, 400.0).lh(13.0);
const BAR_WIDTH: f32 = 340.0;
const BAR_HEIGHT: f32 = 46.0;

fn luminance(color: Color) -> f32 {
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

fn label_colors(color: Color) -> (Color, Color) {
    // Upstream chooses dark labels whenever they contrast better with the
    // (normally pastel) category fill, white labels on dark fills.
    if luminance(color) > 0.16 {
        (crate::theme::rgb(51, 51, 51), crate::theme::rgb(68, 68, 68))
    } else {
        (Color::WHITE, crate::theme::rgb(238, 238, 238))
    }
}

pub struct Bars<'a> {
    pub key: &'a str,
    pub usage: &'a [Usage],
    pub colors: Vec<Color>,
    pub limit: usize,
    pub with_limit: bool,
}

/// Renders the upstream aw-summary visualization. `on_more`/`on_less` are
/// wired when `with_limit` is set and there are more rows than the limit.
pub fn summary_bars(
    bars: Bars<'_>,
    t: AwTheme,
    on_more: impl Fn(&mut AppState, &mut Tx) + 'static,
    on_less: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let max = bars
        .usage
        .iter()
        .map(|u| u.seconds)
        .fold(0.0, f64::max)
        .max(1.0);
    let total = bars.usage.len();
    let shown = bars.usage.iter().take(bars.limit).count();
    let mut list = col().key(bars.key).w_full().gap(5.0);
    for (index, item) in bars.usage.iter().take(bars.limit).enumerate() {
        let color = bars.colors.get(index).copied().unwrap_or(t.uncategorized);
        // Upstream's SVG bars use the full visualization width for the longest
        // entry. Labels begin 5px from the left and intentionally continue
        // past short bars; the row clip is the SVG viewport, not the bar.
        let width = BAR_WIDTH * (item.seconds / max) as f32;
        let (name_color, duration_color) = label_colors(color);
        list = list.child(
            el().w_full()
                .h(BAR_HEIGHT)
                .clip_x()
                .child(
                    el().w(width)
                        .h(BAR_HEIGHT)
                        .radius(5.0)
                        .fill(color)
                        .absolute(0.0, 0.0),
                )
                .child(
                    text(item.key.clone())
                        .font(SUMMARY_NAME)
                        .color(name_color)
                        .absolute(5.0, 4.0),
                )
                .child(
                    text(format_duration(item.seconds))
                        .font(SUMMARY_DURATION)
                        .color(duration_color)
                        .absolute(5.0, 26.0),
                ),
        );
    }
    if bars.usage.is_empty() {
        list = list.child(
            text("No data")
                .font(type_::BODY)
                .color(t.text_muted)
                .py(6.0),
        );
    }
    if bars.with_limit && total > 0 {
        let mut buttons = row().gap(8.0).mt(4.0);
        if shown < total {
            buttons = buttons.child(limit_button(
                &format!("{}-more", bars.key),
                &ANGLE_DOUBLE_DOWN_ICON,
                "Show more",
                t,
                on_more,
            ));
        }
        if bars.limit > 5 {
            buttons = buttons.child(limit_button(
                &format!("{}-less", bars.key),
                &ANGLE_DOUBLE_UP_ICON,
                "Show less",
                t,
                on_less,
            ));
        }
        list = list.child(buttons);
    }
    list
}

fn limit_button(
    key: &str,
    glyph: &'static rune::Icon,
    label: &'static str,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key.to_string())
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(30.0)
        .min_w(105.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .border(1.0, crate::theme::rgb(108, 117, 125))
        .self_start()
        .child(
            row()
                .center_y()
                .gap(5.0)
                .child(icon(glyph, 10.0).color(crate::theme::rgb(73, 80, 87)))
                .child(
                    text(label)
                        .font(type_::LABEL)
                        .color(crate::theme::rgb(73, 80, 87)),
                ),
        )
        .on_press(on_press)
}
