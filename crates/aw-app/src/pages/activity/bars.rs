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
    // Rune stores linear-light channels, which is exactly the luminance input
    // used by the WCAG contrast calculation in upstream's `Color.contrast`.
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

fn contrast(a: Color, b: Color) -> f32 {
    let la = luminance(a);
    let lb = luminance(b);
    let (light, dark) = if la >= lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

fn label_colors(color: Color) -> (Color, Color) {
    // Upstream draws the base copies in #333/#444, then chooses whichever of
    // #333 or white contrasts better for the copies clipped inside the bar.
    let dark = crate::theme::rgb(51, 51, 51);
    if contrast(color, dark) >= contrast(color, Color::WHITE) {
        (dark, dark)
    } else {
        (Color::WHITE, crate::theme::rgb(238, 238, 238))
    }
}

fn truncate_label(label: &str) -> String {
    const MAX_CHARS: usize = 80;
    if label.chars().count() <= MAX_CHARS {
        return label.to_string();
    }
    let mut out = label.chars().take(MAX_CHARS - 1).collect::<String>();
    out.push('…');
    out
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
    locale: &str,
    t: AwTheme,
    on_more: impl Fn(&mut AppState, &mut Tx) + 'static,
    on_less: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let visible = bars
        .usage
        .iter()
        .take(bars.limit)
        .enumerate()
        .filter(|(_, usage)| usage.seconds > 0.0)
        .collect::<Vec<_>>();
    let no_visible_rows = visible.is_empty();
    let max = visible
        .iter()
        .map(|(_, usage)| usage.seconds)
        .fold(0.0, f64::max)
        .max(1.0);
    let total = bars.usage.len();
    let shown = bars.usage.iter().take(bars.limit).count();
    let mut list = col().key(bars.key).w_full().gap(5.0);
    for (index, item) in visible {
        let color = bars.colors.get(index).copied().unwrap_or(t.uncategorized);
        // Upstream's SVG bars use the full visualization width for the longest
        // entry. Every label is painted twice: a page-colored copy outside the
        // bar and a contrast-colored copy clipped to the bar, so long labels
        // remain legible when they continue past a short bar.
        let width = BAR_WIDTH * (item.seconds / max) as f32;
        let (name_color, duration_color) = label_colors(color);
        let name = truncate_label(&item.key);
        let duration = crate::model::format_duration_locale(item.seconds, locale);
        list = list.child(
            el().w_full()
                .h(BAR_HEIGHT)
                .clip_x()
                // Base copies, visible only outside the bar once the bar is
                // painted over their left-hand portion.
                .child(
                    text(name.clone())
                        .font(SUMMARY_NAME)
                        .color(crate::theme::rgb(51, 51, 51))
                        .absolute(5.0, 4.0),
                )
                .child(
                    text(duration.clone())
                        .font(SUMMARY_DURATION)
                        .color(crate::theme::rgb(68, 68, 68))
                        .absolute(5.0, 26.0),
                )
                .child(
                    el().w(width)
                        .h(BAR_HEIGHT)
                        .radius(5.0)
                        .fill(color)
                        .hover_fill(color.mix(crate::theme::rgb(0, 0, 0), 0.1))
                        .absolute(0.0, 0.0),
                )
                .child(
                    el().w(width)
                        .h(BAR_HEIGHT)
                        .clip_x()
                        .absolute(0.0, 0.0)
                        .child(
                            el().size(BAR_WIDTH, BAR_HEIGHT)
                                .child(
                                    text(name)
                                        .font(SUMMARY_NAME)
                                        .color(name_color)
                                        .absolute(5.0, 4.0),
                                )
                                .child(
                                    text(duration)
                                        .font(SUMMARY_DURATION)
                                        .color(duration_color)
                                        .absolute(5.0, 26.0),
                                ),
                        ),
                ),
        );
    }
    if no_visible_rows {
        // Upstream uses the localized empty-data label when no rows were
        // supplied, but intentionally keeps its hardcoded fallback when all
        // supplied rows have zero duration.
        let empty_label = if bars.usage.is_empty() {
            crate::i18n::tr(locale, "visualizations.noData")
        } else {
            "No data"
        };
        list = list.child(
            el().w_full().h(100.0).child(
                text(empty_label)
                    .font(TextStyle::new(20.0, 400.0).lh(24.0))
                    .color(crate::theme::rgb(153, 153, 153))
                    .absolute(0.0, 4.0),
            ),
        );
    }
    if bars.with_limit && total > 0 {
        let mut buttons = row().gap(8.0).mt(4.0);
        if shown < total {
            buttons = buttons.child(limit_button(
                &format!("{}-more", bars.key),
                &ANGLE_DOUBLE_DOWN_ICON,
                crate::i18n::tr(locale, "ui.summary.showMore"),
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
                        .font(type_::label())
                        .color(crate::theme::rgb(73, 80, 87)),
                ),
        )
        .on_press(on_press)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_labels_truncate_to_upstreams_eighty_chars() {
        let long = "x".repeat(81);
        let truncated = truncate_label(&long);
        assert_eq!(truncated.chars().count(), 80);
        assert!(truncated.ends_with('…'));
        assert_eq!(truncate_label("short"), "short");
    }

    #[test]
    fn bar_label_contrast_follows_wcag_choice() {
        let dark_fill = crate::theme::rgb(32, 32, 32);
        let light_fill = crate::theme::rgb(204, 204, 204);
        assert_eq!(label_colors(dark_fill).0, Color::WHITE);
        assert_eq!(label_colors(light_fill).0, crate::theme::rgb(51, 51, 51));
    }
}
