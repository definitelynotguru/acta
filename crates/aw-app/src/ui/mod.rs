//! Ledger presentation primitives shared by Acta pages: line icons, buttons,
//! segmented controls, tabs, headers, notices, states and the sparse stipple.

use std::sync::OnceLock;

use rune::{
    Anim, Cursor, El, Icon, ImageFilter, Pixels, Transition, Tx, col, el, hairline, icon, row, text,
};

use crate::theme::AwTheme;
use crate::theme::awtype as type_;

pub const SPACE_1: f32 = 2.0;
pub const SPACE_2: f32 = 4.0;
pub const SPACE_3: f32 = 8.0;
pub const SPACE_4: f32 = 12.0;
pub const SPACE_5: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;
pub const SPACE_7: f32 = 32.0;
pub const ROW_HEIGHT: f32 = 32.0;
pub const CONTROL_HEIGHT: f32 = 32.0;
pub const RADIUS_CONTROL: f32 = 2.0;
pub const RADIUS_OVERLAY: f32 = 4.0;

static ACTA_A: Icon = Icon::svg(
    "acta-a",
    r#"<svg viewBox="0 0 20 20"><path d="M3.5 16L10 2.5L16.5 16" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="square" stroke-linejoin="miter"/><path d="M6.4 11h7.2" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>"#,
);
pub static ICON_OVERVIEW: Icon = Icon::svg(
    "ledger-overview",
    r#"<svg viewBox="0 0 16 16"><path d="M2.5 7.5L8 2.5l5.5 5M4 6.5v7h8v-7M6.5 13.5V9.5h3v4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_ACTIVITY: Icon = Icon::svg(
    "ledger-activity",
    r#"<svg viewBox="0 0 16 16"><path d="M2 12.5h2.5l2-7 3 9 2-5 1.5 3H14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_TIMELINE: Icon = Icon::svg(
    "ledger-timeline",
    r#"<svg viewBox="0 0 16 16"><path d="M2.5 4.5h11M2.5 8h7M2.5 11.5h9" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><circle cx="12" cy="8" r="1.4" fill="currentColor"/></svg>"#,
);
pub static ICON_STOPWATCH: Icon = Icon::svg(
    "ledger-stopwatch",
    r#"<svg viewBox="0 0 16 16"><circle cx="8" cy="9" r="5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 6.2V9l2 1.3M6 2.2h4M8 2.2v1.8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_SEARCH: Icon = Icon::svg(
    "ledger-search",
    r#"<svg viewBox="0 0 16 16"><circle cx="7" cy="7" r="4.2" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M10.2 10.2L14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_TRENDS: Icon = Icon::svg(
    "ledger-trends",
    r#"<svg viewBox="0 0 16 16"><path d="M2.5 13.5V9M6 13.5V5.5M9.5 13.5V8M13 13.5V3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_REPORT: Icon = Icon::svg(
    "ledger-report",
    r#"<svg viewBox="0 0 16 16"><path d="M4 2.5h5.5L13 6v7.5H4zM9.5 2.5V6H13M5.8 8.5h4.4M5.8 11h3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_TIMESPIRAL: Icon = Icon::svg(
    "ledger-spiral",
    r#"<svg viewBox="0 0 16 16"><path d="M8 8a1 1 0 1 0 1-1 2 2 0 0 0-2 2 3 3 0 0 0 3 3 4 4 0 0 0 4-4 5 5 0 0 0-5-5 6 6 0 0 0-6 6 7 7 0 0 0 7 7" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>"#,
);
pub static ICON_ALERTS: Icon = Icon::svg(
    "ledger-alerts",
    r#"<svg viewBox="0 0 16 16"><path d="M8 2.5l6 10.5H2zM8 6.5v3M8 11.2v.2" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_AI: Icon = Icon::svg(
    "ledger-ai",
    r#"<svg viewBox="0 0 16 16"><path d="M8 2l1.4 4.1L13.5 7.5l-4.1 1.4L8 13l-1.4-4.1L2.5 7.5l4.1-1.4zM12.5 10.5l.6 1.7 1.7.6-1.7.6-.6 1.7-.6-1.7-1.7-.6 1.7-.6z" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_GRAPH: Icon = Icon::svg(
    "ledger-graph",
    r#"<svg viewBox="0 0 16 16"><circle cx="3.5" cy="8" r="1.6" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="12" cy="4" r="1.6" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="12" cy="12" r="1.6" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5 7.2l5.4-2.5M5 8.8l5.4 2.5" fill="none" stroke="currentColor" stroke-width="1.4"/></svg>"#,
);
pub static ICON_WORK: Icon = Icon::svg(
    "ledger-work",
    r#"<svg viewBox="0 0 16 16"><rect x="2.5" y="4.5" width="11" height="8.5" rx="1" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M6 4.5V3h4v1.5M2.5 8h11" fill="none" stroke="currentColor" stroke-width="1.4"/></svg>"#,
);
pub static ICON_BILLING: Icon = Icon::svg(
    "ledger-billing",
    r#"<svg viewBox="0 0 16 16"><path d="M8 2v12M10.5 4.5H6.8a1.8 1.8 0 0 0 0 3.6h2.4a1.8 1.8 0 0 1 0 3.6H5.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_DATABASE: Icon = Icon::svg(
    "ledger-database",
    r#"<svg viewBox="0 0 16 16"><ellipse cx="8" cy="4" rx="5" ry="2.2" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M3 4v4c0 1.2 2.2 2.2 5 2.2s5-1 5-2.2V4M3 8v4c0 1.2 2.2 2.2 5 2.2s5-1 5-2.2V8" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>"#,
);
pub static ICON_TAG: Icon = Icon::svg(
    "ledger-tag",
    r#"<svg viewBox="0 0 16 16"><path d="M2.5 2.5h5l6 6-5 5-6-6z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><circle cx="5.3" cy="5.3" r="0.9" fill="currentColor"/></svg>"#,
);
pub static ICON_QUERY: Icon = Icon::svg(
    "ledger-query",
    r#"<svg viewBox="0 0 16 16"><path d="M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5M9.2 3.2L6.8 12.8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_SETTINGS: Icon = Icon::svg(
    "ledger-settings",
    r#"<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="2.2" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 2v1.8M8 12.2V14M2 8h1.8M12.2 8H14M3.8 3.8l1.2 1.2M11 11l1.2 1.2M12.2 3.8L11 5M5 11l-1.2 1.2" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>"#,
);
pub static ICON_HOST: Icon = Icon::svg(
    "ledger-host",
    r#"<svg viewBox="0 0 16 16"><rect x="2.5" y="3" width="11" height="7.5" rx="1" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M5.5 13.5h5M8 10.5v3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_CHEVRON_LEFT: Icon = Icon::svg(
    "ledger-chevron-left",
    r#"<svg viewBox="0 0 16 16"><path d="M9.5 3.5L5 8l4.5 4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_CHEVRON_RIGHT: Icon = Icon::svg(
    "ledger-chevron-right",
    r#"<svg viewBox="0 0 16 16"><path d="M6.5 3.5L11 8l-4.5 4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_CHEVRON_DOWN: Icon = Icon::svg(
    "ledger-chevron-down",
    r#"<svg viewBox="0 0 16 16"><path d="M3.5 6L8 10.5L12.5 6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_REFRESH: Icon = Icon::svg(
    "ledger-refresh",
    r#"<svg viewBox="0 0 16 16"><path d="M13 8a5 5 0 1 1-1.5-3.5M13 2.5v2.8h-2.8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_PLUS: Icon = Icon::svg(
    "ledger-plus",
    r#"<svg viewBox="0 0 16 16"><path d="M8 3v10M3 8h10" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_FILTER: Icon = Icon::svg(
    "ledger-filter",
    r#"<svg viewBox="0 0 16 16"><path d="M2.5 3.5h11L9.5 8v4l-3-1.2V8z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_CLOSE: Icon = Icon::svg(
    "ledger-close",
    r#"<svg viewBox="0 0 16 16"><path d="M3.5 3.5l9 9M12.5 3.5l-9 9" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_CHECK: Icon = Icon::svg(
    "ledger-check",
    r#"<svg viewBox="0 0 16 16"><path d="M3 8.2l3.2 3.2L13 4.6" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_INFO: Icon = Icon::svg(
    "ledger-info",
    r#"<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 7.2v3.4M8 5.2v.2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>"#,
);
pub static ICON_WARNING: Icon = Icon::svg(
    "ledger-warning",
    r#"<svg viewBox="0 0 16 16"><path d="M8 2.5l6 10.5H2zM8 6.5v3M8 11.2v.2" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_ERROR: Icon = Icon::svg(
    "ledger-error",
    r#"<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M5.8 5.8l4.4 4.4M10.2 5.8l-4.4 4.4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_MENU: Icon = Icon::svg(
    "ledger-menu",
    r#"<svg viewBox="0 0 16 16"><path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#,
);
pub static ICON_EXTERNAL: Icon = Icon::svg(
    "ledger-external",
    r#"<svg viewBox="0 0 16 16"><path d="M7 3H3.5v9.5H13V9M9.5 3H13v3.5M13 3L7.5 8.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_EDIT: Icon = Icon::svg(
    "ledger-edit",
    r#"<svg viewBox="0 0 16 16"><path d="M10.8 2.8l2.4 2.4L6 12.4 3 13l.6-3z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/></svg>"#,
);
pub static ICON_TRASH: Icon = Icon::svg(
    "ledger-trash",
    r#"<svg viewBox="0 0 16 16"><path d="M3 4.5h10M6 4.5V3h4v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5M6.8 7v3.8M9.2 7v3.8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);

pub mod icons {
    pub use super::{
        ICON_ACTIVITY as ACTIVITY, ICON_AI as AI, ICON_ALERTS as ALERTS, ICON_BILLING as BILLING,
        ICON_CHECK as CHECK, ICON_CHEVRON_DOWN as CHEVRON_DOWN, ICON_CHEVRON_LEFT as CHEVRON_LEFT,
        ICON_CHEVRON_RIGHT as CHEVRON_RIGHT, ICON_CLOSE as CLOSE, ICON_DATABASE as DATABASE,
        ICON_EDIT as EDIT, ICON_ERROR as ERROR, ICON_EXTERNAL as EXTERNAL, ICON_FILTER as FILTER,
        ICON_GRAPH as GRAPH, ICON_HOST as HOST, ICON_INFO as INFO, ICON_MENU as MENU,
        ICON_OVERVIEW as OVERVIEW, ICON_PLUS as PLUS, ICON_QUERY as QUERY, ICON_REFRESH as REFRESH,
        ICON_REPORT as REPORT, ICON_SEARCH as SEARCH, ICON_SETTINGS as SETTINGS,
        ICON_STOPWATCH as STOPWATCH, ICON_TAG as TAG, ICON_TIMELINE as TIMELINE,
        ICON_TIMESPIRAL as TIMESPIRAL, ICON_TRASH as TRASH, ICON_TRENDS as TRENDS,
        ICON_WARNING as WARNING, ICON_WORK as WORK,
    };
}

/// Acta ledger mark: serif-like A over a petrol bar.
pub fn acta_mark(t: AwTheme, size: f32) -> El {
    col()
        .size(size, size)
        .child(icon(&ACTA_A, size).color(t.text))
        .child(
            el().w(size * 0.78)
                .h((size * 0.14).max(2.0))
                .fill(t.primary)
                .absolute(size * 0.11, size * 0.68),
        )
}

fn sparse_stipple_inked(cx: u32, cy: u32) -> bool {
    matches!((cx, cy), (0, 0) | (2, 1) | (1, 3) | (3, 2))
}

fn stipple_pixels() -> &'static Pixels {
    static TILE: OnceLock<Pixels> = OnceLock::new();
    TILE.get_or_init(|| {
        // Four sparse marks on an 8px tile. Gaps are evidence, not the
        // dominant mark on the plot, so the pattern stays quiet.
        let mut rgba = vec![0u8; 8 * 8 * 4];
        for cy in 0..4u32 {
            for cx in 0..4u32 {
                if !sparse_stipple_inked(cx, cy) {
                    continue;
                }
                for y in 0..2u32 {
                    for x in 0..2u32 {
                        let px = (cx * 2 + x) as usize;
                        let py = (cy * 2 + y) as usize;
                        let idx = (py * 8 + px) * 4;
                        rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
        Pixels::from_rgba(8, 8, rgba)
    })
}

/// Sparse tiled stipple tinted with the theme's stipple ink. Use for known
/// missing spans or gap swatches at integer sizes.
pub fn stipple(width: f32, height: f32, t: AwTheme) -> El {
    let tint = if t.dark {
        t.stipple.alpha(0.30)
    } else {
        t.stipple.alpha(0.38)
    };
    el().w(width)
        .h(height)
        .pixels_tile(stipple_pixels(), [8.0, 8.0])
        .image_filter(ImageFilter::Nearest)
        .pixels_tint(tint)
}

pub fn stipple_swatch(size: f32, t: AwTheme) -> El {
    stipple(size, size, t)
}

/// A gap swatch with a label, used in legends and inline metadata.
pub fn gap_key(label: impl Into<String>, t: AwTheme) -> El {
    row()
        .center_y()
        .gap(6.0)
        .child(stipple_swatch(13.0, t))
        .child(text(label.into()).font(type_::label()).color(t.text_muted))
}

/// Page content changes land instantly; occasional surfaces below opt in.
pub fn instant_motion(el: El) -> El {
    el.instant_changes()
        .transition(Transition::none())
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
}

fn scoped_motion(el: El, transition: Transition, enter: f32, exit: f32) -> El {
    if crate::theme::active_reduced_motion() {
        el.transition(Transition::none())
            .transition_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        el.transition(transition)
            .transition_motion(crate::theme::tween(enter), crate::theme::tween(exit))
    }
}

/// Shared modal shell: 220/160 ms from 0.97 scale plus fade.
pub fn modal_motion(el: El) -> El {
    scoped_motion(
        el,
        Transition::scale(0.97).combined(Transition::opacity()),
        0.22,
        0.16,
    )
}

pub fn modal_scrim_motion(el: El) -> El {
    scoped_motion(el, Transition::opacity(), 0.22, 0.16)
}

/// Mobile navigation drawer: 240/180 ms slide and fade.
pub fn drawer_motion(el: El) -> El {
    scoped_motion(
        el,
        Transition::offset(-24.0, 0.0).combined(Transition::opacity()),
        0.24,
        0.18,
    )
}

pub fn drawer_scrim_motion(el: El) -> El {
    scoped_motion(el, Transition::opacity(), 0.24, 0.18)
}

/// Inline disclosure panels: 160/120 ms.
pub fn disclosure_motion(el: El) -> El {
    scoped_motion(
        el,
        Transition::offset(0.0, -4.0).combined(Transition::opacity()),
        0.16,
        0.12,
    )
}

/// Anchored pickers: 140/100 ms from the anchor.
pub fn picker_motion(el: El) -> El {
    scoped_motion(
        el,
        Transition::scale(0.97).combined(Transition::opacity()),
        0.14,
        0.10,
    )
}

pub fn picker_scrim_motion(el: El) -> El {
    scoped_motion(el, Transition::opacity(), 0.14, 0.10)
}

pub fn rule(t: AwTheme) -> El {
    hairline(t.border).w_full()
}

pub fn soft_rule(t: AwTheme) -> El {
    hairline(t.border_light).w_full()
}

pub fn page_header(
    title: impl Into<String>,
    subtitle: Option<String>,
    controls: El,
    t: AwTheme,
) -> El {
    let mut heading = col().gap(4.0).grow(1.0).shrink().min_w(0.0).child(
        text(title.into())
            .font(type_::display())
            .color(t.text)
            .wrap(),
    );
    if let Some(subtitle) = subtitle {
        heading = heading.child(
            text(subtitle)
                .font(type_::subtitle())
                .color(t.text_muted)
                .wrap(),
        );
    }
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .items_start()
                .justify_between()
                .gap(16.0)
                .flex_wrap()
                .pb(10.0)
                .child(heading)
                .child(
                    row()
                        .center_y()
                        .gap(8.0)
                        .flex_wrap()
                        .pt(4.0)
                        .child(controls),
                ),
        )
        .child(rule(t))
}

pub fn section_head(title: impl Into<String>, meta: Option<String>, t: AwTheme) -> El {
    let mut line = row()
        .w_full()
        .items_baseline()
        .justify_between()
        .gap(10.0)
        .flex_wrap()
        .child(text(title.into()).font(type_::section()).color(t.text));
    if let Some(meta) = meta {
        line = line.child(text(meta).font(type_::label()).color(t.quiet));
    }
    line
}

pub fn sheet_section(key: &'static str, t: AwTheme) -> El {
    col()
        .key(key)
        .w_full()
        .pt(12.0)
        .pb(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border_light)
}

pub fn pressable(key: impl Into<String>, label: impl Into<String>) -> El {
    // Caller attaches visuals and the press handler; this helper only exists to
    // keep the role/label/focus boilerplate in one place.
    let key = key.into();
    el().key(key)
        .role("button")
        .label(label.into())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
}

pub fn button_primary(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label_text: String = label.into();
    pressable(key, label_text.clone())
        .h(CONTROL_HEIGHT)
        .px(12.0)
        .center_y()
        .justify_center()
        .radius(RADIUS_CONTROL)
        .fill(t.primary)
        .hover_fill(t.primary.alpha(0.9))
        .press_fill(t.primary.alpha(0.82))
        .focus_ring(2.0, 2.0, t.primary)
        .child(
            text(label_text)
                .font(type_::control())
                .color(t.on_selection),
        )
        .on_press(on_press)
}

pub fn button_ghost(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label_text: String = label.into();
    pressable(key, label_text.clone())
        .h(CONTROL_HEIGHT)
        .px(12.0)
        .center_y()
        .justify_center()
        .radius(RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, t.border)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(text(label_text).font(type_::control()).color(t.text_muted))
        .on_press(on_press)
}

pub fn button_quiet(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label_text: String = label.into();
    pressable(key, label_text.clone())
        .h(28.0)
        .px(8.0)
        .center_y()
        .justify_center()
        .radius(RADIUS_CONTROL)
        .fill(rune::Color::TRANSPARENT)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(text(label_text).font(type_::label()).color(t.primary))
        .on_press(on_press)
}

pub fn icon_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    selected: bool,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label_text: String = label.into();
    pressable(key, label_text)
        .size(CONTROL_HEIGHT, CONTROL_HEIGHT)
        .center()
        .radius(RADIUS_CONTROL)
        .fill(if selected { t.primary } else { t.surface })
        .border(1.0, if selected { t.primary } else { t.border })
        .hover_fill(if selected {
            t.primary.alpha(0.9)
        } else {
            t.surface_muted
        })
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(icon(glyph, 15.0).color(if selected {
            t.on_selection
        } else {
            t.text_muted
        }))
        .on_press(on_press)
}

pub fn seg_button(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label_text: String = label.into();
    pressable(key, label_text.clone())
        .h(30.0)
        .px(11.0)
        .center_y()
        .justify_center()
        .radius(RADIUS_CONTROL)
        .fill(if selected {
            t.primary
        } else {
            rune::Color::TRANSPARENT
        })
        .border(1.0, if selected { t.primary } else { t.border })
        .hover_fill(if selected {
            t.primary.alpha(0.9)
        } else {
            t.surface_muted
        })
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(text(label_text).font(type_::tab()).color(if selected {
            t.on_selection
        } else {
            t.text_muted
        }))
        .on_press(on_press)
}

pub fn chip_button(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label_text: String = label.into();
    pressable(key, label_text.clone())
        .h(26.0)
        .px(8.0)
        .center_y()
        .justify_center()
        .radius(RADIUS_CONTROL)
        .fill(if selected {
            t.primary_soft
        } else {
            rune::Color::TRANSPARENT
        })
        .border(1.0, if selected { t.primary } else { t.border })
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(text(label_text).font(type_::tab()).color(if selected {
            t.text
        } else {
            t.text_muted
        }))
        .on_press(on_press)
}

pub fn tab_button(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label_text: String = label.into();
    pressable(key, label_text.clone())
        .role("tab")
        .px(2.0)
        .pt(5.0)
        .pb(8.0)
        .border_sides(
            [0.0, 0.0, 2.0, 0.0],
            if selected {
                t.primary
            } else {
                rune::Color::TRANSPARENT
            },
        )
        .border_layout()
        .focus_ring(2.0, 2.0, t.primary)
        .child(
            text(label_text)
                .font(type_::tab())
                .color(if selected { t.text } else { t.quiet }),
        )
        .on_press(on_press)
}

pub fn input_frame(t: AwTheme) -> El {
    el().min_h(CONTROL_HEIGHT)
        .px(8.0)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, t.border)
}

pub fn section_meta(meta: impl Into<String>, t: AwTheme) -> El {
    text(meta.into()).font(type_::label()).color(t.quiet)
}

/// Ledger stat strip cell: small sans label, serif figure, quiet note.
pub fn stat(
    label: impl Into<String>,
    value: impl Into<String>,
    note: Option<String>,
    t: AwTheme,
) -> El {
    let mut cell = col().grow(1.0).min_w(140.0).px(14.0).py(10.0);
    cell = cell.child(text(label.into()).font(type_::label()).color(t.quiet));
    cell = cell.child(
        text(value.into())
            .font(type_::figure())
            .color(t.text)
            .mt(3.0)
            .wrap(),
    );
    if let Some(note) = note {
        if !note.is_empty() {
            cell = cell.child(
                text(note)
                    .font(type_::micro())
                    .color(t.quiet)
                    .mt(2.0)
                    .wrap(),
            );
        }
    }
    cell
}

pub fn stat_strip(key: &'static str, t: AwTheme, cells: Vec<El>) -> El {
    let mut strip = row()
        .key(key)
        .w_full()
        .items_start()
        .flex_wrap()
        .pb(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border);
    let mut first = true;
    for cell in cells {
        if !first {
            strip = strip.child(el().w(1.0).h(58.0).fill(t.border_light).mt(6.0));
        }
        strip = strip.child(cell);
        first = false;
    }
    strip
}

pub fn notice(key: &'static str, tone: NoticeTone, message: String, t: AwTheme) -> El {
    let (fg, bg, glyph): (rune::Color, rune::Color, &'static Icon) = match tone {
        NoticeTone::Info => (t.primary, t.primary.alpha(0.10), &ICON_INFO),
        NoticeTone::Success => (t.success, t.success.alpha(0.10), &ICON_CHECK),
        NoticeTone::Warning => (t.warning, t.warning.alpha(0.10), &ICON_WARNING),
        NoticeTone::Error => (t.danger, t.danger.alpha(0.10), &ICON_ERROR),
    };
    row()
        .key(key)
        .w_full()
        .items_start()
        .gap(8.0)
        .px(12.0)
        .py(9.0)
        .radius(RADIUS_OVERLAY)
        .fill(bg)
        .border_sides([0.0, 0.0, 0.0, 3.0], fg)
        .child(icon(glyph, 15.0).color(fg).mt(1.0))
        .child(text(message).font(type_::body()).color(fg).wrap().grow(1.0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Success,
    Warning,
    Error,
}

pub fn empty_state(
    key: &'static str,
    message: impl Into<String>,
    action: Option<El>,
    t: AwTheme,
) -> El {
    let mut body = col()
        .key(key)
        .w_full()
        .items_center()
        .gap(10.0)
        .py(28.0)
        .child(
            text(message.into())
                .font(type_::subtitle())
                .color(t.text_muted)
                .wrap()
                .align(rune::Align::Center),
        );
    if let Some(action) = action {
        body = body.child(action);
    }
    body
}

pub fn badge(label: impl Into<String>, tone: NoticeTone, t: AwTheme) -> El {
    let fg = match tone {
        NoticeTone::Info => t.primary,
        NoticeTone::Success => t.success,
        NoticeTone::Warning => t.warning,
        NoticeTone::Error => t.danger,
    };
    row()
        .center_y()
        .px(6.0)
        .py(2.0)
        .radius(RADIUS_CONTROL)
        .fill(fg.alpha(0.12))
        .child(text(label.into()).font(type_::micro()).color(fg))
}

pub fn legend_sep(t: AwTheme) -> El {
    el().w(1.0).h(11.0).fill(t.border)
}

/// Square category dot paired with a readable label outside the fill.
pub fn category_swatch(color: rune::Color) -> El {
    el().w(8.0).h(8.0).fill(color)
}
/// Thin proportional bar used by goal and summary cells.
pub fn progress_bar(ratio: f32, fill: rune::Color, t: AwTheme) -> El {
    let ratio = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut track = row().w_full().h(6.0).fill(t.border_light).border_layout();
    if ratio >= 1.0 {
        track = track.child(el().w_full().h(6.0).fill(fill));
    } else if ratio > 0.0 {
        track = track
            .child(el().grow(ratio).h(6.0).fill(fill))
            .child(el().grow(1.0 - ratio).h(6.0));
    }
    track
}
