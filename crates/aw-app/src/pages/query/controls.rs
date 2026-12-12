use crate::theme::awtype as type_;
use rune::tok::TextStyle;
use rune::{Color, Cursor, El, Icon, Tx, el, hairline, row, text};

use crate::AppState;
use crate::theme::AwTheme;

pub static AW_TRASH: Icon = Icon::svg(
    "aw-trash",
    r#"<svg viewBox="0 0 448 512"><path fill="currentColor" d="M432 32c8.8 0 16 7.2 16 16v32c0 8.8-7.2 16-16 16h-416c-8.8 0-16-7.2-16-16v-32c0-8.8 7.2-16 16-16h120l9.4-18.7c3.6-7.3 13.1-13.3 21.3-13.3h0.1 114.3 0c8.2 0 17.8 6 21.5 13.3l9.4 18.7h120zM53.2 467l-21.2-339h384l-21.2 339c-1.6 24.8-23 45-47.9 45h-245.8c-24.9 0-46.3-20.2-47.9-45z"/></svg>"#,
);

pub static AW_SEARCH: Icon = Icon::svg(
    "aw-search",
    r#"<svg viewBox="0 0 512 512"><path fill="currentColor" d="M505 442.7c9.3 9.4 9.3 24.6-0.1 34l-28.3 28.3c-9.3 9.4-24.5 9.4-33.9 0l-99.7-99.7c-4.5-4.5-7-10.6-7-17v-16.3c-35.3 27.6-79.7 44-128 44-114.9 0-208-93.1-208-208s93.1-208 208-208 208 93.1 208 208c0 48.3-16.4 92.7-44 128h16.3c6.4 0 12.5 2.5 17 7zM208 336c70.8 0 128-57.3 128-128 0-70.8-57.3-128-128-128-70.8 0-128 57.3-128 128 0 70.8 57.3 128 128 128z"/></svg>"#,
);

pub static AW_ANGLE_DOUBLE_DOWN: Icon = Icon::svg(
    "aw-angle-double-down",
    r#"<svg viewBox="0 0 320 512"><path fill="currentColor" d="M143 256.3l-136-136c-9.4-9.4-9.4-24.6 0-33.9l22.6-22.6c9.4-9.4 24.6-9.4 33.9 0l96.4 96.4 96.4-96.4c9.4-9.4 24.6-9.4 33.9 0l22.8 22.5c9.4 9.4 9.4 24.6 0 33.9l-136 136c-9.4 9.5-24.6 9.5-34 0.1zM177 448.3c-9.4 9.4-24.6 9.4-34-0.1l-136-136c-9.4-9.3-9.4-24.5 0-33.9l22.7-22.6c9.3-9.4 24.5-9.4 33.9 0l96.4 96.4 96.5-96.3c9.3-9.4 24.5-9.4 33.9 0l22.6 22.6c9.4 9.3 9.4 24.5 0 33.9z"/></svg>"#,
);

pub static AW_CALENDAR: Icon = Icon::svg(
    "aw-calendar",
    r#"<svg viewBox="0 0 448 512"><path fill="currentColor" d="M12 192h424c6.6 0 12 5.4 12 12v260c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-260c0-6.6 5.4-12 12-12zM448 148c0 6.6-5.4 12-12 12h-424c-6.6 0-12-5.4-12-12v-36c0-26.5 21.5-48 48-48h48v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h128v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h48c26.5 0 48 21.5 48 48v36z"/></svg>"#,
);

pub static AW_CLOCK: Icon = Icon::svg(
    "aw-clock",
    r#"<svg viewBox="0 0 512 512"><path fill="currentColor" d="M256 8c137 0 248 111 248 248s-111 248-248 248-248-111-248-248 111-248 248-248zM313.1 358.1c5.4 3.9 12.9 2.7 16.8-2.6l28.2-38.8c3.9-5.4 2.8-12.9-2.6-16.8l-63.5-46.2v-137.7c0-6.6-5.4-12-12-12h-48c-6.6 0-12 5.4-12 12v168.3c0 3.8 1.8 7.4 4.9 9.7z"/></svg>"#,
);

pub static AW_TAGS: Icon = Icon::svg(
    "aw-tags",
    r#"<svg viewBox="0 0 640 512"><path fill="currentColor" d="M497.9 225.9c18.7 18.7 18.7 49.1 0 67.9l-204.1 204.1c-18.7 18.7-49.1 18.7-67.9 0l-211.9-211.9c-7.8-7.8-14.1-23-14.1-33.9v-204.1c0-26.5 21.5-48 48-48h204.1c11 0 26.2 6.3 33.9 14.1zM112 160c26.5 0 48-21.5 48-48s-21.5-48-48-48-48 21.5-48 48 21.5 48 48 48zM625.9 293.8l-204.1 204.1c-18.7 18.7-49.1 18.7-67.9 0l-0.4-0.4 174.1-174.1c17-17 26.4-39.6 26.4-63.6s-9.4-46.6-26.4-63.6l-196.2-196.2h48.7c11 0 26.2 6.3 33.9 14.1l211.9 211.9c18.7 18.7 18.7 49.1 0 67.9z"/></svg>"#,
);

pub static AW_ANGLE_DOUBLE_UP: Icon = Icon::svg(
    "aw-angle-double-up",
    r#"<svg viewBox="0 0 320 512"><path fill="currentColor" d="M177 255.7l136 136c9.4 9.4 9.4 24.6 0 33.9l-22.6 22.6c-9.4 9.4-24.6 9.4-33.9 0l-96.5-96.3-96.4 96.4c-9.4 9.4-24.6 9.4-33.9 0l-22.7-22.6c-9.4-9.4-9.4-24.6 0-33.9l136-136c9.4-9.5 24.6-9.5 34-0.1zM143 63.7c9.4-9.4 24.6-9.4 33.8 0l136 136c9.4 9.3 9.4 24.5 0 33.9l-22.6 22.6c-9.3 9.4-24.5 9.4-33.9 0l-96.4-96.4-96.4 96.4c-9.3 9.4-24.5 9.4-33.9 0l-22.6-22.6c-9.4-9.3-9.4-24.5 0-33.9z"/></svg>"#,
);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Success,
    Secondary,
    Danger,
    OutlineDark,
}

pub fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    kind: ButtonKind,
    disabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_impl(
        key.into(),
        label.into(),
        kind,
        disabled,
        t,
        None,
        type_::body(),
        on_press,
    )
}

fn button_impl(
    key: String,
    label: String,
    kind: ButtonKind,
    disabled: bool,
    t: AwTheme,
    leading_icon: Option<(&'static Icon, f32)>,
    font: rune::tok::TextStyle,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let (fill, hover, ink, border) = match kind {
        ButtonKind::Primary => (t.primary, shade(t.primary, 0.88), Color::WHITE, t.primary),
        ButtonKind::Success => (t.success, shade(t.success, 0.88), Color::WHITE, t.success),
        ButtonKind::Secondary => (
            rgb_custom(108, 117, 125),
            rgb_custom(90, 98, 104),
            Color::WHITE,
            rgb_custom(108, 117, 125),
        ),
        ButtonKind::Danger => (t.danger, shade(t.danger, 0.88), Color::WHITE, t.danger),
        ButtonKind::OutlineDark => (t.surface, t.surface_muted, t.text, t.border),
    };
    let mut content = row().center_y().gap(6.0);
    if let Some((icon_def, size)) = leading_icon {
        content = content.child(rune::icon(icon_def, size).color(ink));
    }
    content = content.child(text(label.clone()).font(font).color(ink));
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(38.0)
        .px(12.0)
        .center()
        .radius(4.0)
        .fill(fill)
        .hover_fill(hover)
        .border(1.0, border)
        .disabled(disabled)
        .opacity(if disabled { 0.65 } else { 1.0 })
        .child(content)
        .on_press(on_press)
}

pub fn icon_button(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: &'static Icon,
    kind: ButtonKind,
    disabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_impl(
        key.into(),
        label.into(),
        kind,
        disabled,
        t,
        Some((icon, 13.0)),
        type_::body(),
        on_press,
    )
}

pub fn large_icon_button(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: &'static Icon,
    kind: ButtonKind,
    disabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_impl(
        key.into(),
        label.into(),
        kind,
        disabled,
        t,
        Some((icon, 16.0)),
        TextStyle::new(20.0, 400.0).lh(30.0),
        on_press,
    )
}

pub fn small_button(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_impl(
        key.into(),
        label.into(),
        ButtonKind::OutlineDark,
        false,
        t,
        None,
        type_::label(),
        on_press,
    )
    .h(31.0)
    .px(8.0)
}

/// Small `b-button` without an explicit variant: Bootstrap's solid secondary
/// button, unlike the outline-dark buttons used for list pagination.
pub fn small_secondary_button(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_impl(
        key.into(),
        label.into(),
        ButtonKind::Secondary,
        false,
        t,
        None,
        type_::label(),
        on_press,
    )
    .h(31.0)
    .px(8.0)
}

pub fn alert(message: impl Into<String>, t: AwTheme) -> El {
    let bg = Color {
        r: t.danger.r,
        g: t.danger.g,
        b: t.danger.b,
        a: 0.10,
    };
    row()
        .w_full()
        .padding(10.0)
        .radius(4.0)
        .fill(bg)
        .border(1.0, t.danger)
        .child(
            text(message.into())
                .font(type_::body())
                .color(t.danger)
                .wrap()
                .w_full(),
        )
}

pub fn form_label(label: impl Into<String>, t: AwTheme) -> El {
    text(label.into()).font(type_::form_label()).color(t.text)
}

pub fn icon_chip(icon: &'static Icon, label: impl Into<String>, t: AwTheme) -> El {
    let (fill, border) = if t.surface.r < 0.5 {
        (t.surface_muted, t.border)
    } else {
        (rgb_custom(221, 221, 221), rgb_custom(204, 204, 204))
    };
    row()
        .center_y()
        .gap(3.0)
        .px(5.0)
        .py(3.0)
        .radius(2.0)
        .fill(fill)
        .border(1.0, border)
        .child(rune::icon(icon, 12.0).color(t.text))
        .child(text(label.into()).font(type_::label()).color(t.text))
}

pub fn field_box(key: impl Into<String>, width: f32, height: f32, t: AwTheme, child: El) -> El {
    el().key(key.into())
        .w(width)
        .h(height)
        .px(8.0)
        .center_y()
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb_custom(206, 212, 218))
        .child(child)
}

pub fn field_box_fill(key: impl Into<String>, height: f32, t: AwTheme, child: El) -> El {
    el().key(key.into())
        .w_full()
        .h(height)
        .px(8.0)
        .center_y()
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb_custom(206, 212, 218))
        .child(child)
}

pub fn editor_box(key: impl Into<String>, height: f32, t: AwTheme, child: El) -> El {
    el().key(key.into())
        .w_full()
        .h(height)
        .padding(6.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb_custom(206, 212, 218))
        .child(child)
}

pub fn rule(t: AwTheme) -> El {
    hairline(t.border_light).w_full().my(6.0)
}

pub fn checkbox(
    key: impl Into<String>,
    label: impl Into<String>,
    checked: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    row()
        .key(key.into())
        .role("checkbox")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .gap(7.0)
        .child(
            el().size(14.0, 14.0)
                .radius(2.0)
                .fill(if checked { t.primary } else { t.surface })
                .border(1.0, if checked { t.primary } else { t.border })
                .center()
                .child(if checked {
                    text("✓").font(type_::label()).color(Color::WHITE)
                } else {
                    text("").font(type_::label())
                }),
        )
        .child(text(label).font(type_::body()).color(t.text))
        .on_press(on_press)
}

pub fn rgb_custom(r: u8, g: u8, b: u8) -> Color {
    crate::theme::rgb(r, g, b)
}

fn encoded_srgb_channels(color: Color) -> [f64; 3] {
    [
        f64::from(rune::color::srgb_encode(color.r).clamp(0.0, 1.0)),
        f64::from(rune::color::srgb_encode(color.g).clamp(0.0, 1.0)),
        f64::from(rune::color::srgb_encode(color.b).clamp(0.0, 1.0)),
    ]
}

fn rgb_to_hsl_degrees(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let min = r.min(g).min(b);
    let max = r.max(g).max(b);
    let delta = max - min;
    let mut hue = if delta == 0.0 {
        0.0
    } else if r == max {
        (g - b) / delta
    } else if g == max {
        2.0 + (b - r) / delta
    } else {
        4.0 + (r - g) / delta
    };
    hue = (hue * 60.0).min(360.0);
    if hue < 0.0 {
        hue += 360.0;
    }
    let lightness = (min + max) / 2.0;
    let saturation = if delta == 0.0 {
        0.0
    } else if lightness <= 0.5 {
        delta / (max + min)
    } else {
        delta / (2.0 - max - min)
    };
    (hue, saturation * 100.0, lightness * 100.0)
}

/// The `color` package's `.darken(ratio)`: reduce HSL lightness by that
/// proportion of its current value in encoded sRGB space, then convert back.
fn upstream_darken(color: Color, ratio: f64) -> Color {
    let [r, g, b] = encoded_srgb_channels(color);
    let (h, s, l) = rgb_to_hsl_degrees(r, g, b);
    let l = l - l * ratio;
    let [r, g, b] = super::hsl_to_rgb_channels(h, s, l);
    let mut darkened = super::color_from_srgb_channels(r, g, b, f64::from(color.a));
    darkened.a = color.a;
    darkened
}

fn luminosity(color: Color) -> f32 {
    // Rune channels are already linear-light, which is exactly what the WCAG
    // luminosity coefficients used by upstream's Color.contrast expect.
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

fn color_contrast(a: Color, b: Color) -> f32 {
    let la = luminosity(a);
    let lb = luminosity(b);
    if la > lb {
        (la + 0.05) / (lb + 0.05)
    } else {
        (lb + 0.05) / (la + 0.05)
    }
}

fn contrasting_ink(bar: Color, t: AwTheme) -> Color {
    if color_contrast(bar, t.text) >= color_contrast(bar, Color::WHITE) {
        t.text
    } else {
        Color::WHITE
    }
}

/// Simple absolute-fraction timeline rows. Entries are
/// `(label, tooltip, start_fraction, width_fraction, color)`.
pub fn timeline_chart(
    key: impl Into<String>,
    start_label: String,
    end_label: String,
    entries: Vec<(String, String, f32, f32, Color)>,
    t: AwTheme,
) -> El {
    timeline_chart_impl(key, start_label, end_label, entries, "No data", t)
}

pub fn localized_timeline_chart(
    key: impl Into<String>,
    start_label: String,
    end_label: String,
    entries: Vec<(String, String, f32, f32, Color)>,
    no_data_label: &'static str,
    t: AwTheme,
) -> El {
    timeline_chart_impl(key, start_label, end_label, entries, no_data_label, t)
}

fn timeline_chart_impl(
    key: impl Into<String>,
    start_label: String,
    end_label: String,
    entries: Vec<(String, String, f32, f32, Color)>,
    no_data_label: &'static str,
    t: AwTheme,
) -> El {
    let key = key.into();
    let mut out = rune::col().key(key).w_full().gap(4.0).child(
        row()
            .w_full()
            .justify_between()
            .child(text(start_label).font(type_::label()).color(t.text_muted))
            .child(text(end_label).font(type_::label()).color(t.text_muted)),
    );
    if entries.is_empty() {
        return out.child(
            text(no_data_label)
                .font(TextStyle::new(20.0, 400.0))
                .color(t.text_muted),
        );
    }
    for (index, (label, tooltip, start, width, color)) in entries.into_iter().enumerate() {
        let ink = contrasting_ink(color, t);
        out = out.child(
            row()
                .key(format!("timeline-row-{index}"))
                .w_full()
                .h(24.0)
                .child(el().w_frac(start.clamp(0.0, 1.0)))
                .child(
                    el().w_frac(width.clamp(0.001, 1.0))
                        .min_w(2.0)
                        .h(20.0)
                        .px(4.0)
                        .center_y()
                        .radius(2.0)
                        .fill(color)
                        .hover_fill(upstream_darken(color, 0.1))
                        .help(tooltip)
                        .clip_rounded(2.0)
                        .child(text(label).font(type_::label()).color(ink)),
                ),
        );
    }
    out
}

/// Bootstrap/D3-style horizontal summary bars used by the query result views.
/// `entries` is `(label, seconds, color)` in input order, matching upstream's
/// `aw-summary` behavior for already-summed query events.
pub fn summary_chart(
    key: impl Into<String>,
    entries: Vec<(String, f64, Color)>,
    locale: &str,
    t: AwTheme,
) -> El {
    summary_chart_impl(key, entries, "No data", locale, t)
}

pub fn localized_summary_chart(
    key: impl Into<String>,
    entries: Vec<(String, f64, Color)>,
    no_data_label: &'static str,
    locale: &str,
    t: AwTheme,
) -> El {
    summary_chart_impl(key, entries, no_data_label, locale, t)
}

fn summary_chart_impl(
    key: impl Into<String>,
    entries: Vec<(String, f64, Color)>,
    no_data_label: &'static str,
    locale: &str,
    t: AwTheme,
) -> El {
    let key = key.into();
    // Upstream slices the first `limit` entries before filtering zero-duration
    // rows. A positive duration after the first five therefore does not affect
    // scale or rescue the chart from "No data".
    let rows = entries
        .into_iter()
        .take(5)
        .filter(|(_, duration, _)| *duration > 0.0)
        .collect::<Vec<_>>();
    let mut out = rune::col()
        .key(key)
        .w_full()
        .gap(5.0)
        .radius(8.0)
        .border(1.0, rgb_custom(153, 153, 153));
    let Some(longest) = rows.first().map(|(_, duration, _)| *duration) else {
        return out.child(
            text(no_data_label)
                .font(TextStyle::new(20.0, 400.0))
                .color(t.text_muted),
        );
    };
    for (index, (label, duration, color)) in rows.into_iter().enumerate() {
        let display_label = if label.encode_utf16().count() > 80 {
            format!("{}…", super::js_utf16_prefix(&label, 79))
        } else {
            label.clone()
        };
        let tooltip = format!(
            "{label}\n{}",
            crate::pages::buckets::util::friendly_duration(duration, locale)
        );
        let frac = (duration / longest).clamp(0.0, 1.0) as f32;
        let ink = contrasting_ink(color, t);
        out = out.child(
            el().key(format!("summary-bar-{index}"))
                .w_frac(frac)
                .min_w(2.0)
                .h(46.0)
                .px(5.0)
                .py(3.0)
                .radius(5.0)
                .fill(color)
                .hover_fill(upstream_darken(color, 0.1))
                .help(tooltip)
                .clip_rounded(5.0)
                .child(
                    rune::col()
                        .gap(1.0)
                        .child(
                            text(display_label)
                                .font(TextStyle::new(14.0, 400.0))
                                .color(ink),
                        )
                        .child(
                            text(crate::pages::buckets::util::friendly_duration(
                                duration, locale,
                            ))
                            .font(TextStyle::new(14.0, 400.0))
                            .color(ink),
                        ),
                ),
        );
    }
    out
}

fn shade(c: Color, factor: f32) -> Color {
    Color {
        r: c.r * factor,
        g: c.g * factor,
        b: c.b * factor,
        a: c.a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_hover_darkens_hsl_lightness_like_upstream_color() {
        let darkened = upstream_darken(crate::theme::rgb(255, 0, 0), 0.1);
        let [r, g, b] = encoded_srgb_channels(darkened);
        assert!((r - 229.5 / 255.0).abs() < 0.0001, "r={r}");
        assert!(g.abs() < 0.0001, "g={g}");
        assert!(b.abs() < 0.0001, "b={b}");
    }

    #[test]
    fn contrast_uses_wcag_linear_luminosity_ratio() {
        assert!((color_contrast(Color::WHITE, Color::BLACK) - 21.0).abs() < 0.001);
    }
}
