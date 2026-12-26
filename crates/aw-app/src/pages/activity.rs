mod bars;
pub(crate) mod categorize;
mod transform;
pub(crate) mod tree;
mod views;
mod vis;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::theme::awtype as type_;
use aw_models::{Bucket, Event};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Timelike, Utc};
use rune::prefs::Prefs;
use rune::tok::TextStyle;
use rune::{
    Align, Color, Cursor, Cx, El, Icon, Latest, LineCap, Shape, TextEdit, Tx, canvas, col, el,
    icon, row, spacer, text,
};
use rune_kit::{ControlSize, Select, SelectAppearance, SelectOption, SelectState};

use crate::AppState;
use crate::model::{
    ALL_DEVICES, CoreData, HostSelection, Load, Usage, buckets_android, buckets_window,
    data_string, eligible_multidevice_hosts, event_seconds, format_host_param,
    is_multi_host_selection, parse_host_param, resolve_host_selection, sorted_hosts,
    sum_durations_by_key, toggle_host_in_selection,
};
use crate::routes::Route;
use crate::shell::page_card;
use crate::theme::AwTheme;
use crate::ui;

use categorize::{ClassRule, color_for_category, load_classes};
use transform::{categorize_events, filter_window_by_afk};
use tree::build_tree;
pub(crate) use vis::{
    ViewsReloadAnswer, ViewsSaveAnswer, apply_views_reload_answer, apply_views_save_answer,
};
#[cfg(target_os = "linux")]
pub(crate) use vis::{pump_custom_visualization_events, refresh_webviews_after_visibility_restore};

// Font Awesome paths used by upstream aw-webui's toolbar and summary controls.
static FILTER_ICON: Icon = Icon::svg(
    "filter",
    r#"<svg viewBox="0 0 512 512"><path d="M488 0c21.4 0 32 25.9 17 41l-184.9 185v262c0 19.5-22 30.7-37.8 19.7l-80-56c-6.4-4.5-10.2-11.8-10.2-19.7v-206.1l-184.9-185c-15.1-15.1-4.3-41 17-41h463.9z" fill="currentColor"/></svg>"#,
);
static SYNC_ICON: Icon = Icon::svg(
    "sync",
    r#"<svg viewBox="0 0 512 512"><path d="M440.6 12.6c0-0.2 0-0.4 0-0.6 0-6.6 5.4-12 12-12h47.4c6.6 0 12 5.4 12 12v200.3c0 6.6-5.4 12-12 12h-200.2c-6.6 0-12-5.4-12-12v-47.4 0c0-6.6 5.4-12 12-12 0.2 0 0.4 0 0.6 0l101.5 4.9c-28.9-42.9-94.3-77.8-146-77.8-76.5 0-153.1 60.3-171 134.7-1.2 5.1-6.4 9.3-11.7 9.3h-49c-6.6 0-12-5.4-12-12 0-0.6 0.1-1.6 0.2-2.2 21.6-114.9 122.4-201.8 243.5-201.8h0.3c63.2 0 147.7 39.1 188.5 87.3zM255.8 432c76.5 0 153.1-60.4 171-134.7 1.2-5.1 6.4-9.3 11.7-9.3h49c6.6 0 12 5.4 12 12 0 0.6-0.1 1.6-0.2 2.2-21.6 114.9-122.4 201.8-243.6 201.8h-0.2c-63.1 0-147.5-39.1-188.4-87.2l4.1 82.6c0 0.2 0 0.4 0 0.6 0 6.6-5.4 12-12 12h0-47.3c-6.6 0-12-5.4-12-12v-200.3c0-6.6 5.4-12 12-12h200.2c6.6 0 12 5.4 12 12v47.4 0c0 6.6-5.4 12-12 12-0.2 0-0.4 0-0.6 0l-101.8-4.9c28.8 42.9 94.1 77.8 145.8 77.8h0.2z" fill="currentColor"/></svg>"#,
);
static ARROW_LEFT_ICON: Icon = Icon::svg(
    "arrow-left",
    r#"<svg viewBox="0 0 448 512"><path d="M257.5 445.1l-22.2 22.2c-9.4 9.4-24.6 9.4-33.9 0l-194.4-194.3c-9.4-9.4-9.4-24.6 0-33.9l194.4-194.4c9.4-9.4 24.6-9.4 33.9 0l22.2 22.2c9.5 9.5 9.3 25-0.4 34.3l-120.5 114.8h287.4c13.3 0 24 10.7 24 24v32c0 13.3-10.7 24-24 24h-287.4l120.5 114.8c9.8 9.3 10 24.8 0.4 34.3z" fill="currentColor"/></svg>"#,
);
static ARROW_RIGHT_ICON: Icon = Icon::svg(
    "arrow-right",
    r#"<svg viewBox="0 0 448 512"><path d="M190.5 66.9l22.2-22.2c9.4-9.4 24.6-9.4 33.9 0l194.4 194.3c-9.4-9.4-9.4-24.6 0-33.9l-194.4 194.4c-9.4 9.4-24.6 9.4-33.9 0l-22.2-22.2c-9.5-9.5-9.3-25 0.4-34.3l120.5-114.8h-287.4c-13.3 0-24-10.7-24-24v-32c0-13.3 10.7-24 24-24h287.4l-120.5 114.8c-9.8 9.3-10 24.8-0.4 34.3z" fill="currentColor"/></svg>"#,
);
static ELLIPSIS_V_ICON: Icon = Icon::svg(
    "ellipsis-v",
    r#"<svg viewBox="0 0 192 512"><path d="M96 184c39.8 0 72 32.2 72 72s-32.2 72-72 72-72-32.2-72-72 32.2-72 72-72zM24 80c0-39.8 32.2-72 72-72s72 32.2 72 72-32.2 72-72 72-72-32.2-72-72zM24 432c0-39.8 32.2-72 72-72s72 32.2 72 72-32.2 72-72 72-72-32.2-72-72z" fill="currentColor"/></svg>"#,
);
static PLUS_ICON: Icon = Icon::svg(
    "plus",
    r#"<svg viewBox="0 0 448 512"><path d="M416 208c17.7 0 32 14.3 32 32v32c0 17.7-14.3 32-32 32h-144v144c0 17.7-14.3 32-32 32h-32c-17.7 0-32-14.3-32-32v-144h-144c-17.7 0-32-14.3-32-32v-32c0-17.7 14.3-32 32-32h144v-144c0-17.7 14.3-32 32-32h32c17.7 0 32 14.3 32 32v144h144z" fill="currentColor"/></svg>"#,
);
static CALENDAR_ICON: Icon = Icon::svg(
    "regular/calendar",
    r#"<svg viewBox="0 0 448 512"><path d="M400 64c26.5 0 48 21.5 48 48v352c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h48v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h128v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h48zM394 464c3.3 0 6-2.7 6-6v-298h-352v298c0 3.3 2.7 6 6 6h340z" fill="currentColor"/></svg>"#,
);
static TODAY_ICON: Icon = Icon::svg(
    "today",
    r#"<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.3" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 5v3.4l2.2 1.3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
);
static LAYER_GROUP_ICON: Icon = Icon::svg(
    "layer-group",
    r#"<svg viewBox="0 0 512 512"><path d="M12.4 148c-16.5-7.5-16.5-32.5 0-40l232.9-105.7c2.8-1.3 7.6-2.3 10.6-2.3s7.8 1 10.6 2.3l232.9 105.7c16.5 7.5 16.5 32.5 0 40l-232.9 105.7c-6.8 3.1-14.5 3.1-21.3 0zM499.6 236.3c16.5 7.5 16.5 32.5 0 40l-232.9 105.6c-6.8 3.1-14.5 3.1-21.3 0l-232.9-105.6c-16.5-7.5-16.5-32.5 0-40l58.1-26.3 161.6 73.3c7.6 3.4 15.6 5.2 23.9 5.2s16.3-1.7 23.9-5.2l161.6-73.3zM499.6 364.1c16.5 7.5 16.5 32.5 0 40l-232.9 105.6c-6.8 3.1-14.5 3.1-21.3 0l-232.9-105.6c-16.5-7.5-16.5-32.5 0-40l57.9-26.2 161.8 73.4c7.6 3.4 15.6 5.2 23.9 5.2s16.3-1.7 23.9-5.2l161.9-73.4z" fill="currentColor"/></svg>"#,
);
static MOBILE_ICON: Icon = Icon::svg(
    "mobile",
    r#"<svg viewBox="0 0 320 512"><path d="M272 0c26.5 0 48 21.5 48 48v416c0 26.5-21.5 48-48 48h-224c-26.5 0-48-21.5-48-48v-416c0-26.5 21.5-48 48-48h224zM160 480c17.7 0 32-14.3 32-32s-14.3-32-32-32-32 14.3-32 32 14.3 32 32 32z" fill="currentColor"/></svg>"#,
);
static DESKTOP_ICON: Icon = Icon::svg(
    "desktop",
    r#"<svg viewBox="0 0 576 512"><path d="M528 0c26.5 0 48 21.5 48 48v320c0 26.5-21.5 48-48 48h-192l16 48h72c13.3 0 24 10.7 24 24s-10.7 24-24 24h-272c-13.3 0-24-10.7-24-24s10.7-24 24-24h72l16-48h-192c-26.5 0-48-21.5-48-48v-320c0-26.5 21.5-48 48-48h480zM512 352v-288h-448v288h448z" fill="currentColor"/></svg>"#,
);
static ANGLE_DOUBLE_DOWN_ICON: Icon = Icon::svg(
    "angle-double-down",
    r#"<svg viewBox="0 0 320 512"><path d="M143 256.3l-136-136c-9.4-9.4-9.4-24.6 0-33.9l22.6-22.6c9.4-9.4 24.6-9.4 33.9 0l96.4 96.4 96.4-96.4c9.4-9.4 24.6-9.4 33.9 0l22.8 22.5c9.4 9.4 9.4 24.6 0 33.9l-136 136c-9.4 9.5-24.6 9.5-34 0.1zM177 448.3c-9.4 9.4-24.6 9.4-34-0.1l-136-136c-9.4-9.3-9.4-24.5 0-33.9l22.7-22.6c9.3-9.4 24.5-9.4 33.9 0l96.4 96.4 96.5-96.3c9.3-9.4 24.5-9.4 33.9 0l22.6 22.6c9.4 9.3 9.4 24.5 0 33.9z" fill="currentColor"/></svg>"#,
);
static ANGLE_DOUBLE_UP_ICON: Icon = Icon::svg(
    "angle-double-up",
    r#"<svg viewBox="0 0 320 512"><path d="M177 255.7l136 136c9.4 9.4 9.4 24.6 0 33.9l-22.6 22.6c-9.4 9.4-24.6 9.4-33.9 0l-96.5-96.3-96.4 96.4c-9.4 9.4-24.6 9.4-33.9 0l-22.7-22.6c-9.4-9.4-24.6-9.4-33.9 0l-22.7-22.6c-9.4-9.4-24.6-9.4-33.9 0l-22.6-22.6c-9.4-9.3-9.4-24.5 0-33.9l136-136c9.4-9.5 24.6-9.5 34-0.1zM143 63.7c9.4-9.4 24.6-9.4 33.8 0l136 136c9.4 9.3 9.4 24.5 0 33.9l-22.6 22.6c-9.3 9.4-24.5 9.4-33.9 0l-96.4-96.4-96.4 96.4c-9.3 9.4-24.5 9.4-33.9 0l-22.6-22.6c-9.4-9.3-9.4-24.5 0-33.9z" fill="currentColor"/></svg>"#,
);

const NAV_TAB: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
const TICK: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);

fn tick_text_width(label: &str) -> f32 {
    rune::text::measure(label, &[], TICK, None).0
}

fn capitalize_label(label: &str) -> String {
    let mut chars = label.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_uppercase().chain(chars).collect()
}

fn vis_title(title: impl Into<String>, t: AwTheme) -> El {
    text(title.into()).font(type_::section()).color(t.text)
}

fn activity_heading(locale: &str, subtitle: impl Into<String>, controls: El, t: AwTheme) -> El {
    ui::page_header(
        crate::i18n::tr(locale, "activity.title"),
        Some(subtitle.into()),
        controls,
        t,
    )
}

pub struct State {
    pub show_options: bool,
    pub period_menu_open: bool,
    pub host_selector_open: bool,
    pub device_breakdown_open: bool,
    pub filter_afk: bool,
    pub include_audible: bool,
    pub include_stopwatch: bool,
    pub filter_category: Option<String>,
    pub show_percent: bool,
    pub limit_apps: usize,
    pub limit_titles: usize,
    pub limit_categories: usize,
    pub limit_browser_domains: usize,
    pub limit_browser_urls: usize,
    pub limit_browser_titles: usize,
    pub limit_editor_files: usize,
    pub limit_editor_projects: usize,
    pub limit_editor_languages: usize,
    pub limit_bundle_ids: usize,
    pub limit_stopwatches: usize,
    pub limit_bucket_data: usize,
    pub expanded_categories: Vec<String>,
    pub hourly_width: f32,

    /// Draft view list. Upstream's Pinia views store is likewise mutated in
    /// edit mode and only persisted when Save succeeds.
    pub views: Vec<views::View>,
    /// Last confirmed baseline used by Cancel/discard.
    pub confirmed_views: Vec<views::View>,
    pub views_loaded: bool,
    pub views_dirty: bool,
    /// Set after a successful synchronous write until the next core reload
    /// reflects it; prevents the stale ten-second cache from hiding the save.
    pub prefer_local_views: Cell<bool>,
    /// Time-bounded bridge for the synchronous write/cache-refresh race. The
    /// server has no settings revision, so this must expire rather than hide
    /// later external writes forever.
    pub prefer_local_views_since: Cell<Option<std::time::Instant>>,
    /// Background write of the complete draft `views` array. The answer
    /// carries its draft snapshot and flow so stale mutations cannot close or
    /// roll back newer edits.
    pub views_save_loader: Latest<ViewsSaveAnswer>,
    /// Background settings reload used by edit-mode Cancel.
    pub views_reload_loader: Latest<ViewsReloadAnswer>,
    pub editing: bool,
    pub saving: bool,
    pub save_error: String,
    pub confirm_remove: bool,
    pub edit_view_name: TextEdit,

    pub new_view_open: bool,
    pub new_view_id: TextEdit,
    pub new_view_name: TextEdit,
    pub new_view_error: String,
    pub new_view_saving: bool,

    pub custom_vis_open: bool,
    pub custom_vis_watcher: TextEdit,
    pub custom_vis_title: TextEdit,
    pub custom_vis_pending_element: Option<usize>,
    pub custom_vis_error: String,

    /// Open state for dynamically created visualization/bucket/field selects.
    pub select_states: RefCell<HashMap<String, SelectState>>,
    pub top_bucket_custom_fields: RefCell<HashMap<String, TextEdit>>,
    /// Native custom-visualization iframe surfaces, keyed like the upstream
    /// editor's stable view/index element keys. Creation is lazy because Rune's
    /// platform container only exists on the UI thread.
    pub custom_vis_surfaces: RefCell<HashMap<String, vis::CustomVisSurface>>,
    /// Briefly retired surface shells whose iframe element has been unmounted.
    /// Their platform webviews are dropped before retirement, while the old
    /// native host is still mapped; the shells only keep Rune's host handle
    /// alive briefly across the frame transition.
    pub custom_vis_retired: RefCell<Vec<(std::time::Instant, vis::CustomVisRetired)>>,
    /// Active vuedraggable-style visualization reorder gesture:
    /// (view id, source index, pressed handle rect).
    pub vis_drag: Option<(String, usize, [f32; 4])>,
    /// Latest laid-out visualization card rects by `view-id/index`.
    pub vis_card_rects: RefCell<HashMap<String, [f32; 4]>>,
    /// Latest laid-out drag-handle rects by `view-id/index`.
    pub vis_handle_rects: RefCell<HashMap<String, [f32; 4]>>,
}

impl Default for State {
    fn default() -> Self {
        let defaults = views::default_views();
        Self {
            show_options: false,
            period_menu_open: false,
            host_selector_open: false,
            device_breakdown_open: false,
            // Upstream defaults "Exclude AFK time" to on.
            filter_afk: true,
            include_audible: false,
            include_stopwatch: true,
            filter_category: None,
            show_percent: false,
            limit_apps: 5,
            limit_titles: 5,
            limit_categories: 5,
            limit_browser_domains: 5,
            limit_browser_urls: 5,
            limit_browser_titles: 5,
            limit_editor_files: 5,
            limit_editor_projects: 5,
            limit_editor_languages: 5,
            limit_bundle_ids: 5,
            limit_stopwatches: 5,
            limit_bucket_data: 5,
            expanded_categories: Vec::new(),
            hourly_width: 0.0,
            views: defaults.clone(),
            confirmed_views: defaults,
            views_loaded: false,
            views_dirty: false,
            prefer_local_views: Cell::new(false),
            prefer_local_views_since: Cell::new(None),
            views_save_loader: Latest::default(),
            views_reload_loader: Latest::default(),
            editing: false,
            saving: false,
            save_error: String::new(),
            confirm_remove: false,
            edit_view_name: TextEdit::new(""),
            new_view_open: false,
            new_view_id: TextEdit::new(""),
            new_view_name: TextEdit::new(""),
            new_view_error: String::new(),
            new_view_saving: false,
            custom_vis_open: false,
            custom_vis_watcher: TextEdit::new("aw-watcher-"),
            custom_vis_title: TextEdit::new(""),
            custom_vis_pending_element: None,
            custom_vis_error: String::new(),
            select_states: RefCell::new(HashMap::new()),
            top_bucket_custom_fields: RefCell::new(HashMap::new()),
            custom_vis_surfaces: RefCell::new(HashMap::new()),
            custom_vis_retired: RefCell::new(Vec::new()),
            vis_drag: None,
            vis_card_rects: RefCell::new(HashMap::new()),
            vis_handle_rects: RefCell::new(HashMap::new()),
        }
    }
}

/// One button inside a Bootstrap `btn-group`: the parent supplies the outer
/// rounded border, each child supplies only the separator on its right.
fn group_button(
    key: &'static str,
    a11y_label: impl Into<String>,
    selected: bool,
    _trailing_border: bool,
    t: AwTheme,
    content: El,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(a11y_label.into())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(30.0)
        .center()
        .fill(if selected { t.primary } else { t.surface })
        .hover_fill(if selected {
            t.primary.alpha(0.9)
        } else {
            t.surface_muted
        })
        .border_sides([0.0, 0.0, 0.0, 0.0], rune::Color::TRANSPARENT)
        .focus_ring(2.0, 2.0, t.primary)
        .child(content)
        .on_press(on_press)
}

fn button_text(label: impl Into<String>, selected: bool, t: AwTheme) -> El {
    text(label.into()).font(type_::tab()).color(if selected {
        t.on_selection
    } else {
        t.text_muted
    })
}

fn button_icon_text(
    icon_glyph: &'static Icon,
    label: impl Into<String>,
    selected: bool,
    t: AwTheme,
) -> El {
    let color = if selected {
        t.on_selection
    } else {
        t.text_muted
    };
    row()
        .center_y()
        .gap(5.0)
        .px(2.0)
        .child(icon(icon_glyph, 14.0).color(color))
        .child(text(label.into()).font(type_::tab()).color(color))
}

fn button_group(children: Vec<El>, t: AwTheme) -> El {
    let mut group = row()
        .h(30.0)
        .radius(crate::ui::RADIUS_CONTROL)
        .clip_rounded(crate::ui::RADIUS_CONTROL)
        .border(1.0, t.border);
    for child in children {
        group = group.child(child);
    }
    group
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn rounded_rect_points(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Vec<[f32; 2]> {
    let radius = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    if radius == 0.0 {
        return rect(x, y, w, h);
    }
    let mut points = Vec::new();
    for (cx, cy, start_deg) in [
        (x + w - radius, y + radius, -90.0),
        (x + w - radius, y + h - radius, 0.0),
        (x + radius, y + h - radius, 90.0),
        (x + radius, y + radius, 180.0),
    ] {
        for step in 0..=4 {
            let angle = (start_deg + step as f32 * 90.0 / 4.0).to_radians();
            points.push([cx + angle.cos() * radius, cy + angle.sin() * radius]);
        }
    }
    points
}

fn tab_button(view_id: String, label: impl Into<String>, selected: bool, t: AwTheme) -> El {
    let label = label.into();
    text(label.clone())
        .font(NAV_TAB)
        .color(if selected { t.text } else { t.quiet })
        .key(format!("activity-tab-{view_id}"))
        .role("tab")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(2.0)
        .pt(5.0)
        .pb(8.0)
        .mb(-1.0)
        .border_sides(
            [0.0, 0.0, 2.0, 0.0],
            if selected {
                t.primary
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .focus_ring(2.0, 2.0, t.primary)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            if let Route::Activity {
                view_id: route_view,
                ..
            } = &mut s.route
            {
                *route_view = Some(view_id.clone());
            }
            // Upstream's edit flag lives in the routed ActivityView component;
            // navigating unmounts it while leaving any store draft intact.
            s.pages.activity.editing = false;
            s.pages.activity.confirm_remove = false;
            s.pages.activity.custom_vis_open = false;
        })
}

fn checkbox_row(
    key: &'static str,
    label: &'static str,
    checked: bool,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let color = if enabled { t.text } else { t.text_muted };
    let box_el = el().size(14.0, 14.0).radius(2.0).border(1.0, t.border);
    let box_el = if checked {
        box_el.fill(t.primary).child(
            text("✓")
                .font(type_::label())
                .color(t.on_selection)
                .absolute(2.0, -3.0),
        )
    } else {
        box_el
    };
    row()
        .key(key)
        .role("checkbox")
        .label(label)
        .focusable(enabled)
        .focus_on_press()
        .press_on_return()
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .gap(6.0)
        .center_y()
        .py(2.0)
        .child(box_el)
        .child(text(label).font(type_::label()).color(color))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
}

fn dynamic_checkbox_row(
    key: String,
    label: String,
    checked: bool,
    enabled: bool,
    glyph: Option<&'static Icon>,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let color = if enabled { t.text } else { t.text_muted };
    let mut box_el = el().size(14.0, 14.0).radius(2.0).border(1.0, t.border);
    if checked {
        box_el = box_el.fill(t.primary).child(
            text("✓")
                .font(type_::label())
                .color(t.on_selection)
                .absolute(2.0, -3.0),
        );
    }
    let mut content = row().center_y().gap(5.0);
    if let Some(glyph) = glyph {
        content = content.child(icon(glyph, 11.0).color(color));
    }
    content = content.child(text(label.clone()).font(type_::label()).color(color));
    el().key(key)
        .role("checkbox")
        .label(label)
        .focusable(enabled)
        .focus_on_press()
        .press_on_return()
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .gap(6.0)
        .center_y()
        .py(2.0)
        .child(box_el)
        .child(content)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
}

fn is_mobile_host(core: &CoreData, host: &str) -> bool {
    !buckets_android(&core.buckets, host).is_empty()
        && buckets_window(&core.buckets, host).is_empty()
}

fn activity_select_state(state: &State, key: &str) -> SelectState {
    state
        .select_states
        .borrow()
        .get(key)
        .copied()
        .unwrap_or_default()
}

fn activity_select_access(key: String) -> impl for<'a> Fn(&'a mut AppState) -> &'a mut SelectState {
    move |s: &mut AppState| {
        s.pages
            .activity
            .select_states
            .get_mut()
            .entry(key.clone())
            .or_default()
    }
}

fn core_or_empty(s: &AppState) -> Option<&CoreData> {
    match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }
}

fn parse_date(date: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

fn parse_range_dates(value: &str) -> Option<(NaiveDate, NaiveDate)> {
    let (raw_start, raw_end) = value.split_once("..")?;
    let start = parse_date(raw_start)?;
    let end = parse_date(raw_end)?;
    (end >= start).then_some((start, end))
}

fn parse_exact_interval(
    value: &str,
) -> Option<(DateTime<chrono::FixedOffset>, DateTime<chrono::FixedOffset>)> {
    let (raw_start, raw_end) = value.split_once("..")?;
    let start = DateTime::parse_from_rfc3339(raw_start).ok()?;
    let end = DateTime::parse_from_rfc3339(raw_end).ok()?;
    let span = end - start;
    (span > Duration::zero() && span <= Duration::days(92)).then_some((start, end))
}

/// Upstream `invalidRange`: malformed custom ranges and exact intervals are
/// warned about while the query falls back to today.
fn invalid_period_date(date: &str, period: &str) -> bool {
    match period {
        "range" => parse_range_dates(date).is_none(),
        "interval" => parse_exact_interval(date).is_none(),
        _ => false,
    }
}

fn add_calendar_months(date: NaiveDate, months: i32) -> NaiveDate {
    use chrono::Datelike;
    let total = date.year() * 12 + (date.month() as i32 - 1) + months;
    let year = total.div_euclid(12);
    let month = (total.rem_euclid(12) + 1) as u32;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 30,
    };
    NaiveDate::from_ymd_opt(year, month, date.day().min(max_day)).unwrap_or(date)
}

/// Upstream previous/next arithmetic. Fixed browseable periods first snap to
/// the start being displayed, then move one calendar week/month/year; rolling
/// periods move their URL anchor by 7 or 30 days.
fn shift_date_with_week_start(
    date: &str,
    period: &str,
    forward: bool,
    start_of_week: &str,
    start_of_day: &str,
) -> String {
    let direction = if forward { 1 } else { -1 };
    // Custom ranges move by their own inclusive length. When moving forward
    // across today, upstream clips the destination end at today just as the
    // range editor does.
    if period == "range" {
        if let Some((start, end)) = parse_range_dates(date) {
            let days = (end - start).num_days() + 1;
            let shifted_start = start + Duration::days(days * direction as i64);
            let mut shifted_end = end + Duration::days(days * direction as i64);
            let today = crate::model::today_with_offset(start_of_day);
            if forward && shifted_start <= today && shifted_end > today {
                shifted_end = today;
            }
            return format!(
                "{}..{}",
                shifted_start.format("%Y-%m-%d"),
                shifted_end.format("%Y-%m-%d")
            );
        }
        return date.to_string();
    }
    // Exact intervals move both bounds by their elapsed span, preserving the
    // wall-clock offsets encoded in the route.
    if period == "interval" {
        if let Some((start, end)) = parse_exact_interval(date) {
            let span = end - start;
            let shifted_start = start + span * direction;
            let shifted_end = end + span * direction;
            return format!(
                "{}..{}",
                shifted_start.format("%Y-%m-%dT%H:%M:%S%:z"),
                shifted_end.format("%Y-%m-%dT%H:%M:%S%:z")
            );
        }
        return date.to_string();
    }
    let Some(parsed) = parse_date(date) else {
        return date.to_string();
    };
    let browseable = matches!(period, "day" | "week" | "month" | "year");
    let base = if browseable {
        crate::model::period_start_date(parsed, period, start_of_week)
    } else {
        parsed
    };
    let shifted = match period {
        "week" => base + Duration::days(7 * direction as i64),
        "month" => add_calendar_months(base, direction),
        "year" => add_calendar_months(base, 12 * direction),
        "last7d" => base + Duration::days(7 * direction as i64),
        "last30d" => base + Duration::days(30 * direction as i64),
        _ => base + Duration::days(direction as i64),
    };
    shifted.format("%Y-%m-%d").to_string()
}

fn next_navigation_is_future(
    date: &str,
    period: &str,
    start_of_week: &str,
    start_of_day: &str,
) -> bool {
    let next = shift_date_with_week_start(date, period, true, start_of_week, start_of_day);
    if period == "interval" {
        return parse_exact_interval(&next)
            .is_some_and(|(start, _)| start.with_timezone(&Utc) >= crate::clock::now_utc());
    }
    if period == "range" {
        return parse_range_dates(&next)
            .is_some_and(|(start, _)| start > crate::model::today_with_offset(start_of_day));
    }
    parse_date(&next).is_some_and(|next| next > crate::model::today_with_offset(start_of_day))
}

fn shows_period_navigation(period: &str) -> bool {
    period != "all"
}

fn apply_period_to_route(route: &mut Route, period: &str, start_of_week: &str, start_of_day: &str) {
    let Route::Activity {
        period_length,
        date,
        ..
    } = route
    else {
        return;
    };
    if period == "all" {
        *period_length = Some("all".into());
        *date = None;
        return;
    }
    let current_period = period_length.clone().unwrap_or_else(|| "day".into());
    let today = crate::model::today_with_offset(start_of_day);
    let mut anchor = date.as_deref().and_then(parse_date).unwrap_or(today);
    // Upstream keeps the user's position when changing period scale,
    // except that it anchors to today when today is inside the fixed
    // source period currently being browsed.
    if matches!(current_period.as_str(), "day" | "week" | "month" | "year") {
        let source_start = crate::model::period_start_date(anchor, &current_period, start_of_week);
        let source_end = match current_period.as_str() {
            "week" => source_start + Duration::days(7),
            "month" => add_calendar_months(source_start, 1),
            "year" => add_calendar_months(source_start, 12),
            _ => source_start + Duration::days(1),
        };
        if today >= source_start && today < source_end {
            anchor = today;
        }
    }
    *period_length = Some(period.into());
    *date = Some(
        crate::model::period_start_date(anchor, period, start_of_week)
            .format("%Y-%m-%d")
            .to_string(),
    );
}

fn set_period(period: &'static str) -> impl Fn(&mut AppState, &mut Tx) {
    move |s: &mut AppState, _tx: &mut Tx| {
        let start_of_week = s
            .core_ready()
            .and_then(|core| core.settings.get("startOfWeek"))
            .and_then(|value| value.as_str())
            .unwrap_or("Monday")
            .to_string();
        let start_of_day = s
            .core_ready()
            .and_then(|core| core.settings.get("startOfDay"))
            .and_then(|value| value.as_str())
            .unwrap_or("04:00")
            .to_string();
        apply_period_to_route(&mut s.route, period, &start_of_week, &start_of_day);
        s.pages.activity.period_menu_open = false;
        s.force_refresh = true;
    }
}

/// Enter a custom range or exact interval from the period currently being
/// displayed, matching upstream `setDate`'s conversion rules. Both encoded
/// forms are understood by the central activity loader.
fn select_extended_period(period: &'static str) -> impl Fn(&mut AppState, &mut Tx) {
    move |s: &mut AppState, _tx: &mut Tx| {
        let start_of_week = s
            .core_ready()
            .and_then(|core| core.settings.get("startOfWeek"))
            .and_then(|value| value.as_str())
            .unwrap_or("Monday")
            .to_string();
        let start_of_day = s
            .core_ready()
            .and_then(|core| core.settings.get("startOfDay"))
            .and_then(|value| value.as_str())
            .unwrap_or("04:00")
            .to_string();
        if matches!(period, "all" | "week" | "month" | "year") {
            apply_period_to_route(&mut s.route, period, &start_of_week, &start_of_day);
        } else if let Route::Activity {
            period_length,
            date,
            ..
        } = &mut s.route
        {
            let current_period = period_length.clone().unwrap_or_else(|| "day".into());
            let today = crate::model::today_with_offset(&start_of_day);
            let anchor = date.as_deref().and_then(parse_date).unwrap_or(today);
            let browseable = matches!(current_period.as_str(), "day" | "week" | "month" | "year");
            let start = if browseable {
                crate::model::period_start_date(anchor, &current_period, &start_of_week)
            } else if current_period == "last7d" {
                anchor - Duration::days(6)
            } else if current_period == "last30d" {
                anchor - Duration::days(29)
            } else {
                anchor
            };
            let end_period = match current_period.as_str() {
                "week" | "last7d" => start + Duration::days(7),
                "month" => add_calendar_months(start, 1),
                "year" => add_calendar_months(start, 12),
                "last30d" => start + Duration::days(30),
                _ => start + Duration::days(1),
            };
            if period == "range" {
                let end = (end_period - Duration::days(1)).min(today);
                *date = Some(format!(
                    "{}..{}",
                    start.format("%Y-%m-%d"),
                    end.max(start).format("%Y-%m-%d")
                ));
                *period_length = Some("range".into());
            } else if period == "interval" {
                let mut parts = start_of_day.split(':');
                let hour = parts
                    .next()
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(4);
                let minute = parts
                    .next()
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0);
                let local_start = start
                    .and_hms_opt(hour.min(23), minute.min(59), 0)
                    .and_then(|naive| Local.from_local_datetime(&naive).single());
                let days = (end_period - start).num_days().max(1);
                if let Some(local_start) = local_start {
                    let local_end = local_start + Duration::days(days);
                    *date = Some(format!(
                        "{}..{}",
                        local_start.format("%Y-%m-%dT%H:%M:%S%:z"),
                        local_end.format("%Y-%m-%dT%H:%M:%S%:z")
                    ));
                    *period_length = Some("interval".into());
                }
            }
        }
        s.pages.activity.period_menu_open = false;
        s.force_refresh = true;
    }
}

fn navigate_date(forward: bool) -> impl Fn(&mut AppState, &mut Tx) {
    move |s: &mut AppState, _tx: &mut Tx| {
        let start_of_day = s
            .core_ready()
            .and_then(|core| core.settings.get("startOfDay"))
            .and_then(|value| value.as_str())
            .unwrap_or("04:00")
            .to_string();
        let today = crate::model::today_with_offset(&start_of_day)
            .format("%Y-%m-%d")
            .to_string();
        let start_of_week = s
            .core_ready()
            .and_then(|core| core.settings.get("startOfWeek"))
            .and_then(|value| value.as_str())
            .unwrap_or("Monday")
            .to_string();
        if let Route::Activity {
            period_length,
            date,
            ..
        } = &mut s.route
        {
            let period = period_length.clone().unwrap_or_else(|| "day".into());
            let current = date.clone().unwrap_or(today);
            *date = Some(shift_date_with_week_start(
                &current,
                &period,
                forward,
                &start_of_week,
                &start_of_day,
            ));
        }
        s.force_refresh = true;
    }
}

/// Friendly rendering of the browsed period for the page title, mirroring
/// upstream `friendlyperiod` for the browseable period lengths.
#[cfg(test)]
fn friendly_period(date: &str, period: &str, start_of_week: &str) -> String {
    let Some(parsed) = parse_date(date) else {
        return date.to_string();
    };
    let start = crate::model::period_start_date(parsed, period, start_of_week);
    match period {
        "week" => format!(
            "{} W{:02}",
            start.iso_week().year(),
            start.iso_week().week()
        ),
        "month" => start.format("%Y-%m").to_string(),
        "year" => start.format("%Y").to_string(),
        _ => start.format("%Y-%m-%d").to_string(),
    }
}

fn localized_date_span(start: NaiveDate, end: NaiveDate, locale: &str) -> String {
    if start == end {
        return crate::pages::event_editor_datetime::localized_long_date(start, locale);
    }
    let start_label = crate::pages::event_editor_datetime::localized_short_date(start, locale);
    let end_label = crate::pages::event_editor_datetime::localized_short_date(end, locale);
    if start.year() == end.year() {
        format!("{start_label} – {end_label}, {}", start.year())
    } else {
        format!(
            "{start_label} {} – {end_label} {}",
            start.year(),
            end.year()
        )
    }
}

fn localized_period_control_candidates(
    date: &str,
    period: &str,
    start_of_week: &str,
    start_of_day: &str,
    locale: &str,
) -> Vec<String> {
    let medium_date = |day: NaiveDate| {
        vec![
            crate::pages::event_editor_datetime::localized_weekday_year_month_day(day, locale),
            crate::pages::event_editor_datetime::localized_year_month_day(day, locale),
            crate::pages::event_editor_datetime::localized_short_date(day, locale),
        ]
    };
    let mut candidates = Vec::new();
    if period == "all" {
        candidates.push(capitalize_label(crate::i18n::tr(
            locale,
            "activity.periodAllTime",
        )));
        return candidates;
    }
    if period == "range"
        && let Some((start, end)) = parse_range_dates(date)
    {
        if start == end {
            candidates.extend(medium_date(start));
        } else {
            candidates.push(localized_date_span(start, end, locale));
            candidates.push(format!(
                "{} – {}",
                crate::pages::event_editor_datetime::localized_short_date(start, locale),
                crate::pages::event_editor_datetime::localized_short_date(end, locale)
            ));
            candidates.extend(medium_date(end));
        }
        return candidates;
    }
    if period == "interval"
        && let Some((start, end)) = parse_exact_interval(date)
    {
        let start = start.with_timezone(&Local);
        let end = end.with_timezone(&Local);
        if start.date_naive() == end.date_naive() {
            let day = start.date_naive();
            let times = format!("{}–{}", start.format("%H:%M"), end.format("%H:%M"));
            candidates.push(format!(
                "{} · {times}",
                crate::pages::event_editor_datetime::localized_weekday_year_month_day(day, locale)
            ));
            candidates.push(format!(
                "{} · {times}",
                crate::pages::event_editor_datetime::localized_year_month_day(day, locale)
            ));
            candidates.push(format!(
                "{} · {times}",
                crate::pages::event_editor_datetime::localized_short_date(day, locale)
            ));
        } else {
            let start_label = crate::pages::event_editor_datetime::localized_short_date(
                start.date_naive(),
                locale,
            );
            let end_label =
                crate::pages::event_editor_datetime::localized_short_date(end.date_naive(), locale);
            candidates.push(format!(
                "{start_label} {} – {end_label} {}",
                start.format("%H:%M"),
                end.format("%H:%M")
            ));
            candidates.extend(medium_date(end.date_naive()));
        }
        return candidates;
    }
    let anchor = parse_date(date).unwrap_or_else(|| crate::model::today_with_offset(start_of_day));
    let base = crate::model::period_start_date(anchor, period, start_of_week);
    let (start, exclusive_end) = match period {
        "week" => (base, base + Duration::days(7)),
        "month" => (base, add_calendar_months(base, 1)),
        "year" => (base, add_calendar_months(base, 12)),
        "last7d" => (base - Duration::days(6), base + Duration::days(1)),
        "last30d" => (base - Duration::days(29), base + Duration::days(1)),
        _ => (base, base + Duration::days(1)),
    };
    let end = exclusive_end - Duration::days(1);
    if start == end {
        candidates.extend(medium_date(start));
    } else {
        candidates.push(localized_date_span(start, end, locale));
        candidates.push(format!(
            "{} – {}",
            crate::pages::event_editor_datetime::localized_short_date(start, locale),
            crate::pages::event_editor_datetime::localized_short_date(end, locale)
        ));
        candidates.extend(medium_date(anchor));
    }
    if candidates.is_empty() {
        candidates.push(date.to_string());
    }
    candidates
}

fn control_date_text_width(label: &str) -> f32 {
    rune::text::measure(label, &[], type_::control(), None).0
}

fn select_period_control_label(candidates: &[String], max_text_width: f32) -> String {
    candidates
        .iter()
        .find(|candidate| control_date_text_width(candidate) <= max_text_width)
        .or_else(|| candidates.last())
        .cloned()
        .unwrap_or_default()
}

fn events_filtered(core: &CoreData, state: &State, host: &str) -> Vec<Event> {
    let window = core.window_events_for(host);
    if state.filter_afk {
        let afk = core.afk_events_for(host);
        let filtered = filter_window_by_afk(&window, &afk);
        if filtered.is_empty() && afk.is_empty() {
            window
        } else {
            filtered
        }
    } else {
        window
    }
}

/// Bar colors follow upstream `colorfunc = e.data['$category']`: the category
/// of the underlying events, falling back to matching the key itself.
/// Map of data-key value -> category path of its events, built from the
/// categorized window events.
fn key_category_map(
    categorized: &[transform::Categorized<'_>],
    key: &str,
) -> std::collections::HashMap<String, Vec<String>> {
    let mut map = std::collections::HashMap::new();
    for c in categorized {
        if let Some(value) = data_string(c.event, key) {
            map.entry(value.to_string())
                .or_insert_with(|| c.path.clone());
        }
    }
    map
}

fn query_events(core: &CoreData, section: &str, field: &str) -> Vec<Event> {
    core.activity_query
        .get(section)
        .and_then(|section| section.get(field))
        .and_then(|value| value.as_array())
        .map(|events| {
            events
                .iter()
                .filter_map(|event| serde_json::from_value::<Event>(event.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn query_duration(core: &CoreData, section: &str, field: &str) -> Option<f64> {
    core.activity_query
        .get(section)
        .and_then(|section| section.get(field))
        .and_then(|value| value.as_f64())
}

fn editor_query_events(core: &CoreData, field: &str) -> Vec<Event> {
    core.editor_query
        .get(field)
        .and_then(|value| value.as_array())
        .map(|events| {
            events
                .iter()
                .filter_map(|event| serde_json::from_value::<Event>(event.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn query_usage(events: &[Event], key: &str) -> Vec<Usage> {
    sum_durations_by_key(events, key)
}

fn missing_watcher_note(locale: &str, t: AwTheme) -> El {
    row()
        .w_full()
        .radius(4.0)
        .border_sides([0.0, 0.0, 0.0, 3.0], t.warning)
        .fill(t.warning.alpha(0.10))
        .px(10.0)
        .py(6.0)
        .center_y()
        .flex_wrap()
        .child(
            text(format!(
                "{} ",
                crate::i18n::tr(locale, "visualizations.missingWatcher")
            ))
            .font(type_::label())
            .color(t.warning),
        )
        .child(
            text(crate::i18n::tr(locale, "visualizations.docLink"))
                .font(type_::label())
                .color(t.primary)
                .key("missing-watcher-docs")
                .role("link")
                .label(crate::i18n::tr(locale, "visualizations.docLink"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(|_s: &mut AppState, tx: &mut Tx| {
                    let _ = tx.open_url("https://docs.activitywatch.net/en/latest/watchers.html");
                }),
        )
}

fn browser_events(core: &CoreData, host: &str) -> Vec<Event> {
    core.events_of_type_for_host("web.tab.current", host)
}

fn editor_events(core: &CoreData, host: &str) -> Vec<Event> {
    core.events_of_type_for_host("app.editor.activity", host)
}

fn domain_of(event: &Event) -> Option<String> {
    let url = data_string(event, "url")?;
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
}

fn last_path_component(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn category_path_from_event(event: &Event) -> Vec<String> {
    event
        .data
        .get("$category")
        .and_then(|value| value.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

const ACTIVITY_CHART_H: f32 = 220.0;
const ACTIVITY_CHART_TOP: f32 = 22.0;
const ACTIVITY_CHART_PLOT_H: f32 = 160.0;
const ACTIVITY_CHART_LEFT: f32 = 44.0;
const ACTIVITY_CHART_RIGHT: f32 = 6.0;

fn activity_axis_label(seconds: f64) -> String {
    if seconds <= 0.0 {
        "0".into()
    } else if seconds >= 3600.0 {
        let hours = seconds / 3600.0;
        if (hours - hours.round()).abs() < 0.01 {
            format!("{}h", hours.round() as i64)
        } else {
            format!("{hours:.1}h")
        }
    } else {
        format!("{}m", (seconds / 60.0).round() as i64)
    }
}

fn nice_activity_axis(max_seconds: f64) -> (f64, f64) {
    let max_seconds = max_seconds.max(1.0);
    let mut step = 60.0;
    for candidate in [
        60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0, 7200.0, 10800.0, 14400.0, 21600.0,
        43200.0, 86400.0,
    ] {
        step = candidate;
        if max_seconds <= candidate * 4.0 {
            break;
        }
    }
    let axis_max = (max_seconds / step).ceil().max(1.0) * step;
    (axis_max, step)
}

fn activity_chart_legend(entries: &[(Vec<String>, Color, f64)], locale: &str, t: AwTheme) -> El {
    if entries.is_empty() {
        return el();
    }
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut legend = row().w_full().flex_wrap().center_y().gap(14.0).pt(2.0);
    for (path, color, seconds) in sorted.iter().take(6) {
        let label = if path.is_empty() {
            crate::i18n::tr(locale, "common.uncategorized").to_string()
        } else {
            categorize::category_path_label(locale, path)
        };
        legend = legend.child(
            row()
                .center_y()
                .gap(6.0)
                .child(el().size(8.0, 8.0).fill(*color))
                .child(text(label).font(type_::label()).color(t.text_muted))
                .child(
                    text(crate::model::format_duration_compact(*seconds, locale))
                        .font(type_::label())
                        .color(t.quiet),
                ),
        );
    }
    if sorted.len() > 6 {
        let count = (sorted.len() - 6).to_string();
        legend = legend.child(
            text(crate::i18n::interpolate(
                crate::i18n::tr(locale, "activity.moreCategories"),
                &[("count", &count)],
            ))
            .font(type_::label())
            .color(t.quiet),
        );
    }
    legend
}

fn empty_activity_chart(width: f32, locale: &str, t: AwTheme, hourly_start: Option<i64>) -> El {
    let width = width.max(320.0);
    let plot_w = (width - ACTIVITY_CHART_LEFT - ACTIVITY_CHART_RIGHT).max(80.0);
    let top = ACTIVITY_CHART_TOP;
    let plot_h = ACTIVITY_CHART_PLOT_H;
    let mut shape = Shape::new();
    for fraction in [0.0, 0.5, 1.0] {
        let y = (top + plot_h - fraction * plot_h).round();
        shape = shape.line(
            [ACTIVITY_CHART_LEFT, y],
            [ACTIVITY_CHART_LEFT + plot_w, y],
            1.0,
            LineCap::Butt,
            if fraction == 0.0 {
                t.border
            } else {
                t.border_light
            },
        );
    }
    let mut chart = el()
        .size(width, ACTIVITY_CHART_H)
        .child(
            canvas(shape.view_box(width, ACTIVITY_CHART_H))
                .size(width, ACTIVITY_CHART_H)
                .absolute(0.0, 0.0),
        )
        .child(
            text(crate::i18n::tr(locale, "activity.noRecordedActivity"))
                .font(type_::subtitle())
                .color(t.text_muted)
                .w(width)
                .align(Align::Center)
                .absolute(0.0, top + plot_h / 2.0 - 12.0),
        );
    for (fraction, label) in [(1.0, "1h"), (0.5, "30m"), (0.0, "0")] {
        let y = top + plot_h - fraction * plot_h;
        chart = chart.child(
            text(label)
                .font(TICK)
                .color(t.quiet)
                .w(ACTIVITY_CHART_LEFT - 10.0)
                .h(14.0)
                .align(Align::End)
                .absolute(0.0, y - 8.0),
        );
    }
    if let Some(start_hour) = hourly_start {
        let slot = plot_w / 24.0;
        let max_labels = ((plot_w / 44.0).floor() as usize).max(1);
        let step = if 24usize <= max_labels {
            1
        } else {
            24usize.div_ceil(max_labels).max(1)
        };
        for idx in (0..24).step_by(step) {
            let hour = (start_hour + idx as i64).rem_euclid(24);
            let x = ACTIVITY_CHART_LEFT + idx as f32 * slot;
            chart = chart.child(
                text(format!("{hour:02}"))
                    .font(TICK)
                    .color(t.quiet)
                    .w(32.0)
                    .h(16.0)
                    .align(Align::Center)
                    .absolute(x - 16.0, top + plot_h + 8.0),
            );
        }
    }
    chart
}

/// Server-driven upstream `TimelineBarChart`: each input period already has
/// canonical `cat_events` aggregated by `$category`, so unlike the fallback
/// raw-event chart no merged event can smear duration across the wrong hour.
fn hourly_barchart_width(
    events: &[Event],
    classes: &[ClassRule],
    start_hour: i64,
    locale: &str,
    width: f32,
    t: AwTheme,
) -> El {
    let width = width.max(320.0);
    let top = ACTIVITY_CHART_TOP;
    let plot_h = ACTIVITY_CHART_PLOT_H;
    let plot_w = (width - ACTIVITY_CHART_LEFT - ACTIVITY_CHART_RIGHT).max(80.0);

    // Chart.js category buckets for one day. Events are split at wall-clock
    // hour boundaries and grouped by their canonical `$category` label.
    let mut by_category: std::collections::HashMap<String, (Vec<String>, [f64; 24])> =
        std::collections::HashMap::new();
    for c in categorize_events(events, classes) {
        let mut cursor = c.event.timestamp.with_timezone(&Local);
        let end = (c.event.timestamp + c.event.duration).with_timezone(&Local);
        let key = c.path.join(" > ");
        let entry = by_category
            .entry(key)
            .or_insert_with(|| (c.path.clone(), [0.0; 24]));
        while cursor < end {
            let seconds_into_hour = cursor.minute() as i64 * 60 + cursor.second() as i64;
            let segment_end = (cursor + Duration::seconds(3600 - seconds_into_hour)).min(end);
            let idx = ((cursor.hour() as i64 - start_hour).rem_euclid(24)) as usize;
            entry.1[idx] += (segment_end - cursor).num_milliseconds() as f64 / 1000.0;
            cursor = segment_end;
        }
    }

    if by_category.is_empty() {
        return col()
            .key("activity-timeline-barchart")
            .w_full()
            .child(empty_activity_chart(width, locale, t, Some(start_hour)));
    }

    let mut series: Vec<(String, Vec<String>, [f64; 24])> = by_category
        .into_iter()
        .map(|(label, (path, hours))| (label, path, hours))
        .collect();
    series.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hour_totals = [0.0f64; 24];
    let mut legend_entries: Vec<(Vec<String>, Color, f64)> = Vec::new();
    for (_, path, hours) in &series {
        let total = hours.iter().sum::<f64>();
        let color = crate::theme::ledger_category_fill(
            color_for_category(classes, path, t.uncategorized),
            &t,
        );
        legend_entries.push((path.clone(), color, total));
        for (hour, seconds) in hours.iter().enumerate() {
            hour_totals[hour] += seconds;
        }
    }

    let axis_step = 1800.0;
    let horizontal_lines = 2usize;
    let grid = t.border_light;
    let axis = t.border;
    let mut shape = Shape::new();
    let slot = plot_w / 24.0;
    let hour_labels = (0..24)
        .map(|idx| format!("{:02}", (start_hour + idx as i64).rem_euclid(24)))
        .collect::<Vec<_>>();
    let max_hour_label_w = hour_labels
        .iter()
        .map(|label| tick_text_width(label))
        .fold(0.0f32, f32::max);
    let label_w = (max_hour_label_w + 8.0).max(20.0);
    let max_labels = ((plot_w / (label_w + 12.0)).floor() as usize).max(1);
    let label_step = if 24usize <= max_labels {
        1
    } else {
        24usize.div_ceil(max_labels).max(1)
    };
    for i in 0..=horizontal_lines {
        let y = (top + plot_h - plot_h * i as f32 / horizontal_lines as f32).round();
        shape = shape.line(
            [ACTIVITY_CHART_LEFT, y],
            [ACTIVITY_CHART_LEFT + plot_w, y],
            1.0,
            LineCap::Butt,
            if i == 0 { axis } else { grid },
        );
    }
    for idx in (0..24).step_by(label_step) {
        let x = (ACTIVITY_CHART_LEFT + idx as f32 * slot).round();
        shape = shape.line([x, top], [x, top + plot_h], 1.0, LineCap::Butt, grid);
    }

    // Stacked datasets in upstream's alphabetical label order. Overfull hour
    // buckets are proportionally clamped to one hour (`clampStackedHours`).
    let mut stacked = [0.0f32; 24];
    let bar_w = (slot * 0.58).clamp(2.0, 26.0);
    for (_, path, hours) in &series {
        let color = crate::theme::ledger_category_fill(
            color_for_category(classes, path, t.uncategorized),
            &t,
        );
        for hour in 0..24 {
            let seconds = hours[hour];
            if seconds <= 0.0 {
                continue;
            }
            let clamp_scale = if hour_totals[hour] > 3600.0 {
                3600.0 / hour_totals[hour]
            } else {
                1.0
            };
            let h = ((seconds * clamp_scale / 3600.0).min(1.0) * plot_h as f64) as f32;
            let x = ACTIVITY_CHART_LEFT + hour as f32 * slot + (slot - bar_w) * 0.5;
            let y = top + plot_h - stacked[hour] - h;
            shape = shape.rect([x, y, bar_w, h], color);
            stacked[hour] += h;
        }
    }
    let active_hours = hour_totals.iter().filter(|&&total| total > 0.0).count();
    let show_values = active_hours <= 8 && (slot >= 34.0 || active_hours <= 3);

    let mut chart = el().size(width, ACTIVITY_CHART_H).child(
        canvas(shape.view_box(width, ACTIVITY_CHART_H))
            .size(width, ACTIVITY_CHART_H)
            .absolute(0.0, 0.0),
    );
    for i in 0..=horizontal_lines {
        let seconds = axis_step * i as f64;
        let y = (top + plot_h - plot_h * i as f32 / horizontal_lines as f32).round();
        chart = chart.child(
            text(activity_axis_label(seconds))
                .font(TICK)
                .color(t.quiet)
                .w(ACTIVITY_CHART_LEFT - 10.0)
                .h(14.0)
                .align(Align::End)
                .absolute(0.0, y - 8.0),
        );
    }
    for idx in (0..24).step_by(label_step) {
        let x = ACTIVITY_CHART_LEFT + idx as f32 * slot;
        chart = chart.child(
            text(hour_labels[idx].clone())
                .font(TICK)
                .color(t.quiet)
                .w(label_w)
                .h(16.0)
                .align(Align::Center)
                .absolute(x - label_w / 2.0, top + plot_h + 8.0),
        );
    }
    if show_values {
        for hour in 0..24 {
            if stacked[hour] <= 0.0 {
                continue;
            }
            let center = ACTIVITY_CHART_LEFT + (hour as f32 + 0.5) * slot;
            let label_w = if active_hours <= 3 {
                60.0
            } else {
                (slot * 0.96).clamp(30.0, 92.0)
            };
            chart = chart.child(
                text(crate::model::format_duration_compact(
                    hour_totals[hour],
                    locale,
                ))
                .font(type_::label())
                .color(t.text)
                .w(label_w)
                .align(Align::Center)
                .absolute(
                    center - label_w / 2.0,
                    (top + plot_h - stacked[hour] - 19.0).max(0.0),
                ),
            );
        }
    }
    col()
        .key("activity-timeline-barchart")
        .w_full()
        .gap(6.0)
        .child(chart)
        .child(activity_chart_legend(&legend_entries, locale, t))
}

fn keyed_usage(events: &[Event], keyfn: impl Fn(&Event) -> Option<String>) -> Vec<Usage> {
    let mut totals: std::collections::HashMap<String, (f64, usize)> =
        std::collections::HashMap::new();
    for event in events {
        if let Some(key) = keyfn(event) {
            let entry = totals.entry(key).or_default();
            entry.0 += event_seconds(event);
            entry.1 += 1;
        }
    }
    let mut usage = totals
        .into_iter()
        .map(|(key, (seconds, events))| Usage {
            key,
            seconds,
            events,
        })
        .collect::<Vec<_>>();
    usage.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    usage
}

fn category_period_barchart_width(
    core: &CoreData,
    classes: &[ClassRule],
    locale: &str,
    width: f32,
    t: AwTheme,
) -> El {
    let width = width.max(320.0);
    let top = ACTIVITY_CHART_TOP;
    let plot_h = ACTIVITY_CHART_PLOT_H;
    let plot_w = (width - ACTIVITY_CHART_LEFT - ACTIVITY_CHART_RIGHT).max(80.0);

    let periods = &core.category_by_period;
    let bucket_count = periods.len();
    let mut by_category: std::collections::HashMap<String, (Vec<String>, Vec<f64>)> =
        std::collections::HashMap::new();
    for (index, period) in periods.iter().enumerate() {
        for event in &period.events {
            let path = category_path_from_event(event);
            let key = if path.is_empty() {
                "Uncategorized".to_string()
            } else {
                path.join(" > ")
            };
            let entry = by_category
                .entry(key)
                .or_insert_with(|| (path.clone(), vec![0.0; bucket_count]));
            entry.1[index] += event_seconds(event);
        }
    }
    if by_category.is_empty() || bucket_count == 0 {
        return col()
            .key("activity-timeline-barchart")
            .w_full()
            .child(empty_activity_chart(width, locale, t, None));
    }

    let mut series = by_category.into_iter().collect::<Vec<_>>();
    series.sort_by(|a, b| a.0.cmp(&b.0));
    let mut bucket_totals = vec![0.0f64; bucket_count];
    let mut legend_entries: Vec<(Vec<String>, Color, f64)> = Vec::new();
    for (_, (path, values)) in &series {
        let total = values.iter().sum::<f64>();
        let color = crate::theme::ledger_category_fill(
            color_for_category(classes, path, t.uncategorized),
            &t,
        );
        legend_entries.push((path.clone(), color, total));
        for (index, seconds) in values.iter().enumerate() {
            bucket_totals[index] += seconds;
        }
    }
    let first_span = if periods.len() > 1 {
        periods[1].start - periods[0].start
    } else {
        periods[0].end - periods[0].start
    };
    let hourly = first_span <= Duration::hours(2);
    let monthly = first_span >= Duration::days(27);
    let max_bucket = bucket_totals.iter().copied().fold(0.0, f64::max);
    let (axis_max, axis_step) = if hourly {
        (3600.0, 1800.0)
    } else {
        nice_activity_axis(max_bucket)
    };
    let horizontal_lines = (axis_max / axis_step).round().max(1.0) as usize;

    let grid = t.border_light;
    let axis = t.border;
    let mut shape = Shape::new();
    let slot = plot_w / bucket_count.max(1) as f32;
    let weekdays = crate::pages::event_editor_datetime::localized_weekday_names(locale);
    let labels = periods
        .iter()
        .map(|period| {
            let local = period.start.with_timezone(&Local);
            let date = local.date_naive();
            if hourly {
                format!("{:02}", local.hour())
            } else if monthly {
                crate::pages::event_editor_datetime::localized_short_month_name(date, locale)
            } else if core.period_length == "week" {
                weekdays
                    .get(local.weekday().num_days_from_monday() as usize)
                    .cloned()
                    .unwrap_or_else(|| local.format("%a").to_string())
            } else if core.period_length == "month" {
                local.day().to_string()
            } else {
                crate::pages::event_editor_datetime::localized_short_date(date, locale)
            }
        })
        .collect::<Vec<_>>();
    let max_label_w = labels
        .iter()
        .map(|label| tick_text_width(label))
        .fold(0.0f32, f32::max);
    let label_spacing = (max_label_w + 14.0).max(if hourly { 34.0 } else { 46.0 });
    let max_labels = ((plot_w / label_spacing).floor() as usize).max(1);
    let label_step = if bucket_count <= max_labels {
        1
    } else {
        bucket_count.div_ceil(max_labels).max(1)
    };
    let labeled_indices: Vec<usize> = if hourly {
        (0..bucket_count).step_by(label_step).collect()
    } else {
        let mut indices: Vec<usize> = (0..bucket_count).rev().step_by(label_step).collect();
        indices.reverse();
        indices
    };
    for i in 0..=horizontal_lines {
        let y = (top + plot_h - plot_h * i as f32 / horizontal_lines as f32).round();
        shape = shape.line(
            [ACTIVITY_CHART_LEFT, y],
            [ACTIVITY_CHART_LEFT + plot_w, y],
            1.0,
            LineCap::Butt,
            if i == 0 { axis } else { grid },
        );
    }
    for &index in &labeled_indices {
        let x = if hourly {
            (ACTIVITY_CHART_LEFT + index as f32 * slot).round()
        } else {
            (ACTIVITY_CHART_LEFT + (index as f32 + 0.5) * slot).round()
        };
        shape = shape.line([x, top], [x, top + plot_h], 1.0, LineCap::Butt, grid);
    }

    let mut stacked = vec![0.0f32; bucket_count];
    let bar_w = (slot * 0.58).clamp(2.0, 36.0);
    for (index, total) in bucket_totals.iter().enumerate() {
        if *total <= 0.0 {
            let x = ACTIVITY_CHART_LEFT + index as f32 * slot + (slot - bar_w) * 0.5;
            shape = shape.rect([x, top + plot_h - 2.0, bar_w, 2.0], t.quiet.alpha(0.42));
        }
    }
    for (_, (path, values)) in &series {
        let color = crate::theme::ledger_category_fill(
            color_for_category(classes, path, t.uncategorized),
            &t,
        );
        for (index, seconds) in values.iter().copied().enumerate() {
            if seconds <= 0.0 {
                continue;
            }
            let h = ((seconds / axis_max).min(1.0) * plot_h as f64) as f32;
            let x = ACTIVITY_CHART_LEFT + index as f32 * slot + (slot - bar_w) * 0.5;
            let y = top + plot_h - stacked[index] - h;
            shape = shape.fill(rect(x, y, bar_w, h), color);
            stacked[index] += h;
        }
    }

    let mut chart = el().size(width, ACTIVITY_CHART_H).child(
        canvas(shape.view_box(width, ACTIVITY_CHART_H))
            .size(width, ACTIVITY_CHART_H)
            .absolute(0.0, 0.0),
    );
    for i in 0..=horizontal_lines {
        let seconds = axis_step * i as f64;
        let y = (top + plot_h - plot_h * i as f32 / horizontal_lines as f32).round();
        chart = chart.child(
            text(activity_axis_label(seconds))
                .font(TICK)
                .color(t.quiet)
                .w(ACTIVITY_CHART_LEFT - 10.0)
                .h(14.0)
                .align(Align::End)
                .absolute(0.0, y - 8.0),
        );
    }
    let label_w = (max_label_w + 4.0).max(if hourly { 24.0 } else { 28.0 });
    for &index in &labeled_indices {
        let center = if hourly {
            ACTIVITY_CHART_LEFT + index as f32 * slot
        } else {
            ACTIVITY_CHART_LEFT + (index as f32 + 0.5) * slot
        };
        chart = chart.child(
            text(labels[index].clone())
                .font(TICK)
                .color(t.quiet)
                .w(label_w)
                .h(16.0)
                .align(Align::Center)
                .absolute(center - label_w / 2.0, top + plot_h + 8.0),
        );
    }
    let active_buckets = bucket_totals.iter().filter(|&&total| total > 0.0).count();
    let show_values = active_buckets <= 8 && (slot >= 34.0 || active_buckets <= 3);
    if show_values {
        for (index, total) in bucket_totals.iter().copied().enumerate() {
            if total <= 0.0 {
                continue;
            }
            let center = ACTIVITY_CHART_LEFT + (index as f32 + 0.5) * slot;
            let label_w = if active_buckets <= 3 {
                60.0
            } else {
                (slot * 0.96).clamp(30.0, 92.0)
            };
            chart = chart.child(
                text(crate::model::format_duration_compact(total, locale))
                    .font(type_::label())
                    .color(t.text)
                    .w(label_w)
                    .align(Align::Center)
                    .absolute(
                        center - label_w / 2.0,
                        (top + plot_h - stacked[index] - 19.0).max(0.0),
                    ),
            );
        }
    }
    col()
        .key("activity-timeline-barchart")
        .w_full()
        .gap(6.0)
        .child(chart)
        .child(activity_chart_legend(&legend_entries, locale, t))
}

/// The 31-period `aw-periodusage` strip. The centre period is the selected
/// day; in the deterministic fixture it is also the only period with usage,
/// so the neighbouring periods collapse to the dark one-pixel strokes seen in
/// upstream's SVG just below the strip.
fn period_usage_ruler(core: &CoreData, locale: &str, t: AwTheme) -> El {
    const W: f32 = 1088.0;
    const H: f32 = 36.0;
    let mut shape = Shape::new();
    let periods = &core.active_history;
    let mut today_x = None;
    let mut click_targets = Vec::new();
    if !periods.is_empty() {
        let usage_times = periods
            .iter()
            .map(|period| {
                period
                    .events
                    .iter()
                    .filter(|event| data_string(event, "status") == Some("not-afk"))
                    .map(event_seconds)
                    .sum::<f64>()
            })
            .collect::<Vec<_>>();
        let longest = usage_times
            .iter()
            .copied()
            .fold(0.0f64, f64::max)
            .max(0.00000000001);
        let count = periods.len() as f32;
        let padding_pct = 0.26 * (100.0 / count);
        let width_pct = 100.0 / count - padding_pct;
        let center = periods.len() / 2;
        let now = crate::clock::now_utc();
        // Leave a small right gutter so the Today caption never sits on top of
        // the latest usage bar at narrow widths.
        let plot_w = W - 72.0;
        for (index, (period, usage_time)) in periods.iter().zip(usage_times.iter()).enumerate() {
            let usage_time = *usage_time;
            let x_pct = index as f32 * padding_pct + index as f32 * width_pct + 0.25 * width_pct;
            let x = x_pct / 100.0 * plot_w;
            let bar_w = (width_pct / 100.0 * plot_w).max(1.0);
            click_targets.push((
                x,
                bar_w,
                period
                    .start
                    .with_timezone(&Local)
                    .format("%Y-%m-%d")
                    .to_string(),
            ));
            let bar_h = if usage_time > 0.0 {
                4.0 + (H - 8.0) * (usage_time / longest).clamp(0.0, 1.0) as f32
            } else {
                2.0
            };
            let y = H - bar_h;
            let color = if index == center {
                t.primary
            } else if usage_time > 0.0 {
                t.text_muted
            } else {
                t.border_light
            };
            let bar_points = rounded_rect_points(x, y, bar_w, bar_h, 1.5);
            shape = shape.fill(bar_points, color);
            if now >= period.start && now < period.end {
                today_x = Some(x + bar_w * 0.5);
                let center_x = x + bar_w * 0.5;
                let mut dash_y = 0.0;
                while dash_y < H {
                    shape = shape.line(
                        [center_x, dash_y],
                        [center_x, (dash_y + 2.0).min(H)],
                        1.3,
                        LineCap::Butt,
                        t.quiet,
                    );
                    dash_y += 4.0;
                }
            }
        }
    }
    let mut root = el()
        .key("activity-periodusage")
        .w_full()
        .h(H)
        .mt(8.0)
        .radius(2.0)
        .clip_rounded(2.0)
        .fill(t.surface_muted)
        .child(canvas(shape.view_box(W, H)).w_full().h(H));
    let ruler_period_length = core.period_length.clone();
    for (index, (x, bar_w, date)) in click_targets.into_iter().enumerate() {
        let ruler_period_length = ruler_period_length.clone();
        let date_label = date.clone();
        let label = crate::i18n::interpolate(
            crate::i18n::tr(locale, "activity.openPeriod"),
            &[("date", date_label.as_str())],
        );
        root = root.child(
            el().key(format!("activity-periodusage-hit-{index}"))
                .role("button")
                .label(label)
                .focusable(true)
                .press_on_return()
                .focus_ring(2.0, 2.0, t.primary)
                .cursor(Cursor::Pointer)
                .fill(Color::TRANSPARENT)
                .absolute_frac(x / W, 0.0)
                .w_frac(bar_w / W)
                .h(H)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    let mut selected = date.clone();
                    if let Some(parsed) = parse_date(&selected) {
                        let trailing_days = match ruler_period_length.as_str() {
                            "last7d" => 6,
                            "last30d" => 29,
                            _ => 0,
                        };
                        selected = (parsed + Duration::days(trailing_days))
                            .format("%Y-%m-%d")
                            .to_string();
                    }
                    if let Route::Activity {
                        date: route_date, ..
                    } = &mut s.route
                    {
                        *route_date = Some(selected);
                        s.force_refresh = true;
                    }
                }),
        );
    }
    if periods.is_empty() {
        root = root.child(
            text(crate::i18n::tr(
                locale,
                if core.active_history_loaded {
                    "visualizations.noData"
                } else {
                    "common.loading"
                },
            ))
            .font(type_::label())
            .color(t.text_muted)
            .absolute(14.0, 10.0),
        );
    } else if today_x.is_some() {
        root = root.child(
            row()
                .key("activity-periodusage-today")
                .absolute(0.0, 10.0)
                .left_frac(0.94)
                .w_frac(0.06)
                .h(16.0)
                .center_y()
                .justify_end()
                .gap(4.0)
                .child(el().size(5.0, 5.0).radius(3.0).fill(t.quiet))
                .child(
                    text(crate::i18n::tr(locale, "common.today"))
                        .font(type_::micro())
                        .color(t.quiet),
                ),
        );
    }
    root
}

fn activity_prefs() -> Prefs {
    Prefs::open("net.activitywatch.rune")
}

fn multidevice_note_dismissed() -> bool {
    activity_prefs()
        .get::<bool>("aw-multidevice-note-dismissed")
        .unwrap_or(false)
}

fn device_color(index: usize) -> Color {
    const TABLEAU10: [(u8, u8, u8); 10] = [
        (78, 121, 167),
        (242, 142, 44),
        (225, 87, 89),
        (118, 183, 178),
        (89, 161, 79),
        (237, 201, 73),
        (175, 122, 161),
        (255, 157, 167),
        (156, 117, 95),
        (186, 176, 171),
    ];
    let (r, g, b) = TABLEAU10[index % TABLEAU10.len()];
    crate::theme::rgb(r, g, b)
}

fn set_activity_host(encoded_host: String) -> impl Fn(&mut AppState, &mut Tx) {
    move |s: &mut AppState, _tx: &mut Tx| {
        if let Route::Activity { host, .. } = &mut s.route {
            *host = encoded_host.clone();
        }
        s.pages.activity.host_selector_open = false;
        s.force_refresh = true;
    }
}

fn uncategorized_builder_route() -> Route {
    Route::Settings {
        group: crate::routes::SettingsGroup::Categorization,
        builder_open: true,
    }
}

fn disable_uncategorized_notification(s: &mut AppState) {
    let mut data = s
        .core_ready()
        .and_then(|core| core.settings.get("uncategorizedNotificationData"))
        .cloned()
        .filter(|value| value.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    data["isEnabled"] = serde_json::Value::Bool(false);
    if let Ok(client) = crate::api::client_for(&s.server_url) {
        let _ = client.set_setting("uncategorizedNotificationData", &data);
    }
    if let Load::Ready(core) = &mut s.core {
        core.settings
            .as_object_mut()
            .map(|settings| settings.insert("uncategorizedNotificationData".into(), data));
    }
}

fn canonical_hostname(host: &str) -> String {
    let lower = host.to_lowercase();
    let without_dot = lower.strip_suffix('.').unwrap_or(&lower);
    without_dot
        .strip_suffix(".local")
        .unwrap_or(without_dot)
        .to_string()
}

/// Port of upstream `activityDiagnostic`: explain empty single-device desktop
/// views in terms of the exact watcher buckets/hostname pairs, instead of
/// leaving a page of empty visualizations.
fn activity_diagnostic(
    locale: &str,
    host: &str,
    buckets: &HashMap<String, Bucket>,
    is_multidevice: bool,
    is_mobile: bool,
    raw_window_duration: f64,
) -> Option<String> {
    if is_multidevice || is_mobile {
        return None;
    }
    let exact_host = |bucket: &&Bucket| bucket.hostname == host;
    let same_device =
        |bucket: &&Bucket| canonical_hostname(&bucket.hostname) == canonical_hostname(host);
    let windows = buckets
        .values()
        .filter(|bucket| bucket._type == "currentwindow" && same_device(bucket))
        .collect::<Vec<_>>();
    let has_exact_window = windows.iter().any(|bucket| exact_host(bucket));
    let has_window_activity = raw_window_duration > 0.0;
    if windows.is_empty() {
        return Some(crate::i18n::interpolate(
            crate::i18n::tr(locale, "activity.diagnosticMissingWindow"),
            &[("host", host)],
        ));
    }
    let afks = buckets
        .values()
        .filter(|bucket| bucket._type == "afkstatus" && same_device(bucket))
        .collect::<Vec<_>>();
    let has_afk = afks.iter().any(|bucket| exact_host(bucket));
    let mut afk_hosts = afks
        .iter()
        .map(|bucket| bucket.hostname.clone())
        .collect::<Vec<_>>();
    afk_hosts.sort();
    afk_hosts.dedup();
    let paired_windows = windows
        .iter()
        .filter(|bucket| bucket.hostname != host && afk_hosts.contains(&bucket.hostname))
        .copied()
        .collect::<Vec<_>>();
    if !has_exact_window || !has_afk {
        let mut window_hosts = windows
            .iter()
            .map(|bucket| bucket.hostname.clone())
            .collect::<Vec<_>>();
        window_hosts.sort();
        window_hosts.dedup();
        if !paired_windows.is_empty() {
            let ids = paired_windows
                .iter()
                .map(|bucket| bucket.id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Some(crate::i18n::interpolate(
                crate::i18n::tr(locale, "activity.diagnosticAmbiguousWindow"),
                &[("host", host), ("buckets", &ids)],
            ));
        }
        if afks.is_empty() {
            let missing_host = if has_exact_window {
                host.to_string()
            } else {
                window_hosts.join(", ")
            };
            return Some(crate::i18n::interpolate(
                crate::i18n::tr(locale, "activity.diagnosticMissingAfk"),
                &[("host", &missing_host)],
            ));
        }
        return Some(crate::i18n::interpolate(
            crate::i18n::tr(locale, "activity.diagnosticMismatchedHostnames"),
            &[
                ("host", host),
                ("windowHosts", &window_hosts.join(", ")),
                ("afkHosts", &afk_hosts.join(", ")),
            ],
        ));
    }
    if !paired_windows.is_empty() && !has_window_activity {
        let mut ids = windows
            .iter()
            .filter(|bucket| {
                bucket.hostname == host
                    || paired_windows.iter().any(|paired| paired.id == bucket.id)
            })
            .map(|bucket| bucket.id.as_str())
            .collect::<Vec<_>>();
        ids.sort();
        return Some(crate::i18n::interpolate(
            crate::i18n::tr(locale, "activity.diagnosticAmbiguousWindow"),
            &[("host", host), ("buckets", &ids.join(", "))],
        ));
    }
    if !has_window_activity {
        return Some(crate::i18n::tr(locale, "activity.diagnosticNoWindowEvents").to_string());
    }
    None
}

/// Window-level Activity view/editor dialogs.
pub fn modal_overlay(s: &AppState, t: AwTheme) -> Option<El> {
    let locale = crate::effective_locale(s);
    let state = &s.pages.activity;
    if !state.new_view_open && !state.custom_vis_open && !state.confirm_remove {
        return None;
    }
    let mut root = col()
        .key("activity-modal-root")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    if state.new_view_open {
        root = root.child(vis::modal_overlay(
            "new-view-modal",
            vis::new_view_panel(state, &locale, t),
            t,
        ));
    }
    if state.confirm_remove {
        let requested_view_id = match &s.route {
            Route::Activity { view_id, .. } => view_id.clone(),
            _ => None,
        };
        if let views::ViewResolution::Found(index) =
            views::resolve_view(&state.views, requested_view_id.as_deref())
        {
            root = root.child(vis::remove_view_modal(&state.views[index], &locale, t));
        }
    }
    if state.custom_vis_open {
        if let Some(core) = core_or_empty(s) {
            let requested_view_id = match &s.route {
                Route::Activity { view_id, .. } => view_id.clone(),
                _ => None,
            };
            let display_views = vis::effective_views(state, core);
            if let views::ViewResolution::Found(index) =
                views::resolve_view(&display_views, requested_view_id.as_deref())
            {
                root = root.child(vis::modal_overlay(
                    "custom-vis-modal",
                    vis::custom_vis_panel(state, &display_views[index].id, &locale, t),
                    t,
                ));
            }
        }
    }
    Some(root)
}

pub(crate) fn route_category_to_filter(category: &str) -> String {
    category.split('>').collect::<Vec<_>>().join(" > ")
}

pub(crate) fn filter_category_to_route(filter: &str) -> String {
    filter.split(" > ").collect::<Vec<_>>().join(">")
}

/// Activity's category filter is route state upstream: the select writes the
/// browser-style `a>b` query parameter and the route change triggers refresh.
pub(crate) fn set_category_filter(s: &mut AppState, filter: Option<String>) {
    s.pages.activity.filter_category = filter.clone();
    if let Route::Activity { category, .. } = &mut s.route {
        *category = filter.as_deref().map(filter_category_to_route);
    }
    s.force_refresh = true;
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let (host, date, period, requested_view_id) = match &s.route {
        Route::Activity {
            host,
            date,
            period_length,
            view_id,
            ..
        } => (
            host.clone(),
            date.clone(),
            period_length.clone().unwrap_or_else(|| "day".into()),
            view_id.clone(),
        ),
        _ => ("unknown".into(), None, "day".into(), None),
    };
    let start_of_day = core_or_empty(s)
        .and_then(|core| core.settings.get("startOfDay"))
        .and_then(|value| value.as_str())
        .unwrap_or("04:00");
    let today = crate::model::today_with_offset(start_of_day)
        .format("%Y-%m-%d")
        .to_string();
    let date = date.unwrap_or_else(|| today.clone());
    let Some(core) = core_or_empty(s) else {
        let loading_detail = parse_date(&date)
            .map(|parsed| crate::pages::event_editor_datetime::localized_long_date(parsed, &locale))
            .unwrap_or_else(|| date.clone());
        let page =
            page_card("page-activity", t).child(activity_heading(&locale, loading_detail, el(), t));
        return match &s.core {
            Load::Error(error) => page.child(
                row()
                    .w_full()
                    .mt(10.0)
                    .px(12.0)
                    .py(8.0)
                    .radius(4.0)
                    .fill(t.danger.alpha(0.10))
                    .border_sides([0.0, 0.0, 0.0, 3.0], t.danger)
                    .child(
                        text(crate::i18n::interpolate(
                            crate::i18n::tr(&locale, "activity.loadError"),
                            &[("error", error.as_str())],
                        ))
                        .font(type_::body())
                        .color(t.danger),
                    ),
            ),
            _ => page.child(
                text(crate::i18n::tr(&locale, "common.loading"))
                    .font(type_::body())
                    .color(t.text_muted)
                    .mt(14.0),
            ),
        };
    };

    let all_known_hosts = sorted_hosts(&core.buckets, &core.hostname);
    let host_selection = parse_host_param(&host, &all_known_hosts);
    let include_fakedata = host_selection
        .hosts
        .iter()
        .any(|host| host.starts_with("fakedata"));
    let mut selectable_hosts =
        eligible_multidevice_hosts(&all_known_hosts, &core.buckets, include_fakedata);
    let is_multidevice = is_multi_host_selection(&host_selection);
    if !is_multidevice {
        for selected in &host_selection.hosts {
            if !selectable_hosts.contains(selected) {
                selectable_hosts.push(selected.clone());
            }
        }
    }
    let selected_hosts = resolve_host_selection(&host_selection, &selectable_hosts);
    let unavailable_hosts = if is_multidevice {
        host_selection
            .hosts
            .iter()
            .filter(|host| !selectable_hosts.contains(*host))
            .cloned()
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let host_label = if host_selection.all {
        crate::i18n::interpolate(
            crate::i18n::tr(&locale, "activity.allDevicesCount"),
            &[("count", &selected_hosts.len().to_string())],
        )
    } else {
        host_selection.hosts.join(", ")
    };
    let host_durations = core
        .activity_query
        .pointer("/window/host_durations")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some((
                        item.get("host")?.as_str()?.to_string(),
                        item.get("duration")?.as_f64()?,
                        item.get("overlap")?.as_f64()?,
                    ))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let diagnostic_host = host_selection
        .hosts
        .first()
        .cloned()
        .unwrap_or_else(|| host.clone());
    let raw_window_duration = if is_multidevice {
        0.0
    } else {
        core.window_events_for(&diagnostic_host)
            .iter()
            .map(event_seconds)
            .sum()
    };
    let diagnostic = activity_diagnostic(
        &locale,
        &diagnostic_host,
        &core.buckets,
        is_multidevice,
        core.availability.android,
        raw_window_duration,
    );

    let state = &s.pages.activity;
    let local_window_events = events_filtered(core, state, &host);
    let canonical_app_events = query_events(core, "window", "app_events");
    let canonical_app_cat_events = query_events(core, "window", "app_cat_events");
    let canonical_title_events = query_events(core, "window", "title_events");
    let canonical_cat_events = query_events(core, "window", "cat_events");
    // A successful canonical query is authoritative even when every result
    // array is empty (for example a category filter that matches nothing).
    // Only a missing/failed window section uses the raw-event fallback.
    let use_canonical = core.activity_query.get("window").is_some();
    let window_events = local_window_events;
    let category_events = if use_canonical {
        canonical_cat_events.clone()
    } else {
        window_events.clone()
    };
    let classes = load_classes(&core.settings);
    let start_hour = core
        .settings
        .get("startOfDay")
        .and_then(|v| v.as_str())
        .and_then(|v| v.split(':').next())
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(4);
    let categorized = categorize_events(&category_events, &classes);
    let key_categorized = if use_canonical {
        categorize_events(&canonical_app_cat_events, &classes)
    } else {
        categorize_events(&category_events, &classes)
    };

    let app_usage = if use_canonical {
        sum_durations_by_key(&canonical_app_events, "app")
    } else {
        sum_durations_by_key(&window_events, "app")
    };
    let title_usage = if use_canonical {
        sum_durations_by_key(&canonical_title_events, "title")
    } else {
        sum_durations_by_key(&window_events, "title")
    };

    // Top categories: durations grouped by full category path.
    let mut cat_totals: std::collections::HashMap<String, (f64, Vec<String>)> =
        std::collections::HashMap::new();
    for c in &categorized {
        let key = c.path.join(" > ");
        let entry = cat_totals
            .entry(key)
            .or_insert_with(|| (0.0, c.path.clone()));
        entry.0 += c.seconds;
    }
    let mut category_usage: Vec<(Usage, Vec<String>)> = cat_totals
        .into_iter()
        .map(|(key, (seconds, path))| {
            (
                Usage {
                    key,
                    seconds,
                    events: 0,
                },
                path,
            )
        })
        .collect();
    category_usage.sort_by(|a, b| b.0.seconds.total_cmp(&a.0.seconds));

    // Optional category filter (upstream `filter_category` query param).
    let active_seconds = query_duration(core, "window", "duration")
        .unwrap_or_else(|| window_events.iter().map(event_seconds).sum::<f64>());
    let uncategorized_seconds = category_usage
        .iter()
        .find(|(_, path)| path.len() == 1 && path[0] == "Uncategorized")
        .map(|(usage, _)| usage.seconds)
        .unwrap_or(0.0);
    let categorized_total = category_usage
        .iter()
        .map(|(usage, _)| usage.seconds)
        .sum::<f64>();
    let notification_cfg = core.settings.get("uncategorizedNotificationData");
    let notification_enabled = notification_cfg
        .and_then(|cfg| cfg.get("isEnabled"))
        .and_then(|value| value.as_bool())
        .unwrap_or(true);
    let notification_min_total = notification_cfg
        .and_then(|cfg| cfg.get("minTotalSeconds"))
        .and_then(|value| value.as_f64())
        .unwrap_or(3600.0);
    let notification_min_ratio = notification_cfg
        .and_then(|cfg| cfg.get("minRatio"))
        .and_then(|value| value.as_f64())
        .unwrap_or(0.3);

    let cat_nodes = build_tree(&categorized);
    let state = &s.pages.activity;
    let display_views = vis::effective_views(state, core);
    let view_resolution = views::resolve_view(&display_views, requested_view_id.as_deref());
    let current_view_index = match view_resolution {
        views::ViewResolution::Found(index) => Some(index),
        _ => None,
    };
    let current_view_id = current_view_index.map(|index| display_views[index].id.clone());

    let start_of_week = core
        .settings
        .get("startOfWeek")
        .and_then(|value| value.as_str())
        .unwrap_or("Monday");
    // Upstream `filters_set`: a category filter counts as one and switching
    // AFK filtering off counts as another. AFK exclusion is on by default.
    let filters_set = usize::from(state.filter_category.is_some()) + usize::from(!state.filter_afk);

    let next_disabled = next_navigation_is_future(&date, &period, start_of_week, start_of_day);
    let invalid_range = invalid_period_date(&date, &period);

    let mut header_controls = row().center_y().gap(8.0).flex_wrap();
    if selectable_hosts.len() > 1 || is_multidevice {
        let device_icon = if is_multidevice {
            &LAYER_GROUP_ICON
        } else {
            &DESKTOP_ICON
        };
        header_controls = header_controls.child(
            ui::pressable("host-selector", "Select devices")
                .h(32.0)
                .px(9.0)
                .center_y()
                .gap(6.0)
                .radius(crate::ui::RADIUS_CONTROL)
                .fill(t.surface)
                .border(1.0, t.border)
                .hover_fill(t.surface_muted)
                .press_fill(t.recess)
                .focus_ring(2.0, 2.0, t.primary)
                .child(icon(device_icon, 13.0).color(t.text_muted))
                .child(
                    text(host_label.clone())
                        .font(type_::control())
                        .color(t.text),
                )
                .child(icon(&crate::ui::icons::CHEVRON_DOWN, 12.0).color(t.quiet))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.host_selector_open = !s.pages.activity.host_selector_open;
                }),
        );
    }
    if is_multidevice && host_durations.len() > 1 {
        const BAR_W: f32 = 150.0;
        const BAR_H: f32 = 9.0;
        let total = host_durations
            .iter()
            .map(|(_, duration, _)| *duration)
            .sum::<f64>()
            .max(1.0);
        let mut x = 0.0f32;
        let mut shape = Shape::new();
        for (index, (_, duration, _)) in host_durations.iter().enumerate() {
            let width = if index + 1 == host_durations.len() {
                BAR_W - x
            } else {
                BAR_W * (*duration / total) as f32
            };
            shape = shape.fill(rect(x, 0.0, width.max(0.0), BAR_H), device_color(index));
            x += width.max(0.0);
        }
        header_controls = header_controls.child(
            ui::pressable("device-breakdown-toggle", "Show per-device active time")
                .h(32.0)
                .px(9.0)
                .center_y()
                .gap(6.0)
                .radius(crate::ui::RADIUS_CONTROL)
                .fill(t.surface)
                .border(1.0, t.border)
                .hover_fill(t.surface_muted)
                .press_fill(t.recess)
                .focus_ring(2.0, 2.0, t.primary)
                .child(
                    el().size(BAR_W, BAR_H)
                        .radius(3.2)
                        .clip_rounded(3.2)
                        .fill(t.surface_muted)
                        .child(canvas(shape.view_box(BAR_W, BAR_H)).size(BAR_W, BAR_H)),
                )
                .child(
                    text(if state.device_breakdown_open {
                        "▾"
                    } else {
                        "›"
                    })
                    .font(type_::label())
                    .color(t.text_muted),
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.device_breakdown_open =
                        !s.pages.activity.device_breakdown_open;
                }),
        );
    }
    let host_context = if host_selection.all {
        host_label.clone()
    } else if host_selection.hosts.len() > 1 {
        crate::i18n::interpolate(
            crate::i18n::tr(&locale, "activity.trackedHosts"),
            &[("hosts", host_label.as_str())],
        )
    } else {
        crate::i18n::interpolate(
            crate::i18n::tr(&locale, "activity.trackedHost"),
            &[("host", host_label.as_str())],
        )
    };
    let mut root = page_card("page-activity", t)
        .gap(0.0)
        .child(activity_heading(
            &locale,
            host_context.as_str(),
            header_controls,
            t,
        ));

    if state.host_selector_open && (selectable_hosts.len() > 1 || is_multidevice) {
        let mut menu = col()
            .key("activity-host-menu")
            .w(310.0)
            .mt(2.0)
            .radius(4.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .py(5.0);
        menu = menu.child(
            el().key("host-selector-all")
                .role("button")
                .label(crate::i18n::tr(&locale, "activity.allDevices"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .h(30.0)
                .w_full()
                .px(12.0)
                .center_y()
                .fill(if host_selection.all {
                    t.primary
                } else {
                    t.surface
                })
                .hover_fill(if host_selection.all {
                    t.primary
                } else {
                    t.surface_muted
                })
                .child({
                    let color = if host_selection.all {
                        t.on_selection
                    } else {
                        t.text
                    };
                    row()
                        .center_y()
                        .gap(5.0)
                        .child(icon(&LAYER_GROUP_ICON, 11.0).color(color))
                        .child(
                            text(crate::i18n::tr(&locale, "activity.allDevices"))
                                .font(type_::label())
                                .color(color),
                        )
                })
                .on_press(set_activity_host(ALL_DEVICES.to_string())),
        );
        for device in selectable_hosts.clone() {
            let checked = selected_hosts.contains(&device);
            let only_device = device.clone();
            let toggle_device = device.clone();
            let selection_for_toggle = host_selection.clone();
            let eligible_for_toggle = selectable_hosts.clone();
            let disable_uncheck = checked && selected_hosts.len() == 1;
            let checkbox = dynamic_checkbox_row(
                format!("host-check-{device}"),
                device.clone(),
                checked,
                !disable_uncheck,
                Some(if is_mobile_host(core, &device) {
                    &MOBILE_ICON
                } else {
                    &DESKTOP_ICON
                }),
                t,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let next = toggle_host_in_selection(
                        &selection_for_toggle,
                        &toggle_device,
                        &eligible_for_toggle,
                    );
                    if let Route::Activity { host, .. } = &mut s.route {
                        *host = format_host_param(&next);
                    }
                    s.force_refresh = true;
                },
            );
            menu = menu.child(
                row()
                    .w_full()
                    .px(10.0)
                    .py(2.0)
                    .center_y()
                    .child(checkbox)
                    .child(spacer())
                    .child(
                        text(crate::i18n::tr(&locale, "activity.onlyThisDevice"))
                            .font(type_::small())
                            .color(t.primary)
                            .key(format!("host-only-{only_device}"))
                            .role("button")
                            .label(format!("Show only {only_device}"))
                            .focusable(true)
                            .focus_on_press()
                            .press_on_return()
                            .cursor(Cursor::Pointer)
                            .on_press(set_activity_host(format_host_param(&HostSelection {
                                all: false,
                                hosts: vec![only_device.clone()],
                            }))),
                    ),
            );
        }
        for device in unavailable_hosts.clone() {
            menu = menu.child(row().w_full().px(10.0).py(2.0).child(dynamic_checkbox_row(
                format!("host-unavailable-{device}"),
                format!(
                    "{device} {}",
                    crate::i18n::tr(&locale, "visualizations.noData")
                ),
                false,
                false,
                None,
                t,
                |_s, _tx| {},
            )));
        }
        root = root.child(menu);
    }

    if state.device_breakdown_open && is_multidevice && host_durations.len() > 1 {
        let mut table = col()
            .key("device-breakdown-table")
            .mt(3.0)
            .ml(4.0)
            .radius(4.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .px(10.0)
            .py(6.0)
            .gap(3.0);
        for (index, (device, duration, overlap)) in host_durations.iter().enumerate() {
            table = table.child(
                row()
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .child(el().size(8.0, 8.0).radius(1.5).fill(device_color(index)))
                    .child(
                        text(device)
                            .font(type_::small())
                            .color(t.text)
                            .w(160.0)
                            .truncate(),
                    )
                    .child(spacer())
                    .child(
                        text(crate::model::format_duration_locale(*duration, &locale))
                            .font(type_::small())
                            .color(t.text)
                            .align(Align::End),
                    )
                    .child(
                        text(if *overlap >= 60.0 {
                            format!(
                                "({} {})",
                                crate::model::format_duration_locale(*overlap, &locale),
                                crate::i18n::tr(&locale, "activity.overlap")
                            )
                        } else {
                            String::new()
                        })
                        .font(type_::small())
                        .color(t.text_muted)
                        .w(92.0),
                    ),
            );
        }
        root = root.child(table.w(360.0));
    }

    if is_multidevice && !multidevice_note_dismissed() {
        root = root.child(
            row()
                .key("multidevice-note")
                .w_full()
                .mt(4.0)
                .mb(2.0)
                .radius(4.0)
                .fill(t.primary_soft)
                .border_sides([0.0, 0.0, 0.0, 3.0], t.primary)
                .px(10.0)
                .py(6.0)
                .center_y()
                .child(
                    text(crate::i18n::tr(&locale, "activity.multideviceNote"))
                        .font(type_::small())
                        .color(t.text)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text("×")
                        .font(type_::body())
                        .color(t.text_muted)
                        .key("multidevice-note-dismiss")
                        .role("button")
                        .label("Dismiss")
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .px(3.0)
                        .on_press(|_s: &mut AppState, _tx: &mut Tx| {
                            let _ = activity_prefs().set("aw-multidevice-note-dismissed", &true);
                        }),
                ),
        );
    }

    if invalid_range {
        root = root.child(
            row()
                .key("activity-invalid-range")
                .w_full()
                .mb(16.0)
                .radius(4.0)
                .fill(t.warning.alpha(0.10))
                .border_sides([0.0, 0.0, 0.0, 3.0], t.warning)
                .px(12.0)
                .py(9.0)
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        if period == "interval" {
                            "activity.invalidInterval"
                        } else {
                            "activity.invalidRange"
                        },
                    ))
                    .font(type_::body())
                    .color(t.warning),
                ),
        );
    }

    if let Some(message) = diagnostic {
        root = root.child(
            row()
                .key("activity-diagnostic")
                .w_full()
                .mt(4.0)
                .mb(8.0)
                .radius(4.0)
                .fill(t.warning.alpha(0.10))
                .border_sides([0.0, 0.0, 0.0, 3.0], t.warning)
                .px(12.0)
                .py(9.0)
                .center_y()
                .flex_wrap()
                .child(text(message).font(type_::body()).color(t.warning).wrap())
                .child(
                    text(crate::i18n::tr(&locale, "activity.diagnosticOpenRawData"))
                        .font(type_::body())
                        .color(t.primary)
                        .key("activity-diagnostic-raw-data")
                        .role("link")
                        .label(crate::i18n::tr(&locale, "activity.diagnosticOpenRawData"))
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .ml(4.0)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.set_route(Route::Buckets);
                        }),
                ),
        );
    }

    // Toolbar: period groups, date navigation, then filters/refresh flush right.
    let window_width = cx.window_size().0;
    let (max_date_text_width, max_date_pill_width) = if window_width >= 1200.0 {
        (190.0, 224.0)
    } else if window_width >= 992.0 {
        (132.0, 166.0)
    } else {
        (94.0, 126.0)
    };
    let date_candidates =
        localized_period_control_candidates(&date, &period, start_of_week, start_of_day, &locale);
    let date_display = select_period_control_label(&date_candidates, max_date_text_width);
    let date_pill_width =
        (control_date_text_width(&date_display) + 34.0).clamp(126.0, max_date_pill_width);
    let primary = matches!(period.as_str(), "day" | "last7d" | "last30d");
    let extended_label = match period.as_str() {
        "week" => capitalize_label(crate::i18n::tr(&locale, "activity.periodWeek")),
        "month" => capitalize_label(crate::i18n::tr(&locale, "activity.periodMonth")),
        "year" => capitalize_label(crate::i18n::tr(&locale, "activity.periodYear")),
        "range" => capitalize_label(crate::i18n::tr(&locale, "activity.periodCustomRange")),
        "interval" => capitalize_label(crate::i18n::tr(&locale, "activity.periodExactInterval")),
        "all" => format!(
            "{} 🐌",
            capitalize_label(crate::i18n::tr(&locale, "activity.periodAllTime"))
        ),
        _ => String::new(),
    };
    let mut period_buttons = vec![
        group_button(
            "period-day",
            crate::i18n::tr(&locale, "activity.periodDay"),
            period == "day",
            true,
            t,
            button_text(
                crate::i18n::tr(&locale, "activity.periodDay"),
                period == "day",
                t,
            )
            .px(12.0),
            set_period("day"),
        ),
        group_button(
            "period-last7d",
            crate::i18n::tr(&locale, "activity.periodLast7d"),
            period == "last7d",
            true,
            t,
            button_text(
                crate::i18n::tr(&locale, "activity.periodLast7d"),
                period == "last7d",
                t,
            )
            .px(12.0),
            set_period("last7d"),
        ),
        group_button(
            "period-last30d",
            crate::i18n::tr(&locale, "activity.periodLast30d"),
            period == "last30d",
            !primary,
            t,
            button_text(
                crate::i18n::tr(&locale, "activity.periodLast30d"),
                period == "last30d",
                t,
            )
            .px(12.0),
            set_period("last30d"),
        ),
    ];
    if !primary {
        period_buttons.push(group_button(
            "period-extended-active",
            extended_label.clone(),
            true,
            false,
            t,
            button_text(extended_label.clone(), true, t).px(16.0),
            set_period("day"),
        ));
    }
    let period_group = button_group(period_buttons, t);
    let kebab = el()
        .key("period-kebab")
        .role("button")
        .label(crate::i18n::tr(&locale, "ui.activity.moreDateRanges"))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(31.0)
        .px(6.0)
        .center()
        .child(icon(&ELLIPSIS_V_ICON, 13.0).color(t.text_muted))
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.pages.activity.period_menu_open = !s.pages.activity.period_menu_open;
        });
    let next_content =
        icon(&ARROW_RIGHT_ICON, 13.0).color(if next_disabled { t.text_muted } else { t.text });
    let next_button = if next_disabled {
        el().key("period-next")
            .h(31.0)
            .w(40.0)
            .center()
            .fill(t.surface_muted)
            .child(next_content)
    } else {
        group_button(
            "period-next",
            crate::i18n::interpolate(
                crate::i18n::tr(&locale, "activity.nextPeriod"),
                &[("period", &period)],
            ),
            false,
            false,
            t,
            next_content,
            navigate_date(true),
        )
        .w(40.0)
    };
    let today_label = crate::i18n::tr(&locale, "common.today");
    let choose_date_label = crate::i18n::tr(&locale, "activity.chooseDate");
    let date_input_content = row()
        .w_full()
        .center_y()
        .px(8.0)
        .child(
            text(date_display.clone())
                .font(type_::control())
                .color(t.text_muted)
                .truncate(),
        )
        .child(spacer())
        .child(icon(&CALENDAR_ICON, 12.0).color(t.quiet));
    let date_group = button_group(
        vec![
            group_button(
                "period-prev",
                crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "activity.previousPeriod"),
                    &[("period", &period)],
                ),
                false,
                true,
                t,
                icon(&ARROW_LEFT_ICON, 13.0).color(t.text),
                navigate_date(false),
            )
            .w(40.0),
            group_button(
                "period-date",
                choose_date_label,
                false,
                true,
                t,
                date_input_content,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.period_menu_open = !s.pages.activity.period_menu_open;
                },
            )
            .w(date_pill_width)
            .help(choose_date_label),
            next_button,
        ],
        t,
    );
    let today_button = el()
        .key("period-today")
        .role("button")
        .label(crate::i18n::tr(&locale, "activity.jumpToToday"))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(30.0)
        .px(8.0)
        .center_y()
        .gap(4.0)
        .radius(crate::ui::RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, t.border)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(icon(&TODAY_ICON, 12.0).color(t.text_muted))
        .child(button_text(today_label, false, t))
        .help(today_label)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if let Route::Activity { date, .. } = &mut s.route {
                *date = None;
            }
            s.force_refresh = true;
        });
    let filter_content = {
        let mut content = button_icon_text(
            &FILTER_ICON,
            crate::i18n::tr(&locale, "activity.filters"),
            state.show_options,
            t,
        );
        if filters_set > 0 {
            content = content.child(
                el().ml(3.0)
                    .px(5.0)
                    .h(16.0)
                    .center()
                    .radius(8.0)
                    .fill(t.quiet)
                    .child(
                        text(filters_set.to_string())
                            .font(TextStyle::new(10.5, 600.0).lh(12.0))
                            .color(t.surface),
                    ),
            );
        }
        content
    };
    let actions_group = button_group(
        vec![
            group_button(
                "activity-filters",
                crate::i18n::tr(&locale, "activity.filters"),
                state.show_options,
                true,
                t,
                filter_content.px(8.0),
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.show_options = !s.pages.activity.show_options;
                },
            ),
            group_button(
                "activity-refresh",
                crate::i18n::tr(&locale, "activity.refresh"),
                false,
                false,
                t,
                button_icon_text(
                    &SYNC_ICON,
                    crate::i18n::tr(&locale, "activity.refresh"),
                    false,
                    t,
                )
                .px(8.0),
                |s, _tx| {
                    s.force_refresh = true;
                    s.force_earliest_refresh = true;
                },
            ),
        ],
        t,
    );
    let mut controls = row()
        .w_full()
        .flex_wrap()
        .mt(12.0)
        .center_y()
        .gap(6.0)
        .child(period_group)
        .child(kebab);
    if shows_period_navigation(&period) && !invalid_range {
        controls = controls.child(date_group).child(today_button);
    }
    root = root.child(controls.child(spacer()).child(actions_group));

    if state.period_menu_open {
        let mut menu = col()
            .key("activity-period-menu")
            .mt(4.0)
            .w(132.0)
            .radius(crate::ui::RADIUS_OVERLAY)
            .fill(t.surface)
            .border(1.0, t.rule_strong)
            .py(4.0);
        for (value, label) in [
            (
                "week",
                capitalize_label(crate::i18n::tr(&locale, "activity.periodWeek")),
            ),
            (
                "month",
                capitalize_label(crate::i18n::tr(&locale, "activity.periodMonth")),
            ),
            (
                "year",
                capitalize_label(crate::i18n::tr(&locale, "activity.periodYear")),
            ),
            (
                "range",
                capitalize_label(crate::i18n::tr(&locale, "activity.periodCustomRange")),
            ),
            (
                "interval",
                capitalize_label(crate::i18n::tr(&locale, "activity.periodExactInterval")),
            ),
            (
                "all",
                format!(
                    "{} 🐌",
                    capitalize_label(crate::i18n::tr(&locale, "activity.periodAllTime"))
                ),
            ),
        ] {
            let active = period == value;
            menu = menu.child(
                el().key(format!("period-menu-{value}"))
                    .role("button")
                    .label(label.clone())
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(Cursor::Pointer)
                    .h(30.0)
                    .w_full()
                    .px(14.0)
                    .center_y()
                    .fill(if active { t.primary } else { t.surface })
                    .hover_fill(if active { t.primary } else { t.surface_muted })
                    .child(text(label).font(type_::label()).color(if active {
                        t.on_selection
                    } else {
                        t.text
                    }))
                    .on_press(select_extended_period(value)),
            );
        }
        root = root.child(menu);
    }

    let kit = crate::theme::control_kit();
    let mut overlays = Vec::new();

    // Filters panel.
    if state.show_options {
        let cat_filter = state.filter_category.clone();
        let mut left = col()
            .w(360.0)
            .gap(3.0)
            .child(checkbox_row(
                "filter-afk",
                crate::i18n::tr(&locale, "activity.excludeAfk"),
                state.filter_afk,
                true,
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.filter_afk = !s.pages.activity.filter_afk;
                    s.force_refresh = true;
                },
            ))
            .child(row().pl(20.0).child(checkbox_row(
                "filter-audible",
                crate::i18n::tr(&locale, "activity.audibleActive"),
                state.include_audible,
                state.filter_afk,
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.include_audible = !s.pages.activity.include_audible;
                    s.force_refresh = true;
                },
            )));
        let devmode = s
            .core_ready()
            .and_then(|core| core.settings.get("devmode").and_then(|v| v.as_bool()))
            .unwrap_or(false);
        if devmode {
            left = left.child(
                col()
                    .gap(0.0)
                    .child(checkbox_row(
                        "filter-stopwatch",
                        crate::i18n::tr(&locale, "activity.includeStopwatch"),
                        state.include_stopwatch,
                        true,
                        t,
                        |s: &mut AppState, _tx: &mut Tx| {
                            s.pages.activity.include_stopwatch =
                                !s.pages.activity.include_stopwatch;
                            s.force_refresh = true;
                        },
                    ))
                    .child(
                        text(crate::i18n::tr(&locale, "activity.stopwatchWipNote"))
                            .font(type_::small())
                            .color(t.text_muted)
                            .pl(20.0),
                    ),
            );
        }

        // Upstream uses a single small form select populated from the
        // configured category tree, with meta entries for All and
        // Uncategorized, rather than a limited set of observed-value chips.
        let mut category_names = classes
            .iter()
            .map(|class| class.name.join(" > "))
            .collect::<Vec<_>>();
        category_names.sort();
        category_names.dedup();
        if !category_names.iter().any(|name| name == "Uncategorized") {
            category_names.insert(0, "Uncategorized".into());
        }
        let mut select_options = vec![SelectOption::new(
            "__all",
            crate::i18n::tr(&locale, "common.all"),
        )];
        select_options.extend(category_names.iter().map(|name| {
            let label = if name == "Uncategorized" {
                crate::i18n::tr(&locale, "common.uncategorized").to_string()
            } else {
                name.clone()
            };
            SelectOption::new(name.clone(), label)
        }));
        let current_category = cat_filter.clone().unwrap_or_else(|| "__all".into());
        let select_key = "activity-category-filter".to_string();
        let category_select_state = activity_select_state(state, &select_key);
        let category_select = Select::options(select_key.clone(), select_options)
            .current(Some(&current_category))
            .label(crate::i18n::tr(&locale, "activity.showCategory"))
            .appearance(SelectAppearance::Field)
            .control_size(ControlSize::Small)
            .width(320.0)
            .open_state(&category_select_state, activity_select_access(select_key))
            .on_choose(|s: &mut AppState, id, _tx| {
                set_category_filter(s, (id != "__all").then(|| id.to_string()));
            })
            .build(&kit, &mut overlays);
        let right = col()
            .w(360.0)
            .gap(3.0)
            .child(
                text(crate::i18n::tr(&locale, "activity.showCategory"))
                    .font(TextStyle::new(14.1, 400.0).lh(21.0))
                    .color(t.text),
            )
            .child(category_select);

        root = root.child(
            col()
                .key("activity-options")
                .w_full()
                .mt(12.0)
                .mb(12.0)
                .radius(crate::ui::RADIUS_OVERLAY)
                .fill(t.surface_muted)
                .px(14.0)
                .py(12.0)
                .gap(8.0)
                .child(vis_title(
                    crate::i18n::tr(&locale, "activity.filtersTitle"),
                    t,
                ))
                .child(
                    row()
                        .w_full()
                        .items_start()
                        .flex_wrap()
                        .gap(24.0)
                        .child(left)
                        .child(right),
                ),
        );
    }

    // Period usage ruler.
    if core.period_length == "all" {
        root = root.child(
            row().w_full().mb(8.0).child(
                text(format!(
                    "🐌 {}",
                    crate::i18n::tr(&locale, "activity.allTimeSlowHint")
                ))
                .font(type_::small())
                .color(t.text_muted),
            ),
        );
    } else if core.period_length != "range" && core.period_length != "interval" {
        root = root.child(period_usage_ruler(core, &locale, t));
    }

    // Upstream mounts WatcherLivenessBanner inside Activity immediately after
    // the period-usage control, unlike the global release/poll/error banners.
    root = root.child(crate::pages::notifications::watcher_liveness(s, t));

    let show_uncategorized_hint = notification_enabled
        && state.filter_category.is_none()
        && categorized_total > notification_min_total
        && uncategorized_seconds / categorized_total.max(1.0) > notification_min_ratio;
    if show_uncategorized_hint {
        let period_text = match period.as_str() {
            "week" => crate::i18n::tr(&locale, "uncategorized.periodThisWeek"),
            "month" => crate::i18n::tr(&locale, "uncategorized.periodThisMonth"),
            "year" => crate::i18n::tr(&locale, "uncategorized.periodThisYear"),
            "last7d" => crate::i18n::tr(&locale, "uncategorized.periodLast7d"),
            "last30d" => crate::i18n::tr(&locale, "uncategorized.periodLast30d"),
            "range" => crate::i18n::tr(&locale, "uncategorized.periodCustomRange"),
            "interval" => crate::i18n::tr(&locale, "uncategorized.periodExactInterval"),
            "all" => crate::i18n::tr(&locale, "uncategorized.periodAllTime"),
            _ => crate::i18n::tr(&locale, "uncategorized.periodToday"),
        };
        let percent = (100.0 * uncategorized_seconds / categorized_total.max(1.0)).round() as i64;
        root = root.child(
            col()
                .key("uncategorized-notification")
                .w_full()
                .my(8.0)
                .radius(crate::ui::RADIUS_OVERLAY)
                .fill(t.primary_soft)
                .border_sides([0.0, 0.0, 0.0, 3.0], t.primary)
                .px(14.0)
                .py(10.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            row()
                                .flex_wrap()
                                .center_y()
                                .child(
                                    text(crate::i18n::tr(&locale, "uncategorized.title"))
                                        .font(type_::section())
                                        .color(t.text),
                                )
                                .child(
                                    text("⚙")
                                        .font(type_::small())
                                        .color(t.text_muted)
                                        .key("uncategorized-notification-settings")
                                        .role("link")
                                        .label(crate::i18n::tr(
                                            &locale,
                                            "uncategorized.settingsCogTitle",
                                        ))
                                        .focusable(true)
                                        .focus_on_press()
                                        .press_on_return()
                                        .cursor(Cursor::Pointer)
                                        .ml(4.0)
                                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                            s.set_route(Route::Settings {
                                                group: crate::routes::SettingsGroup::General,
                                                builder_open: false,
                                            });
                                        }),
                                ),
                        )
                        .child(spacer())
                        .child(
                            text("×")
                                .font(type_::body())
                                .color(t.text_muted)
                                .key("uncategorized-notification-dismiss")
                                .role("button")
                                .label("Dismiss")
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(Cursor::Pointer)
                                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                    disable_uncategorized_notification(s);
                                }),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .child(
                            text(format!(
                                "{} {} ",
                                crate::i18n::interpolate(
                                    crate::i18n::tr(&locale, "uncategorized.body"),
                                    &[
                                        (
                                            "duration",
                                            &crate::model::format_duration_compact(
                                                uncategorized_seconds,
                                                &locale
                                            )
                                        ),
                                        ("percent", &percent.to_string()),
                                        ("period", period_text),
                                    ],
                                ),
                                crate::i18n::tr(&locale, "uncategorized.hint")
                            ))
                            .font(type_::body())
                            .color(t.text)
                            .wrap(),
                        )
                        .child(
                            text(crate::i18n::tr(&locale, "uncategorized.categoryBuilder"))
                                .font(type_::body())
                                .color(t.primary)
                                .key("uncategorized-category-builder")
                                .role("link")
                                .label(crate::i18n::tr(&locale, "uncategorized.categoryBuilder"))
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(Cursor::Pointer)
                                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                    s.set_route(uncategorized_builder_route());
                                }),
                        )
                        .child(text(".").font(type_::body()).color(t.text)),
                ),
        );
    }

    // Tabs. The tab list is the server-persisted view array, in stored order.
    // Bootstrap's nav row has negative 15px side margins, so its bottom rule
    // spans the card padding while the first label still starts at the edge.
    let mut tabs = row()
        .w_full()
        .mt(16.0)
        .mb(12.0)
        .gap(18.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border);
    for view in display_views.iter() {
        let selected = current_view_id.as_deref() == Some(view.id.as_str());
        tabs = tabs.child(tab_button(
            view.id.clone(),
            views::display_view_name(&locale, view),
            selected,
            t,
        ));
    }
    let new_view = row()
        .center_y()
        .gap(5.0)
        .child(icon(&PLUS_ICON, 12.0).color(t.primary))
        .child(
            text(crate::i18n::tr(&locale, "activity.newView"))
                .font(type_::tab())
                .color(t.primary),
        )
        .key("activity-new-view")
        .role("button")
        .label(crate::i18n::tr(&locale, "activity.newView"))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(4.0)
        .py(6.0)
        .mb(2.0)
        .focus_ring(2.0, 2.0, t.primary)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if s.pages.activity.new_view_saving || s.pages.activity.saving {
                return;
            }
            let open = !s.pages.activity.new_view_open;
            s.pages.activity.new_view_open = open;
            if open {
                s.pages.activity.new_view_error.clear();
                s.pages.activity.new_view_id.replace_text("");
                s.pages.activity.new_view_name.replace_text("");
            }
        });
    root = root.child(tabs.child(spacer()).child(new_view));

    root = root.child(
        row()
            .key("activity-summary")
            .w_full()
            .items_baseline()
            .gap(10.0)
            .pt(2.0)
            .pb(8.0)
            .child(
                text(crate::i18n::tr(&locale, "ui.trends.activeTime"))
                    .font(type_::label())
                    .color(t.quiet),
            )
            .child(
                text(crate::model::format_duration_compact(
                    active_seconds,
                    &locale,
                ))
                .font(type_::figure())
                .color(t.text),
            ),
    );

    // Routed view content. `default` and an absent id mean the first view; a
    // stale explicit id renders upstream's warning rather than wrong content.
    let app_cats = key_category_map(&key_categorized, "app");
    let title_cats = key_category_map(&key_categorized, "title");
    match view_resolution {
        views::ViewResolution::Missing(missing_id) => {
            root = root.child(vis::missing_view_panel(&missing_id, &locale, t));
        }
        views::ViewResolution::Empty => {
            if !state.editing {
                root = root.child(
                    col().w_full().py(10.0).child(
                        text(crate::i18n::tr(&locale, "activity.noViews"))
                            .font(type_::body())
                            .color(t.text_muted)
                            .wrap()
                            .w_full(),
                    ),
                );
            } else {
                root = root.child(vis::empty_edit_controls(state, &locale, t));
            }
        }
        views::ViewResolution::Found(index) => {
            let view = display_views[index].clone();
            let data = vis::ActivityData {
                locale: &locale,
                core,
                server_url: &s.server_url,
                host: &host,
                period: &period,
                classes: &classes,
                app_usage: &app_usage,
                app_cats: &app_cats,
                title_usage: &title_usage,
                title_cats: &title_cats,
                category_usage: &category_usage,
                cat_nodes: &cat_nodes,
                category_events: &category_events,
                categorized: &categorized,
                start_hour,
            };
            root = root.child(vis::render_activity_view(
                &view,
                state.editing,
                &data,
                state,
                t,
                &kit,
                &mut overlays,
            ));
            root = root.child(vis::edit_controls(&view, state, &locale, t));
        }
    }
    for overlay in overlays {
        root = root.child(overlay);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_models::BucketMetadata;

    fn test_bucket(id: &str, hostname: &str, bucket_type: &str) -> Bucket {
        Bucket {
            bid: None,
            id: id.into(),
            _type: bucket_type.into(),
            client: "test".into(),
            hostname: hostname.into(),
            created: None,
            data: serde_json::Map::new(),
            metadata: BucketMetadata::default(),
            events: None,
            last_updated: None,
        }
    }

    #[test]
    fn activity_diagnostic_names_missing_window_and_afk_buckets() {
        let mut buckets = HashMap::new();
        assert_eq!(
            activity_diagnostic("en", "host", &buckets, false, false, 0.0).as_deref(),
            Some("No window bucket for host. Start aw-watcher-window, then refresh this page.")
        );
        buckets.insert(
            "aw-watcher-window_host".into(),
            test_bucket("aw-watcher-window_host", "host", "currentwindow"),
        );
        assert_eq!(
            activity_diagnostic("en", "host", &buckets, false, false, 0.0).as_deref(),
            Some("No AFK bucket for host. Start aw-watcher-afk, then refresh this page.")
        );
        buckets.insert(
            "aw-watcher-afk_host".into(),
            test_bucket("aw-watcher-afk_host", "host", "afkstatus"),
        );
        assert_eq!(
            activity_diagnostic("en", "host", &buckets, false, false, 0.0).as_deref(),
            Some(
                "No window activity was found for this period. Check that aw-watcher-window is running. On Wayland, try awatcher."
            )
        );
        assert_eq!(
            activity_diagnostic("en", "host", &buckets, false, false, 1.0),
            None
        );
    }

    #[test]
    fn activity_diagnostic_detects_local_hostname_variant() {
        let mut buckets = HashMap::new();
        buckets.insert(
            "aw-watcher-window_laptop.local".into(),
            test_bucket(
                "aw-watcher-window_laptop.local",
                "laptop.local",
                "currentwindow",
            ),
        );
        buckets.insert(
            "aw-watcher-afk_laptop.local".into(),
            test_bucket("aw-watcher-afk_laptop.local", "laptop.local", "afkstatus"),
        );
        let diagnostic = activity_diagnostic("en", "laptop", &buckets, false, false, 0.0).unwrap();
        assert!(diagnostic.starts_with("Multiple window buckets may describe laptop:"));
        assert!(diagnostic.contains("aw-watcher-window_laptop.local"));
    }

    #[test]
    fn all_time_period_has_no_date_or_navigation() {
        let mut route = Route::Activity {
            host: "host".into(),
            period_length: Some("day".into()),
            date: Some("2026-02-18".into()),
            view_id: None,
            category: None,
        };
        apply_period_to_route(&mut route, "all", "Monday", "04:00");
        assert_eq!(
            route,
            Route::Activity {
                host: "host".into(),
                period_length: Some("all".into()),
                date: None,
                view_id: None,
                category: None,
            }
        );
        assert!(!shows_period_navigation("all"));
        assert!(shows_period_navigation("day"));
    }

    #[test]
    fn period_navigation_uses_calendar_period_starts() {
        assert_eq!(
            shift_date_with_week_start("2026-02-18", "week", false, "Monday", "04:00"),
            "2026-02-09"
        );
        assert_eq!(
            shift_date_with_week_start("2026-01-31", "month", true, "Monday", "04:00"),
            "2026-02-01"
        );
        assert_eq!(
            shift_date_with_week_start("2026-02-18", "last7d", true, "Monday", "04:00"),
            "2026-02-25"
        );
        assert_eq!(
            shift_date_with_week_start("2026-02-18", "last30d", false, "Monday", "04:00"),
            "2026-01-19"
        );
    }

    #[test]
    fn browseable_titles_match_upstream_formats() {
        assert_eq!(friendly_period("2026-02-18", "day", "Monday"), "2026-02-18");
        assert_eq!(friendly_period("2026-02-18", "week", "Monday"), "2026 W08");
        assert_eq!(friendly_period("2026-02-18", "month", "Monday"), "2026-02");
        assert_eq!(friendly_period("2026-02-18", "year", "Monday"), "2026");
    }

    #[test]
    fn custom_range_navigation_shifts_the_whole_inclusive_range() {
        assert_eq!(
            shift_date_with_week_start("2026-02-10..2026-02-12", "range", false, "Monday", "04:00"),
            "2026-02-07..2026-02-09"
        );
        assert_eq!(
            shift_date_with_week_start("2026-02-10..2026-02-12", "range", true, "Monday", "04:00"),
            "2026-02-13..2026-02-15"
        );
    }

    #[test]
    fn exact_interval_navigation_shifts_by_elapsed_span_and_preserves_offset() {
        assert_eq!(
            shift_date_with_week_start(
                "2026-10-20T13:00:00+02:00..2026-10-20T14:30:00+02:00",
                "interval",
                true,
                "Monday",
                "04:00"
            ),
            "2026-10-20T14:30:00+02:00..2026-10-20T16:00:00+02:00"
        );
        assert_eq!(
            shift_date_with_week_start(
                "2026-10-20T13:00:00+02:00..2026-10-20T14:30:00+02:00",
                "interval",
                false,
                "Monday",
                "04:00"
            ),
            "2026-10-20T11:30:00+02:00..2026-10-20T13:00:00+02:00"
        );
    }

    #[test]
    fn uncategorized_notice_opens_category_builder_not_plain_settings() {
        assert!(matches!(
            super::uncategorized_builder_route(),
            crate::routes::Route::Settings {
                group: crate::routes::SettingsGroup::Categorization,
                builder_open: true
            }
        ));
    }

    #[test]
    fn malformed_custom_periods_are_invalid_without_affecting_fixed_periods() {
        assert!(invalid_period_date("2026-02-12..2026-02-10", "range"));
        assert!(invalid_period_date("not-a-range", "range"));
        assert!(invalid_period_date(
            "2026-10-20T14:00:00Z..2026-10-20T13:00:00Z",
            "interval"
        ));
        assert!(!invalid_period_date("2026-02-10..2026-02-12", "range"));
        assert!(!invalid_period_date("not-a-date", "day"));
    }
    #[test]
    fn remove_view_uses_window_modal() {
        let mut app = AppState::new("http://server".into());
        app.route = Route::Activity {
            host: "host".into(),
            period_length: None,
            date: None,
            view_id: None,
            category: None,
        };
        app.pages.activity.editing = true;
        app.pages.activity.confirm_remove = true;
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (900.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("remove-view-dialog").is_some());
        assert!(rt.find("confirm-remove-default").is_none());
        let modal = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("remove-view-dialog"))
            .expect("remove view modal");
        assert_eq!(modal.rect[2], 500.0);
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("remove-view-dialog").is_none());
        assert!(!rt.state.pages.activity.confirm_remove);
    }

    #[test]
    fn visualization_drag_handle_moves_card_to_arbitrary_position() {
        let mut app = AppState::new("http://server".into());
        app.route = Route::Activity {
            host: "oracle-host".into(),
            period_length: None,
            date: None,
            view_id: None,
            category: None,
        };
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.activity.editing = true;
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let handle = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("vis-drag-handle-summary-0"))
            .expect("drag handle")
            .rect;
        let target = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("vis-summary-3-top_titles"))
            .expect("target card")
            .rect;
        let sx = handle[0] + handle[2] / 2.0;
        let sy = handle[1] + handle[3] / 2.0;
        let tx = target[0] + target[2] * 0.75;
        let ty = target[1] + target[3] * 0.75;

        rt.pointer_move(sx, sy);
        rt.frame(0.016);
        rt.pointer_down(sx, sy);
        rt.frame(0.016);
        rt.pointer_move(tx, ty);
        rt.frame(0.016);
        rt.pointer_up(tx, ty);
        rt.frame(0.016);

        let order = rt.state.pages.activity.views[0]
            .elements
            .iter()
            .map(|element| element.kind.as_str())
            .collect::<Vec<_>>();
        assert_eq!(order[0], "top_apps");
        assert_eq!(order[1], "top_categories");
        assert_eq!(order[2], "top_titles");
        assert_eq!(order[3], "timeline_barchart");
        assert!(rt.state.pages.activity.views_dirty);
    }

    #[test]
    fn devmode_options_expose_and_toggle_stopwatch_inclusion() {
        let mut app = AppState::new("http://server".into());
        app.route = Route::Activity {
            host: "oracle-host".into(),
            period_length: None,
            date: None,
            view_id: None,
            category: None,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings["devmode"] = serde_json::json!(true);
        app.core = crate::model::Load::Ready(core);
        app.pages.activity.show_options = true;
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1100.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("filter-stopwatch").is_some());
        assert!(rt.state.pages.activity.include_stopwatch);
        rt.click("filter-stopwatch");
        assert!(!rt.state.pages.activity.include_stopwatch);
    }

    #[test]
    fn new_view_modal_uses_upstream_top_margin() {
        let mut app = AppState::new("http://server".into());
        app.route = Route::Activity {
            host: "host".into(),
            period_length: None,
            date: None,
            view_id: None,
            category: None,
        };
        app.pages.activity.new_view_open = true;
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (900.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let modal = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("new-view-panel"))
            .expect("new view modal");
        assert_eq!(modal.rect[1], 28.0);
        assert_eq!(modal.rect[2], 500.0);
    }

    #[test]
    fn period_usage_ruler_distinguishes_loading_from_empty_history() {
        let mut core = crate::fixtures::core_fixture();
        core.active_history.clear();
        core.active_history_loaded = false;
        let mut app = AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(core);
        let mut runtime = rune::Runtime::new(
            app,
            |s: &AppState, _cx: &mut Cx<AppState>| {
                period_usage_ruler(
                    s.core_ready().expect("core"),
                    "en",
                    crate::theme::theme(false),
                )
            },
            (1200.0, 100.0),
            rune::Env::new(true, 1.0),
        );
        runtime.frame(0.0);
        let texts = runtime
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect::<Vec<_>>();
        assert_eq!(
            texts,
            vec![crate::i18n::tr("en", "common.loading").to_string()]
        );

        let core = match runtime.state.core {
            crate::model::Load::Ready(mut core) => {
                core.active_history_loaded = true;
                core
            }
            _ => panic!("ready core"),
        };
        let mut app = AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(core);
        let mut runtime = rune::Runtime::new(
            app,
            |s: &AppState, _cx: &mut Cx<AppState>| {
                period_usage_ruler(
                    s.core_ready().expect("core"),
                    "en",
                    crate::theme::theme(false),
                )
            },
            (1200.0, 100.0),
            rune::Env::new(true, 1.0),
        );
        runtime.frame(0.0);
        let texts = runtime
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect::<Vec<_>>();
        assert_eq!(
            texts,
            vec![crate::i18n::tr("en", "visualizations.noData").to_string()]
        );
    }

    #[test]
    fn selecting_a_category_filter_updates_the_route_query() {
        let mut state = crate::AppState::default();
        state.route = crate::routes::Route::Activity {
            host: "host".into(),
            period_length: Some("day".into()),
            date: Some("2026-12-10".into()),
            view_id: None,
            category: None,
        };

        crate::pages::activity::set_category_filter(&mut state, Some("Work > Email".into()));
        assert_eq!(
            state.route,
            crate::routes::Route::Activity {
                host: "host".into(),
                period_length: Some("day".into()),
                date: Some("2026-12-10".into()),
                view_id: None,
                category: Some("Work>Email".into()),
            }
        );
        assert_eq!(
            state.pages.activity.filter_category.as_deref(),
            Some("Work > Email")
        );

        crate::pages::activity::set_category_filter(&mut state, None);
        assert!(matches!(
            state.route,
            crate::routes::Route::Activity { category: None, .. }
        ));
        assert_eq!(state.pages.activity.filter_category, None);
    }

    #[test]
    fn period_control_localizes_date_and_range_with_compact_fallbacks() {
        let en_day =
            localized_period_control_candidates("2026-12-10", "day", "Monday", "04:00", "en");
        assert!(en_day[0].contains("Thu"), "{:?}", en_day);
        assert!(en_day[0].contains("Dec 10, 2026"), "{:?}", en_day);
        assert_eq!(select_period_control_label(&en_day, 94.0), en_day[1]);
        assert!(!control_date_text_width(&en_day[1]).gt(&94.0));

        let de_day =
            localized_period_control_candidates("2026-12-10", "day", "Monday", "04:00", "de");
        assert!(de_day[0].contains("Do."), "{:?}", de_day);
        let de_compact = select_period_control_label(&de_day, 94.0);
        assert!(!de_compact.is_empty());
        assert!(control_date_text_width(&de_compact) <= 94.0);

        let range =
            localized_period_control_candidates("2026-12-10", "last30d", "Monday", "04:00", "en");
        assert!(range[0].contains("Nov 11"), "{:?}", range);
        assert!(range[0].contains("Dec 10, 2026"), "{:?}", range);
        let compact_range = select_period_control_label(&range, 94.0);
        assert!(!compact_range.is_empty());
        assert!(control_date_text_width(&compact_range) <= 94.0);

        let custom = localized_period_control_candidates(
            "2026-12-01..2026-12-10",
            "range",
            "Monday",
            "04:00",
            "en",
        );
        assert!(custom[0].contains("Dec 1"), "{:?}", custom);
        assert!(custom[0].contains("Dec 10, 2026"), "{:?}", custom);
        let interval = localized_period_control_candidates(
            "2026-12-10T09:30:00+00:00..2026-12-10T17:45:00+00:00",
            "interval",
            "Monday",
            "04:00",
            "en",
        );
        assert!(interval[0].contains("09:30–17:45"), "{:?}", interval);
        let all = localized_period_control_candidates("", "all", "Monday", "04:00", "en");
        assert_eq!(all, vec!["All time".to_string()]);
    }

    #[test]
    fn header_shows_tracked_host_without_repeating_the_date_control() {
        fn mount(
            date: Option<&str>,
            period: &str,
            locale: &str,
            size: (f32, f32),
        ) -> rune::Runtime<AppState> {
            let mut app = AppState::new("http://server".into());
            app.route = Route::Activity {
                host: "oracle-host".into(),
                period_length: Some(period.into()),
                date: date.map(str::to_string),
                view_id: None,
                category: None,
            };
            let mut core = crate::fixtures::core_fixture();
            core.settings["locale"] = serde_json::json!(locale);
            app.core = crate::model::Load::Ready(core);
            let mut rt = rune::Runtime::new(
                app,
                |s: &AppState, cx: &mut Cx<AppState>| {
                    crate::shell::shell(s, cx, crate::theme::theme(false))
                },
                size,
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.frame(0.016);
            rt
        }
        fn header_and_date<'a>(
            rt: &'a rune::Runtime<AppState>,
        ) -> (String, Option<(String, [f32; 4], bool)>) {
            let elements = rt.elements();
            let header = elements
                .iter()
                .find(|e| {
                    e.text.as_deref().is_some_and(|t| {
                        t == "Tracked host: oracle-host" || t == "Erfasstes Gerät: oracle-host"
                    })
                })
                .and_then(|e| e.text.clone())
                .expect("tracked host subtitle");
            let date = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("period-date"))
                .and_then(|button| {
                    elements.iter().find_map(|e| {
                        let text = e.text.as_deref()?;
                        (text != "Choose date range"
                            && e.rect[0] >= button.rect[0]
                            && e.rect[1] >= button.rect[1]
                            && e.rect[0] + e.rect[2] <= button.rect[0] + button.rect[2] + 1.0
                            && e.rect[1] + e.rect[3] <= button.rect[1] + button.rect[3] + 1.0)
                            .then(|| (text.to_string(), button.rect, e.text_cut))
                    })
                });
            (header, date)
        }

        let wide = mount(Some("2026-12-10"), "day", "en", (1280.0, 900.0));
        let texts: Vec<String> = wide.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(texts.iter().any(|t| t == "Tracked host: oracle-host"));
        assert!(
            !texts.iter().any(|t| t.contains("December 10, 2026")),
            "static header date must not repeat the control: {texts:?}"
        );
        let (header, date) = header_and_date(&wide);
        assert_eq!(header, "Tracked host: oracle-host");
        let (date_text, button_rect, cut) = date.expect("wide date control text");
        assert!(date_text.contains("Thu"), "{date_text}");
        assert!(date_text.contains("Dec 10, 2026"), "{date_text}");
        assert!(!cut);
        assert!(button_rect[2] > 126.0);

        let narrow = mount(Some("2026-12-10"), "day", "en", (900.0, 650.0));
        let (_, date) = header_and_date(&narrow);
        let (narrow_text, narrow_rect, narrow_cut) = date.expect("narrow date control text");
        assert_eq!(narrow_text, "Dec 10, 2026");
        assert!(narrow_rect[2] <= 126.5);
        assert!(!narrow_cut);

        let narrow_de = mount(Some("2026-12-10"), "day", "de", (900.0, 650.0));
        let (header_de, date_de) = header_and_date(&narrow_de);
        assert_eq!(header_de, "Erfasstes Gerät: oracle-host");
        let (_, rect_de, cut_de) = date_de.expect("translated compact date control text");
        assert!(rect_de[2] <= 126.5);
        assert!(!cut_de);

        let month = mount(Some("2026-12-10"), "last30d", "en", (1280.0, 900.0));
        let (_, date_month) = header_and_date(&month);
        let (date_month_text, _, cut_month) = date_month.expect("30d date control text");
        assert!(date_month_text.contains("Nov 11"), "{date_month_text}");
        assert!(
            date_month_text.contains("Dec 10, 2026"),
            "{date_month_text}"
        );
        assert!(!cut_month);
        let mut month = month;
        month.click("period-date");
        month.frame(0.016);
        assert!(month.state.pages.activity.period_menu_open);
        assert!(month.find("activity-period-menu").is_some());

        let all = mount(None, "all", "en", (1280.0, 900.0));
        assert!(all.find("period-date").is_none());
        let all_texts: Vec<String> = all.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(all_texts.iter().any(|t| t == "Tracked host: oracle-host"));
        assert!(
            !all_texts.iter().any(|t| t.contains("December")),
            "{all_texts:?}"
        );
    }
}
