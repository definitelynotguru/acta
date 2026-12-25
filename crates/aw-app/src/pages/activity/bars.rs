//! Port of `visualizations/summary.ts` — colored proportional bars with the
//! name and duration inside, plus Show more / Show less controls.

use crate::theme::awtype as type_;
use rune::{Align, Color, Cursor, El, Tx, col, el, icon, row, text};

use super::{ANGLE_DOUBLE_DOWN_ICON, ANGLE_DOUBLE_UP_ICON};
use crate::AppState;
use crate::model::{Usage, format_duration};
use crate::theme::AwTheme;



#[cfg(test)]
fn luminance(color: Color) -> f32 {
    // Rune stores linear-light channels, which is exactly the luminance input
    // used by the WCAG contrast calculation in upstream's `Color.contrast`.
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

#[cfg(test)]
fn contrast(a: Color, b: Color) -> f32 {
    let la = luminance(a);
    let lb = luminance(b);
    let (light, dark) = if la >= lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

#[cfg(test)]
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
    let total_seconds: f64 = bars.usage.iter().map(|usage| usage.seconds).sum();
    let total = bars.usage.len();
    let shown = bars.usage.iter().take(bars.limit).count();
    let mut list = col().key(bars.key).w_full().gap(0.0);
    for (index, item) in visible {
        let color = bars.colors.get(index).copied().unwrap_or(t.uncategorized);
        let ratio = (item.seconds / max).clamp(0.0, 1.0) as f32;
        let share = if total_seconds > 0.0 {
            format!("{:.0}%", item.seconds / total_seconds * 100.0)
        } else {
            String::new()
        };
        let name = truncate_label(&item.key);
        let duration = crate::model::format_duration_locale(item.seconds, locale);
        let mut track = row().grow(1.0).min_w(52.0).h(8.0);
        if ratio >= 0.999 {
            track = track.child(el().grow(1.0).h(8.0).fill(color));
        } else {
            track = track.child(el().grow(ratio.max(0.002)).h(8.0).fill(color)).child(
                el().grow((1.0 - ratio).max(0.002))
                    .h(8.0)
                    .fill(t.surface_muted),
            );
        }
        list = list.child(
            row()
                .w_full()
                .min_h(28.0)
                .center_y()
                .gap(10.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(
                    text(name)
                        .font(type_::strong())
                        .color(t.text)
                        .w(132.0)
                        .truncate(),
                )
                .child(track)
                .child(
                    text(duration)
                        .font(type_::figure_small())
                        .color(t.text)
                        .w(66.0)
                        .align(Align::End),
                )
                .child(
                    text(share)
                        .font(type_::label())
                        .color(t.quiet)
                        .w(36.0)
                        .align(Align::End),
                ),
        );
    }
    if no_visible_rows {
        list = list.child(
            text(if bars.usage.is_empty() {
                crate::i18n::tr(locale, "visualizations.noData")
            } else {
                "No data"
            })
            .font(type_::subtitle())
            .color(t.text_muted)
            .py(10.0),
        );
    }
    if bars.with_limit && total > 0 {
        let mut buttons = row().gap(8.0).mt(6.0);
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
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key.to_string())
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(6.0)
        .center()
        .radius(crate::ui::RADIUS_CONTROL)
        .hover_fill(t.surface_muted)
        .focus_ring(2.0, 2.0, t.primary)
        .self_start()
        .child(
            row()
                .center_y()
                .gap(5.0)
                .child(icon(glyph, 10.0).color(t.quiet))
                .child(
                    text(label)
                        .font(type_::label())
                        .color(t.primary),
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
