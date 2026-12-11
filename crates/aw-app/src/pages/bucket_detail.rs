use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use rune::{
    Color, Cursor, Cx, El, Icon, Latest, LineCap, ScrollSpec, Shape, TextEdit, Tx, canvas, col, el,
    hairline, icon, row, spacer, text, text_input,
};

use crate::AppState;
use crate::model::Load;
use crate::routes::Route;
use crate::shell::{page_card, page_title};
use crate::theme::AwTheme;

use crate::pages::buckets::util;

const PAGE_SIZE: usize = 100;
const LIST_H: f32 = 400.0;

static SYNC: Icon = Icon::svg(
    "sync",
    r#"<svg viewBox="0 0 512 512"><path d="M440.6 12.6c0-0.2 0-0.4 0-0.6 0-6.6 5.4-12 12-12h47.4c6.6 0 12 5.4 12 12v200.3c0 6.6-5.4 12-12 12h-200.2c-6.6 0-12-5.4-12-12v-47.4 0c0-6.6 5.4-12 12-12 0.2 0 0.4 0 0.6 0l101.5 4.9c-28.9-42.9-94.3-77.8-146-77.8-76.5 0-153.1 60.3-171 134.7-1.2 5.1-6.4 9.3-11.7 9.3h-49c-6.6 0-12-5.4-12-12 0-0.6 0.1-1.6 0.2-2.2 21.6-114.9 122.4-201.8 243.5-201.8h0.3c63.2 0 147.7 39.1 188.5 87.3zM255.8 432c76.5 0 153.1-60.4 171-134.7 1.2-5.1 6.4-9.3 11.7-9.3h49c6.6 0 12 5.4 12 12 0 0.6-0.1 1.6-0.2 2.2-21.6 114.9-122.4 201.8-243.6 201.8h-0.2c-63.1 0-147.5-39.1-188.4-87.2l4.1 82.6c0 0.2 0 0.4 0 0.6 0 6.6-5.4 12-12 12h0-47.3c-6.6 0-12-5.4-12-12v-200.3c0-6.6 5.4-12 12-12h200.2c6.6 0 12 5.4 12 12v47.4 0c0 6.6-5.4 12-12 12-0.2 0-0.4 0-0.6 0l-101.8-4.9c28.8 42.9 94.1 77.8 145.8 77.8h0.2z" fill="currentColor"/></svg>"#,
);
static CALENDAR: Icon = Icon::svg(
    "calendar",
    r#"<svg viewBox="0 0 448 512"><path d="M12 192h424c6.6 0 12 5.4 12 12v260c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-260c0-6.6 5.4-12 12-12zM448 148c0 6.6-5.4 12-12 12h-424c-6.6 0-12-5.4-12-12v-36c0-26.5 21.5-48 48-48h48v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h128v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h48c26.5 0 48 21.5 48 48v36z" fill="currentColor"/></svg>"#,
);
static CLOCK: Icon = Icon::svg(
    "clock",
    r#"<svg viewBox="0 0 512 512"><path d="M256 8c137 0 248 111 248 248s-111 248-248 248-248-111-248-248 111-248 248-248zM313.1 358.1c5.4 3.9 12.9 2.7 16.8-2.6l28.2-38.8c3.9-5.4 2.8-12.9-2.6-16.8l-63.5-46.2v-137.7c0-6.6-5.4-12-12-12h-48c-6.6 0-12 5.4-12 12v168.3c0 3.8 1.8 7.4 4.9 9.7z" fill="currentColor"/></svg>"#,
);
static EDIT: Icon = Icon::svg(
    "edit",
    r#"<svg viewBox="0 0 576 512"><path d="M402.6 83.2l90.2 90.2c3.8 3.8 3.8 10 0 13.8l-218.4 218.4-92.8 10.3c-12.4 1.4-22.9-9.1-21.5-21.5l10.3-92.8 218.4-218.4c3.8-3.8 10-3.8 13.8 0zM564.6 60.3c15.2 15.2 15.2 39.9 0 55.2l-35.4 35.4c-3.8 3.8-10 3.8-13.8 0l-90.2-90.2c-3.8-3.8-3.8-10 0-13.8l35.4-35.4c15.3-15.2 40-15.2 55.2 0zM384 346.2c0-3.2 1.3-6.2 3.5-8.5l40-40c7.6-7.5 20.5-2.2 20.5 8.5v157.8c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h285.8c10.7 0 16.1 12.9 8.5 20.5l-40 40c-2.3 2.2-5.3 3.5-8.5 3.5h-229.8v320h320v-101.8z" fill="currentColor"/></svg>"#,
);
static TAGS: Icon = Icon::svg(
    "tags",
    r#"<svg viewBox="0 0 640 512"><path d="M497.9 225.9c18.7 18.7 18.7 49.1 0 67.9l-204.1 204.1c-18.7 18.7-49.1 18.7-67.9 0l-211.9-211.9c-7.8-7.8-14.1-23-14.1-33.9v-204.1c0-26.5 21.5-48 48-48h204.1c11 0 26.2 6.3 33.9 14.1zM112 160c26.5 0 48-21.5 48-48s-21.5-48-48-48-48 21.5-48 48 21.5 48 48 48zM625.9 293.8l-204.1 204.1c-18.7 18.7-49.1 18.7-67.9 0l-0.4-0.4 174.1-174.1c17-17 26.4-39.6 26.4-63.6s-9.4-46.6-26.4-63.6l-196.2-196.2h48.7c11 0 26.2 6.3 33.9 14.1l211.9 211.9c18.7 18.7 18.7 49.1 0 67.9z" fill="currentColor"/></svg>"#,
);
static TRASH: Icon = Icon::svg(
    "trash",
    r#"<svg viewBox="0 0 448 512"><path d="M432 32h-120l-9.4-18.7c-3.5-7.3-10.9-13.3-22.6-13.3h-112c-11.7 0-19.1 6-22.6 13.3l-9.4 18.7h-120c-8.8 0-16 7.2-16 16v32c0 8.8 7.2 16 16 16h416c8.8 0 16-7.2 16-16v-32c0-8.8-7.2-16-16-16zM53.2 467c1.6 25.4 22.9 45 48.4 45h244.8c21.5 0 46.8-19.6 48.4-45l27.2-371h-368l27.2 371z" fill="currentColor"/></svg>"#,
);
static TIMES: Icon = Icon::svg(
    "times",
    r#"<svg viewBox="0 0 352 512"><path d="M242.7 256l100.1-100.1c12.3-12.3 12.3-32.2 0-44.5l-22.3-22.3c-12.3-12.3-32.2-12.3-44.5 0l-100 100-100.1-100.1c-12.3-12.3-32.2-12.3-44.5 0l-22.3 22.3c-12.3 12.3-12.3 32.2 0 44.5l100.1 100.1-100.1 100.1c-12.3 12.3-12.3 32.2 0 44.5l22.3 22.3c12.3 12.3 32.2 12.3 44.5 0l100.1-100.1 100.1 100.1c12.3 12.3 32.2 12.3 44.5 0l22.3-22.3c12.3-12.3 12.3-32.2 0-44.5l-100.1-100.1z" fill="currentColor"/></svg>"#,
);
static SAVE: Icon = Icon::svg(
    "save",
    r#"<svg viewBox="0 0 448 512"><path d="M433.9 129.9l-83.9-83.9c-4-4-9.4-6-14.1-6h-304c-17.7 0-32 14.3-32 32v368c0 17.7 14.3 32 32 32h352c17.7 0 32-14.3 32-32v-304c0-4.7-2-10.1-6.1-14.1zM224 416c-35.3 0-64-28.7-64-64s28.7-64 64-64 64 28.7 64 64-28.7 64-64 64zm96-304v96c0 8.8-7.2 16-16 16h-192c-8.8 0-16-7.2-16-16v-96c0-8.8 7.2-16 16-16h192c8.8 0 16 7.2 16 16z" fill="currentColor"/></svg>"#,
);

/// Quick durations of the upstream input-timeinterval, in hours.
const DURATIONS: [f64; 10] = [0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 12.0, 24.0, 48.0];
/// EventList's 11pt fields use the browser's tighter normal line box rather
/// than the app-wide 21px label token.
const FIELD_TEXT: rune::tok::TextStyle = rune::tok::TextStyle::new(14.0, 400.0).lh(17.5);

/// Bucket detail's `friendlytime` filter, including upstream's odd future
/// fast path: a future timestamp is rendered as a negative second count rather
/// than moment's "in ..." phrasing (visible in the oracle capture).
fn upstream_friendly_time(ts: DateTime<Utc>) -> String {
    let since_now = (ts - Utc::now()).num_milliseconds() as f64 / 1000.0;
    if -since_now <= 60.0 {
        format!("{}s ago", (-since_now).round() as i64)
    } else {
        util::friendly_time(ts)
    }
}

fn duration_label(hours: f64) -> String {
    if hours < 1.0 {
        if hours == 0.25 {
            "¼h".into()
        } else {
            "½h".into()
        }
    } else if hours.fract() == 0.0 {
        format!("{}h", hours as i64)
    } else {
        format!("{hours}h")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorDateTimeField {
    Start,
    End,
}

#[derive(Clone)]
pub struct EditDraft {
    pub event_id: i64,
    pub start: TextEdit,
    pub end: TextEdit,
    pub data_fields: Vec<(String, TextEdit, serde_json::Value)>,
    pub error: Option<String>,
    /// Whether the authoritative event was loaded and the form may be shown.
    /// Load failures keep the modal open with only its error/refresh affordance,
    /// matching EventEditor.vue's `draftReady` gate.
    pub ready: bool,
}

pub struct State {
    pub expanded: bool,
    pub limit: usize,
    /// Event count from the server (`get_event_count`), fetched on navigation.
    pub eventcount: Option<i64>,
    /// Bucket id the cached count/events belong to.
    pub loaded_for: Option<String>,
    /// Most recent events fallback (upstream #136): used when the selected
    /// range has no events but the bucket has data.
    pub recent_events: Vec<Event>,
    /// Server-fetched events for the exact selected interval, keyed by
    /// bucket/range so stale answers cannot be applied to a newer selection.
    pub range_events: Vec<Event>,
    pub range_events_key: Option<(String, i64, i64)>,
    pub range_events_failed: bool,
    pub detail_loader: Latest<(String, Option<i64>, Vec<Event>)>,
    pub range_loader: Latest<(String, i64, i64, Result<Vec<Event>, String>)>,
    pub edit_load_loader: Latest<(i64, Result<Option<Event>, String>)>,
    pub edit_mutation_loader: Latest<(String, bool, Result<(), String>)>,
    pub edit_loading: bool,
    pub edit_busy: bool,
    pub edit_busy_backup: Option<EditDraft>,
    pub edit: Option<EditDraft>,
    /// Owned datetime-picker popup state for the event editor. The picker is
    /// inline inside the modal rather than a shared component/overlay.
    edit_datetime_open: Option<EditorDateTimeField>,
    edit_calendar_month: Option<NaiveDate>,
    // input-timeinterval state: `last_duration` mode with quick durations is
    // the upstream default; `range` mode edits explicit start/end dates.
    pub duration_hours: f64,
    pub last_duration_mode: bool,
    pub range_start_date: TextEdit,
    pub range_end_date: TextEdit,
    pub range_start: Option<DateTime<Utc>>,
    pub range_end: Option<DateTime<Utc>>,
    /// Last time the interval control emitted a range, matching
    /// InputTimeInterval's `lastUpdate` display.
    pub last_update: Option<DateTime<Utc>>,
}

impl Default for State {
    fn default() -> Self {
        // InputTimeInterval emits its default one-hour range when mounted;
        // after that the parent's v-model range remains fixed until a control
        // emits again. Keep the same snapshot rather than advancing every frame.
        let end = Utc::now();
        let start = end - Duration::hours(1);
        Self {
            expanded: false,
            limit: PAGE_SIZE,
            eventcount: None,
            loaded_for: None,
            recent_events: Vec::new(),
            range_events: Vec::new(),
            range_events_key: None,
            range_events_failed: false,
            detail_loader: Latest::default(),
            range_loader: Latest::default(),
            edit_load_loader: Latest::default(),
            edit_mutation_loader: Latest::default(),
            edit_loading: false,
            edit_busy: false,
            edit_busy_backup: None,
            edit: None,
            edit_datetime_open: None,
            edit_calendar_month: None,
            duration_hours: 1.0,
            last_duration_mode: true,
            range_start_date: TextEdit::new(""),
            range_end_date: TextEdit::new(""),
            range_start: Some(start),
            range_end: Some(end),
            last_update: Some(end),
        }
    }
}

impl Default for EditDraft {
    fn default() -> Self {
        Self {
            event_id: 0,
            start: TextEdit::default(),
            end: TextEdit::default(),
            data_fields: Vec::new(),
            error: None,
            ready: false,
        }
    }
}

impl State {
    /// Reset server-side snapshots for a newly opened bucket. Network transfer
    /// itself is owned by the `Latest` loaders started in `prefetch`.
    pub fn load_for(&mut self, _server_url: &str, bucket_id: &str) {
        self.eventcount = None;
        self.recent_events.clear();
        self.loaded_for = Some(bucket_id.to_string());
        self.limit = PAGE_SIZE;
        self.edit = None;
        self.edit_datetime_open = None;
        self.edit_calendar_month = None;
        self.edit_loading = false;
        self.edit_busy = false;
        self.edit_busy_backup = None;
        self.edit_load_loader.cancel();
        self.edit_mutation_loader.cancel();
        self.range_events.clear();
        self.range_events_key = None;
        self.range_events_failed = false;
    }
}

fn range_key(bucket_id: &str, selection: (DateTime<Utc>, DateTime<Utc>)) -> (String, i64, i64) {
    (
        bucket_id.to_string(),
        selection.0.timestamp_millis(),
        selection.1.timestamp_millis(),
    )
}

fn current_selection(state: &State) -> (DateTime<Utc>, DateTime<Utc>) {
    if let (Some(start), Some(end)) = (state.range_start, state.range_end) {
        (start, end)
    } else {
        let now = Utc::now();
        (
            now - Duration::milliseconds((state.duration_hours * 3600_000.0) as i64),
            now,
        )
    }
}

fn begin_range_request(state: &mut State) {
    // EventList.vue watches its `events` prop and resets pagination whenever a
    // fresh array arrives. Starting a new range is the closest synchronous seam:
    // the old page depth must not leak into the next range.
    state.limit = PAGE_SIZE;
    state.range_events.clear();
    state.range_events_key = None;
    state.range_events_failed = false;
}

fn load_range_events(s: &mut AppState, bucket_id: &str) {
    begin_range_request(&mut s.pages.bucket_detail);
    let selection = current_selection(&s.pages.bucket_detail);
    let key = range_key(bucket_id, selection);
    s.pages.bucket_detail.range_loader.request(
        (s.server_url.clone(), bucket_id.to_string(), selection),
        move |(server_url, bucket_id, selection)| {
            let result = util::events_in_range(&server_url, &bucket_id, selection.0, selection.1)
                .map(|mut events| {
                    events.sort_by_key(|event| std::cmp::Reverse(event.timestamp));
                    events
                });
            (key.0.clone(), key.1, key.2, result)
        },
    );
}

/// Triggered from the buckets page when navigating into a bucket, from this
/// page's mount/mutation handlers, and after event edits.
pub fn prefetch(s: &mut AppState, bucket_id: &str) {
    let server_url = s.server_url.clone();
    s.pages.bucket_detail.load_for(&server_url, bucket_id);
    s.pages.bucket_detail.detail_loader.request(
        (server_url.clone(), bucket_id.to_string()),
        |(server_url, bucket_id)| {
            let count = util::count_events(&server_url, &bucket_id).ok();
            let recent = util::recent_events(&server_url, &bucket_id).unwrap_or_default();
            (bucket_id, count, recent)
        },
    );
    load_range_events(s, bucket_id);
}

fn field_chip(glyph: &'static Icon, label: String, t: AwTheme) -> El {
    row()
        .center_y()
        .gap(4.0)
        .px(5.0)
        .py(3.0)
        .radius(2.0)
        .fill(rgb(221, 221, 221))
        .border(1.0, rgb(204, 204, 204))
        .child(icon(glyph, 11.0).color(t.text))
        .child(text(label).font(FIELD_TEXT).color(t.text))
}

fn small_button(
    key: String,
    label: String,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut button = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .px(8.0)
        .py(4.0)
        .radius(4.0)
        .fill(t.surface)
        .border(
            1.0,
            if enabled {
                rgb(52, 58, 64)
            } else {
                rgb(173, 181, 189)
            },
        )
        .child(text(label).font(type_::LABEL).color(if enabled {
            rgb(52, 58, 64)
        } else {
            rgb(108, 117, 125)
        }));
    if enabled {
        button = button
            .focus_on_press()
            .press_on_return()
            .hover_fill(t.surface_muted)
            .on_press(on_press);
    }
    button
}

/// The header expand/condense and refresh actions: solid Bootstrap `secondary`
/// (`b-button` without a variant) and `outline-dark` respectively.
fn secondary_button(
    key: String,
    label: String,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let _ = t;
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(8.0)
        .py(4.0)
        .radius(4.0)
        .fill(rgb(108, 117, 125))
        .hover_fill(rgb(90, 98, 104))
        .child(text(label).font(type_::LABEL).color(Color::WHITE))
        .on_press(on_press)
}

/// Segmented radio-style button of the upstream input-timeinterval: the active
// segment renders dark (`#495057` checked state), inactive ones `btn-light`.
fn seg_button(
    key: String,
    label: String,
    selected: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(8.0)
        .py(4.0)
        .fill(if selected {
            rgb(73, 80, 87)
        } else {
            rgb(248, 249, 250)
        })
        .hover_fill(if selected {
            rgb(73, 80, 87)
        } else {
            rgb(226, 230, 234)
        })
        .border(
            1.0,
            if selected {
                rgb(73, 80, 87)
            } else {
                rgb(206, 212, 218)
            },
        )
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if selected { Color::WHITE } else { t.text }),
        )
        .on_press(on_press)
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    crate::theme::rgb(r, g, b)
}

fn meta_row(label: &'static str, value: String, _mono: bool, t: AwTheme) -> El {
    row()
        .w_full()
        .items_baseline()
        .child(
            text(label)
                .font(rune::tok::TextStyle {
                    weight: 700.0,
                    ..type_::BODY
                })
                .color(t.text)
                .w(124.0),
        )
        .child(text(value).font(type_::BODY).color(t.text))
}

fn axis_step(span_seconds: f64) -> f64 {
    // Nice vis-timeline-like steps targeting one tick every ~90px at the desktop width.
    for step in [
        300.0, 900.0, 1800.0, 3600.0, 7200.0, 10800.0, 21600.0, 43200.0, 86400.0,
    ] {
        if span_seconds / step <= 12.0 {
            return step;
        }
    }
    86400.0
}

/// Port of the upstream vis-timeline strip: event bars fitted to their extent,
/// an hour axis with tick labels, per-day date labels and a red now-line.
fn timeline(
    events: &[Event],
    range: (DateTime<Utc>, DateTime<Utc>),
    bucket_type: &str,
    settings: &serde_json::Value,
    t: AwTheme,
) -> El {
    // The desktop shell is 1140px wide with 8px outer inset and 16px card
    // padding on both sides, leaving exactly 1092px for upstream's full-width
    // vis-timeline at the oracle viewport.
    const W: f32 = 1092.0;
    // Measured from the upstream oracle: 6px top offset, 36px items, a
    // 52px center panel, then the minor and major axis rows in a 112px frame.
    const BAR_TOP: f32 = 6.0;
    const BAR_H: f32 = 36.0;
    const PLOT_H: f32 = 52.0;
    const LABELS_Y: f32 = 62.0;
    const DATES_Y: f32 = 91.0;
    const HEIGHT: f32 = 112.0;

    // vis-timeline fits the axis to the items with a small margin; fall back
    // to the selected range when there is nothing to draw.
    let (fit_start, fit_end) = if events.is_empty() {
        range
    } else {
        let min_start = events.iter().map(|e| e.timestamp).min().unwrap();
        let max_end = events
            .iter()
            .map(|e| e.timestamp + e.duration)
            .max()
            .unwrap();
        let span = (max_end - min_start).num_milliseconds().max(1) as f64 / 1000.0;
        let pad = (span * 0.04).max(120.0);
        (
            min_start - Duration::milliseconds((pad * 1000.0) as i64),
            max_end + Duration::milliseconds((pad * 1000.0) as i64),
        )
    };
    let span = (fit_end - fit_start).num_milliseconds().max(1) as f64 / 1000.0;
    let x_for = |ts: DateTime<Utc>| {
        (((ts - fit_start).num_milliseconds() as f64 / 1000.0) / span) as f32 * W
    };

    // Bucket.vue passes vis-timeline's default `stack: false`: overlapping
    // items share the single row rather than being assigned separate lanes.
    let mut sorted: Vec<&Event> = events.iter().collect();
    sorted.sort_by_key(|e| e.timestamp);
    struct Bar {
        x0: f32,
        w: f32,
        y: f32,
        label: String,
    }
    let mut placed: Vec<&Event> = Vec::new();
    for event in sorted {
        let ev_end = event.timestamp + event.duration;
        if ev_end <= fit_start || event.timestamp >= fit_end {
            continue;
        }
        placed.push(event);
    }
    let plot_h = PLOT_H;
    let labels_y = LABELS_Y;
    let dates_y = DATES_Y;
    let height = HEIGHT;

    let mut shape = Shape::new().line(
        [0.0, plot_h],
        [W, plot_h],
        1.0,
        LineCap::Butt,
        rgb(191, 191, 191),
    );
    let step = axis_step(span);
    let first_tick = fit_start.timestamp().div_euclid(step as i64) * step as i64;
    let mut tick = first_tick;
    while tick <= fit_end.timestamp() + step as i64 {
        if tick >= fit_start.timestamp() {
            let ts = DateTime::<Utc>::from_timestamp(tick, 0).unwrap_or(fit_start);
            let x = x_for(ts);
            shape = shape.line(
                [x, 0.0],
                [x, height - 1.0],
                0.55,
                LineCap::Butt,
                t.border_light,
            );
        }
        tick += step as i64;
    }

    // Event bars, colored by category like the upstream vis-timeline.
    let mut bars: Vec<Bar> = Vec::new();
    for event in placed {
        let (_, color) =
            crate::pages::timeline::viz::categorize_event(bucket_type, event, settings);
        let border = Color {
            r: color.r * 0.65,
            g: color.g * 0.65,
            b: color.b * 0.65,
            a: 1.0,
        };
        let ev_start = event.timestamp.max(fit_start);
        let ev_end = (event.timestamp + event.duration).min(fit_end);
        if ev_end <= ev_start {
            continue;
        }
        let bar_y = BAR_TOP;
        let x0 = x_for(ev_start).max(0.0);
        let x1 = x_for(ev_end).min(W);
        let w = (x1 - x0).max(2.0);
        shape = shape.rounded_rect([x0, bar_y, w, BAR_H], 2.0, color);
        shape = shape.stroke_with(
            vec![
                [x0, bar_y],
                [x0 + w, bar_y],
                [x0 + w, bar_y + BAR_H],
                [x0, bar_y + BAR_H],
                [x0, bar_y],
            ],
            true,
            0.8,
            LineCap::Butt,
            border,
        );
        let label = event
            .data
            .get("app")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| {
                event
                    .data
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        bars.push(Bar {
            x0,
            w,
            y: bar_y,
            label,
        });
    }

    // Red now-line, as vis-timeline's current-time marker.
    let now = Utc::now();
    let now_x = (now >= fit_start && now <= fit_end).then(|| x_for(now));
    if let Some(x) = now_x {
        shape = shape.line([x, 0.0], [x, height], 1.0, LineCap::Butt, rgb(234, 84, 70));
    }

    let mut overlay = el()
        .key("bucket-timeline")
        .w_full()
        .h(height)
        .fill(t.surface)
        .border(1.0, rgb(191, 191, 191));
    overlay = overlay.child(
        canvas(shape.view_box(W, height))
            .size(W, height)
            .absolute(0.0, 0.0),
    );

    for bar in bars {
        if bar.w > 42.0 && !bar.label.is_empty() {
            overlay = overlay.child(
                text(bar.label)
                    .font(type_::SMALL)
                    .color(t.text)
                    .absolute(bar.x0 + 4.0, bar.y + 8.0)
                    .w(bar.w - 7.0)
                    .truncate(),
            );
        }
    }

    // Hour tick labels.
    let mut tick = first_tick;
    while tick <= fit_end.timestamp() {
        if tick >= fit_start.timestamp() {
            let ts = DateTime::<Utc>::from_timestamp(tick, 0).unwrap_or(fit_start);
            let x = x_for(ts);
            overlay = overlay.child(
                text(ts.with_timezone(&Local).format("%H:%M").to_string())
                    .font(type_::SMALL)
                    .color(rgb(77, 77, 77))
                    .absolute(x - 18.0, labels_y)
                    .w(36.0),
            );
        }
        tick += step as i64;
    }

    // Per-day date labels centered under each visible day.
    let mut day = fit_start
        .with_timezone(&Local)
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    let end_local = fit_end.with_timezone(&Local);
    while day <= end_local.naive_local() {
        if let Some(day_start_local) = Local.from_local_datetime(&day).single() {
            let day_start = day_start_local.with_timezone(&Utc);
            let day_end = day_start + Duration::days(1);
            let vis_start = day_start.max(fit_start);
            let vis_end = day_end.min(fit_end);
            if vis_end > vis_start {
                let cx = (x_for(vis_start) + x_for(vis_end)) / 2.0;
                overlay = overlay.child(
                    text(day_start_local.format("%a %-d %B").to_string())
                        .font(type_::SMALL)
                        .color(rgb(77, 77, 77))
                        .absolute((cx - 55.0).max(0.0), dates_y)
                        .w(110.0),
                );
            }
        }
        day += chrono::Duration::days(1);
    }

    overlay
}

fn event_row(
    event: &Event,
    index: usize,
    editable: bool,
    is_last: bool,
    locale: &str,
    t: AwTheme,
) -> El {
    // Upstream keeps desktop rows on one nowrap line; horizontal overflow is
    // preferable to a title pushing later fields onto a second visual row.
    let mut chips = row().w_full().gap(5.0).px(7.0).py(7.0);
    chips = chips.child(
        field_chip(&CALENDAR, upstream_friendly_time(event.timestamp), t)
            .help(event.timestamp.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()),
    );
    chips = chips.child(field_chip(&CLOCK, util::event_friendly_duration(event), t));
    for (key, value) in &event.data {
        let rendered = match value {
            serde_json::Value::String(s) => s.clone(),
            // Vue's interpolation serializes plain objects/arrays as indented
            // JSON rather than Rust's compact Debug/serde form.
            other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
        };
        chips = chips.child(field_chip(&TAGS, format!("{key}: {rendered}"), t));
    }
    if editable {
        let event = event.clone();
        chips = chips.child(
            el().key(format!("edit-event-{}", event.id.unwrap_or(index as i64)))
                .role("button")
                .label(crate::i18n::tr(locale, "ui.eventList.edit"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .px(7.0)
                .py(2.0)
                .radius(4.0)
                .fill(rgb(221, 221, 221))
                .hover_fill(rgb(212, 212, 212))
                .border(1.0, rgb(204, 204, 204))
                .child(
                    row()
                        .center_y()
                        .gap(4.0)
                        .child(icon(&EDIT, 11.0).color(rgb(52, 58, 64)))
                        .child(
                            text(crate::i18n::tr(locale, "ui.eventList.edit"))
                                .font(FIELD_TEXT)
                                .color(rgb(52, 58, 64)),
                        ),
                )
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    let Some(event_id) = event.id else {
                        return;
                    };
                    // EventEditor.vue reads the authoritative event before editing; the row can be
                    // a stale or range-clipped snapshot. Load it in the background and keep the
                    // modal in its upstream loading state until the answer arrives.
                    if let crate::routes::Route::Bucket { id } = s.route.clone() {
                        load_event_draft(s, &id, event_id);
                    } else {
                        s.pages.bucket_detail.edit = Some(draft_from_event(&event));
                    }
                }),
        );
    }
    el().key(format!("event-row-{index}"))
        .w_full()
        .border_sides(
            [0.0, 0.0, if is_last { 0.0 } else { 1.0 }, 0.0],
            rgb(221, 221, 221),
        )
        .child(chips)
}

fn load_event_draft(s: &mut AppState, bucket_id: &str, event_id: i64) {
    s.pages.bucket_detail.edit = None;
    s.pages.bucket_detail.edit_datetime_open = None;
    s.pages.bucket_detail.edit_calendar_month = None;
    s.pages.bucket_detail.edit_loading = true;
    s.pages.bucket_detail.edit_load_loader.request(
        (s.server_url.clone(), bucket_id.to_string(), event_id),
        |(server_url, bucket_id, event_id)| {
            (event_id, util::get_event(&server_url, &bucket_id, event_id))
        },
    );
}

#[derive(Clone)]
enum EditMutation {
    Save(Event),
    Delete(i64),
}

fn start_edit_mutation(
    s: &mut AppState,
    bucket_id: &str,
    draft: EditDraft,
    mutation: EditMutation,
    is_save: bool,
) {
    s.pages.bucket_detail.edit_busy = true;
    s.pages.bucket_detail.edit_datetime_open = None;
    s.pages.bucket_detail.edit_calendar_month = None;
    s.pages.bucket_detail.edit_busy_backup = Some(draft);
    s.pages.bucket_detail.edit_mutation_loader.request(
        (
            s.server_url.clone(),
            bucket_id.to_string(),
            mutation,
            is_save,
        ),
        |(server_url, bucket_id, mutation, is_save)| {
            let result = match mutation {
                EditMutation::Save(event) => util::save_event(&server_url, &bucket_id, &event),
                EditMutation::Delete(event_id) => {
                    util::delete_event(&server_url, &bucket_id, event_id)
                }
            };
            (bucket_id, is_save, result)
        },
    );
}

pub(crate) fn draft_from_event(event: &Event) -> EditDraft {
    // EventEditor's datetime computed values use moment().format(): second
    // precision in the browser's local offset, not the server's UTC `Z` form.
    let start = format_editor_datetime(event.timestamp.with_timezone(&Local));
    let end = format_editor_datetime((event.timestamp + event.duration).with_timezone(&Local));
    let data_fields = event
        .data
        .iter()
        .map(|(k, v)| {
            let text_value = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (k.clone(), TextEdit::new(text_value), v.clone())
        })
        .collect();
    EditDraft {
        event_id: event.id.unwrap_or(0),
        start: TextEdit::new(start),
        end: TextEdit::new(end),
        data_fields,
        error: None,
        ready: true,
    }
}

fn format_editor_datetime(dt: DateTime<Local>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn parse_dt(text: &str) -> Result<chrono::DateTime<chrono::Utc>, String> {
    chrono::DateTime::parse_from_rfc3339(text.trim())
        .map(|dt| dt.with_timezone(&chrono::Utc))
        .map_err(|err| format!("Invalid datetime \"{text}\": {err}"))
}

fn draft_datetime_text_mut<'a>(
    draft: &'a mut EditDraft,
    field: EditorDateTimeField,
) -> &'a mut TextEdit {
    match field {
        EditorDateTimeField::Start => &mut draft.start,
        EditorDateTimeField::End => &mut draft.end,
    }
}

fn draft_datetime_text<'a>(draft: &'a EditDraft, field: EditorDateTimeField) -> &'a TextEdit {
    match field {
        EditorDateTimeField::Start => &draft.start,
        EditorDateTimeField::End => &draft.end,
    }
}

fn draft_local_datetime(draft: &EditDraft, field: EditorDateTimeField) -> DateTime<Local> {
    parse_dt(&draft_datetime_text(draft, field).text)
        .map(|dt| dt.with_timezone(&Local))
        .unwrap_or_else(|_| Local::now())
}

/// Resolve a local wall-clock date/time the way the browser datetime picker
/// does. Ambiguous fall-back times use the first occurrence; spring-forward
/// gaps move forward minute-by-minute to the first valid instant.
fn resolve_local_wall(date: NaiveDate, time: NaiveTime) -> Option<DateTime<Local>> {
    let mut naive = date.and_time(time);
    for _ in 0..=180 {
        match Local.from_local_datetime(&naive) {
            chrono::LocalResult::Single(dt) => return Some(dt),
            chrono::LocalResult::Ambiguous(first, _) => return Some(first),
            chrono::LocalResult::None => naive += Duration::minutes(1),
        }
    }
    None
}

fn write_editor_datetime(edit: &mut TextEdit, dt: DateTime<Local>) {
    edit.replace_text(format_editor_datetime(dt));
}

fn set_editor_date(state: &mut State, field: EditorDateTimeField, date: NaiveDate) {
    if state.edit_busy {
        return;
    }
    let Some(draft) = state.edit.as_mut() else {
        return;
    };
    let time = draft_local_datetime(draft, field).time();
    if let Some(instant) = resolve_local_wall(date, time) {
        write_editor_datetime(draft_datetime_text_mut(draft, field), instant);
    }
}

fn shift_editor_datetime(state: &mut State, field: EditorDateTimeField, minutes: i64) {
    if state.edit_busy {
        return;
    }
    let Some(draft) = state.edit.as_mut() else {
        return;
    };
    let current = draft_local_datetime(draft, field);
    let shifted_naive = current.naive_local() + Duration::minutes(minutes);
    if let Some(instant) = resolve_local_wall(shifted_naive.date(), shifted_naive.time()) {
        write_editor_datetime(draft_datetime_text_mut(draft, field), instant);
    }
}

fn shift_month(month: NaiveDate, delta: i32) -> NaiveDate {
    let month0 = month.month0() as i32 + delta;
    let year = month.year() + month0.div_euclid(12);
    let month1 = month0.rem_euclid(12) as u32 + 1;
    NaiveDate::from_ymd_opt(year, month1, 1).unwrap_or(month)
}

fn toggle_editor_datetime_picker(state: &mut State, field: EditorDateTimeField) {
    if state.edit_busy {
        return;
    }
    if state.edit_datetime_open == Some(field) {
        state.edit_datetime_open = None;
        return;
    }
    let month = state
        .edit
        .as_ref()
        .map(|draft| draft_local_datetime(draft, field).date_naive())
        .unwrap_or_else(|| Local::now().date_naive());
    state.edit_calendar_month = month.with_day(1).or(Some(month));
    state.edit_datetime_open = Some(field);
}

fn data_value_editor(
    field_index: usize,
    key: &str,
    value_edit: &TextEdit,
    original: &serde_json::Value,
    busy: bool,
    t: AwTheme,
) -> El {
    if matches!(original, serde_json::Value::Bool(_)) {
        let checked = value_edit.text.trim() == "true";
        let mut checkbox = el()
            .key(format!("edit-data-{key}"))
            .role("checkbox")
            .label(format!("{key} value"))
            .focusable(!busy)
            .cursor(if busy {
                Cursor::Default
            } else {
                Cursor::Pointer
            })
            .w(331.0)
            .h(31.0)
            .center_y()
            .px(4.0)
            .child(
                el().size(15.0, 15.0)
                    .radius(2.0)
                    .fill(if checked { t.primary } else { t.surface })
                    .border(1.0, if checked { t.primary } else { t.border })
                    .center()
                    .child(if checked {
                        text("✓").font(type_::LABEL).color(Color::WHITE)
                    } else {
                        text("").font(type_::LABEL)
                    }),
            );
        if !busy {
            checkbox = checkbox.focus_on_press().press_on_return().on_press(
                move |s: &mut AppState, _tx: &mut Tx| {
                    if let Some(draft) = s.pages.bucket_detail.edit.as_mut()
                        && let Some((_, value, _)) = draft.data_fields.get_mut(field_index)
                    {
                        let next = value.text.trim() != "true";
                        value.replace_text(if next { "true" } else { "false" });
                    }
                },
            );
        }
        return checkbox;
    }

    // EventEditor.vue has inputs only for booleans, strings and numbers. Rows
    // for objects/arrays/null still show their key, but the value cell is a
    // disabled blank input and the original JSON is preserved unchanged.
    if !matches!(
        original,
        serde_json::Value::String(_) | serde_json::Value::Number(_)
    ) {
        return el()
            .w(331.0)
            .h(31.0)
            .radius(3.0)
            .fill(rgb(233, 236, 239))
            .border(1.0, rgb(206, 212, 218));
    }

    let numeric = matches!(original, serde_json::Value::Number(_));
    let mut input = text_input(value_edit, type_::BODY)
        .key(format!("edit-data-{key}"))
        .label(format!("{key} value"))
        .single_line()
        .read_only(busy)
        .on_edit(move |s: &mut AppState| {
            &mut s
                .pages
                .bucket_detail
                .edit
                .as_mut()
                .expect("edit draft")
                .data_fields[field_index]
                .1
        });
    if numeric {
        input = input.input_mode(rune::InputMode::Decimal);
    }
    el().w(331.0)
        .h(31.0)
        .center_y()
        .border(1.0, rgb(206, 212, 218))
        .radius(3.0)
        .px(4.0)
        .child(input)
}

fn datetime_picker_button(
    key: String,
    label: String,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut button = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .px(5.0)
        .py(1.0)
        .radius(3.0)
        .fill(if enabled { t.surface } else { t.surface_muted })
        .border(1.0, rgb(206, 212, 218))
        .child(
            text(label)
                .font(type_::SMALL)
                .color(if enabled { t.text } else { t.text_muted }),
        );
    if enabled {
        button = button
            .focus_on_press()
            .press_on_return()
            .hover_fill(rgb(226, 230, 234))
            .on_press(on_press);
    }
    button
}

fn datetime_input_row(
    label: &'static str,
    field: EditorDateTimeField,
    edit: &TextEdit,
    busy: bool,
    t: AwTheme,
) -> El {
    let field_name = if field == EditorDateTimeField::Start {
        "start"
    } else {
        "end"
    };
    let mut calendar_button = el()
        .key(format!("edit-{field_name}-calendar"))
        .role("button")
        .label(format!("Choose {label} date"))
        .focusable(!busy)
        .cursor(if busy {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .w(31.0)
        .h(31.0)
        .center()
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(206, 212, 218))
        .child(icon(&CALENDAR, 13.0).color(if busy { t.text_muted } else { rgb(52, 58, 64) }));
    if !busy {
        calendar_button = calendar_button
            .focus_on_press()
            .press_on_return()
            .hover_fill(t.surface_muted)
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                toggle_editor_datetime_picker(&mut s.pages.bucket_detail, field);
            });
    }

    row()
        .w_full()
        .center_y()
        .py(2.0)
        .child(
            text(label)
                .font(rune::tok::TextStyle {
                    weight: 700.0,
                    ..type_::BODY
                })
                .color(t.text)
                .w(130.0),
        )
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(input_shell(
                    text_input(edit, type_::BODY)
                        .key(format!("edit-{field_name}"))
                        .label(label)
                        .single_line()
                        .read_only(busy)
                        .on_edit(move |s: &mut AppState| {
                            draft_datetime_text_mut(
                                s.pages.bucket_detail.edit.as_mut().expect("edit draft"),
                                field,
                            )
                        }),
                    296.0,
                    t,
                ))
                .child(calendar_button),
        )
}

fn editor_datetime_picker(
    field: EditorDateTimeField,
    draft: &EditDraft,
    month: NaiveDate,
    busy: bool,
    t: AwTheme,
) -> El {
    let field_name = if field == EditorDateTimeField::Start {
        "start"
    } else {
        "end"
    };
    let current = draft_local_datetime(draft, field);
    let selected_date = current.date_naive();
    let month = month.with_day(1).unwrap_or(month);

    let mut panel = col()
        .key(format!("edit-{field_name}-picker"))
        .w(331.0)
        .ml(130.0)
        .mt(2.0)
        .mb(6.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(206, 212, 218));

    panel = panel.child(
        row()
            .w_full()
            .center_y()
            .px(6.0)
            .py(5.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], rgb(222, 226, 230))
            .child(datetime_picker_button(
                format!("edit-{field_name}-prev-month"),
                "‹".into(),
                !busy,
                t,
                move |s, _tx| {
                    let state = &mut s.pages.bucket_detail;
                    if let Some(month) = state.edit_calendar_month {
                        state.edit_calendar_month = Some(shift_month(month, -1));
                    }
                },
            ))
            .child(spacer())
            .child(
                text(month.format("%B %Y").to_string())
                    .font(rune::tok::TextStyle::new(14.0, 700.0))
                    .color(t.text),
            )
            .child(spacer())
            .child(datetime_picker_button(
                format!("edit-{field_name}-next-month"),
                "›".into(),
                !busy,
                t,
                move |s, _tx| {
                    let state = &mut s.pages.bucket_detail;
                    if let Some(month) = state.edit_calendar_month {
                        state.edit_calendar_month = Some(shift_month(month, 1));
                    }
                },
            )),
    );

    let mut weekdays = row().w_full().px(6.0).pt(4.0);
    for weekday in ["S", "M", "T", "W", "T", "F", "S"] {
        weekdays = weekdays.child(
            el().w(45.0)
                .center()
                .child(text(weekday).font(type_::SMALL).color(t.text_muted)),
        );
    }
    panel = panel.child(weekdays);

    let first_cell = month - Duration::days(month.weekday().num_days_from_sunday() as i64);
    for week in 0..6 {
        let mut week_row = row().w_full().px(6.0).py(1.0);
        for weekday in 0..7 {
            let date = first_cell + Duration::days((week * 7 + weekday) as i64);
            let in_month = date.month() == month.month() && date.year() == month.year();
            let selected = date == selected_date;
            let mut day = el()
                .key(format!("edit-{field_name}-day-{}", date.format("%Y-%m-%d")))
                .role("button")
                .label(format!("Choose {}", date.format("%Y-%m-%d")))
                .focusable(!busy)
                .cursor(if busy {
                    Cursor::Default
                } else {
                    Cursor::Pointer
                })
                .w(45.0)
                .h(28.0)
                .center()
                .radius(3.0)
                .fill(if selected { t.primary } else { t.surface })
                .child(
                    text(date.day().to_string())
                        .font(type_::SMALL)
                        .color(if selected {
                            Color::WHITE
                        } else if in_month {
                            t.text
                        } else {
                            t.text_muted
                        }),
                );
            if !busy {
                day = day
                    .focus_on_press()
                    .press_on_return()
                    .hover_fill(if selected {
                        t.primary
                    } else {
                        rgb(226, 230, 234)
                    })
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        set_editor_date(&mut s.pages.bucket_detail, field, date);
                    });
            }
            week_row = week_row.child(day);
        }
        panel = panel.child(week_row);
    }

    let mut time_row = row()
        .w_full()
        .center_y()
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], rgb(222, 226, 230))
        .child(icon(&CLOCK, 12.0).color(t.text_muted))
        .child(
            text(current.format("%H:%M:%S").to_string())
                .font(type_::LABEL.mono())
                .color(t.text)
                .w(74.0),
        );
    for (label, minutes) in [("-1h", -60), ("-15m", -15), ("+15m", 15), ("+1h", 60)] {
        time_row = time_row.child(datetime_picker_button(
            format!("edit-{field_name}-time-{label}"),
            label.to_string(),
            !busy,
            t,
            move |s, _tx| {
                shift_editor_datetime(&mut s.pages.bucket_detail, field, minutes);
            },
        ));
    }
    panel = panel.child(time_row);
    panel
}

fn editor_modal(
    bucket_id: &str,
    draft: &EditDraft,
    busy: bool,
    picker_open: Option<EditorDateTimeField>,
    picker_month: Option<NaiveDate>,
    locale: &str,
    t: AwTheme,
) -> El {
    let mut rows = col().px(16.0).py(12.0).gap(6.0);

    if let Some(err) = &draft.error {
        let mut alert = row()
            .w_full()
            .center_y()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(4.0)
            .fill(rgb(248, 215, 218))
            .border(1.0, rgb(245, 198, 203))
            .child(
                text(err.clone())
                    .font(type_::BODY)
                    .color(rgb(114, 28, 36))
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
        if !draft.ready {
            alert = alert.child(small_button(
                "event-editor-reload".into(),
                crate::i18n::tr(locale, "activity.refresh").into(),
                !busy,
                t,
                |s, _tx| {
                    let Some(event_id) = s
                        .pages
                        .bucket_detail
                        .edit
                        .as_ref()
                        .map(|draft| draft.event_id)
                    else {
                        return;
                    };
                    if let Route::Bucket { id } = s.route.clone() {
                        load_event_draft(s, &id, event_id);
                    }
                },
            ));
        }
        rows = rows.child(alert);
    }

    if !draft.ready {
        if draft.error.is_none() {
            rows = rows.child(
                text(crate::i18n::tr(locale, "ui.eventEditor.loading"))
                    .font(type_::BODY)
                    .color(t.text),
            );
        }
    } else {
        rows = rows.child(meta_row(
            crate::i18n::tr(locale, "ui.eventEditor.bucket"),
            bucket_id.to_string(),
            true,
            t,
        ));
        rows = rows.child(meta_row("ID", draft.event_id.to_string(), false, t));

        rows = rows.child(datetime_input_row(
            crate::i18n::tr(locale, "ui.eventEditor.start"),
            EditorDateTimeField::Start,
            &draft.start,
            busy,
            t,
        ));
        if picker_open == Some(EditorDateTimeField::Start) {
            rows = rows.child(editor_datetime_picker(
                EditorDateTimeField::Start,
                draft,
                picker_month.unwrap_or_else(|| {
                    draft_local_datetime(draft, EditorDateTimeField::Start).date_naive()
                }),
                busy,
                t,
            ));
        }
        rows = rows.child(datetime_input_row(
            crate::i18n::tr(locale, "ui.eventEditor.end"),
            EditorDateTimeField::End,
            &draft.end,
            busy,
            t,
        ));
        if picker_open == Some(EditorDateTimeField::End) {
            rows = rows.child(editor_datetime_picker(
                EditorDateTimeField::End,
                draft,
                picker_month.unwrap_or_else(|| {
                    draft_local_datetime(draft, EditorDateTimeField::End).date_naive()
                }),
                busy,
                t,
            ));
        }

        let duration_text = match (parse_dt(&draft.start.text), parse_dt(&draft.end.text)) {
            (Ok(start), Ok(end)) => {
                let seconds = (end - start).num_milliseconds() as f64 / 1000.0;
                util::friendly_duration(seconds)
            }
            _ => "?".to_string(),
        };
        rows = rows.child(meta_row(
            crate::i18n::tr(locale, "ui.eventEditor.duration"),
            duration_text,
            false,
            t,
        ));
        rows = rows.child(hairline(t.border_light).w_full().my(4.0));
        rows = rows.child(
            row()
                .w_full()
                .child(
                    text(crate::i18n::tr(locale, "ui.eventEditor.key"))
                        .font(rune::tok::TextStyle {
                            weight: 700.0,
                            ..type_::BODY
                        })
                        .color(t.text)
                        .w(130.0),
                )
                .child(
                    text(crate::i18n::tr(locale, "ui.eventEditor.value"))
                        .font(rune::tok::TextStyle {
                            weight: 700.0,
                            ..type_::BODY
                        })
                        .color(t.text),
                ),
        );
        for (field_index, (key, value_edit, original)) in draft.data_fields.iter().enumerate() {
            rows = rows.child(
                row()
                    .w_full()
                    .center_y()
                    .py(2.0)
                    .child(
                        el().w(130.0)
                            .h(31.0)
                            .center_y()
                            .px(4.0)
                            .radius(3.0)
                            .fill(rgb(233, 236, 239))
                            .border(1.0, rgb(206, 212, 218))
                            .child(
                                text(key.clone())
                                    .font(type_::SMALL.mono())
                                    .color(t.text_muted)
                                    .truncate(),
                            ),
                    )
                    .child(el().w(4.0))
                    .child(data_value_editor(
                        field_index,
                        key,
                        value_edit,
                        original,
                        busy,
                        t,
                    )),
            );
        }
    }

    let close = {
        let mut close = el()
            .key("event-editor-close")
            .role("button")
            .label("Close")
            .focusable(!busy)
            .cursor(if busy {
                Cursor::Default
            } else {
                Cursor::Pointer
            })
            .px(3.0)
            .py(1.0)
            .child(icon(&TIMES, 13.0).color(if busy { t.text_muted } else { t.text }));
        if !busy {
            close = close.focus_on_press().press_on_return().on_press(
                |s: &mut AppState, _tx: &mut Tx| {
                    let state = &mut s.pages.bucket_detail;
                    state.edit = None;
                    state.edit_datetime_open = None;
                    state.edit_calendar_month = None;
                },
            );
        }
        close
    };

    let mut dialog = col()
        .key("editor-dialog")
        .role("dialog")
        .label(crate::i18n::tr(locale, "ui.eventEditor.editTitle"))
        .w(500.0)
        .radius(6.0)
        .fill(t.surface)
        .border(1.0, rgb(204, 204, 204))
        .child(
            row()
                .w_full()
                .center_y()
                .px(16.0)
                .py(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], rgb(222, 226, 230))
                .child(
                    text(crate::i18n::tr(locale, "ui.eventEditor.editTitle"))
                        .font(type_::H5)
                        .color(t.text),
                )
                .child(spacer())
                .child(close),
        )
        .child(rows);

    if draft.ready {
        let buttons = row()
            .w_full()
            .justify_between()
            .px(16.0)
            .py(12.0)
            .child(editor_button(
                "event-delete",
                crate::i18n::tr(locale, "common.delete").into(),
                &TRASH,
                t.danger,
                rgb(200, 35, 51),
                !busy,
                t,
                |s, _tx| {
                    if s.pages.bucket_detail.edit_busy {
                        return;
                    }
                    let Some(draft) = s.pages.bucket_detail.edit.clone() else {
                        return;
                    };
                    if !draft.ready {
                        return;
                    }
                    if let Route::Bucket { id } = s.route.clone() {
                        start_edit_mutation(
                            s,
                            &id,
                            draft.clone(),
                            EditMutation::Delete(draft.event_id),
                            false,
                        );
                    }
                },
            ))
            .child(
                row()
                    .gap(8.0)
                    .child(editor_button(
                        "event-cancel",
                        crate::i18n::tr(locale, "common.cancel").into(),
                        &TIMES,
                        rgb(108, 117, 125),
                        rgb(90, 98, 104),
                        !busy,
                        t,
                        |s, _tx| {
                            if !s.pages.bucket_detail.edit_busy {
                                let state = &mut s.pages.bucket_detail;
                                state.edit = None;
                                state.edit_datetime_open = None;
                                state.edit_calendar_month = None;
                            }
                        },
                    ))
                    .child(editor_button(
                        "event-save",
                        crate::i18n::tr(locale, "common.save").into(),
                        &SAVE,
                        t.primary,
                        rgb(0, 105, 217),
                        !busy,
                        t,
                        |s, _tx| {
                            if s.pages.bucket_detail.edit_busy {
                                return;
                            }
                            let Some(draft) = s.pages.bucket_detail.edit.clone() else {
                                return;
                            };
                            if !draft.ready {
                                return;
                            }
                            match build_event(
                                &draft,
                                crate::i18n::tr(
                                    &crate::effective_locale(s),
                                    "ui.eventEditor.invalidStart",
                                ),
                                crate::i18n::tr(
                                    &crate::effective_locale(s),
                                    "ui.eventEditor.invalidEnd",
                                ),
                            ) {
                                Ok(event) => {
                                    if let Route::Bucket { id } = s.route.clone() {
                                        start_edit_mutation(
                                            s,
                                            &id,
                                            draft,
                                            EditMutation::Save(event),
                                            true,
                                        );
                                    }
                                }
                                Err(message) => {
                                    if let Some(failed) = s.pages.bucket_detail.edit.as_mut() {
                                        failed.error = Some(message);
                                    }
                                }
                            }
                        },
                    )),
            );
        dialog = dialog
            .child(hairline(rgb(222, 226, 230)).w_full())
            .child(buttons);
    }

    el().key("editor-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .modal(true, |s: &mut AppState| {
            if !s.pages.bucket_detail.edit_busy {
                let state = &mut s.pages.bucket_detail;
                state.edit = None;
                state.edit_datetime_open = None;
                state.edit_calendar_month = None;
            }
        })
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.5,
        })
        .center()
        .child(dialog)
}

/// JavaScript `parseFloat`, as used by Vue's `.number` input modifier: it
/// consumes the longest valid numeric prefix rather than requiring the whole
/// input to parse. The caller keeps the original string when there is no
/// numeric prefix, matching Vue's fallback.
fn js_parse_float_prefix(text: &str) -> Option<f64> {
    let input = text.trim_start();
    let bytes = input.as_bytes();
    let mut index = 0;
    if matches!(bytes.get(index), Some(b'+') | Some(b'-')) {
        index += 1;
    }
    if input[index..].starts_with("Infinity") {
        let sign = if input.starts_with('-') { -1.0 } else { 1.0 };
        return Some(sign * f64::INFINITY);
    }

    let digits_start = index;
    while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
        index += 1;
    }
    let before_digits = index - digits_start;
    let mut after_digits = 0;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let fraction_start = index;
        while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
            index += 1;
        }
        after_digits = index - fraction_start;
    }
    if before_digits + after_digits == 0 {
        return None;
    }

    let mut end = index;
    if matches!(bytes.get(index), Some(b'e') | Some(b'E')) {
        let exponent_marker = index;
        index += 1;
        if matches!(bytes.get(index), Some(b'+') | Some(b'-')) {
            index += 1;
        }
        let exponent_start = index;
        while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
            index += 1;
        }
        if index > exponent_start {
            end = index;
        } else {
            // parseFloat('1e') is 1: an incomplete exponent is not consumed.
            end = exponent_marker;
        }
    }
    input[..end].parse::<f64>().ok()
}

fn vue_number_input_value(text: &str) -> serde_json::Value {
    match js_parse_float_prefix(text) {
        Some(value) if value.is_finite() => serde_json::json!(value),
        // Browser JSON serialization turns Infinity into null. NaN cannot be
        // produced by parseFloat text that passes its numeric-prefix grammar.
        Some(_) => serde_json::Value::Null,
        None => serde_json::Value::String(text.to_string()),
    }
}

fn build_event(
    draft: &EditDraft,
    invalid_start: &'static str,
    invalid_end: &'static str,
) -> Result<Event, String> {
    let start = parse_dt(&draft.start.text).map_err(|_| invalid_start.to_string())?;
    let end = parse_dt(&draft.end.text).map_err(|_| invalid_end.to_string())?;
    // EventEditor.vue performs no start/end ordering validation: its computed
    // setter simply writes the resulting (possibly negative) duration and the
    // server response is the authority. Keep that behavior rather than adding
    // a client-side rejection upstream does not have.
    let duration = end - start;
    let mut data = serde_json::Map::new();
    for (key, value_edit, original) in &draft.data_fields {
        let text = value_edit.text.clone();
        let value = match original {
            serde_json::Value::Bool(_) => serde_json::Value::Bool(text.trim() == "true"),
            // JavaScript has one number type. Vue's `.number` modifier can
            // change an originally integral field to a fractional number, and
            // unparsable input falls back to a string instead of producing a
            // local validation error.
            serde_json::Value::Number(_) => vue_number_input_value(&text),
            serde_json::Value::String(_) => serde_json::Value::String(text),
            // Non-scalar values have no upstream editor control; keep the
            // authoritative server's value byte-for-byte instead of coercing
            // editable JSON text into a string.
            other => other.clone(),
        };
        data.insert(key.clone(), value);
    }
    Ok(Event {
        id: Some(draft.event_id),
        timestamp: start,
        duration,
        data,
    })
}

fn editor_button(
    key: &'static str,
    label: String,
    glyph: &'static Icon,
    fill: Color,
    hover: Color,
    enabled: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut button = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .px(12.0)
        .py(6.0)
        .radius(4.0)
        .fill(fill)
        .opacity(if enabled { 1.0 } else { 0.65 })
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(icon(glyph, 13.0).color(Color::WHITE))
                .child(text(label).font(type_::BODY).color(Color::WHITE)),
        );
    if enabled {
        button = button
            .focus_on_press()
            .press_on_return()
            .hover_fill(hover)
            .on_press(on_press);
    }
    button
}

fn wall_datetime(date: NaiveDate, time: Option<NaiveTime>) -> Option<DateTime<Utc>> {
    let time = time.unwrap_or_else(|| NaiveTime::from_hms_opt(0, 0, 0).unwrap());
    let naive = date.and_time(time);
    Some(
        Local
            .from_local_datetime(&naive)
            .single()?
            .with_timezone(&Utc),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RangeStatus {
    Empty,
    Invalid,
    TooLong,
    Valid,
}

/// Parse the date-only range exactly as Bucket.vue's InputTimeInterval does:
/// the start date is local midnight and an omitted end date means the start
/// date; the end date is inclusive by ending at the following local midnight.
fn parse_range_dates(state: &State) -> (RangeStatus, Option<(DateTime<Utc>, DateTime<Utc>)>) {
    let start_text = state.range_start_date.text.trim();
    if start_text.is_empty() {
        return (RangeStatus::Empty, None);
    }
    let Ok(start_date) = NaiveDate::parse_from_str(start_text, "%Y-%m-%d") else {
        return (RangeStatus::Invalid, None);
    };
    let end_text = state.range_end_date.text.trim();
    let end_date = if end_text.is_empty() {
        start_date
    } else {
        match NaiveDate::parse_from_str(end_text, "%Y-%m-%d") {
            Ok(date) => date,
            Err(_) => return (RangeStatus::Invalid, None),
        }
    };
    if end_date < start_date {
        return (RangeStatus::Invalid, None);
    }
    let Some(start) = wall_datetime(start_date, None) else {
        return (RangeStatus::Invalid, None);
    };
    let Some(end) = wall_datetime(end_date + Duration::days(1), None) else {
        return (RangeStatus::Invalid, None);
    };
    if end - start > Duration::days(31) {
        return (RangeStatus::TooLong, None);
    }
    (RangeStatus::Valid, Some((start, end)))
}

fn emit_last_duration(state: &mut State) {
    let end = Utc::now();
    state.range_end = Some(end);
    state.range_start =
        Some(end - Duration::milliseconds((state.duration_hours * 3600_000.0) as i64));
    state.last_update = Some(end);
}

fn refresh_interval_selection(state: &mut State) -> bool {
    if state.last_duration_mode {
        emit_last_duration(state);
        true
    } else {
        apply_range(state)
    }
}

fn apply_range(state: &mut State) -> bool {
    let (status, range) = parse_range_dates(state);
    if let Some((start, end)) = range {
        state.range_start = Some(start);
        state.range_end = Some(end);
        state.last_update = Some(Utc::now());
        true
    } else {
        debug_assert_ne!(status, RangeStatus::Valid);
        false
    }
}

fn shift_range_inputs(state: &mut State, days: i64) -> bool {
    let Ok(start_date) = NaiveDate::parse_from_str(state.range_start_date.text.trim(), "%Y-%m-%d")
    else {
        return false;
    };
    let end_date = if state.range_end_date.text.trim().is_empty() {
        start_date
    } else {
        match NaiveDate::parse_from_str(state.range_end_date.text.trim(), "%Y-%m-%d") {
            Ok(date) => date,
            Err(_) => return false,
        }
    };
    let shifted_start = start_date + Duration::days(days);
    let shifted_end = end_date + Duration::days(days);
    state.range_start_date = TextEdit::new(shifted_start.format("%Y-%m-%d").to_string());
    state.range_end_date = TextEdit::new(shifted_end.format("%Y-%m-%d").to_string());
    apply_range(state)
}

fn set_range_today(state: &mut State) -> bool {
    let today = Local::now().date_naive();
    state.range_start_date = TextEdit::new(today.format("%Y-%m-%d").to_string());
    state.range_end_date = TextEdit::new(today.format("%Y-%m-%d").to_string());
    apply_range(state)
}

fn input_shell(child: El, width: f32, t: AwTheme) -> El {
    el().w(width)
        .h(31.0)
        .px(6.0)
        .center_y()
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(206, 212, 218))
        .child(child)
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let id = match &s.route {
        Route::Bucket { id } => id.clone(),
        _ => "unknown".to_string(),
    };
    let state = &s.pages.bucket_detail;
    let Some(core) = s.core_ready() else {
        let mut page = page_card("page-bucket_detail", t).child(page_title(id.clone(), t));
        page = match &s.core {
            Load::Error(error) => page.child(
                row()
                    .w_full()
                    .mt(10.0)
                    .px(12.0)
                    .py(8.0)
                    .radius(4.0)
                    .fill(rgb(248, 215, 218))
                    .border(1.0, rgb(245, 198, 203))
                    .child(
                        text(crate::i18n::interpolate(
                            crate::i18n::tr(&locale, "ui.bucketDetail.loadError"),
                            &[("error", error.as_str())],
                        ))
                        .font(type_::BODY)
                        .color(rgb(114, 28, 36)),
                    ),
            ),
            _ => page.child(
                text(crate::i18n::tr(&locale, "ui.bucketDetail.loading"))
                    .font(type_::BODY)
                    .color(t.text_muted)
                    .mt(14.0),
            ),
        };
        return page;
    };

    let bucket = core.buckets.get(&id);
    if bucket.is_none() {
        let mut page = page_card("page-bucket_detail", t).child(page_title(id.clone(), t));
        page = page.child(
            row()
                .w_full()
                .mt(10.0)
                .px(12.0)
                .py(8.0)
                .radius(4.0)
                .fill(rgb(255, 243, 205))
                .border(1.0, rgb(255, 238, 186))
                .child(
                    row()
                        .gap(4.0)
                        .child(
                            text(crate::i18n::interpolate(
                                crate::i18n::tr(&locale, "extraViews.bucket.notFound"),
                                &[("id", id.as_str())],
                            ))
                            .font(type_::BODY)
                            .color(rgb(133, 100, 4)),
                        )
                        .child(
                            text(crate::i18n::tr(&locale, "extraViews.bucket.seeAll"))
                                .font(type_::BODY)
                                .color(t.primary)
                                .cursor(Cursor::Pointer)
                                .role("link")
                                .label(crate::i18n::tr(&locale, "extraViews.bucket.seeAll"))
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                    s.set_route(Route::Buckets);
                                }),
                        ),
                ),
        );
        return page;
    }
    let bucket = bucket.unwrap();

    let mut page = page_card("page-bucket_detail", t)
        .gap(0.0)
        .child(page_title(id.clone(), t).mb(10.0));

    // Metadata table. Upstream's iso8601 filter renders second precision in
    // the timestamp's original offset; first/last event echoes the server's UTC Z form.
    let created = bucket
        .created
        .map(|c| {
            // The Rust API model has already normalized the server's timestamp
            // to UTC. Preserve that offset (`+00:00`), as moment.parseZone does,
            // rather than silently rewriting it to the viewer's local zone.
            c.with_timezone(&Utc)
                .format("%Y-%m-%dT%H:%M:%S%:z")
                .to_string()
        })
        .unwrap_or_else(|| "unknown".into());
    let count_loaded = state.loaded_for.as_deref() == Some(id.as_str());
    let eventcount = if count_loaded {
        state
            .eventcount
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".into())
    } else {
        "?".into()
    };
    let data_str = if bucket.data.is_empty() {
        "{}".to_string()
    } else {
        serde_json::to_string_pretty(&bucket.data).unwrap_or_else(|_| "{}".into())
    };
    let mut meta = col().w_full().gap(1.0);
    meta = meta.child(meta_row(
        crate::i18n::tr(&locale, "ui.bucketDetail.type"),
        bucket._type.clone(),
        false,
        t,
    ));
    meta = meta.child(meta_row(
        crate::i18n::tr(&locale, "ui.bucketDetail.client"),
        bucket.client.clone(),
        false,
        t,
    ));
    meta = meta.child(meta_row(
        crate::i18n::tr(&locale, "ui.bucketDetail.hostname"),
        bucket.hostname.clone(),
        false,
        t,
    ));
    meta = meta.child(meta_row(
        crate::i18n::tr(&locale, "ui.bucketDetail.created"),
        created,
        false,
        t,
    ));
    if bucket.metadata.start.is_some() || bucket.metadata.end.is_some() {
        let first = bucket
            .metadata
            .start
            .map(|t2| {
                t2.with_timezone(&Utc)
                    .format("%Y-%m-%dT%H:%M:%SZ")
                    .to_string()
            })
            .unwrap_or_else(|| "?".into());
        let last = bucket
            .metadata
            .end
            .map(|t2| {
                t2.with_timezone(&Utc)
                    .format("%Y-%m-%dT%H:%M:%SZ")
                    .to_string()
            })
            .unwrap_or_else(|| "?".into());
        meta = meta.child(meta_row(
            crate::i18n::tr(&locale, "ui.bucketDetail.firstLastEvent"),
            format!("{first} / {last}"),
            false,
            t,
        ));
    }
    meta = meta.child(meta_row(
        crate::i18n::tr(&locale, "ui.bucketDetail.eventCount"),
        eventcount,
        false,
        t,
    ));
    meta = meta.child(meta_row(
        crate::i18n::tr(&locale, "ui.bucketDetail.data"),
        data_str,
        true,
        t,
    ));
    page = page.child(meta);

    // input-timeinterval port: the Mode radio group, quick durations or
    // explicit range inputs, and the refresh control with its last-update note.
    let selection = current_selection(state);
    let (range_status, _) = parse_range_dates(state);
    let apply_enabled = !state.last_duration_mode && range_status == RangeStatus::Valid;

    let mode_row = row()
        .w_full()
        .center_y()
        .mt(12.0)
        .child(
            text(crate::i18n::tr(&locale, "ui.timeInterval.mode"))
                .font(type_::LABEL)
                .color(t.text)
                .w(76.0),
        )
        .child(
            row()
                .child(
                    seg_button(
                        "mode-last".into(),
                        crate::i18n::tr(&locale, "ui.timeInterval.lastDuration").into(),
                        state.last_duration_mode,
                        t,
                        |s, _tx| {
                            {
                                let state = &mut s.pages.bucket_detail;
                                state.last_duration_mode = true;
                                emit_last_duration(state);
                            }
                            if let Route::Bucket { id } = s.route.clone() {
                                load_range_events(s, &id);
                            }
                        },
                    )
                    .w(181.0)
                    .center(),
                )
                .child(
                    el().ml(-1.0).child(
                        seg_button(
                            "mode-range".into(),
                            crate::i18n::tr(&locale, "ui.timeInterval.dateRange").into(),
                            !state.last_duration_mode,
                            t,
                            |s, _tx| {
                                // Upstream starts range mode with empty date inputs; it does not
                                // invent a 24h range. The prior emitted range remains active
                                // until Apply or a shift control produces a valid one.
                                s.pages.bucket_detail.last_duration_mode = false;
                            },
                        )
                        .w(181.0)
                        .center(),
                    ),
                ),
        )
        .child(spacer())
        .child(
            col()
                .child(
                    row().w_full().justify_end().child(
                        el().key("bucket-refresh")
                            .role("button")
                            .label(crate::i18n::tr(&locale, "ui.timeInterval.refresh"))
                            .focusable(true)
                            .focus_on_press()
                            .press_on_return()
                            .cursor(Cursor::Pointer)
                            .px(8.0)
                            .py(4.0)
                            .radius(4.0)
                            .fill(t.surface)
                            .hover_fill(t.surface_muted)
                            .border(1.0, rgb(52, 58, 64))
                            .child(
                                row()
                                    .center_y()
                                    .gap(4.0)
                                    .child(icon(&SYNC, 11.0).color(rgb(52, 58, 64)))
                                    .child(
                                        text(crate::i18n::tr(&locale, "ui.timeInterval.refresh"))
                                            .font(type_::LABEL)
                                            .color(rgb(52, 58, 64)),
                                    ),
                            )
                            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                // InputTimeInterval.refresh() re-emits the control's current
                                // value. In range mode that applies valid edited dates even
                                // when Apply was not pressed; invalid/incomplete input emits
                                // nothing and therefore does not reload or touch lastUpdate.
                                if !refresh_interval_selection(&mut s.pages.bucket_detail) {
                                    return;
                                }
                                s.force_refresh = true;
                                if let Route::Bucket { id } = s.route.clone() {
                                    prefetch(s, &id);
                                }
                            }),
                    ),
                )
                .child(
                    row().w_full().justify_end().pt(4.0).child(
                        text(
                            state
                                .last_update
                                .map(|updated| {
                                    format!(
                                        "{}: {}",
                                        crate::i18n::tr(&locale, "ui.timeInterval.lastUpdate"),
                                        upstream_friendly_time(updated)
                                    )
                                })
                                .unwrap_or_default(),
                        )
                        .font(type_::SMALL)
                        .color(t.text_muted),
                    ),
                ),
        );
    if !state.last_duration_mode {
        let warning = match range_status {
            RangeStatus::Invalid => {
                Some(crate::i18n::tr(&locale, "ui.timeInterval.invalidRange").to_string())
            }
            RangeStatus::TooLong => Some(crate::i18n::interpolate(
                crate::i18n::tr(&locale, "ui.timeInterval.tooLong"),
                &[("days", "31")],
            )),
            RangeStatus::Empty | RangeStatus::Valid => None,
        };
        if let Some(warning) = warning {
            page = page.child(
                row()
                    .w_full()
                    .mt(8.0)
                    .px(12.0)
                    .py(8.0)
                    .radius(4.0)
                    .fill(rgb(255, 243, 205))
                    .border(1.0, rgb(255, 238, 186))
                    .child(text(warning).font(type_::BODY).color(rgb(133, 100, 4))),
            );
        }
    }
    page = page.child(mode_row);

    let mut range_row = row().w_full().center_y().mt(8.0).child(
        text(crate::i18n::tr(&locale, "ui.timeInterval.range"))
            .font(type_::LABEL)
            .color(t.text)
            .w(76.0),
    );
    if state.last_duration_mode {
        let mut first = true;
        for hours in DURATIONS {
            let pill = seg_button(
                format!("duration-{hours}"),
                duration_label(hours),
                (state.duration_hours - hours).abs() < 0.001,
                t,
                move |s, _tx| {
                    {
                        let state = &mut s.pages.bucket_detail;
                        state.duration_hours = hours;
                        state.last_duration_mode = true;
                        emit_last_duration(state);
                    }
                    if let Route::Bucket { id } = s.route.clone() {
                        load_range_events(s, &id);
                    }
                },
            );
            range_row = range_row.child(if first {
                first = false;
                pill
            } else {
                el().ml(-1.0).child(pill)
            });
        }
    } else {
        range_row = range_row
            .child(input_shell(
                text_input(&state.range_start_date, type_::LABEL)
                    .key("range-start-date")
                    .label(crate::i18n::tr(&locale, "ui.timeInterval.startDate"))
                    .single_line()
                    .color(t.text)
                    .on_edit(|s: &mut AppState| &mut s.pages.bucket_detail.range_start_date),
                100.0,
                t,
            ))
            .child(el().w(4.0))
            .child(input_shell(
                text_input(&state.range_end_date, type_::LABEL)
                    .key("range-end-date")
                    .label(crate::i18n::tr(&locale, "ui.timeInterval.endDate"))
                    .single_line()
                    .color(t.text)
                    .on_edit(|s: &mut AppState| &mut s.pages.bucket_detail.range_end_date),
                100.0,
                t,
            ))
            .child(el().w(6.0))
            .child(small_button(
                "apply-range".into(),
                crate::i18n::tr(&locale, "ui.timeInterval.apply").into(),
                apply_enabled,
                t,
                |s, _tx| {
                    if apply_range(&mut s.pages.bucket_detail)
                        && let Route::Bucket { id } = s.route.clone()
                    {
                        load_range_events(s, &id);
                    }
                },
            ));
    }
    page = page.child(range_row);

    if !state.last_duration_mode {
        let mut shift_row = row()
            .w_full()
            .center_y()
            .mt(8.0)
            .child(text("Shift").font(type_::LABEL).color(t.text).w(76.0));
        for (label, days) in [("-1w", -7), ("-1d", -1)] {
            shift_row = shift_row.child(small_button(
                format!("shift-{label}"),
                label.to_string(),
                true,
                t,
                move |s, _tx| {
                    if shift_range_inputs(&mut s.pages.bucket_detail, days)
                        && let Route::Bucket { id } = s.route.clone()
                    {
                        load_range_events(s, &id);
                    }
                },
            ));
        }
        shift_row = shift_row.child(small_button(
            "shift-today".into(),
            "Today".into(),
            true,
            t,
            |s, _tx| {
                if set_range_today(&mut s.pages.bucket_detail)
                    && let Route::Bucket { id } = s.route.clone()
                {
                    load_range_events(s, &id);
                }
            },
        ));
        for (label, days) in [("+1d", 1), ("+1w", 7)] {
            shift_row = shift_row.child(small_button(
                format!("shift-{label}"),
                label.to_string(),
                true,
                t,
                move |s, _tx| {
                    if shift_range_inputs(&mut s.pages.bucket_detail, days)
                        && let Route::Bucket { id } = s.route.clone()
                    {
                        load_range_events(s, &id);
                    }
                },
            ));
        }
        page = page.child(shift_row);
    }

    // Events intersecting the selected range; fall back to the most recent
    // events when the range is empty but the bucket has data (upstream #136).
    // aw-server returns events newest first, so the list does too.
    let mut day_events: Vec<Event> = core.bucket_events(&id).to_vec();
    day_events.sort_by_key(|e| std::cmp::Reverse(e.timestamp));
    let exact_key = range_key(&id, selection);
    let exact_events_available =
        state.range_events_key.as_ref() == Some(&exact_key) && !state.range_events_failed;
    let source_events = if exact_events_available {
        state.range_events.clone()
    } else if state.range_loader.is_pending()
        || state.range_events_failed
        || state.loaded_for.as_deref() == Some(id.as_str())
    {
        // Bucket.vue clears `events` as soon as the date range changes. Rows
        // from the prior interval (or the unrelated core day snapshot) must
        // never remain visible while the exact range request is pending or
        // after it fails.
        Vec::new()
    } else {
        // Fixture scenes that never started the server-backed prefetch retain
        // the previous core-day approximation rather than blanking.
        day_events.clone()
    };
    let in_range: Vec<Event> = source_events
        .iter()
        .filter(|e| {
            let end = e.timestamp + e.duration;
            end > selection.0 && e.timestamp < selection.1
        })
        .cloned()
        .collect();
    // Upstream gates the recent-events fallback solely on the bucket metadata's
    // last-event timestamp (`this.bucket.metadata && this.bucket.metadata.end`).
    let has_data = bucket.metadata.end.is_some();
    let showing_fallback = exact_events_available && in_range.is_empty() && has_data;
    let events: Vec<Event> = if showing_fallback {
        if !state.recent_events.is_empty() {
            state.recent_events.clone()
        } else if !state.detail_loader.is_pending() {
            // Without a navigation prefetch (fixture scenes, deep links) the
            // day-range events are the best local approximation of the bucket's
            // most recent events.
            day_events.iter().take(100).cloned().collect()
        } else {
            // The exact range is empty, but the recent-events answer is still
            // in flight. Upstream publishes only the complete fallback refresh;
            // do not flash unrelated day rows in the meantime.
            Vec::new()
        }
    } else {
        in_range
    };
    if showing_fallback {
        if let Some(first) = events.first() {
            page = page.child(
                row()
                    .w_full()
                    .mt(10.0)
                    .px(12.0)
                    .py(8.0)
                    .radius(4.0)
                    .fill(rgb(209, 236, 241))
                    .border(1.0, rgb(190, 229, 235))
                    .child(
                        text(format!(
                            "{} {}{}",
                            crate::i18n::tr(&locale, "extraViews.bucket.noEventsPrefix"),
                            upstream_friendly_time(first.timestamp),
                            crate::i18n::interpolate(
                                crate::i18n::tr(&locale, "extraViews.bucket.noEventsSuffix"),
                                &[("count", events.len().to_string().as_str())],
                            )
                        ))
                        .font(type_::BODY)
                        .color(rgb(12, 84, 96)),
                    ),
            );
        }
    }

    // Timeline visualization.
    page = page.child(col().w_full().mt(12.0).child(timeline(
        &events,
        selection,
        &bucket._type,
        &core.settings,
        t,
    )));

    // Event list card.
    let total = events.len();
    let shown = total.min(state.limit);
    let expanded = state.expanded;
    let mut card = col()
        .key("event-list-card")
        .w_full()
        .mt(14.0)
        .radius(6.0)
        .border(1.0, rgb(223, 223, 223))
        .fill(t.surface)
        .child(
            row()
                .w_full()
                .center_y()
                .px(16.0)
                .py(8.0)
                .fill(rgb(247, 247, 247))
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(
                    text(crate::i18n::tr(&locale, "ui.eventList.title"))
                        .font(type_::H4)
                        .color(t.text),
                )
                .child(
                    text(format!(
                        "  {}",
                        crate::i18n::interpolate(
                            crate::i18n::tr(&locale, "ui.eventList.showing"),
                            &[
                                ("shown", shown.to_string().as_str()),
                                ("total", total.to_string().as_str()),
                            ],
                        )
                    ))
                    .font(type_::BODY)
                    .color(rgb(102, 102, 102)),
                )
                .child(spacer())
                .child(secondary_button(
                    "expand-toggle".into(),
                    if expanded {
                        crate::i18n::tr(&locale, "ui.eventList.condense").to_string()
                    } else {
                        crate::i18n::tr(&locale, "ui.eventList.expand").to_string()
                    },
                    t,
                    |s, _tx| {
                        s.pages.bucket_detail.expanded = !s.pages.bucket_detail.expanded;
                    },
                )),
        );

    let base_list = col().key("event-list").w_full();
    let mut list = if expanded {
        base_list
    } else {
        base_list.h(LIST_H).scroll(ScrollSpec::default())
    };
    for (index, event) in events.iter().take(shown).enumerate() {
        list = list.child(event_row(
            event,
            index,
            true,
            index + 1 == shown,
            &locale,
            t,
        ));
    }
    card = card.child(list);

    if total > shown {
        let remaining = (total - shown).min(PAGE_SIZE);
        card = card.child(
            row()
                .w_full()
                .justify_center()
                .px(12.0)
                .py(8.0)
                .child(small_button(
                    "show-more".into(),
                    crate::i18n::interpolate(
                        crate::i18n::tr(&locale, "ui.eventList.showMore"),
                        &[("count", remaining.to_string().as_str())],
                    ),
                    true,
                    t,
                    |s, _tx| {
                        s.pages.bucket_detail.limit += PAGE_SIZE;
                    },
                )),
        );
    }
    page = page.child(card);

    if let Some(draft) = &state.edit {
        page = page.child(editor_modal(
            &id,
            draft,
            state.edit_busy,
            state.edit_datetime_open,
            state.edit_calendar_month,
            &locale,
            t,
        ));
    } else if state.edit_loading {
        let close_loading = |s: &mut AppState| {
            s.pages.bucket_detail.edit_load_loader.cancel();
            s.pages.bucket_detail.edit_loading = false;
        };
        page = page.child(
            el().key("editor-loading-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .modal(true, move |s: &mut AppState| close_loading(s))
                .fill(Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.5,
                })
                .center()
                .child(
                    col()
                        .key("editor-loading-dialog")
                        .role("dialog")
                        .label(crate::i18n::tr(&locale, "ui.eventEditor.editTitle"))
                        .w(500.0)
                        .radius(6.0)
                        .fill(t.surface)
                        .border(1.0, rgb(204, 204, 204))
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .px(16.0)
                                .py(12.0)
                                .border_sides([0.0, 0.0, 1.0, 0.0], rgb(222, 226, 230))
                                .child(
                                    text(crate::i18n::tr(&locale, "ui.eventEditor.editTitle"))
                                        .font(type_::H5)
                                        .color(t.text),
                                )
                                .child(spacer())
                                .child(
                                    el().key("editor-loading-close")
                                        .role("button")
                                        .label("Close")
                                        .focusable(true)
                                        .focus_on_press()
                                        .press_on_return()
                                        .cursor(Cursor::Pointer)
                                        .px(3.0)
                                        .py(1.0)
                                        .child(icon(&TIMES, 13.0).color(t.text))
                                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                            s.pages.bucket_detail.edit_load_loader.cancel();
                                            s.pages.bucket_detail.edit_loading = false;
                                        }),
                                ),
                        )
                        .child(
                            row().w_full().px(16.0).py(16.0).child(
                                text(crate::i18n::tr(&locale, "ui.eventEditor.loading"))
                                    .font(type_::BODY)
                                    .color(t.text),
                            ),
                        ),
                ),
        );
    }

    page.on_mount(|s: &mut AppState, _tx: &mut Tx| {
        let bucket_id = match &s.route {
            Route::Bucket { id } => id.clone(),
            _ => return,
        };
        if s.pages.bucket_detail.loaded_for.as_deref() != Some(bucket_id.as_str()) {
            prefetch(s, &bucket_id);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_test_event(draft: &EditDraft) -> Result<Event, String> {
        build_event(
            draft,
            "Start must be a valid datetime.",
            "End must be a valid datetime.",
        )
    }

    #[test]
    fn date_range_end_is_inclusive_and_capped() {
        let mut state = State::default();
        state.range_start_date.replace_text("2024-01-10");
        state.range_end_date.replace_text("");
        let (status, range) = parse_range_dates(&state);
        assert_eq!(status, RangeStatus::Valid);
        let (start, end) = range.expect("valid range");
        assert_eq!(end - start, Duration::hours(24));

        state.range_end_date.replace_text("2024-03-01");
        let (status, _) = parse_range_dates(&state);
        assert_eq!(status, RangeStatus::TooLong);
    }

    #[test]
    fn editor_preserves_scalar_json_types() {
        let draft = EditDraft {
            event_id: 7,
            start: TextEdit::new("2024-01-01T00:00:00+00:00"),
            end: TextEdit::new("2024-01-01T00:00:02+00:00"),
            data_fields: vec![
                (
                    "running".into(),
                    TextEdit::new("true"),
                    serde_json::json!(true),
                ),
                ("count".into(), TextEdit::new("3"), serde_json::json!(1)),
                (
                    "label".into(),
                    TextEdit::new("work"),
                    serde_json::json!("old"),
                ),
            ],
            error: None,
            ready: true,
        };
        let event = build_test_event(&draft).expect("event");
        assert_eq!(event.id, Some(7));
        assert_eq!(event.duration, Duration::seconds(2));
        assert_eq!(event.data.get("running"), Some(&serde_json::json!(true)));
        assert_eq!(
            event.data.get("count").and_then(serde_json::Value::as_f64),
            Some(3.0)
        );
        assert_eq!(event.data.get("label"), Some(&serde_json::json!("work")));
    }

    #[test]
    fn editor_preserves_nested_values_without_a_control() {
        let nested = serde_json::json!({"inner": [1, 2]});
        let draft = EditDraft {
            event_id: 8,
            start: TextEdit::new("2024-01-01T00:00:00+00:00"),
            end: TextEdit::new("2024-01-01T00:00:02+00:00"),
            data_fields: vec![("nested".into(), TextEdit::new("not json"), nested.clone())],
            error: None,
            ready: true,
        };
        let event = build_test_event(&draft).expect("event");
        assert_eq!(event.data.get("nested"), Some(&nested));
    }

    #[test]
    fn editor_validation_rejects_bad_datetime_but_allows_upstream_negative_duration() {
        let mut draft = EditDraft {
            event_id: 9,
            start: TextEdit::new("not a datetime"),
            end: TextEdit::new("2024-01-01T00:00:02+00:00"),
            data_fields: Vec::new(),
            error: None,
            ready: true,
        };
        assert_eq!(
            build_test_event(&draft).unwrap_err(),
            "Start must be a valid datetime."
        );

        draft.start.replace_text("2024-01-01T00:00:02+00:00");
        let event = build_test_event(&draft).expect("upstream permits reversed datetimes");
        assert_eq!(event.duration, Duration::zero());
        draft.end.replace_text("2024-01-01T00:00:00+00:00");
        let event = build_test_event(&draft).expect("upstream permits negative durations");
        assert_eq!(event.duration, Duration::seconds(-2));
    }

    #[test]
    fn editor_number_input_matches_vue_number_modifier_type_behavior() {
        assert_eq!(vue_number_input_value("3.5"), serde_json::json!(3.5));
        assert_eq!(vue_number_input_value("3abc"), serde_json::json!(3.0));
        assert_eq!(vue_number_input_value("1e"), serde_json::json!(1.0));
        assert_eq!(
            vue_number_input_value("abc"),
            serde_json::Value::String("abc".into())
        );
        assert_eq!(
            vue_number_input_value(""),
            serde_json::Value::String(String::new())
        );
        assert_eq!(vue_number_input_value("Infinity"), serde_json::Value::Null);
    }

    #[test]
    fn draft_editor_uses_local_offset_text_for_the_same_instant() {
        let timestamp = DateTime::parse_from_rfc3339("2024-06-15T13:45:30+00:00")
            .expect("timestamp")
            .with_timezone(&Utc);
        let event = Event {
            id: Some(11),
            timestamp,
            duration: Duration::seconds(90),
            data: serde_json::Map::new(),
        };
        let draft = draft_from_event(&event);
        assert!(draft.ready);
        assert!(!draft.start.text.ends_with('Z'));
        assert_eq!(
            parse_dt(&draft.start.text).expect("start parses"),
            timestamp
        );
        assert_eq!(
            parse_dt(&draft.end.text).expect("end parses"),
            timestamp + Duration::seconds(90)
        );
    }

    #[test]
    fn range_request_state_resets_stale_rows_and_pagination() {
        let mut state = State::default();
        state.limit = 300;
        state.range_events_key = Some(("bucket".into(), 1, 2));
        state.range_events_failed = true;
        begin_range_request(&mut state);
        assert_eq!(state.limit, PAGE_SIZE);
        assert_eq!(state.range_events_key, None);
        assert!(!state.range_events_failed);
    }

    #[test]
    fn calendar_date_choice_preserves_the_wall_time() {
        let mut state = State::default();
        state.edit = Some(EditDraft {
            event_id: 12,
            start: TextEdit::new("2024-06-15T13:45:30+00:00"),
            end: TextEdit::new("2024-06-15T14:45:30+00:00"),
            data_fields: Vec::new(),
            error: None,
            ready: true,
        });
        let original_time = parse_dt("2024-06-15T13:45:30+00:00")
            .expect("original")
            .with_timezone(&Local)
            .time();
        set_editor_date(
            &mut state,
            EditorDateTimeField::Start,
            NaiveDate::from_ymd_opt(2024, 6, 20).expect("date"),
        );
        let draft = state.edit.as_ref().expect("draft");
        let changed = parse_dt(&draft.start.text)
            .expect("changed")
            .with_timezone(&Local);
        assert_eq!(
            changed.date_naive(),
            NaiveDate::from_ymd_opt(2024, 6, 20).unwrap()
        );
        assert_eq!(changed.time(), original_time);
    }

    #[test]
    fn month_picker_navigation_crosses_year_boundaries() {
        let jan = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let dec = NaiveDate::from_ymd_opt(2023, 12, 1).unwrap();
        let feb = NaiveDate::from_ymd_opt(2024, 2, 1).unwrap();
        assert_eq!(shift_month(jan, -1), dec);
        assert_eq!(shift_month(jan, 1), feb);
    }

    #[test]
    fn friendly_time_matches_upstream_future_fast_path() {
        let rendered = upstream_friendly_time(Utc::now() + Duration::seconds(120));
        assert_eq!(rendered, "-120s ago");
    }

    #[test]
    fn refresh_applies_valid_range_input_but_not_invalid_input() {
        let mut state = State::default();
        state.last_duration_mode = false;
        state.range_start_date.replace_text("2024-01-10");
        state.range_end_date.replace_text("2024-01-10");
        let prior_start = state.range_start;
        assert!(refresh_interval_selection(&mut state));
        assert_ne!(state.range_start, prior_start);
        assert_eq!(
            state.range_end.expect("end") - state.range_start.expect("start"),
            Duration::hours(24)
        );

        let applied_start = state.range_start;
        let applied_update = state.last_update;
        state.range_start_date.replace_text("2024-01-12");
        state.range_end_date.replace_text("2024-01-11");
        assert!(!refresh_interval_selection(&mut state));
        assert_eq!(state.range_start, applied_start);
        assert_eq!(state.last_update, applied_update);
    }

    #[test]
    fn bucket_detail_catalog_keys_exist_upstream() {
        for key in [
            "extraViews.bucket.notFound",
            "extraViews.bucket.seeAll",
            "extraViews.bucket.noEventsPrefix",
            "extraViews.bucket.noEventsSuffix",
            "ui.bucketDetail.type",
            "ui.bucketDetail.client",
            "ui.bucketDetail.hostname",
            "ui.bucketDetail.created",
            "ui.bucketDetail.firstLastEvent",
            "ui.bucketDetail.eventCount",
            "ui.bucketDetail.data",
            "ui.timeInterval.mode",
            "ui.timeInterval.lastDuration",
            "ui.timeInterval.dateRange",
            "ui.timeInterval.refresh",
            "ui.timeInterval.lastUpdate",
            "ui.timeInterval.invalidRange",
            "ui.timeInterval.tooLong",
            "ui.timeInterval.range",
            "ui.timeInterval.startDate",
            "ui.timeInterval.endDate",
            "ui.timeInterval.apply",
            "ui.eventList.title",
            "ui.eventList.showing",
            "ui.eventList.expand",
            "ui.eventList.condense",
            "ui.eventList.showMore",
            "ui.eventList.edit",
            "ui.eventEditor.editTitle",
            "ui.eventEditor.loading",
            "ui.eventEditor.bucket",
            "ui.eventEditor.start",
            "ui.eventEditor.end",
            "ui.eventEditor.duration",
            "ui.eventEditor.key",
            "ui.eventEditor.value",
            "activity.refresh",
            "common.delete",
            "common.cancel",
            "common.save",
        ] {
            assert_ne!(
                crate::i18n::tr("en", key),
                key,
                "missing upstream catalog key: {key}"
            );
        }
    }

    #[test]
    fn event_list_copy_matches_upstream_interpolation() {
        assert_eq!(
            crate::i18n::interpolate(
                crate::i18n::tr("en", "ui.eventList.showing"),
                &[("shown", "7"), ("total", "42")],
            ),
            "Showing 7 events (out of 42)"
        );
        assert_eq!(
            crate::i18n::interpolate(
                crate::i18n::tr("en", "ui.eventList.showMore"),
                &[("count", "100")],
            ),
            "Show 100 more"
        );
        assert_eq!(
            crate::i18n::interpolate(
                crate::i18n::tr("en", "extraViews.bucket.notFound"),
                &[("id", "aw-watcher-window_host")],
            ),
            "No bucket named \"aw-watcher-window_host\" was found."
        );
    }
}
