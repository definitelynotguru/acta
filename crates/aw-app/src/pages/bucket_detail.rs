use std::cell::Cell;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use rune::{
    Color, Cursor, Cx, El, Icon, Latest, LineCap, ScrollSpec, Shape, TextEdit, Tx, canvas, col, el,
    hairline, icon, row, spacer, text, text_input,
};

use rune_kit::{DateField, DateFieldState, DateValue};

use crate::AppState;
use crate::model::Load;
use crate::routes::Route;
use crate::shell::{page_card, page_title};
use crate::theme::AwTheme;

use crate::pages::buckets::util;
use crate::pages::event_editor::vue_number_input_value;
use crate::pages::event_editor_datetime::{self, EditorDateTimeField};

const PAGE_SIZE: usize = 100;
const LIST_H: f32 = 400.0;

static SYNC: Icon = Icon::svg(
    "sync",
    r#"<svg viewBox="0 0 512 512"><path d="M440.6 12.6c0-0.2 0-0.4 0-0.6 0-6.6 5.4-12 12-12h47.4c6.6 0 12 5.4 12 12v200.3c0 6.6-5.4 12-12 12h-200.2c-6.6 0-12-5.4-12-12v-47.4 0c0-6.6 5.4-12 12-12 0.2 0 0.4 0 0.6 0l101.5 4.9c-28.9-42.9-94.3-77.8-146-77.8-76.5 0-153.1 60.3-171 134.7-1.2 5.1-6.4 9.3-11.7 9.3h-49c-6.6 0-12-5.4-12-12 0-0.6 0.1-1.6 0.2-2.2 21.6-114.9 122.4-201.8 243.5-201.8h0.3c63.2 0 147.7 39.1 188.5 87.3zM255.8 432c76.5 0 153.1-60.4 171-134.7 1.2-5.1 6.4-9.3 11.7-9.3h49c6.6 0 12 5.4 12 12 0 0.6-0.1 1.6-0.2 2.2-21.6 114.9-122.4 201.8-243.6 201.8h-0.2c-63.1 0-147.5-39.1-188.4-87.2l4.1 82.6c0 0.2 0 0.4 0 0.6 0 6.6-5.4 12-12 12h0-47.3c-6.6 0-12-5.4-12-12v-200.3c0-6.6 5.4-12 12-12h200.2c6.6 0 12 5.4 12 12v47.4 0c0 6.6-5.4 12-12 12-0.2 0-0.4 0-0.6 0l-101.8-4.9c28.8 42.9 94.1 77.8 145.8 77.8h0.2z" fill="currentColor"/></svg>"#,
);
static EDIT: Icon = Icon::svg(
    "edit",
    r#"<svg viewBox="0 0 576 512"><path d="M402.6 83.2l90.2 90.2c3.8 3.8 3.8 10 0 13.8l-218.4 218.4-92.8 10.3c-12.4 1.4-22.9-9.1-21.5-21.5l10.3-92.8 218.4-218.4c3.8-3.8 10-3.8 13.8 0zM564.6 60.3c15.2 15.2 15.2 39.9 0 55.2l-35.4 35.4c-3.8 3.8-10 3.8-13.8 0l-90.2-90.2c-3.8-3.8-3.8-10 0-13.8l35.4-35.4c15.3-15.2 40-15.2 55.2 0zM384 346.2c0-3.2 1.3-6.2 3.5-8.5l40-40c7.6-7.5 20.5-2.2 20.5 8.5v157.8c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h285.8c10.7 0 16.1 12.9 8.5 20.5l-40 40c-2.3 2.2-5.3 3.5-8.5 3.5h-229.8v320h320v-101.8z" fill="currentColor"/></svg>"#,
);
static TAGS: Icon = Icon::svg(
    "tags",
    r#"<svg viewBox="0 0 640 512"><path d="M497.9 225.9c18.7 18.7 18.7 49.1 0 67.9l-204.1 204.1c-18.7 18.7-49.1 18.7-67.9 0l-211.9-211.9c-7.8-7.8-14.1-23-14.1-33.9v-204.1c0-26.5 21.5-48 48-48h204.1c11 0 26.2 6.3 33.9 14.1zM112 160c26.5 0 48-21.5 48-48s-21.5-48-48-48-48 21.5-48 48 21.5 48 48 48zM625.9 293.8l-204.1 204.1c-18.7 18.7-49.1 18.7-67.9 0l-0.4-0.4 174.1-174.1c17-17 26.4-39.6 26.4-63.6s-9.4-46.6-26.4-63.6l-196.2-196.2h48.7c11 0 26.2 6.3 33.9 14.1l211.9 211.9c18.7 18.7 18.7 49.1 0 67.9z" fill="currentColor"/></svg>"#,
);

/// Quick durations of the upstream input-timeinterval, in hours.
const DURATIONS: [f64; 10] = [0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 12.0, 24.0, 48.0];
/// EventList's 11pt fields use the browser's tighter normal line box rather
/// than the app-wide 21px label token.
const FIELD_TEXT: rune::tok::TextStyle = rune::tok::TextStyle::new(14.6667, 400.0).lh(17.5);

/// Bucket detail's `friendlytime` filter, including upstream's odd future
/// fast path: a future timestamp is rendered as a negative second count rather
/// than moment's "in ..." phrasing (visible in the oracle capture).
pub(crate) fn upstream_friendly_time(ts: DateTime<Utc>) -> String {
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

#[derive(Clone)]
pub struct EditDraft {
    pub event_id: i64,
    pub start: TextEdit,
    pub end: TextEdit,
    pub authoritative_timestamp: DateTime<Utc>,
    pub authoritative_duration: Duration,
    pub initial_start: String,
    pub initial_end: String,
    pub start_committed: bool,
    pub end_committed: bool,
    pub data_fields: Vec<(String, TextEdit, serde_json::Value)>,
    pub error: Option<String>,
    /// Whether the authoritative event was loaded and the form may be shown.
    /// Load failures keep the modal open with only its error/refresh affordance,
    /// matching EventEditor.vue's `draftReady` gate.
    pub ready: bool,
}

impl event_editor_datetime::EditorDateTimeDraft for EditDraft {
    fn datetime_text(&self, field: EditorDateTimeField) -> &TextEdit {
        match field {
            EditorDateTimeField::Start => &self.start,
            EditorDateTimeField::End => &self.end,
        }
    }

    fn datetime_text_mut(&mut self, field: EditorDateTimeField) -> &mut TextEdit {
        match field {
            EditorDateTimeField::Start => &mut self.start,
            EditorDateTimeField::End => &mut self.end,
        }
    }

    fn datetime_committed(&mut self, field: EditorDateTimeField) {
        match field {
            EditorDateTimeField::Start => self.start_committed = true,
            EditorDateTimeField::End => self.end_committed = true,
        }
    }
}

pub(crate) struct BucketRangeAnswer {
    pub bucket_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub request_serial: u64,
    pub preserve_rows: bool,
    pub exact: Result<Vec<Event>, String>,
    /// Recent-events fallback requested only after the exact range returned no
    /// events. Upstream treats this as one logical events request: a fallback
    /// failure means no exact empty result is published over retained rows.
    pub fallback: Option<Result<Vec<Event>, String>>,
}

#[derive(Clone)]
pub(crate) enum BucketMutationSuccess {
    Save(Event),
    Delete(i64),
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
    pub fallback_events_key: Option<(String, i64, i64)>,
    pub range_events_failed: bool,
    pub events_request_serial: Cell<u64>,
    pub detail_loader: Latest<(String, Option<i64>)>,
    pub range_loader: Latest<BucketRangeAnswer>,
    pub edit_load_loader: Latest<(i64, Result<Option<Event>, String>)>,
    pub edit_mutation_loader: Latest<(String, bool, Result<BucketMutationSuccess, String>)>,
    pub edit_loading: bool,
    pub edit_busy: bool,
    pub edit_busy_backup: Option<EditDraft>,
    pub edit: Option<EditDraft>,
    /// Owned datetime-picker popup state for the event editor. The picker is
    /// inline inside the modal rather than a shared component/overlay.
    pub(crate) edit_datetime_picker: Option<event_editor_datetime::EditorDateTimePickerState>,
    // input-timeinterval state: `last_duration` mode with quick durations is
    // the upstream default; `range` mode edits explicit start/end dates.
    pub duration_hours: f64,
    pub last_duration_mode: bool,
    pub range_start_date: DateFieldState,
    pub range_end_date: DateFieldState,
    pub range_start: Option<DateTime<Utc>>,
    pub range_end: Option<DateTime<Utc>>,
    /// Visible bucket-timeline viewport. `None` means vis-timeline's initial
    /// fit-to-items window; interaction stores an explicit user viewport.
    pub timeline_view_start: Option<DateTime<Utc>>,
    pub timeline_view_end: Option<DateTime<Utc>>,
    /// Window captured at pointer-down for vis-timeline-style drag panning.
    pub timeline_drag_origin: Option<(DateTime<Utc>, DateTime<Utc>)>,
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
            fallback_events_key: None,
            range_events_failed: false,
            events_request_serial: Cell::new(0),
            detail_loader: Latest::default(),
            range_loader: Latest::default(),
            edit_load_loader: Latest::default(),
            edit_mutation_loader: Latest::default(),
            edit_loading: false,
            edit_busy: false,
            edit_busy_backup: None,
            edit: None,
            edit_datetime_picker: None,
            duration_hours: 1.0,
            last_duration_mode: true,
            range_start_date: DateFieldState::empty(),
            range_end_date: DateFieldState::empty(),
            range_start: Some(start),
            range_end: Some(end),
            timeline_view_start: None,
            timeline_view_end: None,
            timeline_drag_origin: None,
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
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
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
        self.edit_datetime_picker = None;
        self.edit_loading = false;
        self.edit_busy = false;
        self.edit_busy_backup = None;
        self.edit_load_loader.cancel();
        self.edit_mutation_loader.cancel();
        self.range_events.clear();
        self.range_events_key = None;
        self.fallback_events_key = None;
        self.range_events_failed = false;
        self.timeline_view_start = None;
        self.timeline_view_end = None;
        self.timeline_drag_origin = None;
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
    state.fallback_events_key = None;
    state.range_events_failed = false;
}

fn request_range_events(s: &mut AppState, bucket_id: &str, preserve_rows: bool) {
    if !preserve_rows {
        begin_range_request(&mut s.pages.bucket_detail);
    }
    let state = &mut s.pages.bucket_detail;
    state
        .events_request_serial
        .set(state.events_request_serial.get() + 1);
    let request_serial = state.events_request_serial.get();
    let selection = current_selection(state);
    let key = range_key(bucket_id, selection);
    state.range_loader.request(
        (s.server_url.clone(), bucket_id.to_string(), selection),
        move |(server_url, bucket_id, selection)| {
            let fetched =
                util::range_events_with_fallback(&server_url, &bucket_id, selection.0, selection.1);
            let exact = fetched.exact.map(|mut events| {
                events.sort_by_key(|event| std::cmp::Reverse(event.timestamp));
                events
            });
            BucketRangeAnswer {
                bucket_id: key.0.clone(),
                start_ms: key.1,
                end_ms: key.2,
                request_serial,
                preserve_rows,
                exact,
                fallback: fetched.fallback,
            }
        },
    );
}

/// Apply one logical upstream `getEvents` answer atomically. The recent-events
/// fallback is part of the same request: when it fails, rows retained by a
/// same-range deletion refresh stay visible instead of being replaced by the
/// empty exact-range result.
pub(crate) fn apply_range_answer(state: &mut State, answer: BucketRangeAnswer) -> bool {
    if answer.request_serial != state.events_request_serial.get() {
        return false;
    }
    let key = (answer.bucket_id, answer.start_ms, answer.end_ms);
    match answer.exact {
        Ok(exact_events) => {
            state.range_events_failed = false;
            match answer.fallback {
                Some(Ok(recent_events)) if !recent_events.is_empty() => {
                    state.range_events = exact_events;
                    state.recent_events = recent_events;
                    state.fallback_events_key = Some(key.clone());
                }
                Some(Ok(_)) | None => {
                    state.range_events = exact_events;
                    state.fallback_events_key = None;
                }
                Some(Err(err)) => {
                    log::warn!("bucket recent-events fallback for {}: {err}", key.0);
                    if !answer.preserve_rows {
                        state.range_events.clear();
                    }
                }
            }
        }
        Err(err) => {
            log::warn!("bucket range events for {}: {err}", key.0);
            if !answer.preserve_rows {
                state.range_events.clear();
                state.range_events_failed = true;
            }
        }
    }
    state.timeline_view_start = None;
    state.timeline_view_end = None;
    state.timeline_drag_origin = None;
    state.range_events_key = Some(key);
    true
}

fn events_for_display(
    source_events: Vec<Event>,
    exact_events_available: bool,
    selection: (DateTime<Utc>, DateTime<Utc>),
) -> Vec<Event> {
    if exact_events_available {
        // Bucket.vue passes the server range response straight into EventList.
        // Refiltering would hide edge/zero-duration events and confirmed edits
        // whose timestamps moved outside the original interval.
        return source_events;
    }
    source_events
        .into_iter()
        .filter(|e| {
            let end = e.timestamp + e.duration;
            end > selection.0 && e.timestamp < selection.1
        })
        .collect()
}

fn load_range_events(s: &mut AppState, bucket_id: &str) {
    request_range_events(s, bucket_id, false);
}

fn refresh_range_events_preserving_rows(s: &mut AppState, bucket_id: &str) {
    request_range_events(s, bucket_id, true);
}

fn request_detail_snapshot(s: &mut AppState, bucket_id: &str) {
    let server_url = s.server_url.clone();
    s.pages.bucket_detail.detail_loader.request(
        (server_url, bucket_id.to_string()),
        |(server_url, bucket_id)| {
            let count = util::count_events(&server_url, &bucket_id).ok();
            (bucket_id, count)
        },
    );
}

/// Triggered from the buckets page when navigating into a bucket and from this
/// page's mount handler.
pub fn prefetch(s: &mut AppState, bucket_id: &str) {
    // Bucket.vue refreshes the bucket list before declaring a missing cached
    // bucket "not found"; creation in another client can otherwise make a real
    // bucket look absent forever.
    if s.core_ready()
        .is_some_and(|core| !core.buckets.contains_key(bucket_id))
    {
        s.force_refresh = true;
    }
    let server_url = s.server_url.clone();
    s.pages.bucket_detail.load_for(&server_url, bucket_id);
    request_detail_snapshot(s, bucket_id);
    load_range_events(s, bucket_id);
}

/// Bucket.vue refreshes count and range rows after a confirmed deletion while
/// retaining the locally removed rows if either refresh fails.
pub(crate) fn refresh_after_delete(s: &mut AppState, bucket_id: &str) {
    request_detail_snapshot(s, bucket_id);
    refresh_range_events_preserving_rows(s, bucket_id);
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
        .border_layout()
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
        .child(text(label).font(type_::label()).color(if enabled {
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
        .border(1.0, rgb(108, 117, 125))
        .border_layout()
        .child(text(label).font(type_::label()).color(Color::WHITE))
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
        .border_layout()
        .child(
            text(label)
                .font(type_::label())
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
        .py(1.0)
        .child(
            text(label)
                .font(rune::tok::TextStyle {
                    weight: 700.0,
                    ..type_::body()
                })
                .color(t.text)
                .w(124.0),
        )
        .child(text(value).font(type_::body()).color(t.text))
}

fn axis_step(span_seconds: f64, width_px: f32) -> f64 {
    // vis-timeline chooses the smallest canonical step whose on-screen spacing
    // is at least `maxMinorChars` (7) measured characters. Its default minor
    // character width is about 7px at the oracle font size.
    let minimum_step = span_seconds * (7.0 * 7.0) / width_px.max(1.0) as f64;
    for step in [
        0.001,
        0.005,
        0.01,
        0.05,
        0.1,
        0.2,
        1.0,
        5.0,
        10.0,
        15.0,
        60.0,
        300.0,
        600.0,
        900.0,
        3600.0,
        4.0 * 3600.0,
    ] {
        if step > minimum_step {
            return step;
        }
    }
    // With `showWeekScale` disabled vis-timeline moves directly from four-hour
    // ticks to calendar-day ticks, then two-day ticks, then month/year scales.
    if 12.0 * 3600.0 > minimum_step {
        86400.0
    } else if 86400.0 > minimum_step {
        86400.0
    } else if 2.0 * 86400.0 > minimum_step {
        2.0 * 86400.0
    } else if 30.0 * 86400.0 > minimum_step {
        30.0 * 86400.0
    } else if 90.0 * 86400.0 > minimum_step {
        90.0 * 86400.0
    } else {
        365.0 * 86400.0
    }
}

fn local_hour_step_floor(instant: DateTime<Utc>, step_seconds: i64) -> DateTime<Utc> {
    let step_hours = (step_seconds / 3600).max(1) as u32;
    let local = instant.with_timezone(&Local);
    let hour = (local.hour() / step_hours) * step_hours;
    let Some(naive) = local.date_naive().and_hms_opt(hour, 0, 0) else {
        return instant;
    };
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(tick) => tick.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(tick, _) => tick.with_timezone(&Utc),
        chrono::LocalResult::None => instant,
    }
}

fn axis_ticks(start: DateTime<Utc>, end: DateTime<Utc>, step_ms: i64) -> Vec<DateTime<Utc>> {
    let mut ticks = Vec::new();
    if step_ms <= 0 {
        return ticks;
    }
    let mut tick = if step_ms == 3_600_000 || step_ms == 4 * 3_600_000 {
        local_hour_step_floor(start, step_ms / 1000)
    } else {
        let first = start.timestamp_millis().div_euclid(step_ms) * step_ms;
        DateTime::<Utc>::from_timestamp_millis(first).unwrap_or(start)
    };
    while tick < start {
        tick += Duration::milliseconds(step_ms);
    }
    while tick <= end {
        ticks.push(tick);
        tick += Duration::milliseconds(step_ms);
    }
    ticks
}

fn bucket_timeline_pan(
    view_start: DateTime<Utc>,
    view_end: DateTime<Utc>,
    seconds: f64,
) -> (DateTime<Utc>, DateTime<Utc>) {
    // BucketDetail installs no queried-interval min/max bounds, so upstream
    // panning is a pure translation even outside the loaded event extent.
    let shift = Duration::milliseconds((seconds * 1000.0).round() as i64);
    (view_start + shift, view_end + shift)
}

fn bucket_timeline_zoom(
    view_start: DateTime<Utc>,
    view_end: DateTime<Utc>,
    factor: f64,
    pointer_fraction: f64,
) -> (DateTime<Utc>, DateTime<Utc>) {
    // The upstream source labels zoomMin "10min" but writes `1000 * 60`;
    // vis-timeline enforces the written one-minute value. zoomMax is about
    // three months.
    let min_seconds = 60.0;
    let max_seconds = 24.0 * 31.0 * 3.0 * 3600.0;
    let old_seconds = (view_end - view_start).num_milliseconds().max(1) as f64 / 1000.0;
    let new_seconds = (old_seconds * factor).clamp(min_seconds, max_seconds);
    let anchor_seconds =
        view_start.timestamp_millis() as f64 / 1000.0 + old_seconds * pointer_fraction;
    let new_start_ms = ((anchor_seconds - new_seconds * pointer_fraction) * 1000.0).round() as i64;
    let new_end_ms = new_start_ms + (new_seconds * 1000.0).round() as i64;
    match (
        DateTime::<Utc>::from_timestamp_millis(new_start_ms),
        DateTime::<Utc>::from_timestamp_millis(new_end_ms),
    ) {
        (Some(start), Some(end)) => (start, end),
        _ => (view_start, view_end),
    }
}

fn bucket_timeline_tooltip(locale: &str, bucket_type: &str, event: &Event) -> String {
    let start = event.timestamp.with_timezone(&Local);
    let stop = (event.timestamp + event.duration).with_timezone(&Local);
    let same_day = start.date_naive() == stop.date_naive();
    let (start_text, stop_text) = if same_day {
        (
            start.format("%H:%M:%S").to_string(),
            stop.format("%H:%M:%S").to_string(),
        )
    } else {
        (
            start.format("%Y-%m-%d %H:%M:%S").to_string(),
            stop.format("%Y-%m-%d %H:%M:%S").to_string(),
        )
    };
    let mut rows = vec![
        format!("Start: {start_text}"),
        format!("Stop: {stop_text}"),
        format!("Duration: {}", util::event_friendly_duration(event, locale)),
    ];
    let data = &event.data;
    match bucket_type {
        "currentwindow" => {
            rows.push(format!(
                "App: {}",
                data.get("app").and_then(|v| v.as_str()).unwrap_or("")
            ));
            rows.push(format!(
                "Title: {}",
                data.get("title").and_then(|v| v.as_str()).unwrap_or("")
            ));
        }
        "web.tab.current" => {
            rows.push(format!(
                "Title: {}",
                data.get("title").and_then(|v| v.as_str()).unwrap_or("")
            ));
            rows.push(format!(
                "URL: {}",
                data.get("url").and_then(|v| v.as_str()).unwrap_or("")
            ));
        }
        kind if kind.starts_with("app.editor") => {
            let file = data.get("file").and_then(|v| v.as_str()).unwrap_or("");
            rows.push(format!(
                "Filename: {}",
                file.rsplit('/').next().unwrap_or("")
            ));
            rows.push(format!("Path: {file}"));
            rows.push(format!(
                "Language: {}",
                data.get("language").and_then(|v| v.as_str()).unwrap_or("")
            ));
        }
        kind if kind.starts_with("general.stopwatch") => {
            rows.push(format!(
                "Label: {}",
                data.get("label").and_then(|v| v.as_str()).unwrap_or("")
            ));
        }
        _ => rows.push(format!(
            "Data: {}",
            crate::json_order::upstream_json_value_compact(&serde_json::Value::Object(
                data.clone()
            ))
        )),
    }
    rows.join("\n")
}

fn timeline_source_events(events: &[Event]) -> Vec<&Event> {
    // vis-timeline's default `filterShortEvents` drops events of one second
    // or less before indexing/fitting the chart.
    events
        .iter()
        .filter(|event| event.duration > Duration::seconds(1))
        .collect()
}

fn timeline_bar_label(bucket_type: &str, event: &Event) -> String {
    crate::pages::timeline::viz::title_for_event(bucket_type, event)
}

/// Port of the upstream vis-timeline strip: event bars fitted to their extent,
/// an hour axis with tick labels, per-day date labels and a red now-line.
fn timeline(
    events: &[Event],
    range: (DateTime<Utc>, DateTime<Utc>),
    bucket_type: &str,
    settings: &serde_json::Value,
    view_start: Option<DateTime<Utc>>,
    view_end: Option<DateTime<Utc>>,
    locale: &str,
    t: AwTheme,
) -> El {
    // The desktop shell's 1124px border box reserves one border pixel and
    // 16px of padding on each side, leaving exactly 1090px for upstream's
    // full-width vis-timeline at the oracle viewport.
    const W: f32 = 1090.0;
    // Measured from the upstream oracle: 6px top offset, 36px items, a
    // 52px center panel, then the minor and major axis rows in a 112px frame.
    const BAR_TOP: f32 = 6.0;
    const BAR_H: f32 = 36.0;
    const PLOT_H: f32 = 52.0;
    const LABELS_Y: f32 = 62.0;
    const DATES_Y: f32 = 91.0;
    const HEIGHT: f32 = 112.0;

    let source_events = timeline_source_events(events);

    // vis-timeline fits the axis to the items with a small margin; fall back
    // to the selected range when there is nothing to draw.
    let (base_start, base_end) = if source_events.is_empty() {
        range
    } else {
        let min_start = source_events.iter().map(|e| e.timestamp).min().unwrap();
        let max_end = source_events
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
    let fit_start = view_start.unwrap_or(base_start);
    let fit_end = view_end.unwrap_or(base_end);
    let span = (fit_end - fit_start).num_milliseconds().max(1) as f64 / 1000.0;
    let x_for = |ts: DateTime<Utc>| {
        (((ts - fit_start).num_milliseconds() as f64 / 1000.0) / span) as f32 * W
    };

    // Bucket.vue passes vis-timeline's default `stack: false`: overlapping
    // items share the single row rather than being assigned separate lanes.
    let mut sorted = source_events;
    sorted.sort_by_key(|e| e.timestamp);
    struct Bar {
        x0: f32,
        w: f32,
        y: f32,
        label: String,
        event: Event,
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
    let step = axis_step(span, W);
    let step_ms = (step * 1000.0).round() as i64;
    let ticks = axis_ticks(fit_start, fit_end, step_ms);
    for ts in ticks.iter().copied() {
        let x = x_for(ts);
        shape = shape.line(
            [x, 0.0],
            [x, height - 1.0],
            0.55,
            LineCap::Butt,
            t.border_light,
        );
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
        let label = timeline_bar_label(bucket_type, event);
        bars.push(Bar {
            x0,
            w,
            y: bar_y,
            label,
            event: event.clone(),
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
        .focusable(true)
        .focus_on_press()
        .label("Timeline visualization")
        .fill(t.surface)
        .border(1.0, rgb(191, 191, 191));
    overlay = overlay.child(
        canvas(shape.view_box(W, height))
            .size(W, height)
            .absolute(0.0, 0.0),
    );

    for bar in &bars {
        if !bar.label.is_empty() {
            overlay = overlay.child(
                text(bar.label.clone())
                    .font(type_::small())
                    .color(t.text)
                    .absolute(bar.x0 + 4.0, bar.y + 5.0)
                    .w((bar.w - 7.0).max(1.0))
                    .truncate(),
            );
        }
    }

    // Independent hit targets open EventEditor for the authoritative event,
    // as vis-timeline's tap-select handler does. Native `help` carries the
    // same start/stop/duration/type-specific data in plain-text form.
    for (index, bar) in bars.iter().enumerate() {
        let press_event = bar.event.clone();
        let help = bucket_timeline_tooltip(locale, bucket_type, &bar.event);
        overlay = overlay.child(
            el().key(format!("bucket-timeline-hit-{index}"))
                .role("button")
                .label(if bar.label.is_empty() {
                    "event"
                } else {
                    &bar.label
                })
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .absolute(bar.x0, bar.y)
                .size(bar.w, BAR_H)
                .help(help)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    let Some(event_id) = press_event.id else {
                        return;
                    };
                    if let Route::Bucket { id } = s.route.clone() {
                        load_event_draft(s, &id, event_id);
                    }
                }),
        );
    }

    // Minor tick labels. Hour and minute scales use HH:mm in vis-timeline.
    for ts in ticks.iter().copied() {
        let x = x_for(ts);
        overlay = overlay.child(
            text(ts.with_timezone(&Local).format("%H:%M").to_string())
                .font(type_::small())
                .color(rgb(77, 77, 77))
                .absolute(x - 18.0, labels_y)
                .w(36.0),
        );
    }

    // Major labels are anchored to the left edge and to visible midnights,
    // not centered underneath each day. This mirrors vis-timeline's major
    // text placement for hour/minute scales.
    let start_local = fit_start.with_timezone(&Local);
    overlay = overlay.child(
        text(start_local.format("%a %-d %B").to_string())
            .font(type_::small())
            .color(rgb(77, 77, 77))
            .absolute(3.0, dates_y)
            .w(120.0),
    );
    let mut day = start_local.date_naive() + chrono::Duration::days(1);
    let end_day = fit_end.with_timezone(&Local).date_naive();
    while day <= end_day {
        if let Some(naive) = day.and_hms_opt(0, 0, 0)
            && let Some(midnight) = Local.from_local_datetime(&naive).earliest()
        {
            let x = x_for(midnight.with_timezone(&Utc));
            if x > 110.0 && x < W - 20.0 {
                overlay = overlay.child(
                    text(day.format("%a %-d %B").to_string())
                        .font(type_::small())
                        .color(rgb(77, 77, 77))
                        .absolute(x + 3.0, dates_y)
                        .w(120.0),
                );
            }
        }
        day += chrono::Duration::days(1);
    }

    overlay
        .on_wheel(move |s: &mut AppState, ev, _| {
            let state = &mut s.pages.bucket_detail;
            let current_start = state.timeline_view_start.unwrap_or(base_start);
            let current_end = state.timeline_view_end.unwrap_or(base_end);
            if ev.dx.abs() > ev.dy.abs() {
                let window_seconds =
                    (current_end - current_start).num_milliseconds().max(1) as f64 / 1000.0;
                let (start, end) = bucket_timeline_pan(
                    current_start,
                    current_end,
                    ev.dx as f64 / 120.0 * window_seconds / 20.0,
                );
                state.timeline_view_start = Some(start);
                state.timeline_view_end = Some(end);
            } else {
                // vis-timeline's default zoomFriction of 5 scales one discrete
                // wheel step by 1/(1+1/5) in and 1+1/5 out.
                let factor = if ev.dy < 0.0 { 5.0 / 6.0 } else { 1.2 };
                let fraction = (ev.x / W.max(1.0)).clamp(0.0, 1.0) as f64;
                let (start, end) =
                    bucket_timeline_zoom(current_start, current_end, factor, fraction);
                state.timeline_view_start = Some(start);
                state.timeline_view_end = Some(end);
            }
            true
        })
        .on_drag(
            move |s: &mut AppState, drag: &mut rune::Drag, tx: &mut Tx| {
                let state = &mut s.pages.bucket_detail;
                match drag.phase {
                    rune::Phase::Down => {
                        let start = state.timeline_view_start.unwrap_or(base_start);
                        let end = state.timeline_view_end.unwrap_or(base_end);
                        state.timeline_drag_origin = Some((start, end));
                    }
                    rune::Phase::Move => {
                        if let Some((origin_start, origin_end)) = state.timeline_drag_origin {
                            let window_seconds =
                                (origin_end - origin_start).num_milliseconds().max(1) as f64
                                    / 1000.0;
                            // Dragging content right moves the visible time
                            // window left, matching vis-timeline panning.
                            let seconds = -drag.dx as f64 / W.max(1.0) as f64 * window_seconds;
                            let (start, end) =
                                bucket_timeline_pan(origin_start, origin_end, seconds);
                            state.timeline_view_start = Some(start);
                            state.timeline_view_end = Some(end);
                            tx.instant();
                        }
                    }
                    rune::Phase::Up => {
                        state.timeline_drag_origin = None;
                    }
                }
            },
        )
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
        field_chip(
            &event_editor_datetime::CALENDAR,
            upstream_friendly_time(event.timestamp),
            t,
        )
        .help(event.timestamp.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()),
    );
    chips = chips.child(field_chip(
        &event_editor_datetime::CLOCK,
        util::event_friendly_duration(event, locale),
        t,
    ));
    for (key, value) in crate::json_order::upstream_json_entries(&event.data) {
        let rendered = match value {
            serde_json::Value::String(s) => s.clone(),
            // Vue's interpolation serializes plain objects/arrays as indented
            // JSON rather than Rust's compact Debug/serde form.
            other => crate::json_order::upstream_json_value_pretty(other),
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
        .border_layout()
        .child(chips)
}

fn load_event_draft(s: &mut AppState, bucket_id: &str, event_id: i64) {
    s.pages.bucket_detail.edit = None;
    s.pages.bucket_detail.edit_datetime_picker = None;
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
    s.pages.bucket_detail.edit_datetime_picker = None;
    if let Some(edit) = s.pages.bucket_detail.edit.as_mut() {
        edit.error = None;
    }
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
                EditMutation::Save(event) => util::save_event(&server_url, &bucket_id, &event)
                    .map(|_| BucketMutationSuccess::Save(event)),
                EditMutation::Delete(event_id) => {
                    util::delete_event(&server_url, &bucket_id, event_id)
                        .map(|_| BucketMutationSuccess::Delete(event_id))
                }
            };
            (bucket_id, is_save, result)
        },
    );
}

/// Apply the parent Bucket.vue mutation handlers synchronously: saves patch
/// the visible row and invalidate older event responses; deletes remove the
/// row and mark the count unknown before the follow-up refresh.
pub(crate) fn apply_mutation_success(state: &mut State, success: BucketMutationSuccess) {
    match success {
        BucketMutationSuccess::Save(event) => {
            state
                .events_request_serial
                .set(state.events_request_serial.get() + 1);
            for events in [&mut state.range_events, &mut state.recent_events] {
                if let Some(existing) = events.iter_mut().find(|existing| existing.id == event.id) {
                    *existing = event.clone();
                }
            }
        }
        BucketMutationSuccess::Delete(event_id) => {
            // Bucket.vue replaces `events` with a filtered array immediately.
            // EventList's watcher sees that fresh array and restores the first
            // page even before the follow-up range refresh settles.
            state.limit = PAGE_SIZE;
            state
                .range_events
                .retain(|event| event.id != Some(event_id));
            state
                .recent_events
                .retain(|event| event.id != Some(event_id));
            state.eventcount = None;
        }
    }
}

pub(crate) fn draft_from_event(event: &Event) -> EditDraft {
    // EventEditor's datetime computed values use moment().format(): second
    // precision in the browser's local offset, not the server's UTC `Z` form.
    let start =
        event_editor_datetime::format_editor_datetime(event.timestamp.with_timezone(&Local));
    let end = event_editor_datetime::format_editor_datetime(
        (event.timestamp + event.duration).with_timezone(&Local),
    );
    let data_fields = crate::json_order::upstream_json_entries(&event.data)
        .into_iter()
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
        authoritative_timestamp: event.timestamp,
        authoritative_duration: event.duration,
        initial_start: start.clone(),
        initial_end: end.clone(),
        start: TextEdit::new(start),
        end: TextEdit::new(end),
        start_committed: false,
        end_committed: false,
        data_fields,
        error: None,
        ready: true,
    }
}

fn parse_dt(text: &str) -> Result<DateTime<Utc>, String> {
    event_editor_datetime::parse_editor_datetime(text)
}

fn editor_datetime_action(s: &mut AppState, action: event_editor_datetime::EditorDateTimeAction) {
    let state = &mut s.pages.bucket_detail;
    let busy = state.edit_busy;
    event_editor_datetime::apply_action(
        state.edit.as_mut(),
        &mut state.edit_datetime_picker,
        busy,
        action,
    );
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
            .size(16.0, 16.0)
            .radius(4.0)
            .fill(if checked { t.primary } else { t.surface })
            .border(
                1.0,
                if checked {
                    t.primary
                } else {
                    rgb(173, 181, 189)
                },
            )
            .center()
            .child(if checked {
                text("✓").font(type_::label()).color(Color::WHITE)
            } else {
                text("").font(type_::label())
            });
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
        return crate::pages::event_editor::unsupported_value_input("edit", key, 231.0, t);
    }

    crate::pages::event_editor::scalar_value_input(
        "edit",
        key,
        value_edit,
        231.0,
        matches!(original, serde_json::Value::Number(_)),
        busy,
        t,
        move |s: &mut AppState| {
            &mut s
                .pages
                .bucket_detail
                .edit
                .as_mut()
                .expect("edit draft")
                .data_fields[field_index]
                .1
        },
    )
}

fn editor_modal(
    bucket_id: &str,
    draft: &EditDraft,
    busy: bool,
    picker: Option<event_editor_datetime::EditorDateTimePickerState>,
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
                    .font(type_::body())
                    .color(rgb(114, 28, 36))
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
        if !draft.ready {
            alert = alert.child(crate::pages::event_editor::small_secondary_button(
                "event-editor-reload",
                crate::i18n::tr(locale, "activity.refresh"),
                !busy,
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
                    .font(type_::body())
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

        rows = rows.child(event_editor_datetime::datetime_input_row(
            "edit",
            crate::i18n::tr(locale, "ui.eventEditor.start"),
            EditorDateTimeField::Start,
            &draft.start,
            busy,
            t,
            editor_datetime_action,
        ));
        rows = rows.child(event_editor_datetime::datetime_input_row(
            "edit",
            crate::i18n::tr(locale, "ui.eventEditor.end"),
            EditorDateTimeField::End,
            &draft.end,
            busy,
            t,
            editor_datetime_action,
        ));

        let duration_text = match (parse_dt(&draft.start.text), parse_dt(&draft.end.text)) {
            (Ok(start), Ok(end)) => {
                let seconds = crate::pages::event_editor::moment_diff_seconds(start, end)
                    .num_seconds() as f64;
                util::friendly_duration(seconds, locale)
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
                            ..type_::body()
                        })
                        .color(t.text)
                        .w(233.0),
                )
                .child(
                    text(crate::i18n::tr(locale, "ui.eventEditor.value"))
                        .font(rune::tok::TextStyle {
                            weight: 700.0,
                            ..type_::body()
                        })
                        .color(t.text),
                ),
        );
        for (field_index, (key, value_edit, original)) in draft.data_fields.iter().enumerate() {
            rows = rows.child(
                row()
                    .w_full()
                    .center_y()
                    .child(crate::pages::event_editor::data_input_cell(
                        crate::pages::event_editor::key_input("edit", key, 231.0, t),
                    ))
                    .child(if original.is_boolean() {
                        crate::pages::event_editor::data_checkbox_cell(data_value_editor(
                            field_index,
                            key,
                            value_edit,
                            original,
                            busy,
                            t,
                        ))
                    } else {
                        crate::pages::event_editor::data_input_cell(data_value_editor(
                            field_index,
                            key,
                            value_edit,
                            original,
                            busy,
                            t,
                        ))
                    }),
            );
        }
    }

    let close = (!busy).then(|| {
        event_editor_datetime::modal_close_button(
            "event-editor-close",
            t,
            |s: &mut AppState, _tx: &mut Tx| {
                let state = &mut s.pages.bucket_detail;
                state.edit = None;
                state.edit_datetime_picker = None;
            },
        )
    });
    let mut header = row()
        .w_full()
        .center_y()
        .px(16.0)
        .py(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], rgb(222, 226, 230))
        .child(
            text(crate::i18n::tr(locale, "ui.eventEditor.editTitle"))
                .font(type_::h5())
                .color(t.text),
        );
    if let Some(close) = close {
        header = header.child(spacer()).child(close);
    }

    let mut dialog = col()
        .key("editor-dialog")
        .modal(true, |s: &mut AppState| {
            if !s.pages.bucket_detail.edit_busy {
                let state = &mut s.pages.bucket_detail;
                state.edit = None;
                state.edit_datetime_picker = None;
            }
        })
        .role("dialog")
        .label(crate::i18n::tr(locale, "ui.eventEditor.editTitle"))
        .focusable(true)
        .tab_index(-1)
        .w_full()
        .max_w(500.0)
        .radius(6.0)
        .fill(t.surface)
        .border(1.0, rgb(204, 204, 204))
        .child(header)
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
                &crate::pages::event_editor::TRASH_ICON,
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
                    .child(
                        editor_button(
                            "event-cancel",
                            crate::i18n::tr(locale, "common.cancel").into(),
                            &crate::pages::event_editor::TIMES_ICON,
                            rgb(108, 117, 125),
                            rgb(90, 98, 104),
                            !busy,
                            t,
                            |s, _tx| {
                                if !s.pages.bucket_detail.edit_busy {
                                    let state = &mut s.pages.bucket_detail;
                                    state.edit = None;
                                    state.edit_datetime_picker = None;
                                }
                            },
                        )
                        .autofocus(),
                    )
                    .child(editor_button(
                        "event-save",
                        crate::i18n::tr(locale, "common.save").into(),
                        &crate::pages::event_editor::SAVE_ICON,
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

    let mut scrim = el()
        .key("editor-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.5,
        })
        .child(
            row()
                .w_full()
                .h_full()
                .px(8.0)
                .justify_center()
                .items_center()
                .child(dialog),
        );
    if let Some(picker) = picker {
        scrim = scrim.child(event_editor_datetime::datetime_popup(
            "edit",
            picker,
            busy,
            editor_datetime_action,
        ));
    }
    scrim
}

/// JavaScript `parseFloat`, as used by Vue's `.number` input modifier: it
/// consumes the longest valid numeric prefix rather than requiring the whole
/// input to parse. The caller keeps the original string when there is no
/// numeric prefix, matching Vue's fallback.
fn build_event(
    draft: &EditDraft,
    invalid_start: &'static str,
    invalid_end: &'static str,
) -> Result<Event, String> {
    // Upstream's datetime text is a second-precision view of hidden Date
    // state. Merely editing data therefore must not rebuild and truncate the
    // authoritative fractional timestamp/duration; only a picker commit (or a
    // changed endpoint string in tests/future editable text) invokes the Vue
    // computed setter semantics.
    let start_dirty = draft.start_committed || draft.start.text != draft.initial_start;
    let end_dirty = draft.end_committed || draft.end.text != draft.initial_end;
    let start = if start_dirty {
        parse_dt(&draft.start.text).map_err(|_| invalid_start.to_string())?
    } else {
        draft.authoritative_timestamp
    };
    let duration = if start_dirty || end_dirty {
        let end = parse_dt(&draft.end.text).map_err(|_| invalid_end.to_string())?;
        crate::pages::event_editor::moment_diff_seconds(start, end)
    } else {
        draft.authoritative_duration
    };
    // EventEditor.vue performs no start/end ordering validation: its computed
    // setter simply writes the resulting (possibly negative) duration and the
    // server response is the authority. Keep that behavior rather than adding
    // a client-side rejection upstream does not have.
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
                .child(text(label).font(type_::body()).color(Color::WHITE)),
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

fn date_value_from_naive(date: NaiveDate) -> DateValue {
    DateValue::new(date.year(), date.month() as u8, date.day() as u8).expect("valid date")
}

fn naive_date_from_value(value: DateValue) -> NaiveDate {
    NaiveDate::from_ymd_opt(value.year(), value.month() as u32, value.day() as u32)
        .expect("validated date")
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
    if state.range_start_date.is_invalid() || state.range_end_date.is_invalid() {
        return (RangeStatus::Invalid, None);
    }
    let Some(start_date) = state.range_start_date.value().map(naive_date_from_value) else {
        return (RangeStatus::Empty, None);
    };
    let end_date = state
        .range_end_date
        .value()
        .map(naive_date_from_value)
        .unwrap_or(start_date);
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

fn enter_range_mode(state: &mut State) -> bool {
    state.last_duration_mode = false;
    // InputTimeInterval's radio `@change` calls valueChanged immediately. In
    // range mode a complete valid date input therefore emits at once, without
    // waiting for Apply/Refresh.
    apply_range(state)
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
    let Some(start_date) = state.range_start_date.value().map(naive_date_from_value) else {
        return false;
    };
    let end_date = state.range_end_date.value().map(naive_date_from_value);
    state.range_start_date = DateFieldState::new(Some(date_value_from_naive(
        start_date + Duration::days(days),
    )));
    state.range_end_date = DateFieldState::new(
        end_date.map(|date| date_value_from_naive(date + Duration::days(days))),
    );
    apply_range(state)
}

fn set_range_today(state: &mut State) -> bool {
    let today = date_value_from_naive(Local::now().date_naive());
    state.range_start_date = DateFieldState::new(Some(today));
    state.range_end_date = DateFieldState::new(Some(today));
    apply_range(state)
}

fn interval_label(label: &'static str, t: AwTheme) -> El {
    el().w(76.0)
        .h(31.0)
        .center_y()
        .child(text(label).font(type_::label()).color(t.text))
}

fn cancel_edit_loading(s: &mut AppState) {
    s.pages.bucket_detail.edit_load_loader.cancel();
    s.pages.bucket_detail.edit_loading = false;
}

fn cancel_edit_loading_tx(s: &mut AppState, _tx: &mut Tx) {
    cancel_edit_loading(s);
}

/// Window-level Bucket Detail event editor overlay.
pub fn modal_overlay(s: &AppState, t: AwTheme) -> Option<El> {
    let locale = crate::effective_locale(s);
    let id = match &s.route {
        Route::Bucket { id } => id.clone(),
        _ => "unknown".to_string(),
    };
    let state = &s.pages.bucket_detail;
    let mut root = None;

    if let Some(draft) = &state.edit {
        root = Some(editor_modal(
            &id,
            draft,
            state.edit_busy,
            state.edit_datetime_picker,
            &locale,
            t,
        ));
    } else if state.edit_loading {
        root = Some(crate::pages::event_editor::loading_modal(
            "editor-loading-scrim",
            "editor-loading-dialog",
            "editor-loading-close",
            &locale,
            t,
            cancel_edit_loading,
            cancel_edit_loading_tx,
        ));
    }

    root
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    // Browser date inputs follow the host browser/system locale rather than
    // ActivityWatch's user-selected interface language.
    let browser_locale = cx.locale().unwrap_or("").to_string();
    let kit = crate::theme::control_kit();
    let mut control_overlays = Vec::new();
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
                        .font(type_::body())
                        .color(rgb(114, 28, 36)),
                    ),
            ),
            _ => page.child(
                text(crate::i18n::tr(&locale, "ui.bucketDetail.loading"))
                    .font(type_::body())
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
                            .font(type_::body())
                            .color(rgb(133, 100, 4)),
                        )
                        .child(
                            text(crate::i18n::tr(&locale, "extraViews.bucket.seeAll"))
                                .font(type_::body())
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
        .child(page_title(id.clone(), t).mb(8.0));

    // Metadata table. Upstream's client parses bucket timestamps into Date
    // objects before the iso8601 filter formats them, so the zone is the
    // viewer's local zone rather than the server's original UTC spelling.
    // First/last event echoes the server's UTC Z form.
    let created = bucket
        .created
        .map(|c| {
            c.with_timezone(&Local)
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
    let mut meta = col().w_full().gap(0.0);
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
        .items_start()
        .child(interval_label(
            crate::i18n::tr(&locale, "ui.timeInterval.mode"),
            t,
        ))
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
                    .w(188.90625)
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
                                let emitted = enter_range_mode(&mut s.pages.bucket_detail);
                                if emitted && let Route::Bucket { id } = s.route.clone() {
                                    load_range_events(s, &id);
                                }
                            },
                        )
                        .w(175.171875)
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
                            .border_layout()
                            .child(
                                row()
                                    .center_y()
                                    .gap(8.0)
                                    .child(icon(&SYNC, 16.0).color(rgb(52, 58, 64)))
                                    .child(
                                        text(crate::i18n::tr(&locale, "ui.timeInterval.refresh"))
                                            .font(type_::label())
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
                    row().w_full().justify_end().pt(8.0).child(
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
                        .font(rune::tok::TextStyle::new(12.8, 400.0).lh(21.0))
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
                    .child(text(warning).font(type_::body()).color(rgb(133, 100, 4))),
            );
        }
    }
    page = page.child(mode_row);

    // Upstream lays Mode and Range out as a two-row CSS grid. The refresh
    // note at the right does not push the Range row down, so the row overlaps
    // the taller outer flex row by exactly the height of that note.
    let mut range_row = row().w_full().items_start().mt(-21.0).child(interval_label(
        crate::i18n::tr(&locale, "ui.timeInterval.range"),
        t,
    ));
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
            // The quick-duration labels keep Bootstrap's 8px bottom margin,
            // which is why the input-timeinterval grid is 39px tall here.
            let pill = pill.mb(8.0);
            range_row = range_row.child(if first {
                first = false;
                pill
            } else {
                el().ml(-1.0).child(pill)
            });
        }
    } else {
        let mut start_date_control = DateField::new(&state.range_start_date)
            .key("range-start-date")
            .label(crate::i18n::tr(&locale, "ui.timeInterval.startDate"))
            .locale(&browser_locale)
            .width(Some(112.0))
            .height(31.0)
            .text_style(type_::label())
            .on_edit(|s: &mut AppState| &mut s.pages.bucket_detail.range_start_date);
        if let Some(end) = state.range_end_date.value() {
            start_date_control = start_date_control.max(end);
        }
        let mut end_date_control = DateField::new(&state.range_end_date)
            .key("range-end-date")
            .label(crate::i18n::tr(&locale, "ui.timeInterval.endDate"))
            .locale(&browser_locale)
            .width(Some(112.0))
            .height(31.0)
            .text_style(type_::label())
            .on_edit(|s: &mut AppState| &mut s.pages.bucket_detail.range_end_date);
        if let Some(start) = state.range_start_date.value() {
            end_date_control = end_date_control.min(start);
        }
        range_row = range_row
            .child(start_date_control.build(&kit, &mut control_overlays))
            .child(el().w(4.0))
            .child(end_date_control.build(&kit, &mut control_overlays))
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
            .child(text("Shift").font(type_::label()).color(t.text).w(76.0));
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
    } else if state.range_loader.is_busy()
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
    let in_range = events_for_display(source_events, exact_events_available, selection);
    // Upstream gates the recent-events fallback solely on the bucket metadata's
    // last-event timestamp (`this.bucket.metadata && this.bucket.metadata.end`).
    let has_data = bucket.metadata.end.is_some();
    let showing_fallback = exact_events_available
        && in_range.is_empty()
        && has_data
        && state.fallback_events_key.as_ref() == Some(&exact_key)
        && !state.recent_events.is_empty();
    let events: Vec<Event> = if showing_fallback {
        state.recent_events.clone()
    } else {
        in_range
    };
    if showing_fallback {
        if let Some(first) = events.first() {
            page = page.child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(12.0)
                    .radius(4.0)
                    .fill(rgb(209, 236, 241))
                    .border(1.0, rgb(190, 229, 235))
                    .border_layout()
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
                        .font(type_::body())
                        .color(rgb(12, 84, 96)),
                    ),
            );
        }
    }

    // Timeline visualization.
    page = page.child(col().w_full().mt(16.0).child(timeline(
        &events,
        selection,
        &bucket._type,
        &core.settings,
        state.timeline_view_start,
        state.timeline_view_end,
        &locale,
        t,
    )));

    // Event list card.
    let total = events.len();
    let shown = total.min(state.limit);
    let expanded = state.expanded;
    let mut card = col()
        .key("event-list-card")
        .w_full()
        .mt(8.0)
        .radius(4.0)
        .border(1.0, rgb(223, 223, 223))
        .border_layout()
        .fill(t.surface)
        .child(
            row()
                .w_full()
                .center_y()
                .px(20.0)
                .py(12.0)
                .fill(rgb(247, 247, 247))
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(
                    text(crate::i18n::tr(&locale, "ui.eventList.title"))
                        .font(type_::h4())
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
                    .font(type_::body())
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

    for overlay in control_overlays {
        page = page.child(overlay);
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

    fn set_date(state: &mut DateFieldState, text: &str) {
        *state = if text.is_empty() {
            DateFieldState::empty()
        } else {
            let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("test date");
            DateFieldState::new(Some(date_value_from_naive(date)))
        };
    }

    fn date_text(state: &DateFieldState) -> String {
        state
            .value()
            .map(|value| naive_date_from_value(value).format("%Y-%m-%d").to_string())
            .unwrap_or_default()
    }

    #[test]
    fn bucket_timeline_pan_is_unbounded_and_zoom_uses_vis_limits() {
        let start = "2026-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let end = "2026-01-01T04:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let (pan_start, pan_end) = bucket_timeline_pan(start, end, 7200.0);
        assert_eq!(pan_start, start + Duration::hours(2));
        assert_eq!(pan_end, end + Duration::hours(2));

        let (zoom_start, zoom_end) = bucket_timeline_zoom(start, end, 0.5, 0.25);
        assert_eq!(zoom_end - zoom_start, Duration::hours(2));
        assert_eq!(zoom_start, start + Duration::minutes(30));
    }

    #[test]
    fn bucket_timeline_filters_short_events_and_uses_upstream_title_attrs() {
        let mut short = aw_models::Event::default();
        short.duration = Duration::milliseconds(999);
        let mut long = aw_models::Event::default();
        long.duration = Duration::milliseconds(1001);
        let events = vec![short, long.clone()];
        assert_eq!(timeline_source_events(&events), vec![&long]);

        long.data.insert(
            "url".into(),
            serde_json::json!("https://www.example.com/path"),
        );
        long.data
            .insert("status".into(), serde_json::json!("not-afk"));
        assert_eq!(timeline_bar_label("web.tab.current", &long), "example.com");
        assert_eq!(timeline_bar_label("afkstatus", &long), "not-afk");
    }

    #[test]
    fn vis_axis_step_uses_oracle_pixel_density() {
        // A roughly 29-hour extent across 1090px gives 4-hour ticks in
        // upstream vis-timeline, not the old fixed count-based 3-hour ticks.
        assert_eq!(axis_step(29.0 * 3600.0, 1090.0), 4.0 * 3600.0);
        assert_eq!(axis_step(24.0 * 3600.0, 1090.0), 4.0 * 3600.0);
    }

    #[test]
    fn hour_axis_ticks_align_to_local_wall_clock_step() {
        let start = DateTime::<Utc>::from_timestamp(1_787_286_000, 0).unwrap();
        let end = start + Duration::hours(12);
        let ticks = axis_ticks(start, end, 4 * 3_600_000);
        assert!(!ticks.is_empty());
        assert!(ticks.iter().all(|tick| {
            let local = tick.with_timezone(&Local);
            local.hour() % 4 == 0 && local.minute() == 0 && local.second() == 0
        }));
        assert!(ticks[0] >= start);
        assert!(ticks[0] - start <= Duration::hours(4));
    }

    #[test]
    fn subsecond_axis_ticks_are_not_rounded_away() {
        let start = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap();
        let end = start + Duration::milliseconds(700);
        assert!(!axis_ticks(start, end, 200).is_empty());
    }

    #[test]
    fn date_range_end_is_inclusive_and_capped() {
        let mut state = State::default();
        set_date(&mut state.range_start_date, "2024-01-10");
        set_date(&mut state.range_end_date, "");
        let (status, range) = parse_range_dates(&state);
        assert_eq!(status, RangeStatus::Valid);
        let (start, end) = range.expect("valid range");
        assert_eq!(end - start, Duration::hours(24));

        set_date(&mut state.range_end_date, "2024-03-01");
        let (status, _) = parse_range_dates(&state);
        assert_eq!(status, RangeStatus::TooLong);
    }

    #[test]
    fn editor_preserves_scalar_json_types() {
        let draft = EditDraft {
            event_id: 7,
            start: TextEdit::new("2024-01-01T00:00:00+00:00"),
            end: TextEdit::new("2024-01-01T00:00:02+00:00"),
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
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
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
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
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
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
    fn opening_a_bucket_missing_from_the_core_cache_refreshes_bucket_metadata() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        prefetch(&mut app, "newly-created-bucket");
        assert!(app.force_refresh);
    }

    #[test]
    fn exact_server_rows_are_not_filtered_a_second_time() {
        let start = "2026-12-01T00:00:00Z"
            .parse::<chrono::DateTime<Utc>>()
            .unwrap();
        let end = start + chrono::Duration::hours(1);
        let edge = aw_models::Event::new(start, chrono::Duration::zero(), serde_json::Map::new());
        assert_eq!(
            events_for_display(vec![edge.clone()], true, (start, end)),
            vec![edge]
        );
    }

    #[test]
    fn entering_date_mode_immediately_emits_valid_existing_dates() {
        let mut state = State::default();
        state.range_start_date = DateFieldState::new(Some(date_value_from_naive(
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        )));
        state.range_end_date = DateFieldState::new(Some(date_value_from_naive(
            NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(),
        )));
        let start_before = state.range_start;
        assert!(enter_range_mode(&mut state));
        assert!(!state.last_duration_mode);
        assert_ne!(state.range_start, start_before);
        assert!(state.last_update.is_some());
    }

    #[test]
    fn editor_duration_truncates_fractional_seconds_like_moment_diff() {
        for (end, expected) in [
            ("2024-01-01T12:00:05.750+00:00", 5),
            ("2024-01-01T11:59:55.250+00:00", -5),
        ] {
            let draft = EditDraft {
                event_id: 3,
                start: TextEdit::new("2024-01-01T12:00:00.500+00:00"),
                end: TextEdit::new(end),
                authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
                authoritative_duration: Duration::zero(),
                initial_start: String::new(),
                initial_end: String::new(),
                start_committed: false,
                end_committed: false,
                data_fields: Vec::new(),
                error: None,
                ready: true,
            };
            let event = build_event(&draft, "invalid start", "invalid end").expect("event");
            assert_eq!(event.duration, chrono::Duration::seconds(expected));
        }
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
    fn data_only_edit_preserves_authoritative_fractional_timestamp_and_duration() {
        let timestamp = DateTime::parse_from_rfc3339("2024-06-15T13:45:30.500+00:00")
            .expect("timestamp")
            .with_timezone(&Utc);
        let event = Event {
            id: Some(11),
            timestamp,
            duration: Duration::milliseconds(1500),
            data: serde_json::Map::from_iter([(
                "title".to_string(),
                serde_json::Value::String("old".into()),
            )]),
        };
        let mut draft = draft_from_event(&event);
        draft.data_fields[0].1.replace_text("new");
        let built = build_test_event(&draft).expect("data-only draft builds");
        assert_eq!(built.timestamp, timestamp);
        assert_eq!(built.duration, Duration::milliseconds(1500));
    }

    #[test]
    fn end_commit_uses_hidden_fractional_start_like_the_vue_setter() {
        let timestamp = DateTime::parse_from_rfc3339("2024-06-15T13:45:30.500+00:00")
            .expect("timestamp")
            .with_timezone(&Utc);
        let event = Event {
            id: Some(11),
            timestamp,
            duration: Duration::milliseconds(1500),
            data: serde_json::Map::new(),
        };
        let mut draft = draft_from_event(&event);
        // Confirming the popup without changing the visible second still runs
        // upstream's end setter. It keeps the hidden fractional start Date but
        // recomputes a whole-second duration.
        draft.end_committed = true;
        let built = build_test_event(&draft).expect("end-committed draft builds");
        assert_eq!(built.timestamp, timestamp);
        assert_eq!(built.duration, Duration::seconds(1));
    }

    #[test]
    fn mutation_success_patches_rows_and_invalidates_event_responses() {
        let mut state = State::default();
        let mut event = Event::new(Utc::now(), Duration::seconds(5), serde_json::Map::new());
        event.id = Some(9);
        state.range_events.push(event.clone());
        state.recent_events.push(event.clone());
        state.eventcount = Some(12);
        let serial = state.events_request_serial.get();

        let mut saved = event.clone();
        saved.data.insert("app".into(), serde_json::json!("edited"));
        apply_mutation_success(&mut state, BucketMutationSuccess::Save(saved));
        assert!(state.events_request_serial.get() > serial);
        assert_eq!(
            state.range_events[0].data.get("app"),
            Some(&serde_json::json!("edited"))
        );
        assert_eq!(
            state.recent_events[0].data.get("app"),
            Some(&serde_json::json!("edited"))
        );
        assert_eq!(state.eventcount, Some(12));

        state.limit = 300;
        apply_mutation_success(&mut state, BucketMutationSuccess::Delete(9));
        assert_eq!(state.limit, PAGE_SIZE);
        assert!(state.range_events.is_empty());
        assert!(state.recent_events.is_empty());
        assert_eq!(state.eventcount, None);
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
    fn fallback_failure_retains_rows_from_a_delete_refresh() {
        let mut state = State::default();
        let mut survivor = Event::new(Utc::now(), Duration::seconds(5), serde_json::Map::new());
        survivor.id = Some(4);
        state.range_events.push(survivor.clone());
        state.events_request_serial.set(2);

        apply_range_answer(
            &mut state,
            BucketRangeAnswer {
                bucket_id: "bucket".into(),
                start_ms: 1,
                end_ms: 2,
                request_serial: 2,
                preserve_rows: true,
                exact: Ok(Vec::new()),
                fallback: Some(Err("network".into())),
            },
        );

        assert_eq!(state.range_events, vec![survivor]);
        assert_eq!(state.fallback_events_key, None);
        assert!(!state.range_events_failed);
    }

    #[test]
    fn fallback_success_marks_recent_rows_for_the_exact_range() {
        let mut state = State::default();
        state.events_request_serial.set(2);
        let mut recent = Event::new(Utc::now(), Duration::seconds(5), serde_json::Map::new());
        recent.id = Some(4);

        apply_range_answer(
            &mut state,
            BucketRangeAnswer {
                bucket_id: "bucket".into(),
                start_ms: 1,
                end_ms: 2,
                request_serial: 2,
                preserve_rows: false,
                exact: Ok(Vec::new()),
                fallback: Some(Ok(vec![recent.clone()])),
            },
        );

        assert!(state.range_events.is_empty());
        assert_eq!(state.recent_events, vec![recent]);
        assert_eq!(state.fallback_events_key, Some(("bucket".into(), 1, 2)));
    }

    #[test]
    fn deletion_range_refresh_retains_rows_and_current_pagination_while_pending() {
        let mut app = AppState::new("http://server".into());
        let mut event = Event::new(Utc::now(), Duration::seconds(5), serde_json::Map::new());
        event.id = Some(3);
        app.pages.bucket_detail.range_events.push(event);
        app.pages.bucket_detail.range_events_key = Some(("bucket".into(), 1, 2));
        app.pages.bucket_detail.limit = 300;
        let serial = app.pages.bucket_detail.events_request_serial.get();

        refresh_range_events_preserving_rows(&mut app, "bucket");

        assert_eq!(app.pages.bucket_detail.range_events.len(), 1);
        assert_eq!(app.pages.bucket_detail.limit, 300);
        assert!(app.pages.bucket_detail.events_request_serial.get() > serial);
        assert!(app.pages.bucket_detail.range_loader.is_busy());
    }

    #[test]
    fn calendar_date_choice_preserves_the_wall_time() {
        let mut state = State::default();
        state.edit = Some(EditDraft {
            event_id: 12,
            start: TextEdit::new("2024-06-15T13:45:30+00:00"),
            end: TextEdit::new("2024-06-15T14:45:30+00:00"),
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
            data_fields: Vec::new(),
            error: None,
            ready: true,
        });
        let original_time = parse_dt("2024-06-15T13:45:30+00:00")
            .expect("original")
            .with_timezone(&Local)
            .time();
        for action in [
            event_editor_datetime::EditorDateTimeAction::Open(EditorDateTimeField::Start),
            event_editor_datetime::EditorDateTimeAction::ChooseDate(
                NaiveDate::from_ymd_opt(2024, 6, 20).expect("date"),
            ),
            event_editor_datetime::EditorDateTimeAction::Confirm,
            event_editor_datetime::EditorDateTimeAction::Confirm,
        ] {
            event_editor_datetime::apply_action(
                state.edit.as_mut(),
                &mut state.edit_datetime_picker,
                state.edit_busy,
                action,
            );
        }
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
        assert_eq!(event_editor_datetime::shift_month(jan, -1), dec);
        assert_eq!(event_editor_datetime::shift_month(jan, 1), feb);
    }

    #[test]
    fn friendly_time_matches_upstream_future_fast_path() {
        let rendered = upstream_friendly_time(Utc::now() + Duration::seconds(120));
        assert_eq!(rendered, "-120s ago");
    }

    #[test]
    fn bucket_range_uses_native_style_segmented_date_controls() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Bucket {
            id: "aw-watcher-window_oracle-host".into(),
        };
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.bucket_detail.last_duration_mode = false;
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| view(s, cx, crate::theme::theme(false)),
            (1100.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        for key in [
            "range-start-date-month",
            "range-start-date-day",
            "range-start-date-year",
            "range-end-date-month",
            "range-end-date-day",
            "range-end-date-year",
        ] {
            assert!(
                rt.find(key).is_some(),
                "missing segmented control part {key}"
            );
        }
    }

    #[test]
    fn shifting_a_single_day_range_preserves_its_empty_optional_end() {
        let mut state = State::default();
        state.last_duration_mode = false;
        set_date(&mut state.range_start_date, "2026-10-17");
        set_date(&mut state.range_end_date, "");

        assert!(shift_range_inputs(&mut state, -7));

        assert_eq!(date_text(&state.range_start_date), "2026-10-10");
        assert_eq!(date_text(&state.range_end_date), "");
        assert_eq!(
            state.range_end.expect("end") - state.range_start.expect("start"),
            Duration::hours(24)
        );
    }

    #[test]
    fn shift_controls_match_upstream_edge_cases() {
        for days in [-7, -1, 1, 7] {
            let mut empty = State::default();
            assert!(!shift_range_inputs(&mut empty, days));
            assert_eq!(date_text(&empty.range_start_date), "");
            assert_eq!(date_text(&empty.range_end_date), "");
        }

        let mut end_only = State::default();
        set_date(&mut end_only.range_end_date, "2026-10-17");
        assert!(!shift_range_inputs(&mut end_only, 1));
        assert_eq!(date_text(&end_only.range_start_date), "");
        assert_eq!(date_text(&end_only.range_end_date), "2026-10-17");

        let mut both = State::default();
        set_date(&mut both.range_start_date, "2026-10-30");
        set_date(&mut both.range_end_date, "2026-10-31");
        assert!(shift_range_inputs(&mut both, 7));
        assert_eq!(date_text(&both.range_start_date), "2026-11-06");
        assert_eq!(date_text(&both.range_end_date), "2026-11-07");
    }

    #[test]
    fn refresh_applies_valid_range_input_but_not_invalid_input() {
        let mut state = State::default();
        state.last_duration_mode = false;
        set_date(&mut state.range_start_date, "2024-01-10");
        set_date(&mut state.range_end_date, "2024-01-10");
        let prior_start = state.range_start;
        assert!(refresh_interval_selection(&mut state));
        assert_ne!(state.range_start, prior_start);
        assert_eq!(
            state.range_end.expect("end") - state.range_start.expect("start"),
            Duration::hours(24)
        );

        let applied_start = state.range_start;
        let applied_update = state.last_update;
        set_date(&mut state.range_start_date, "2024-01-12");
        set_date(&mut state.range_end_date, "2024-01-11");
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
    #[test]
    fn bucket_timeline_bar_opens_authoritative_event_editor() {
        let bucket_id = "aw-watcher-window_oracle-host";
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Bucket {
            id: bucket_id.into(),
        };
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let selection = current_selection(&app.pages.bucket_detail);
        let mut data = serde_json::Map::new();
        data.insert("app".into(), serde_json::json!("Code"));
        data.insert("title".into(), serde_json::json!("main.rs"));
        let mut event = Event::new(
            Utc::now() - Duration::minutes(2),
            Duration::minutes(2),
            data,
        );
        event.id = Some(42);
        app.pages.bucket_detail.loaded_for = Some(bucket_id.into());
        app.pages.bucket_detail.range_events = vec![event];
        app.pages.bucket_detail.range_events_key = Some(range_key(bucket_id, selection));
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1124.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("bucket-timeline-hit-0").is_some());

        rt.click("bucket-timeline-hit-0");
        rt.frame(0.032);
        assert!(rt.state.pages.bucket_detail.edit_loading);
    }

    #[test]
    fn editor_loading_modal_is_responsive_bootstrap_dialog() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Bucket {
            id: "aw-watcher-window_host".into(),
        };
        app.pages.bucket_detail.edit_loading = true;
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (400.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let dialog = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("editor-loading-dialog"))
            .expect("loading dialog");
        assert_eq!(dialog.role, "dialog");
        assert_eq!(dialog.rect[2], 384.0);
        assert!(dialog.focusable);
        assert!(rt.find("editor-loading-close").is_some());
    }

    #[test]
    fn editor_outside_click_cancels_like_upstream() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Bucket {
            id: "aw-watcher-window_host".into(),
        };
        app.pages.bucket_detail.edit = Some(EditDraft {
            event_id: 12,
            start: TextEdit::new("2024-06-15 13:45"),
            end: TextEdit::new("2024-06-15 14:45"),
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
            data_fields: Vec::new(),
            error: None,
            ready: true,
        });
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
        assert!(rt.find("editor-dialog").is_some());
        assert!(rt.find("event-editor-close").is_some());
        let dialog = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("editor-dialog"))
            .expect("event editor dialog");
        assert_eq!(dialog.role, "dialog");
        assert_eq!(
            dialog.label.as_deref(),
            Some(crate::i18n::tr("en", "ui.eventEditor.editTitle"))
        );
        assert!(dialog.focusable);
        assert!(rt.find("edit-datetime-popup").is_none());
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("editor-dialog").is_none());
        assert!(rt.state.pages.bucket_detail.edit.is_none());
    }
}
