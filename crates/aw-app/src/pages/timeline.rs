pub mod calendar;
pub mod viz;

use std::collections::{HashMap, HashSet};

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use rune::{
    Color, Cursor, Cx, El, Key, Latest, LineCap, Shape, TextEdit, Tx, canvas, col, el, icon, row,
    spacer, text,
};

use rune_kit::{DateField, DateFieldState, DateValue, TimeField, TimeFieldState, TimeValue};

use crate::AppState;
use crate::model::{CoreData, Load, event_seconds};
use crate::pages::event_editor_datetime::{self, EditorDateTimeField};
use crate::shell::page_card;
use crate::theme::{AwTheme, rgb};
use crate::ui;
use viz::{
    FILTER_ICON, SYNC_ICON, active_periods_for_host_with_events, all_category_options, button,
    button_dark_enabled, button_light, categorize_event_with_classes, checkbox_row, event_end,
    filter_period_intersect, format_clock, format_datetime, friendly_duration, icon_button_dark,
    select_menu, short_bucket_label, small_chip, title_for_event, warning_alert,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TimelineViewMode {
    #[default]
    Timeline,
    List,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Swimlane {
    #[default]
    None,
    Category,
    BucketType,
}

/// Editable copy of one stored event. The text fields mirror the upstream
/// EventEditor: start/end datetimes plus every scalar data value, with the
/// original JSON value retained so booleans round-trip and non-scalar values
/// upstream cannot edit are preserved byte-for-byte.
#[derive(Clone)]
pub struct EditDraft {
    pub bucket_id: String,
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
    /// Whether the authoritative event loaded and the form may be shown.
    pub ready: bool,
}

impl Default for EditDraft {
    fn default() -> Self {
        Self {
            bucket_id: String::new(),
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

pub struct State {
    pub duration_hours: f64,
    pub duration_configured: bool,
    /// Upstream input-timeinterval emits a fixed `[now-duration, now]` value
    /// when the duration/mode/refresh control changes; it does not advance on
    /// every render. These fields store that emitted interval.
    pub last_range_start: Option<DateTime<Utc>>,
    pub last_range_end: Option<DateTime<Utc>>,
    pub last_duration_mode: bool,
    pub filters_open: bool,
    pub host_index: usize,
    pub client_index: usize,
    pub duration_index: usize,
    pub filter_afk: bool,
    pub merge_similar: bool,
    pub category_pick: usize,
    pub filter_categories: Vec<Vec<String>>,
    pub swimlane: Swimlane,
    pub swimlane_menu_open: bool,
    pub view_mode: TimelineViewMode,
    pub list_limit: usize,
    pub list_key: String,
    pub hover_event: Option<String>,
    pub selected_event: Option<String>,
    pub selected_event_key: Option<String>,
    pub edit: Option<EditDraft>,
    /// Shared EventEditor datetime-picker state: which endpoint is open and
    /// the month its inline calendar is browsing.
    pub(crate) edit_datetime_picker: Option<event_editor_datetime::EditorDateTimePickerState>,
    pub edit_load_loader: Latest<(String, i64, Result<Option<Event>, String>)>,
    pub edit_mutation_loader: Latest<(String, bool, Result<TimelineMutationSuccess, String>)>,
    pub edit_loading: bool,
    pub edit_busy: bool,
    pub edit_busy_backup: Option<EditDraft>,
    /// Composite short-event groups expanded by clicking them.
    pub expanded_groups: Vec<String>,
    /// Positive values pan the visible window backwards from the natural end anchor.
    pub pan_offset_seconds: f64,
    pub range_start_date: DateFieldState,
    pub range_start_time: TimeFieldState,
    pub range_end_date: DateFieldState,
    pub range_end_time: TimeFieldState,
    pub range_start: Option<DateTime<Utc>>,
    pub range_end: Option<DateTime<Utc>>,
    /// InputTimeInterval's last valid `input` emission time. It updates whenever
    /// a valid duration/range is emitted, including refresh re-emission.
    pub interval_last_update: Option<DateTime<Utc>>,
    /// Events fetched specifically for the applied custom range. The shared
    /// core cache covers Activity's selected period only; upstream Timeline
    /// queries its independent range directly.
    pub range_events_by_bucket: HashMap<String, Vec<Event>>,
    pub range_events_start: Option<DateTime<Utc>>,
    pub range_events_end: Option<DateTime<Utc>>,
    pub range_events_error: Option<String>,
    /// Server-executed upstream `categoryTimelineQuery` results, after
    /// upstream `mergeCategoryIntervals` payload stripping. Unlike the raw-row
    /// cache this is keyed by the full query inputs because host/client and
    /// category filters change the canonical source union itself.
    pub category_events: Vec<Event>,
    pub category_events_error: Option<String>,
    pub category_query_key: Option<String>,
    /// Per-window-bucket canonical AFK-filtered events used when the raw-row
    /// AFK switch is enabled. Missing entries intentionally mean query failure
    /// and fall back to locally filtered raw events, matching upstream.
    pub afk_events_by_bucket: HashMap<String, Vec<Event>>,
    pub afk_query_key: Option<String>,
    /// Background requests for the server canonical category/AFK rows. Keys in
    /// answers are the same keys stored in the fields above, so stale answers
    /// cannot be applied to a newer range/filter selection.
    pub category_loader: Latest<(String, Result<Vec<Event>, String>)>,
    pub afk_loader: Latest<(String, HashMap<String, Vec<Event>>)>,
    pub range_events_loader: Latest<(
        DateTime<Utc>,
        DateTime<Utc>,
        HashMap<String, Vec<Event>>,
        Vec<String>,
    )>,
    /// Visible vis-timeline window. The date inputs and queried interval remain the
    /// control-selected range; wheel/keyboard navigation only moves this viewport.
    pub view_range_start: Option<DateTime<Utc>>,
    pub view_range_end: Option<DateTime<Utc>>,
    /// Laid-out width of the visualization frame, used to size the vector chart
    /// to the same fluid width vis-timeline occupies upstream.
    pub visual_width: f32,
    /// Dev-only experimental calendar state, hidden unless the `devmode`
    /// server setting is enabled.
    pub calendar: calendar::CalendarState,
}

impl Default for State {
    fn default() -> Self {
        Self {
            duration_hours: 4.0,
            duration_configured: false,
            last_range_start: None,
            last_range_end: None,
            last_duration_mode: true,
            filters_open: false,
            host_index: 0,
            client_index: 0,
            duration_index: 0,
            filter_afk: false,
            merge_similar: false,
            category_pick: 0,
            filter_categories: Vec::new(),
            swimlane: Swimlane::None,
            swimlane_menu_open: false,
            view_mode: TimelineViewMode::Timeline,
            list_limit: 100,
            list_key: String::new(),
            hover_event: None,
            selected_event: None,
            selected_event_key: None,
            edit: None,
            edit_datetime_picker: None,
            edit_load_loader: Latest::default(),
            edit_mutation_loader: Latest::default(),
            edit_loading: false,
            edit_busy: false,
            edit_busy_backup: None,
            expanded_groups: Vec::new(),
            pan_offset_seconds: 0.0,
            range_start_date: DateFieldState::empty(),
            range_start_time: TimeFieldState::empty(),
            range_end_date: DateFieldState::empty(),
            range_end_time: TimeFieldState::empty(),
            range_start: None,
            range_end: None,
            interval_last_update: None,
            range_events_by_bucket: HashMap::new(),
            range_events_start: None,
            range_events_end: None,
            range_events_error: None,
            category_events: Vec::new(),
            category_events_error: None,
            category_query_key: None,
            afk_events_by_bucket: HashMap::new(),
            afk_query_key: None,
            category_loader: Latest::default(),
            afk_loader: Latest::default(),
            range_events_loader: Latest::default(),
            view_range_start: None,
            view_range_end: None,
            visual_width: 0.0,
            calendar: calendar::CalendarState::default(),
        }
    }
}

#[derive(Clone)]
struct RowEvent {
    bucket_id: String,
    bucket_type: String,
    hostname: String,
    event: Event,
    category: Vec<String>,
    color: Color,
    title: String,
    /// Stable identifier for a grouped short-event composite.
    group_id: Option<String>,
    /// Members of a grouped short-event composite. Empty for ordinary events.
    group_members: Vec<RowEvent>,
}

#[derive(Clone)]
struct TimelineRow {
    id: String,
    label: String,
    bucket_type: String,
    events: Vec<RowEvent>,
    /// Unfiltered source intervals clipped to the queried range. Gap evidence
    /// comes from these intervals, not from display filters or AFK intersection.
    coverage: Vec<(DateTime<Utc>, DateTime<Utc>)>,
}

const DURATIONS: [f64; 10] = [0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 12.0, 24.0, 48.0];
const FILTER_DURATIONS: [f64; 11] = [
    2.0, 5.0, 10.0, 30.0, 60.0, 120.0, 180.0, 600.0, 1800.0, 3600.0, 7200.0,
];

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

fn filter_duration_label(seconds: f64, locale: &str) -> String {
    let (count, key) = if seconds < 60.0 {
        (seconds as i64, "ui.timeline.seconds")
    } else if seconds < 3600.0 {
        ((seconds / 60.0) as i64, "ui.timeline.minutes")
    } else {
        ((seconds / 3600.0) as i64, "ui.timeline.hours")
    };
    let count = count.to_string();
    crate::i18n::interpolate(crate::i18n::tr(locale, key), &[("count", &count)])
}

fn merge_similar(events: Vec<RowEvent>) -> Vec<RowEvent> {
    if events.len() <= 1 {
        return events;
    }
    let mut sorted = events;
    sorted.sort_by_key(|row| row.event.timestamp);
    let mut merged: Vec<RowEvent> = Vec::new();
    for row in sorted {
        if let Some(last) = merged.last_mut() {
            let last_app = crate::model::data_string(&last.event, "app");
            let row_app = crate::model::data_string(&row.event, "app");
            let same_app = last.bucket_type == "currentwindow"
                && row.bucket_type == "currentwindow"
                && last_app.is_some_and(|app| !app.is_empty())
                && last_app == row_app;
            let gap = row.event.timestamp - event_end(&last.event);
            if same_app && gap < Duration::seconds(30) {
                let end = event_end(&last.event).max(event_end(&row.event));
                last.event.duration = end - last.event.timestamp;
                continue;
            }
        }
        merged.push(row);
    }
    merged
}

fn load_event_draft(s: &mut AppState, bucket_id: &str, event_id: i64) {
    s.pages.timeline.edit = None;
    s.pages.timeline.edit_datetime_picker = None;
    s.pages.timeline.edit_loading = true;
    s.pages.timeline.edit_load_loader.request(
        (s.server_url.clone(), bucket_id.to_string(), event_id),
        |(server_url, bucket_id, event_id)| {
            let result = crate::api::client_for(&server_url).and_then(|client| {
                client
                    .get_event(&bucket_id, event_id)
                    .map_err(|err| err.to_string())
            });
            (bucket_id, event_id, result)
        },
    );
}

#[derive(Clone)]
enum EditMutation {
    Save(Event),
    Delete(i64),
}

#[derive(Clone)]
pub(crate) enum TimelineMutationSuccess {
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
    s.pages.timeline.edit_busy = true;
    s.pages.timeline.edit_datetime_picker = None;
    if let Some(edit) = s.pages.timeline.edit.as_mut() {
        edit.error = None;
    }
    s.pages.timeline.edit_busy_backup = Some(draft);
    s.pages.timeline.edit_mutation_loader.request(
        (
            s.server_url.clone(),
            bucket_id.to_string(),
            mutation,
            is_save,
        ),
        |(server_url, bucket_id, mutation, is_save)| {
            let result = crate::api::client_for(&server_url).and_then(|client| {
                match mutation {
                    EditMutation::Save(event) => client
                        .insert_event(&bucket_id, &event)
                        .map(|_| TimelineMutationSuccess::Save(event)),
                    EditMutation::Delete(event_id) => client
                        .delete_event(&bucket_id, event_id)
                        .map(|_| TimelineMutationSuccess::Delete(event_id)),
                }
                .map_err(|err| err.to_string())
            });
            (bucket_id, is_save, result)
        },
    );
}

/// VisTimeline bridges the confirmed save with an immediate local override
/// while the parent Timeline invalidates and refetches its cached range.
pub(crate) fn apply_saved_event_to_cache(state: &mut State, bucket_id: &str, saved: &Event) {
    if let Some(events) = state.range_events_by_bucket.get_mut(bucket_id)
        && let Some(existing) = events.iter_mut().find(|existing| existing.id == saved.id)
    {
        *existing = saved.clone();
    }
}

/// Re-fetch the data families VisTimeline/Timeline invalidate after a save.
/// Both range modes use Timeline's independent exact-interval bucket query.
/// Canonical category/AFK rows are invalidated in both modes.
pub(crate) fn refresh_after_save(s: &mut AppState) {
    if s.pages.timeline.last_duration_mode {
        s.force_refresh = true;
        if let Some((start, end)) = current_timeline_query_range(s) {
            load_range_events(s, start, end);
        }
    } else if let Some((start, end)) = s.pages.timeline.range_start.zip(s.pages.timeline.range_end)
    {
        load_range_events(s, start, end);
    }
    load_timeline_server_queries(s);
}

fn editor_datetime_action(s: &mut AppState, action: event_editor_datetime::EditorDateTimeAction) {
    let state = &mut s.pages.timeline;
    let busy = state.edit_busy;
    event_editor_datetime::apply_action(
        state.edit.as_mut(),
        &mut state.edit_datetime_picker,
        busy,
        action,
    );
}

pub(crate) fn draft_from_event(bucket_id: &str, event: &Event) -> EditDraft {
    let data_fields = crate::json_order::upstream_json_entries(&event.data)
        .into_iter()
        .map(|(key, value)| {
            let text_value = match value {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            (key.clone(), TextEdit::new(text_value), value.clone())
        })
        .collect();
    let start =
        event_editor_datetime::format_editor_datetime(event.timestamp.with_timezone(&Local));
    let end = event_editor_datetime::format_editor_datetime(
        (event.timestamp + event.duration).with_timezone(&Local),
    );
    EditDraft {
        bucket_id: bucket_id.to_string(),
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

fn parse_edit_datetime(
    text: &str,
    invalid_datetime: &'static str,
) -> Result<DateTime<Utc>, String> {
    event_editor_datetime::parse_editor_datetime_parts(text).map_err(|(text, error)| {
        crate::i18n::interpolate(
            invalid_datetime,
            &[("text", text.as_str()), ("error", error.as_str())],
        )
    })
}

fn build_edit_event(
    draft: &EditDraft,
    invalid_datetime: &'static str,
    _invalid_number: &'static str,
) -> Result<Event, String> {
    let start_dirty = draft.start_committed || draft.start.text != draft.initial_start;
    let end_dirty = draft.end_committed || draft.end.text != draft.initial_end;
    let start = if start_dirty {
        parse_edit_datetime(&draft.start.text, invalid_datetime)?
    } else {
        draft.authoritative_timestamp
    };
    let duration = if start_dirty || end_dirty {
        let end = parse_edit_datetime(&draft.end.text, invalid_datetime)?;
        crate::pages::event_editor::moment_diff_seconds(start, end)
    } else {
        draft.authoritative_duration
    };
    let mut data = serde_json::Map::new();
    for (key, value_edit, original) in &draft.data_fields {
        let text = value_edit.text.clone();
        let value = match original {
            serde_json::Value::Bool(_) => serde_json::Value::Bool(text.trim() == "true"),
            serde_json::Value::Number(_) => {
                crate::pages::event_editor::vue_number_input_value(&text)
            }
            serde_json::Value::String(_) => serde_json::Value::String(text),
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

fn timeline_editor_modal(
    draft: &EditDraft,
    busy: bool,
    picker: Option<event_editor_datetime::EditorDateTimePickerState>,
    t: AwTheme,
    locale: &str,
) -> El {
    let invalid_datetime = crate::i18n::tr(locale, "ui.eventEditor.invalidDatetime");
    let invalid_number = crate::i18n::tr(locale, "ui.eventEditor.invalidNumber");
    let mut rows = col().px(16.0).py(12.0).gap(6.0);
    if let Some(error) = &draft.error {
        let retry_bucket_id = draft.bucket_id.clone();
        let retry_event_id = draft.event_id;
        let mut alert = row()
            .w_full()
            .center_y()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(4.0)
            .fill(t.danger.alpha(0.10))
            .border_sides([0.0, 0.0, 0.0, 3.0], t.danger)
            .child(
                text(error.clone())
                    .font(type_::body())
                    .color(t.danger)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
        if !draft.ready {
            alert = alert.child(crate::pages::event_editor::small_secondary_button(
                "timeline-event-refresh",
                crate::i18n::tr(locale, "activity.refresh"),
                !busy,
                t,
                move |s, _| load_event_draft(s, &retry_bucket_id, retry_event_id),
            ));
        }
        rows = rows.child(alert);
    }
    if busy {
        rows = rows.child(
            row()
                .center_y()
                .gap(8.0)
                .child(text("◌").font(type_::body()).color(t.text_muted))
                .child(
                    text(crate::i18n::tr(locale, "ui.timeline.applyingMutation"))
                        .font(type_::label())
                        .color(t.text_muted),
                ),
        );
    }
    if draft.ready {
        rows = rows.child(
            row()
                .center_y()
                .child(
                    text(crate::i18n::tr(locale, "ui.eventEditor.bucket"))
                        .font(type_::label())
                        .color(t.text)
                        .w(130.0),
                )
                .child(
                    text(draft.bucket_id.clone())
                        .font(type_::body().mono())
                        .color(t.text),
                ),
        );
        rows = rows.child(
            row()
                .center_y()
                .child(text("ID").font(type_::label()).color(t.text).w(130.0))
                .child(
                    text(draft.event_id.to_string())
                        .font(type_::body().mono())
                        .color(t.text),
                ),
        );
        rows = rows.child(event_editor_datetime::datetime_input_row(
            "timeline-edit",
            crate::i18n::tr(locale, "ui.eventEditor.start"),
            EditorDateTimeField::Start,
            &draft.start,
            busy,
            t,
            editor_datetime_action,
        ));
        rows = rows.child(event_editor_datetime::datetime_input_row(
            "timeline-edit",
            crate::i18n::tr(locale, "ui.eventEditor.end"),
            EditorDateTimeField::End,
            &draft.end,
            busy,
            t,
            editor_datetime_action,
        ));
        if let (Ok(start), Ok(end)) = (
            parse_edit_datetime(&draft.start.text, invalid_datetime),
            parse_edit_datetime(&draft.end.text, invalid_datetime),
        ) {
            rows = rows.child(
                row()
                    .center_y()
                    .child(
                        text(crate::i18n::tr(locale, "ui.eventEditor.duration"))
                            .font(type_::label())
                            .color(t.text)
                            .w(130.0),
                    )
                    .child(
                        text(friendly_duration(
                            crate::pages::event_editor::moment_diff_seconds(start, end)
                                .num_seconds() as f64,
                            locale,
                        ))
                        .font(type_::body())
                        .color(t.text_muted),
                    ),
            );
        }
        rows = rows.child(el().h(1.0).w_full().fill(t.border_light).my(4.0));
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
            let value_control = if original.is_boolean() {
                let checked = value_edit.text.trim() == "true";
                let mut checkbox = el()
                    .key(format!("timeline-edit-bool-{key}"))
                    .role("checkbox")
                    .label(format!("{key}: {checked}"))
                    .focusable(!busy)
                    .disabled(busy)
                    .cursor(if busy {
                        Cursor::Default
                    } else {
                        Cursor::Pointer
                    })
                    .size(16.0, 16.0)
                    .radius(2.0)
                    .fill(if checked { t.primary } else { t.surface })
                    .border(1.0, if checked { t.primary } else { t.border })
                    .focus_ring(2.0, 2.0, t.primary)
                    .center()
                    .child(if checked {
                        text("✓").font(type_::label()).color(t.on_selection)
                    } else {
                        text("").font(type_::label())
                    });
                if !busy {
                    checkbox = checkbox.focus_on_press().press_on_return().on_press(
                        move |s: &mut AppState, _tx: &mut Tx| {
                            let Some(draft) = s.pages.timeline.edit.as_mut() else {
                                return;
                            };
                            let edit = &mut draft.data_fields[field_index].1;
                            edit.text = if edit.text.trim() == "true" {
                                "false".into()
                            } else {
                                "true".into()
                            };
                        },
                    );
                }
                checkbox
            } else if !matches!(
                original,
                serde_json::Value::String(_) | serde_json::Value::Number(_)
            ) {
                crate::pages::event_editor::unsupported_value_input("timeline-edit", key, 231.0, t)
            } else {
                crate::pages::event_editor::scalar_value_input(
                    "timeline-edit",
                    key,
                    value_edit,
                    231.0,
                    matches!(original, serde_json::Value::Number(_)),
                    busy,
                    t,
                    move |s: &mut AppState| {
                        &mut s
                            .pages
                            .timeline
                            .edit
                            .as_mut()
                            .expect("timeline edit draft")
                            .data_fields[field_index]
                            .1
                    },
                )
            };
            rows = rows.child(
                row()
                    .w_full()
                    .center_y()
                    .child(crate::pages::event_editor::data_input_cell(
                        crate::pages::event_editor::key_input("timeline-edit", key, 231.0, t),
                    ))
                    .child(if original.is_boolean() {
                        crate::pages::event_editor::data_checkbox_cell(value_control)
                    } else {
                        crate::pages::event_editor::data_input_cell(value_control)
                    }),
            );
        }
    }

    let buttons = row()
        .w_full()
        .justify_between()
        .px(16.0)
        .py(12.0)
        .child(crate::pages::event_editor::editor_button(
            "timeline-event-delete",
            crate::i18n::tr(locale, "common.delete"),
            &crate::pages::event_editor::TRASH_ICON,
            !busy,
            t,
            |s, _tx| {
                if s.pages.timeline.edit_busy {
                    return;
                }
                let Some(draft) = s.pages.timeline.edit.clone() else {
                    return;
                };
                if !draft.ready {
                    return;
                }
                let bucket_id = draft.bucket_id.clone();
                start_edit_mutation(
                    s,
                    &bucket_id,
                    draft.clone(),
                    EditMutation::Delete(draft.event_id),
                    false,
                );
            },
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    crate::pages::event_editor::editor_button(
                        "timeline-event-cancel",
                        crate::i18n::tr(locale, "common.cancel"),
                        &crate::pages::event_editor::TIMES_ICON,
                        !busy,
                        t,
                        |s, _tx| {
                            if !s.pages.timeline.edit_busy {
                                s.pages.timeline.edit = None;
                                s.pages.timeline.edit_datetime_picker = None;
                            }
                        },
                    )
                    .autofocus(),
                )
                .child(crate::pages::event_editor::editor_button(
                    "timeline-event-save",
                    crate::i18n::tr(locale, "common.save"),
                    &crate::pages::event_editor::SAVE_ICON,
                    !busy,
                    t,
                    |s, _tx| {
                        if s.pages.timeline.edit_busy {
                            return;
                        }
                        let Some(draft) = s.pages.timeline.edit.clone() else {
                            return;
                        };
                        if !draft.ready {
                            return;
                        }
                        match build_edit_event(&draft, invalid_datetime, invalid_number) {
                            Ok(event) => {
                                let bucket_id = draft.bucket_id.clone();
                                start_edit_mutation(
                                    s,
                                    &bucket_id,
                                    draft,
                                    EditMutation::Save(event),
                                    true,
                                );
                            }
                            Err(error) => {
                                if let Some(failed) = s.pages.timeline.edit.as_mut() {
                                    failed.error = Some(error);
                                }
                            }
                        }
                    },
                )),
        );

    let close = (!busy).then(|| {
        event_editor_datetime::modal_close_button(
            "timeline-editor-close",
            t,
            |s: &mut AppState, _tx: &mut Tx| {
                if !s.pages.timeline.edit_busy {
                    s.pages.timeline.edit = None;
                    s.pages.timeline.edit_datetime_picker = None;
                }
            },
        )
    });
    let mut header = row()
        .w_full()
        .center_y()
        .px(16.0)
        .py(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
        .child(
            text(crate::i18n::tr(locale, "ui.eventEditor.editTitle"))
                .font(type_::h5())
                .color(t.text),
        );
    if let Some(close) = close {
        header = header.child(spacer()).child(close);
    }
    let mut dialog = ui::modal_motion(col().key("timeline-editor-dialog"))
        .modal(true, |s: &mut AppState| {
            if !s.pages.timeline.edit_busy {
                s.pages.timeline.edit = None;
                s.pages.timeline.edit_datetime_picker = None;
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
        .border(1.0, t.border_light)
        .child(header)
        .child(rows);
    if draft.ready {
        dialog = dialog
            .child(el().h(1.0).w_full().fill(t.border_light))
            .child(buttons);
    }

    let mut scrim = ui::modal_scrim_motion(
        el().key("timeline-editor-scrim")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(t.scrim),
    )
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
            "timeline-edit",
            picker,
            busy,
            t,
            editor_datetime_action,
        ));
    }
    scrim
}

fn effective_event_map<'a>(
    _core: &'a CoreData,
    state: &'a State,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> &'a HashMap<String, Vec<Event>> {
    if state.range_events_start == Some(start) && state.range_events_end == Some(end) {
        &state.range_events_by_bucket
    } else {
        static EMPTY: std::sync::OnceLock<HashMap<String, Vec<Event>>> = std::sync::OnceLock::new();
        EMPTY.get_or_init(HashMap::new)
    }
}

fn events_from_map<'a>(
    events_by_bucket: &'a HashMap<String, Vec<Event>>,
    bucket_id: &str,
) -> &'a [Event] {
    events_by_bucket
        .get(bucket_id)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn selected_host_client(core: &CoreData, s: &State) -> (Option<String>, Option<String>) {
    let mut hosts = core.hostnames();
    hosts.sort();
    let mut clients = core
        .buckets
        .values()
        .map(|bucket| bucket.client.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    clients.sort();
    (
        if s.host_index > 0 {
            hosts.get(s.host_index - 1).cloned()
        } else {
            None
        },
        if s.client_index > 0 {
            clients.get(s.client_index - 1).cloned()
        } else {
            None
        },
    )
}

fn category_query_key(
    core: &CoreData,
    s: &State,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> String {
    let (host, client) = selected_host_client(core, s);
    let mut bucket_ids = core.buckets.keys().cloned().collect::<Vec<_>>();
    bucket_ids.sort();
    serde_json::json!({
        "start": start.to_rfc3339(),
        "end": end.to_rfc3339(),
        "host": host,
        "client": client,
        "filter_categories": s.filter_categories,
        "buckets": bucket_ids,
        "categories": crate::api::classes_for_query_from_settings(&core.settings),
        "always_active_pattern": core.settings.get("always_active_pattern").cloned().unwrap_or(serde_json::Value::Null),
    })
    .to_string()
}

fn timeline_query_buckets(
    core: &CoreData,
    host_filter: Option<&str>,
    client_filter: Option<&str>,
) -> (
    Vec<crate::canonical_queries::TimelineQueryBucket>,
    Vec<crate::canonical_queries::TimelineQueryBucket>,
) {
    let mut bucket_ids = core.buckets.keys().cloned().collect::<Vec<_>>();
    bucket_ids.sort();
    let mut all = Vec::new();
    let mut visible = Vec::new();
    for bucket_id in bucket_ids {
        let bucket = &core.buckets[&bucket_id];
        let item = crate::canonical_queries::TimelineQueryBucket::new(
            bucket.id.clone(),
            bucket._type.clone(),
            bucket.hostname.clone(),
        );
        if host_filter.is_none_or(|host| bucket.hostname == host)
            && client_filter.is_none_or(|client| bucket.client == client)
        {
            visible.push(item.clone());
        }
        all.push(item);
    }
    (visible, all)
}

fn merge_category_interval_events(events: &[Event]) -> Vec<Event> {
    let mut sorted = events.to_vec();
    sorted.sort_by_key(|event| event.timestamp);
    let mut merged: Vec<Event> = Vec::new();
    for event in sorted {
        if event.duration.num_milliseconds() <= 0 {
            continue;
        }
        let category = event
            .data
            .get("$category")
            .and_then(|value| value.as_array())
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|part| part.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .filter(|parts| !parts.is_empty())
            .unwrap_or_else(|| vec!["Uncategorized".into()]);
        let start = event.timestamp;
        let end = start + event.duration;
        if let Some(last) = merged.last_mut() {
            let last_category = last
                .data
                .get("$category")
                .and_then(|value| value.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|part| part.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let last_end = last.timestamp + last.duration;
            if last_category == category && start <= last_end {
                last.duration = end.max(last_end) - last.timestamp;
                continue;
            }
        }
        let mut data = serde_json::Map::new();
        data.insert("$category".into(), serde_json::json!(category));
        merged.push(Event {
            id: None,
            timestamp: start,
            duration: event.duration,
            data,
        });
    }
    merged
}

fn natural_timeline_end(core: &CoreData) -> DateTime<Utc> {
    let mut end = crate::clock::now_utc();
    let mut has_past_event = false;
    let mut latest_window_end: Option<DateTime<Utc>> = None;
    for bucket in core.buckets.values() {
        if bucket.metadata.start.is_some_and(|start| start <= end) {
            has_past_event = true;
        }
        for event in core.bucket_events(&bucket.id) {
            if event.timestamp <= end {
                has_past_event = true;
            }
            if bucket._type == "currentwindow" {
                let event_end = event_end(event);
                latest_window_end =
                    Some(latest_window_end.map_or(event_end, |latest| latest.max(event_end)));
            }
        }
    }
    if !has_past_event && let Some(latest) = latest_window_end {
        end = latest;
    }
    end
}

fn refresh_last_duration_range(s: &mut AppState) {
    let Some(core) = s.core_ready() else {
        return;
    };
    let end = natural_timeline_end(core);
    let start = end - Duration::milliseconds((s.pages.timeline.duration_hours * 3600_000.0) as i64);
    let state = &mut s.pages.timeline;
    state.last_range_start = Some(start);
    state.last_range_end = Some(end);
    // A refreshed/emitted interval resets vis-timeline's window; only its
    // loaded data buffer is reused for subsequent viewport pans.
    state.view_range_start = None;
    state.view_range_end = None;
    state.pan_offset_seconds = 0.0;
    state.interval_last_update = Some(crate::clock::now_utc());
}

fn current_timeline_query_range(s: &AppState) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let core = s.core_ready()?;
    let state = &s.pages.timeline;
    if !state.last_duration_mode
        && let (Some(range_start), Some(range_end)) = (state.range_start, state.range_end)
    {
        return Some((range_start, range_end));
    }
    if let (Some(start), Some(end)) = (state.last_range_start, state.last_range_end) {
        return Some((start, end));
    }
    let end = natural_timeline_end(core);
    Some((
        end - Duration::milliseconds((state.duration_hours * 3600_000.0) as i64),
        end,
    ))
}

fn afk_query_key(core: &CoreData, start: DateTime<Utc>, end: DateTime<Utc>) -> String {
    let mut pairs = Vec::new();
    let mut bucket_ids = core.buckets.keys().cloned().collect::<Vec<_>>();
    bucket_ids.sort();
    for bucket_id in bucket_ids {
        let bucket = &core.buckets[&bucket_id];
        if bucket._type != "currentwindow" {
            continue;
        }
        let afk = core
            .buckets
            .values()
            .filter(|candidate| {
                candidate._type == "afkstatus" && candidate.hostname == bucket.hostname
            })
            .map(|candidate| candidate.id.clone())
            .min();
        pairs.push((bucket.id.clone(), afk));
    }
    serde_json::json!({
        "start": start.to_rfc3339(),
        "end": end.to_rfc3339(),
        "pairs": pairs,
        "always_active_pattern": core.settings.get("always_active_pattern").cloned().unwrap_or(serde_json::Value::Null),
    })
    .to_string()
}

fn load_afk_filtered_events(s: &mut AppState, start: DateTime<Utc>, end: DateTime<Utc>) {
    let server_url = s.server_url.clone();
    let Some(core) = s.core_ready() else {
        return;
    };
    let key = afk_query_key(core, start, end);
    let always_active_pattern = core
        .settings
        .get("always_active_pattern")
        .and_then(serde_json::Value::as_str)
        .filter(|pattern| !pattern.is_empty())
        .map(str::to_string);
    let mut bucket_ids = core.buckets.keys().cloned().collect::<Vec<_>>();
    bucket_ids.sort();
    let mut requests = Vec::new();
    for bucket_id in bucket_ids {
        let bucket = &core.buckets[&bucket_id];
        if bucket._type != "currentwindow" {
            continue;
        }
        let Some(afk_id) = core
            .buckets
            .values()
            .filter(|candidate| {
                candidate._type == "afkstatus" && candidate.hostname == bucket.hostname
            })
            .map(|candidate| candidate.id.clone())
            .min()
        else {
            continue;
        };
        let statements = crate::canonical_queries::timeline_afk_filter_query(
            &bucket.id,
            &afk_id,
            always_active_pattern.clone(),
        );
        requests.push((bucket.id.clone(), statements.join("\n")));
    }

    {
        let state = &mut s.pages.timeline;
        state.afk_events_by_bucket.clear();
        state.afk_query_key = None;
    }
    s.pages.timeline.afk_loader.request(
        (server_url, key, requests, start, end),
        |(server_url, key, requests, start, end)| {
            let mut filtered = HashMap::new();
            for (bucket_id, query) in requests {
                if let Ok(mut values) = crate::api::query(&server_url, &query, vec![(start, end)])
                    && let Some(value) = values.pop()
                    && let Ok(events) = serde_json::from_value::<Vec<Event>>(value)
                {
                    filtered.insert(bucket_id, events);
                }
            }
            (key, filtered)
        },
    );
}

fn load_timeline_server_queries(s: &mut AppState) {
    if let Some((start, end)) = current_timeline_query_range(s) {
        load_category_timeline(s, start, end);
        if s.pages.timeline.filter_afk {
            load_afk_filtered_events(s, start, end);
        } else {
            s.pages.timeline.afk_loader.cancel();
            s.pages.timeline.afk_events_by_bucket.clear();
            s.pages.timeline.afk_query_key = None;
        }
    }
}

fn load_category_timeline(s: &mut AppState, start: DateTime<Utc>, end: DateTime<Utc>) {
    let server_url = s.server_url.clone();
    let Some(core) = s.core_ready() else {
        return;
    };
    let key = category_query_key(core, &s.pages.timeline, start, end);
    let (host_filter, client_filter) = selected_host_client(core, &s.pages.timeline);
    let (visible, all) =
        timeline_query_buckets(core, host_filter.as_deref(), client_filter.as_deref());
    let always_active_pattern = core
        .settings
        .get("always_active_pattern")
        .and_then(serde_json::Value::as_str)
        .filter(|pattern| !pattern.is_empty())
        .map(str::to_string);
    let params = crate::canonical_queries::CategoryTimelineParams {
        categories: Some(crate::api::classes_for_query_from_settings(&core.settings)),
        filter_categories: s.pages.timeline.filter_categories.clone(),
        always_active_pattern,
    };
    let statements = crate::canonical_queries::category_timeline_query(&visible, &all, &params);

    {
        let state = &mut s.pages.timeline;
        state.category_events.clear();
        state.category_events_error = None;
        state.category_query_key = None;
    }
    let Some(statements) = statements else {
        s.pages.timeline.category_loader.cancel();
        s.pages.timeline.category_query_key = Some(key);
        return;
    };
    s.pages.timeline.category_loader.request(
        (server_url, key, statements.join("\n"), start, end),
        |(server_url, key, query, start, end)| {
            let result =
                crate::api::query(&server_url, &query, vec![(start, end)]).map(|mut values| {
                    let raw = values
                        .pop()
                        .and_then(|value| serde_json::from_value::<Vec<Event>>(value).ok())
                        .unwrap_or_default();
                    merge_category_interval_events(&raw)
                });
            (key, result)
        },
    );
}

fn collect_rows(
    core: &CoreData,
    s: &crate::pages::timeline::State,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> (Vec<TimelineRow>, Vec<String>, Vec<String>, usize) {
    let mut hosts = core.hostnames();
    hosts.sort();
    let mut clients = core
        .buckets
        .values()
        .map(|bucket| bucket.client.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    clients.sort();

    let host_filter = if s.host_index > 0 {
        hosts.get(s.host_index - 1).cloned()
    } else {
        None
    };
    let client_filter = if s.client_index > 0 {
        clients.get(s.client_index - 1).cloned()
    } else {
        None
    };
    let duration_filter = if s.duration_index > 0 {
        FILTER_DURATIONS.get(s.duration_index - 1).copied()
    } else {
        None
    };
    let mut active_periods_by_host: HashMap<String, Vec<(DateTime<Utc>, DateTime<Utc>)>> =
        HashMap::new();

    let classes = crate::pages::activity::categorize::load_classes(&core.settings);
    let mut rows = Vec::new();
    let mut total_events = 0usize;
    let empty_range_events = HashMap::new();
    let events_by_bucket = if s.range_events_loader.is_busy() {
        &empty_range_events
    } else {
        effective_event_map(core, s, start, end)
    };
    let afk_server_key = afk_query_key(core, start, end);
    let afk_server_matches =
        s.filter_afk && s.afk_query_key.as_deref() == Some(afk_server_key.as_str());
    let mut bucket_ids = core.buckets.keys().collect::<Vec<_>>();
    bucket_ids.sort();
    for bucket_id in bucket_ids {
        let bucket = &core.buckets[bucket_id];
        if let Some(host) = &host_filter
            && bucket.hostname != *host
        {
            continue;
        }
        if let Some(client) = &client_filter
            && bucket.client != *client
        {
            continue;
        }
        if s.filter_afk && bucket._type == "afkstatus" {
            continue;
        }
        if s.filter_afk && bucket._type == "currentwindow" && s.afk_loader.is_busy() {
            // Upstream does not publish partially filtered rows while its
            // canonical AFK query is still in flight.
            continue;
        }

        let mut events = Vec::new();
        let server_filtered = afk_server_matches
            && bucket._type == "currentwindow"
            && s.afk_events_by_bucket.contains_key(&bucket.id);
        let server_failed = afk_server_matches
            && bucket._type == "currentwindow"
            && !s.afk_events_by_bucket.contains_key(&bucket.id);
        let raw_events = events_from_map(events_by_bucket, &bucket.id);
        let coverage = raw_events
            .iter()
            .filter_map(|event| {
                let start_clipped = event.timestamp.max(start);
                let end_clipped = event_end(event).min(end);
                (end_clipped > start_clipped).then_some((start_clipped, end_clipped))
            })
            .collect::<Vec<_>>();
        let originals: &[Event] = if server_filtered {
            &s.afk_events_by_bucket[&bucket.id]
        } else {
            raw_events
        };
        for original in originals {
            // Duration/category filters run before upstream's AFK filtering.
            // Thus a long raw event can contribute a short intersected fragment;
            // filtering that fragment again would incorrectly hide it. Canonical
            // server results have already been produced from prefiltered input.
            if !server_filtered {
                if duration_filter.is_some_and(|minimum| event_seconds(original) < minimum) {
                    continue;
                }
                if !s.filter_categories.is_empty() && bucket._type != "afkstatus" {
                    let (category, _) = categorize_event_with_classes(
                        &bucket._type,
                        original,
                        &core.settings,
                        &classes,
                    );
                    // Events from bucket types without a categorization string are always kept,
                    // matching getCategorizationStringFromEvent returning null upstream.
                    let categorizable = bucket._type == "currentwindow"
                        || bucket._type == "web.tab.current"
                        || bucket._type.starts_with("app.editor")
                        || bucket._type.starts_with("general.stopwatch");
                    if categorizable {
                        let matches = s.filter_categories.iter().any(|filter| {
                            category.len() >= filter.len() && category[..filter.len()] == filter[..]
                        });
                        if !matches {
                            continue;
                        }
                    }
                }
            }
            let candidates = if s.filter_afk && bucket._type == "currentwindow" {
                if server_filtered || server_failed {
                    // Successful canonical results are already filtered. A failed
                    // upstream query also keeps the raw bucket unchanged rather
                    // than silently applying a different local filtering rule.
                    vec![original.clone()]
                } else {
                    let periods = active_periods_by_host
                        .entry(bucket.hostname.clone())
                        .or_insert_with(|| {
                            active_periods_for_host_with_events(
                                core,
                                events_by_bucket,
                                &bucket.hostname,
                            )
                        });
                    filter_period_intersect(original, periods)
                }
            } else {
                vec![original.clone()]
            };
            for event in candidates {
                if event_end(&event) < start || event.timestamp > end {
                    continue;
                }
                let (category, color) =
                    categorize_event_with_classes(&bucket._type, &event, &core.settings, &classes);
                let title = title_for_event(&bucket._type, &event);
                events.push(RowEvent {
                    bucket_id: bucket.id.clone(),
                    bucket_type: bucket._type.clone(),
                    hostname: bucket.hostname.clone(),
                    event,
                    category,
                    color,
                    title,
                    group_id: None,
                    group_members: Vec::new(),
                });
            }
        }
        events.sort_by_key(|row| row.event.timestamp);
        if s.merge_similar {
            events = merge_similar(events);
        }
        total_events += events.len();
        if !events.is_empty() {
            rows.push(TimelineRow {
                id: bucket.id.clone(),
                label: short_bucket_label(&bucket.id),
                bucket_type: bucket._type.clone(),
                events,
                coverage,
            });
        }
    }

    // The upstream category row is a separate canonical-events query, not a recoloring of the
    // filtered raw rows. It uses only window/ScreenTime sources, is AFK-filtered whenever that
    // host has an AFK bucket (independent of the raw-row AFK switch), resolves overlaps with
    // earlier visible sources winning, applies category filters after overlap resolution, and only
    // then applies the minimum-duration filter to the merged category intervals.
    let mut canonical: Vec<RowEvent> = Vec::new();
    let mut category_bucket_ids = core.buckets.keys().collect::<Vec<_>>();
    category_bucket_ids.sort();
    for bucket_id in category_bucket_ids {
        let bucket = &core.buckets[bucket_id];
        let is_source = bucket._type == "currentwindow"
            || (bucket._type == "app" && bucket.id.starts_with("aw-import-screentime"));
        if !is_source {
            continue;
        }
        if let Some(host) = &host_filter
            && bucket.hostname != *host
        {
            continue;
        }
        if let Some(client) = &client_filter
            && bucket.client != *client
        {
            continue;
        }
        let has_afk = core.buckets.values().any(|candidate| {
            candidate._type == "afkstatus" && candidate.hostname == bucket.hostname
        });
        let periods = if has_afk {
            active_periods_by_host
                .entry(bucket.hostname.clone())
                .or_insert_with(|| {
                    active_periods_for_host_with_events(core, events_by_bucket, &bucket.hostname)
                })
                .clone()
        } else {
            Vec::new()
        };
        let mut source_events = Vec::new();
        for original in events_from_map(events_by_bucket, &bucket.id) {
            let candidates = if has_afk {
                filter_period_intersect(original, &periods)
            } else {
                vec![original.clone()]
            };
            for event in candidates {
                if event_end(&event) < start || event.timestamp > end {
                    continue;
                }
                let (category, color) =
                    categorize_event_with_classes(&bucket._type, &event, &core.settings, &classes);
                let title = title_for_event(&bucket._type, &event);
                source_events.push(RowEvent {
                    bucket_id: bucket.id.clone(),
                    bucket_type: bucket._type.clone(),
                    hostname: bucket.hostname.clone(),
                    event,
                    category,
                    color,
                    title,
                    group_id: None,
                    group_members: Vec::new(),
                });
            }
        }
        source_events.sort_by_key(|row| row.event.timestamp);

        // union_no_overlap: existing/higher-priority intervals keep their time; lower-priority
        // events contribute only the fragments not covered by anything already present.
        for incoming in source_events {
            let mut fragments = vec![incoming];
            for existing in &canonical {
                let high_start = existing.event.timestamp;
                let high_end = event_end(&existing.event);
                let mut next = Vec::new();
                for fragment in fragments {
                    let low_start = fragment.event.timestamp;
                    let low_end = event_end(&fragment.event);
                    if high_end <= low_start || high_start >= low_end {
                        next.push(fragment);
                        continue;
                    }
                    if high_start > low_start {
                        let mut before = fragment.clone();
                        before.event.duration = high_start - low_start;
                        next.push(before);
                    }
                    if high_end < low_end {
                        let mut after = fragment;
                        after.event.timestamp = high_end;
                        after.event.duration = low_end - high_end;
                        next.push(after);
                    }
                }
                fragments = next;
                if fragments.is_empty() {
                    break;
                }
            }
            canonical.extend(fragments);
        }
        canonical.sort_by_key(|row| row.event.timestamp);
    }

    // Category filtering deliberately happens after overlap resolution: hiding a high-priority
    // category must not reveal lower-priority device activity underneath it.
    if !s.filter_categories.is_empty() {
        canonical.retain(|row| {
            s.filter_categories.iter().any(|filter| {
                row.category.len() >= filter.len() && row.category[..filter.len()] == filter[..]
            })
        });
    }

    let mut merged_cat: Vec<RowEvent> = Vec::new();
    for row in canonical {
        if event_seconds(&row.event) <= 0.0 {
            continue;
        }
        if let Some(last) = merged_cat.last_mut() {
            // mergeCategoryIntervals merges overlapping or touching equal categories, but does
            // not bridge even a one-second gap of no data.
            if last.category == row.category && row.event.timestamp <= event_end(&last.event) {
                let end = event_end(&last.event).max(event_end(&row.event));
                last.event.duration = end - last.event.timestamp;
                continue;
            }
        }
        let mut data = serde_json::Map::new();
        data.insert(
            "$category".into(),
            serde_json::Value::Array(
                row.category
                    .iter()
                    .map(|part| serde_json::Value::String(part.clone()))
                    .collect(),
            ),
        );
        merged_cat.push(RowEvent {
            bucket_id: "__categorized__".into(),
            bucket_type: "categorized".into(),
            hostname: row.hostname.clone(),
            event: Event {
                id: None,
                timestamp: row.event.timestamp,
                duration: row.event.duration,
                data,
            },
            category: row.category,
            color: row.color,
            title: row.title,
            group_id: None,
            group_members: Vec::new(),
        });
    }
    if let Some(minimum) = duration_filter {
        merged_cat.retain(|row| event_seconds(&row.event) >= minimum);
    }
    if !merged_cat.is_empty() {
        rows.insert(
            0,
            TimelineRow {
                id: "__categorized__".into(),
                label: "Categorized".into(),
                bucket_type: "categorized".into(),
                events: merged_cat,
                coverage: Vec::new(),
            },
        );
    }
    // Prefer the server-executed canonical category timeline whenever its key
    // matches this render. The local reconstruction above remains only a
    // fallback before the first server query has been initiated; while one is
    // pending upstream clears the old category row rather than pairing stale
    // or approximated intervals with the new range.
    if s.category_loader.is_busy() {
        rows.retain(|row| row.bucket_type != "categorized");
    }
    let server_key = category_query_key(core, s, start, end);
    if s.category_query_key.as_deref() == Some(server_key.as_str()) {
        rows.retain(|row| row.bucket_type != "categorized");
        let cats = viz::categories(&core.settings);
        let mut server_events = Vec::new();
        for event in &s.category_events {
            if duration_filter.is_some_and(|minimum| event_seconds(event) < minimum) {
                continue;
            }
            let category = event
                .data
                .get("$category")
                .and_then(|value| value.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|part| part.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .filter(|parts| !parts.is_empty())
                .unwrap_or_else(|| vec!["Uncategorized".into()]);
            server_events.push(RowEvent {
                bucket_id: "__categorized__".into(),
                bucket_type: "categorized".into(),
                hostname: String::new(),
                event: event.clone(),
                color: viz::category_color(&category, &cats),
                title: category.join(" > "),
                category,
                group_id: None,
                group_members: Vec::new(),
            });
        }
        if !server_events.is_empty() {
            rows.insert(
                0,
                TimelineRow {
                    id: "__categorized__".into(),
                    label: "Categorized".into(),
                    bucket_type: "categorized".into(),
                    events: server_events,
                    coverage: Vec::new(),
                },
            );
        }
    }

    (rows, hosts, clients, total_events)
}

fn finish_event_group(
    members: &mut Vec<RowEvent>,
    output: &mut Vec<RowEvent>,
    expanded_groups: &[String],
    locale: &str,
) {
    if members.len() <= 1 {
        output.append(members);
        return;
    }
    let first = members[0].clone();
    let last_end = members
        .iter()
        .map(event_end_for_row)
        .max()
        .unwrap_or_else(|| event_end_for_row(&first));
    let member_key = members
        .iter()
        .map(|member| {
            member
                .event
                .id
                .map(|id| id.to_string())
                .unwrap_or_else(|| member.event.timestamp.timestamp_micros().to_string())
        })
        .collect::<Vec<_>>()
        .join(",");
    let group_id = format!("{}:group:{member_key}", first.bucket_id);
    if expanded_groups.iter().any(|id| id == &group_id) {
        output.append(members);
        return;
    }

    let total_duration: f64 = members
        .iter()
        .map(|member| event_seconds(&member.event))
        .sum();
    let count = members.len();
    let count_text = count.to_string();
    let duration_text = crate::model::format_duration_compact(total_duration, locale);
    let visible_duration = Duration::microseconds(
        (last_end - first.event.timestamp)
            .num_microseconds()
            .unwrap_or(0),
    );
    let mut composite = first.clone();
    composite.event = Event {
        id: None,
        timestamp: first.event.timestamp,
        duration: visible_duration,
        data: serde_json::Map::new(),
    };
    composite.category.clear();
    composite.color = rgb(119, 119, 119);
    composite.title = crate::i18n::interpolate(
        crate::i18n::tr(locale, "ui.timeline.groupedEvents"),
        &[("count", &count_text), ("duration", &duration_text)],
    );
    composite.group_id = Some(group_id);
    composite.group_members = std::mem::take(members);
    output.push(composite);
}

fn event_end_for_row(row: &RowEvent) -> DateTime<Utc> {
    event_end(&row.event)
}

/// Group consecutive short raw events according to the upstream
/// `timelineGroupGranularity` setting. The categorized row is exempt because
/// it is already a merged query result in VisTimeline.vue.
fn apply_event_grouping(
    rows: &mut [TimelineRow],
    threshold_seconds: f64,
    expanded_groups: &[String],
    locale: &str,
) {
    if !(threshold_seconds.is_finite() && threshold_seconds > 0.0) {
        return;
    }
    for row in rows
        .iter_mut()
        .filter(|row| row.bucket_type != "categorized")
    {
        let events = std::mem::take(&mut row.events);
        let mut output = Vec::with_capacity(events.len());
        let mut members: Vec<RowEvent> = Vec::new();
        for event in events {
            if event_seconds(&event.event) >= threshold_seconds {
                finish_event_group(&mut members, &mut output, expanded_groups, locale);
                output.push(event);
                continue;
            }
            if let Some(last) = members.last() {
                let gap_ms = (event.event.timestamp - event_end_for_row(last))
                    .num_milliseconds()
                    .abs();
                if gap_ms >= 1 {
                    finish_event_group(&mut members, &mut output, expanded_groups, locale);
                }
            }
            members.push(event);
            if let Some(first) = members.first() {
                let span_ms = (event_end_for_row(members.last().unwrap()) - first.event.timestamp)
                    .num_milliseconds();
                if span_ms as f64 >= threshold_seconds * 1000.0 {
                    finish_event_group(&mut members, &mut output, expanded_groups, locale);
                }
            }
        }
        finish_event_group(&mut members, &mut output, expanded_groups, locale);
        row.events = output;
    }
}

fn date_value_from_naive(date: NaiveDate) -> DateValue {
    DateValue::new(date.year(), date.month() as u8, date.day() as u8).expect("valid date")
}

fn naive_date_from_value(value: DateValue) -> NaiveDate {
    NaiveDate::from_ymd_opt(value.year(), value.month() as u32, value.day() as u32)
        .expect("validated date")
}

fn time_value_from_naive(time: NaiveTime) -> TimeValue {
    TimeValue::new(time.hour() as u8, time.minute() as u8, time.second() as u8).expect("valid time")
}

fn naive_time_from_value(value: TimeValue) -> NaiveTime {
    NaiveTime::from_hms_opt(
        value.hour() as u32,
        value.minute() as u32,
        value.second() as u32,
    )
    .expect("validated time")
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TimelineRangeAnalysis {
    empty: bool,
    invalid: bool,
    too_long: bool,
    unresolvable: bool,
    range: Option<(DateTime<Utc>, DateTime<Utc>)>,
}

/// Analyze already-resolved range endpoints as independent browser warnings.
/// InputTimeInterval can show several alerts together: exact wall times may be
/// unresolvable while the date-only fallback range is still long enough to
/// trigger maxDuration. Exact ordering is only invalid when both endpoints
/// resolve; unresolvable endpoints suppress that separate warning upstream.
fn analyze_resolved_timeline_range(
    start_date: NaiveDate,
    end_date: NaiveDate,
    exact_start: Option<DateTime<Utc>>,
    exact_end: Option<DateTime<Utc>>,
    fallback_range: Option<(DateTime<Utc>, DateTime<Utc>)>,
    has_time: bool,
) -> TimelineRangeAnalysis {
    let mut analysis = TimelineRangeAnalysis {
        invalid: !has_time && end_date < start_date,
        ..Default::default()
    };
    if let (Some(start), Some(end)) = (exact_start, exact_end) {
        if end <= start {
            analysis.invalid = true;
        }
    }
    analysis.unresolvable = has_time && (exact_start.is_none() || exact_end.is_none());

    let duration_range = match (exact_start, exact_end) {
        (Some(start), Some(end)) => Some((start, end)),
        _ => fallback_range,
    };
    if let Some((start, end)) = duration_range {
        analysis.too_long = end - start > Duration::days(31);
    }

    if !analysis.invalid && !analysis.unresolvable && !analysis.too_long {
        if let (Some(start), Some(end)) = (exact_start, exact_end) {
            analysis.range = Some((start, end));
        }
    }
    analysis
}

/// Analyze the editable interval with InputTimeInterval's separate validation
/// states. Malformed text is invalid, an exact local wall time with no unique
/// instant is unresolvable, and maxDuration compares elapsed seconds rather
/// than calendar-day count.
fn analyze_timeline_range(state: &State) -> TimelineRangeAnalysis {
    if state.range_start_date.is_invalid()
        || state.range_end_date.is_invalid()
        || state.range_start_time.is_invalid()
        || state.range_end_time.is_invalid()
    {
        return TimelineRangeAnalysis {
            invalid: true,
            ..Default::default()
        };
    }
    let Some(start_date) = state.range_start_date.value().map(naive_date_from_value) else {
        return TimelineRangeAnalysis {
            empty: true,
            ..Default::default()
        };
    };
    let start_time = state.range_start_time.value().map(naive_time_from_value);
    let end_date = state
        .range_end_date
        .value()
        .map(naive_date_from_value)
        .unwrap_or(start_date);
    let end_time = state.range_end_time.value().map(naive_time_from_value);

    let has_time = start_time.is_some() || end_time.is_some();
    let exact_start = wall_datetime(start_date, start_time);
    let exact_end = if end_time.is_none() {
        wall_datetime(end_date + Duration::days(1), None)
    } else {
        wall_datetime(end_date, end_time)
    };
    let fallback_range = match (
        wall_datetime(start_date, None),
        wall_datetime(end_date + Duration::days(1), None),
    ) {
        (Some(start), Some(end)) => Some((start, end)),
        _ => None,
    };
    analyze_resolved_timeline_range(
        start_date,
        end_date,
        exact_start,
        exact_end,
        fallback_range,
        has_time,
    )
}

fn parse_timeline_range(state: &State) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    analyze_timeline_range(state).range
}

/// Apply the edited range inputs only when they form a valid exact interval.
/// This is the shared `valueChanged` emission path used by Apply, refresh,
/// shift controls and Today: invalid input emits nothing and leaves the prior
/// applied interval and last-update timestamp untouched.
fn apply_timeline_range_inputs(state: &mut State) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let range = parse_timeline_range(state);
    if let Some((start, end)) = range {
        state.range_start = Some(start);
        state.range_end = Some(end);
        state.view_range_start = None;
        state.view_range_end = None;
        state.pan_offset_seconds = 0.0;
        state.interval_last_update = Some(crate::clock::now_utc());
    } else {
    }
    range
}

/// InputTimeInterval.shiftDays shifts the date input strings while preserving
/// the optional end date and both time inputs. It emits only when the edited
/// inputs form a valid interval; empty or end-only input does not fall back to
/// the previously applied range.
fn shift_timeline_inputs(state: &mut State, days: i64) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let start_date = state.range_start_date.value().map(naive_date_from_value)?;
    let end_date = state.range_end_date.value().map(naive_date_from_value);

    state.range_start_date = DateFieldState::new(Some(date_value_from_naive(
        start_date + Duration::days(days),
    )));
    state.range_end_date = DateFieldState::new(
        end_date.map(|date| date_value_from_naive(date + Duration::days(days))),
    );

    apply_timeline_range_inputs(state)
}

/// InputTimeInterval.setToday initializes both date inputs to today. Existing
/// optional time inputs are untouched, so entering an exact sub-day range and
/// pressing Today keeps those endpoint times rather than resetting them.
fn set_timeline_today(state: &mut State) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let today = date_value_from_naive(crate::clock::now_local().date_naive());
    state.range_start_date = DateFieldState::new(Some(today));
    state.range_end_date = DateFieldState::new(Some(today));
    apply_timeline_range_inputs(state)
}

fn time_axis_step(seconds: f64) -> f64 {
    if seconds <= 2.0 * 3600.0 {
        15.0 * 60.0
    } else if seconds <= 6.0 * 3600.0 {
        15.0 * 60.0
    } else if seconds <= 12.0 * 3600.0 {
        30.0 * 60.0
    } else if seconds <= 24.0 * 3600.0 {
        3600.0
    } else {
        6.0 * 3600.0
    }
}

fn swimlane_key(row: &RowEvent, swimlane: Swimlane) -> String {
    match swimlane {
        Swimlane::None => String::new(),
        // Upstream's category swimlane actually uses the event color as the subgroup key.
        Swimlane::Category => format!(
            "{}:{}:{}",
            (row.color.r * 255.0).round() as u8,
            (row.color.g * 255.0).round() as u8,
            (row.color.b * 255.0).round() as u8
        ),
        Swimlane::BucketType => match row.bucket_type.as_str() {
            "currentwindow" => crate::model::data_string(&row.event, "app")
                .unwrap_or("unknown")
                .to_string(),
            "web.tab.current" => crate::model::data_string(&row.event, "url")
                .and_then(|url| url.split("://").nth(1))
                .and_then(|rest| rest.split('/').next())
                .map(|host| host.strip_prefix("www.").unwrap_or(host).to_string())
                .filter(|host| !host.is_empty())
                .unwrap_or_else(|| "unknown".into()),
            kind if kind.starts_with("app.editor") => {
                crate::model::data_string(&row.event, "language")
                    .unwrap_or("unknown")
                    .to_string()
            }
            kind if kind.starts_with("general.stopwatch") => {
                crate::model::data_string(&row.event, "label")
                    .unwrap_or("unknown")
                    .to_string()
            }
            _ => "unknown".into(),
        },
    }
}

fn pan_timeline_window(state: &mut State, seconds: f64) {
    if !state.last_duration_mode
        && let (Some(query_start), Some(query_end)) = (state.range_start, state.range_end)
    {
        let view_start = state.view_range_start.unwrap_or(query_start);
        let view_end = state.view_range_end.unwrap_or(query_end);
        let shift = Duration::milliseconds((seconds * 1000.0).round() as i64);
        let mut new_start = view_start + shift;
        let mut new_end = view_end + shift;
        let width = view_end - view_start;
        if width < query_end - query_start {
            if new_start < query_start {
                new_start = query_start;
                new_end = new_start + width;
            }
            if new_end > query_end {
                new_end = query_end;
                new_start = new_end - width;
            }
        } else {
            new_start = query_start;
            new_end = query_end;
        }
        state.view_range_start = Some(new_start);
        state.view_range_end = Some(new_end);
    } else {
        let shift = Duration::milliseconds((seconds * 1000.0).round() as i64);
        if let (Some(view_start), Some(view_end)) = (state.view_range_start, state.view_range_end) {
            state.view_range_start = Some(view_start + shift);
            state.view_range_end = Some(view_end + shift);
        } else {
            // Positive pan_offset means backwards from the live/default end anchor.
            state.pan_offset_seconds -= seconds;
        }
    }
}

fn zoom_timeline_window(state: &mut State, factor: f64, pointer_fraction: f64) {
    let min_seconds = 10.0 * 60.0;
    let max_seconds = 24.0 * 31.0 * 3.0 * 3600.0;
    if !state.last_duration_mode
        && let (Some(query_start), Some(query_end)) = (state.range_start, state.range_end)
    {
        let start = state.view_range_start.unwrap_or(query_start);
        let end = state.view_range_end.unwrap_or(query_end);
        let old_seconds = (end - start).num_milliseconds().max(1) as f64 / 1000.0;
        let query_seconds = (query_end - query_start).num_milliseconds().max(1) as f64 / 1000.0;
        let new_seconds = (old_seconds * factor)
            .clamp(min_seconds, max_seconds)
            .min(query_seconds);
        if (new_seconds - query_seconds).abs() < 0.001 {
            state.view_range_start = Some(query_start);
            state.view_range_end = Some(query_end);
            return;
        }
        let anchor_seconds =
            start.timestamp_millis() as f64 / 1000.0 + old_seconds * pointer_fraction;
        let mut new_start_ms =
            ((anchor_seconds - new_seconds * pointer_fraction) * 1000.0).round() as i64;
        let width_ms = (new_seconds * 1000.0).round() as i64;
        if width_ms >= query_end.timestamp_millis() - query_start.timestamp_millis() {
            state.view_range_start = Some(query_start);
            state.view_range_end = Some(query_end);
            return;
        }
        new_start_ms = new_start_ms.clamp(
            query_start.timestamp_millis(),
            query_end.timestamp_millis() - width_ms,
        );
        let new_end_ms = new_start_ms + width_ms;
        if let (Some(new_start), Some(new_end)) = (
            DateTime::<Utc>::from_timestamp_millis(new_start_ms),
            DateTime::<Utc>::from_timestamp_millis(new_end_ms),
        ) {
            state.view_range_start = Some(new_start);
            state.view_range_end = Some(new_end);
        }
    } else {
        let end = state.view_range_end.or_else(|| {
            state
                .last_range_end
                .map(|end| end - Duration::milliseconds((state.pan_offset_seconds * 1000.0) as i64))
        });
        let end = end.unwrap_or_else(crate::clock::now_utc);
        let start = state.view_range_start.unwrap_or_else(|| {
            end - Duration::milliseconds((state.duration_hours * 3600_000.0) as i64)
        });
        let old_seconds = (end - start).num_milliseconds().max(1) as f64 / 1000.0;
        let new_seconds = (old_seconds * factor).clamp(min_seconds, max_seconds);
        let anchor_seconds =
            start.timestamp_millis() as f64 / 1000.0 + old_seconds * pointer_fraction;
        let new_start_ms =
            ((anchor_seconds - new_seconds * pointer_fraction) * 1000.0).round() as i64;
        let new_end_ms = new_start_ms + (new_seconds * 1000.0).round() as i64;
        if let (Some(new_start), Some(new_end)) = (
            DateTime::<Utc>::from_timestamp_millis(new_start_ms),
            DateTime::<Utc>::from_timestamp_millis(new_end_ms),
        ) {
            state.view_range_start = Some(new_start);
            state.view_range_end = Some(new_end);
            state.pan_offset_seconds = 0.0;
        }
    }
}

fn timeline_event_key(row: &TimelineRow, event_index: usize, event: &RowEvent) -> String {
    format!(
        "timeline-hit-{}-{}-{}",
        row.id,
        event_index,
        event.event.timestamp.timestamp_millis()
    )
}

fn uncovered_spans(row: &TimelineRow, start_ms: i64, end_ms: i64) -> Vec<(i64, i64)> {
    let mut intervals: Vec<(i64, i64)> = row
        .coverage
        .iter()
        .filter_map(|(span_start, span_end)| {
            let s = span_start.timestamp_millis().max(start_ms);
            let e = span_end.timestamp_millis().min(end_ms);
            (e > s).then_some((s, e))
        })
        .collect();
    intervals.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (s, e) in intervals {
        if let Some(last) = merged.last_mut()
            && s <= last.1
        {
            last.1 = last.1.max(e);
            continue;
        }
        merged.push((s, e));
    }
    let mut spans = Vec::new();
    let mut cursor = start_ms;
    for (s, e) in merged {
        if s > cursor {
            spans.push((cursor, s));
        }
        cursor = cursor.max(e);
    }
    if cursor < end_ms {
        spans.push((cursor, end_ms));
    }
    spans
}

fn rows_have_unrecorded(rows: &[TimelineRow], start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
    let start_ms = start.timestamp_millis();
    let end_ms = end.timestamp_millis();
    rows.iter().any(|row| {
        row.bucket_type != "categorized" && !uncovered_spans(row, start_ms, end_ms).is_empty()
    })
}

fn rows_have_afk_idle(rows: &[TimelineRow]) -> bool {
    rows.iter().any(|row| {
        row.bucket_type == "afkstatus"
            && row
                .events
                .iter()
                .any(|event| event.title == "afk" || event.title == "hibernating")
    })
}

fn timeline_row_label(row: &TimelineRow, locale: &str) -> String {
    match row.bucket_type.as_str() {
        "categorized" => crate::i18n::tr(locale, "timeline.rowCategorized").to_string(),
        "afkstatus" => crate::i18n::tr(locale, "timeline.rowAfk").to_string(),
        "currentwindow" => crate::i18n::tr(locale, "timeline.rowWindow").to_string(),
        "web.tab.current" => crate::i18n::tr(locale, "timeline.rowBrowser").to_string(),
        kind if kind.starts_with("app.editor") => {
            crate::i18n::tr(locale, "timeline.rowEditor").to_string()
        }
        _ => row.label.clone(),
    }
}

fn timeline_afk_status_label(status: &str, locale: &str) -> String {
    match status {
        "not-afk" => crate::i18n::tr(locale, "timeline.afkActive").to_string(),
        "afk" => crate::i18n::tr(locale, "timeline.afkIdle").to_string(),
        "hibernating" => crate::i18n::tr(locale, "timeline.afkHibernating").to_string(),
        other => other.to_string(),
    }
}

fn timeline_event_label(row: &TimelineRow, event: &RowEvent, locale: &str) -> String {
    if row.bucket_type == "afkstatus" {
        return timeline_afk_status_label(&event.title, locale);
    }
    if row.bucket_type == "categorized" {
        return crate::pages::activity::categorize::category_path_label(locale, &event.category);
    }
    if event.group_id.is_some() {
        return event.title.clone();
    }
    if event.title.is_empty() {
        let category =
            crate::pages::activity::categorize::category_path_label(locale, &event.category);
        if !category.is_empty() {
            return category;
        }
    }
    event.title.clone()
}

fn timeline_event_inspector_title(row: &TimelineRow, event: &RowEvent, locale: &str) -> String {
    if event.group_id.is_some() {
        return event.title.clone();
    }
    if row.bucket_type == "currentwindow" && !event.title.is_empty() {
        let window_title = crate::model::data_string(&event.event, "title").unwrap_or("");
        if !window_title.is_empty() && window_title != event.title {
            return format!("{} — {}", event.title, window_title);
        }
    }
    timeline_event_label(row, event, locale)
}

fn timeline_event_context(row: &TimelineRow, event: &RowEvent, locale: &str) -> String {
    let row_label = timeline_row_label(row, locale);
    if row.bucket_type == "afkstatus" || row.bucket_type == "categorized" {
        return row_label;
    }
    if event.group_id.is_some() {
        return row_label;
    }
    let category = crate::pages::activity::categorize::category_path_label(locale, &event.category);
    if category.is_empty() || category == crate::i18n::tr(locale, "common.uncategorized") {
        row_label
    } else {
        format!("{row_label} · {category}")
    }
}

fn timeline_event_display_color(row: &TimelineRow, event: &RowEvent, t: AwTheme) -> Color {
    if event.group_id.is_some() {
        return t.text_muted;
    }
    if row.bucket_type == "afkstatus" {
        return match event.title.as_str() {
            "not-afk" => t.primary,
            "afk" => t.recess,
            "hibernating" => t.surface_muted,
            _ => t.text_muted,
        };
    }
    crate::theme::ledger_category_fill(event.color, &t)
}

fn timeline_event_detail_text(row: &TimelineRow, event: &RowEvent, locale: &str) -> String {
    if event.group_members.is_empty() {
        return format!(
            "{}\n{}\n{}\n{}: {}\n{}: {}",
            timeline_event_inspector_title(row, event, locale),
            timeline_event_context(row, event, locale),
            localized_timeline_time_span(event.event.timestamp, event_end(&event.event), locale),
            crate::i18n::tr(locale, "ui.eventEditor.duration"),
            crate::model::format_duration_compact(event_seconds(&event.event), locale),
            crate::i18n::tr(locale, "ui.eventEditor.bucket"),
            event.bucket_id
        );
    }
    let mut totals: Vec<(String, f64)> = Vec::new();
    for member in &event.group_members {
        let title = timeline_event_inspector_title(row, member, locale);
        if let Some((_, total)) = totals.iter_mut().find(|(existing, _)| *existing == title) {
            *total += event_seconds(&member.event);
        } else {
            totals.push((title, event_seconds(&member.event)));
        }
    }
    totals.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let rows = totals
        .iter()
        .map(|(title, seconds)| {
            format!(
                "{title}: {}",
                crate::model::format_duration_compact(*seconds, locale)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "{}\n{}: {}\n{rows}",
        event.title,
        timeline_row_label(row, locale),
        crate::i18n::tr(locale, "ui.timeline.groupBreakdown")
    )
}

struct SelectedTimelineEvent<'a> {
    row: &'a TimelineRow,
    event: &'a RowEvent,
}

fn find_selected_timeline_event<'a>(
    rows: &'a [TimelineRow],
    key: Option<&str>,
) -> Option<SelectedTimelineEvent<'a>> {
    let key = key?;
    for row in rows {
        for (event_index, event) in row.events.iter().enumerate() {
            if timeline_event_key(row, event_index, event) == key {
                return Some(SelectedTimelineEvent { row, event });
            }
        }
    }
    None
}

fn timeline_idle_key(locale: &str, t: AwTheme) -> El {
    row()
        .center_y()
        .gap(6.0)
        .child(
            el().size(13.0, 13.0)
                .radius(2.0)
                .fill(t.recess)
                .border(1.0, t.border),
        )
        .child(
            text(crate::i18n::tr(locale, "timeline.afkIdle"))
                .font(type_::label())
                .color(t.text_muted),
        )
}

fn localized_timeline_endpoint(ts: DateTime<Utc>, locale: &str) -> String {
    let local = ts.with_timezone(&Local);
    let date =
        crate::pages::event_editor_datetime::localized_short_date(local.date_naive(), locale);
    format!("{}, {}", date, local.format("%H:%M"))
}

fn localized_timeline_time_span(start: DateTime<Utc>, end: DateTime<Utc>, locale: &str) -> String {
    let start_local = start.with_timezone(&Local);
    let end_local = end.with_timezone(&Local);
    let start_date = start_local.date_naive();
    let end_date = end_local.date_naive();
    let start_date_label =
        crate::pages::event_editor_datetime::localized_long_date(start_date, locale);
    if start_date == end_date {
        let time_format = if start_local.second() == 0 && end_local.second() == 0 {
            "%H:%M"
        } else {
            "%H:%M:%S"
        };
        return format!(
            "{start_date_label} · {}–{}",
            start_local.format(time_format),
            end_local.format(time_format)
        );
    }
    let end_date_label = crate::pages::event_editor_datetime::localized_long_date(end_date, locale);
    format!(
        "{start_date_label}, {} → {end_date_label}, {}",
        start_local.format("%H:%M:%S"),
        end_local.format("%H:%M:%S")
    )
}

fn localized_last_duration(hours: f64, locale: &str) -> String {
    if hours < 1.0 {
        let count = (hours * 60.0).round() as i64;
        let count = count.to_string();
        return crate::i18n::interpolate(
            crate::i18n::tr(locale, "timeline.lastMinutes"),
            &[("count", &count)],
        );
    }
    if (hours - 1.0).abs() < 0.001 {
        return crate::i18n::tr(locale, "timeline.lastHour").to_string();
    }
    let count = if hours.fract() == 0.0 {
        (hours as i64).to_string()
    } else {
        format!("{hours}")
    };
    crate::i18n::interpolate(
        crate::i18n::tr(locale, "timeline.lastHours"),
        &[("count", &count)],
    )
}

fn localized_timeline_day_label(day: NaiveDate, locale: &str) -> String {
    let weekdays = crate::pages::event_editor_datetime::localized_weekday_names(locale);
    let weekday = weekdays
        .get(day.weekday().num_days_from_monday() as usize)
        .cloned()
        .unwrap_or_else(|| day.format("%a").to_string());
    let date = crate::pages::event_editor_datetime::localized_short_date(day, locale);
    format!("{weekday}, {date}")
}

fn timeline_canvas(
    rows: &[TimelineRow],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    swimlane: Swimlane,
    selected_key: Option<&str>,
    hovering_event: bool,
    width: f32,
    t: AwTheme,
    locale: &str,
) -> El {
    const LABEL_W: f32 = 132.0;
    const AXIS_H: f32 = 64.0;
    const ROW_H: f32 = 58.0;
    let width = width.max(360.0);
    // vis-timeline subgroups are dynamic per row. The category option keys subgroups by
    // event color; the bucket-type option keys them by app/domain/language/label.
    let lane_maps = rows
        .iter()
        .map(|row| {
            let mut keys = row
                .events
                .iter()
                .map(|event| {
                    if swimlane == Swimlane::None
                        || row.bucket_type == "categorized"
                        || !event.group_members.is_empty()
                    {
                        String::new()
                    } else {
                        swimlane_key(event, swimlane)
                    }
                })
                .collect::<Vec<_>>();
            keys.sort();
            keys.dedup();
            keys.into_iter()
                .enumerate()
                .map(|(index, key)| (key, index))
                .collect::<HashMap<String, usize>>()
        })
        .collect::<Vec<_>>();
    let lanes = lane_maps.iter().map(HashMap::len).max().unwrap_or(1).max(1);
    let lane_h = if lanes == 1 { 36.0 } else { 23.0 };
    let row_h = if lanes == 1 {
        ROW_H
    } else {
        lanes as f32 * (lane_h + 4.0) + 14.0
    };
    let plot_h = if rows.is_empty() {
        31.0
    } else {
        rows.len() as f32 * row_h
    };
    let height = plot_h + AXIS_H;
    let label_w = if rows.is_empty() { 0.0 } else { LABEL_W };
    let plot_x = label_w;
    let plot_w = width - label_w - 2.0;
    let range_seconds = (end - start).num_milliseconds().max(1) as f64 / 1000.0;
    let x_for = |ts: DateTime<Utc>| {
        plot_x + (((ts - start).num_milliseconds() as f64 / 1000.0) / range_seconds) as f32 * plot_w
    };

    let axis_line = t.border;
    let minor_grid = t.border_light;
    let axis_text = t.quiet;
    let mut shape = Shape::new().rect([0.0, 0.0, width, height], t.surface);
    shape = shape.line(
        [0.0, height - 1.0],
        [width, height - 1.0],
        1.0,
        LineCap::Butt,
        axis_line,
    );
    if !rows.is_empty() {
        shape = shape.line(
            [plot_x, 0.0],
            [plot_x, plot_h],
            1.0,
            LineCap::Butt,
            axis_line,
        );
    }
    for r in 1..rows.len() {
        let y = r as f32 * row_h;
        shape = shape.line([0.0, y], [width, y], 1.0, LineCap::Butt, minor_grid);
    }

    let step = time_axis_step(range_seconds);
    let first_tick = start.timestamp().div_euclid(step as i64) * step as i64;
    let tick_spacing = (step / range_seconds) as f32 * plot_w;
    let label_every = if tick_spacing >= 42.0 {
        1
    } else {
        (42.0 / tick_spacing.max(1.0)).ceil() as i64
    };
    let mut labeled_ticks: Vec<(f32, DateTime<Utc>)> = Vec::new();
    let mut tick = first_tick;
    while tick <= end.timestamp() + step as i64 {
        if tick >= start.timestamp() {
            let ts = DateTime::<Utc>::from_timestamp(tick, 0).unwrap_or(start);
            let x = x_for(ts);
            if x <= width - 1.0 && x >= plot_x {
                shape = shape.line([x, 0.0], [x, plot_h], 1.0, LineCap::Butt, minor_grid);
                let index = (tick - first_tick) / step as i64;
                if index.rem_euclid(label_every) == 0 {
                    shape = shape.line(
                        [x, plot_h],
                        [x, plot_h + 4.0],
                        1.0,
                        LineCap::Butt,
                        axis_line,
                    );
                    labeled_ticks.push((x, ts));
                }
            }
        }
        tick += step as i64;
    }
    shape = shape.line(
        [0.0, plot_h],
        [width, plot_h],
        1.0,
        LineCap::Butt,
        axis_line,
    );

    let visible_count = rows
        .iter()
        .map(|row| {
            row.events
                .iter()
                .filter(|event| event.event.timestamp.max(start) < event_end(&event.event).min(end))
                .count()
        })
        .sum::<usize>();
    let dense = visible_count > 240;
    let mut label_budget = if dense { 24usize } else { usize::MAX };
    let label_threshold = if dense { 92.0 } else { 38.0 };

    // Known missing spans: uncovered time in each non-derived row between the
    // row's clipped, merged source intervals. Wide gaps use the recessive
    // stipple; narrow gaps become quiet boundary marks.
    let start_ms = start.timestamp_millis();
    let end_ms = end.timestamp_millis();
    let mask_h = if lanes == 1 {
        lane_h
    } else {
        lanes as f32 * (lane_h + 4.0) - 4.0
    };
    let mask_offset = if lanes == 1 {
        (row_h - lane_h) / 2.0
    } else {
        7.0
    };
    let mut gap_masks: Vec<(usize, f32, f32, String)> = Vec::new();
    let mut gap_boundaries: Vec<(f32, f32, f32)> = Vec::new();
    for (row_index, row) in rows.iter().enumerate() {
        if row.bucket_type == "categorized" {
            continue;
        }
        let base_y = row_index as f32 * row_h;
        for (gap_start, gap_end) in uncovered_spans(row, start_ms, end_ms) {
            let gx = x_for(DateTime::<Utc>::from_timestamp_millis(gap_start).unwrap_or(start))
                .max(plot_x);
            let gx2 = x_for(DateTime::<Utc>::from_timestamp_millis(gap_end).unwrap_or(end))
                .min(plot_x + plot_w);
            if gx2 - gx < 0.75 {
                continue;
            }
            if gx2 - gx < 5.0 {
                gap_boundaries.push((base_y + mask_offset + 2.0, gx, gx2));
                continue;
            }
            let gap_start_text = DateTime::<Utc>::from_timestamp_millis(gap_start)
                .map(format_datetime)
                .unwrap_or_default();
            let gap_end_text = DateTime::<Utc>::from_timestamp_millis(gap_end)
                .map(format_datetime)
                .unwrap_or_default();
            let help = crate::i18n::interpolate(
                crate::i18n::tr(locale, "timeline.gapHelp"),
                &[
                    ("row", timeline_row_label(row, locale).as_str()),
                    ("start", gap_start_text.as_str()),
                    ("end", gap_end_text.as_str()),
                ],
            );
            gap_masks.push((row_index, gx, gx2, help));
        }
    }
    gap_masks.sort_by(|a, b| {
        (b.2 - b.1)
            .partial_cmp(&(a.2 - a.1))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    gap_masks.truncate(180);
    gap_masks.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    let has_gap_boundaries = !gap_boundaries.is_empty();
    let mut gap_shape = Shape::new();
    for (y0, gx, gx2) in gap_boundaries {
        let y1 = y0 + mask_h - 4.0;
        gap_shape = gap_shape
            .line([gx, y0], [gx, y1], 1.0, LineCap::Butt, t.border)
            .line(
                [gx2 - 1.0, y0],
                [gx2 - 1.0, y1],
                1.0,
                LineCap::Butt,
                t.border,
            );
    }
    let mut overlay = el()
        .w_full()
        .h(height)
        .key("timeline-visualization")
        .focusable(true)
        .focus_on_press()
        .focus_ring(2.0, 2.0, t.primary)
        .label(crate::i18n::tr(locale, "timeline.visualizationLabel"));
    if !hovering_event {
        overlay = overlay.help(crate::i18n::tr(locale, "timeline.scrollHint"));
    }
    overlay = overlay.child(
        canvas(shape.view_box(width, height))
            .size(width, height)
            .absolute(0.0, 0.0),
    );
    for (mask_index, (row_index, gx, gx2, help)) in gap_masks.into_iter().enumerate() {
        let base_y = row_index as f32 * row_h + mask_offset;
        let label = format!("{}: {help}", crate::i18n::tr(locale, "timeline.unrecorded"));
        overlay = overlay.child(
            ui::stipple(gx2 - gx, mask_h, t)
                .key(format!("timeline-gap-{row_index}-{mask_index}"))
                .role("img")
                .label(label)
                .help(help)
                .absolute(gx, base_y),
        );
    }
    if has_gap_boundaries {
        overlay = overlay.child(
            canvas(gap_shape.view_box(width, height))
                .size(width, height)
                .absolute(0.0, 0.0),
        );
    }

    for (row_index, row) in rows.iter().enumerate() {
        let base_y = row_index as f32 * row_h;
        overlay = overlay.child(
            text(timeline_row_label(row, locale))
                .font(type_::strong())
                .color(t.text_muted)
                .absolute(8.0, base_y + (row_h - 18.0) / 2.0)
                .w(LABEL_W - 16.0)
                .truncate(),
        );
    }

    let mut bars = Shape::new();
    let mut labels: Vec<El> = Vec::new();
    let mut hits: Vec<El> = Vec::new();
    let mut selected_rect: Option<[f32; 4]> = None;

    for (row_index, row) in rows.iter().enumerate() {
        let base_y = row_index as f32 * row_h;
        for (event_index, event) in row.events.iter().enumerate() {
            let ev_start = event.event.timestamp.max(start);
            let ev_end = event_end(&event.event).min(end);
            if ev_end <= ev_start {
                continue;
            }
            let x = x_for(ev_start).max(plot_x);
            let x2 = x_for(ev_end).min(plot_x + plot_w);
            if x2 <= x {
                continue;
            }
            let bar_width = (x2 - x).max(2.0);
            let lane_key = if swimlane == Swimlane::None
                || row.bucket_type == "categorized"
                || !event.group_members.is_empty()
            {
                String::new()
            } else {
                swimlane_key(event, swimlane)
            };
            let lane = lane_maps
                .get(row_index)
                .and_then(|lanes| lanes.get(&lane_key).copied())
                .unwrap_or(0);
            let y = base_y + mask_offset + lane as f32 * (lane_h + 4.0);
            let color = timeline_event_display_color(row, event, t);
            let idle = row.bucket_type == "afkstatus"
                && (event.title == "afk" || event.title == "hibernating");
            bars = bars.rounded_rect([x, y, bar_width, lane_h], 2.0, color);
            if bar_width >= 4.0 {
                let border = if idle {
                    t.border
                } else {
                    Color {
                        r: color.r * 0.62,
                        g: color.g * 0.62,
                        b: color.b * 0.62,
                        a: 0.9,
                    }
                };
                bars = bars.stroke_with(
                    vec![
                        [x, y],
                        [x + bar_width, y],
                        [x + bar_width, y + lane_h],
                        [x, y + lane_h],
                        [x, y],
                    ],
                    true,
                    0.8,
                    LineCap::Butt,
                    border,
                );
            }

            let label = timeline_event_label(row, event, locale);
            let key = timeline_event_key(row, event_index, event);
            let is_selected = selected_key == Some(key.as_str());
            if is_selected {
                selected_rect = Some([x, y, bar_width, lane_h]);
            }
            if bar_width > label_threshold && label_budget > 0 {
                label_budget -= 1;
                labels.push(
                    text(label.clone())
                        .font(type_::label())
                        .color(crate::theme::ink_on(color))
                        .absolute(x + 5.0, y + lane_h / 2.0 - 8.0)
                        .w(bar_width - 10.0)
                        .truncate(),
                );
            }

            let detail = timeline_event_detail_text(row, event, locale);
            let hover_detail = detail.clone();
            let press_detail = detail.clone();
            let press_key = key.clone();
            let mut hit = el()
                .key(key)
                .role("button")
                .label(label)
                .checked(is_selected)
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .focus_ring(2.0, 2.0, t.primary)
                .focus_ring_radius(2.0)
                .cursor(Cursor::Pointer)
                .absolute(x, y)
                .size(bar_width, lane_h);
            if !is_selected {
                hit = hit.help(detail);
            }
            hits.push(
                hit.on_hover_change(move |s: &mut AppState, inside, _tx: &mut Tx| {
                    s.pages.timeline.hover_event = inside.then(|| hover_detail.clone());
                })
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.timeline.selected_event = Some(press_detail.clone());
                    s.pages.timeline.selected_event_key = Some(press_key.clone());
                }),
            );
        }
    }
    if let Some([x, y, w, h]) = selected_rect {
        let pad = 3.0;
        let selection_outline = vec![
            [x - pad, y - pad],
            [x + w + pad, y - pad],
            [x + w + pad, y + h + pad],
            [x - pad, y + h + pad],
            [x - pad, y - pad],
        ];
        bars = bars.stroke_with(
            selection_outline.clone(),
            true,
            4.0,
            LineCap::Butt,
            t.surface,
        );
        bars = bars.stroke_with(selection_outline, true, 2.0, LineCap::Butt, t.text);
    }
    overlay = overlay.child(
        canvas(bars.view_box(width, height))
            .size(width, height)
            .absolute(0.0, 0.0),
    );
    for label in labels {
        overlay = overlay.child(label);
    }
    overlay = overlay.child(
        el().key("timeline-event-group")
            .focus_group()
            .absolute(0.0, 0.0)
            .size(width, height)
            .children(hits),
    );

    for (x, ts) in &labeled_ticks {
        overlay = overlay.child(
            text(format_clock(*ts))
                .font(type_::small())
                .color(axis_text)
                .absolute(*x - 20.0, plot_h + 9.0)
                .w(40.0)
                .align(rune::Align::Center),
        );
    }

    let start_day = start.with_timezone(&Local).date_naive();
    let end_day = end.with_timezone(&Local).date_naive();
    let mut day = start_day;
    let mut last_day_right = f32::NEG_INFINITY;
    while day <= end_day {
        let midnight = day
            .and_hms_opt(0, 0, 0)
            .and_then(|naive| Local.from_local_datetime(&naive).single())
            .map(|dt| dt.with_timezone(&Utc));
        let x = if day == start_day {
            plot_x + 4.0
        } else if let Some(midnight) = midnight {
            x_for(midnight) + 4.0
        } else {
            f32::NAN
        };
        if x.is_finite() && x >= plot_x && x <= width - 60.0 && x >= last_day_right + 2.0 {
            let label = localized_timeline_day_label(day, locale);
            last_day_right = x + (label.chars().count() as f32 * 5.4).clamp(52.0, 150.0);
            overlay = overlay.child(
                text(label)
                    .font(type_::small())
                    .color(axis_text)
                    .absolute(x, plot_h + 31.0),
            );
        }
        day += Duration::days(1);
    }

    overlay
        .on_wheel(move |s: &mut AppState, ev, _| {
            let state = &mut s.pages.timeline;
            if ev.dx.abs() > ev.dy.abs() {
                let window_seconds = if !state.last_duration_mode
                    && let (Some(query_start), Some(query_end)) =
                        (state.range_start, state.range_end)
                {
                    let start = state.view_range_start.unwrap_or(query_start);
                    let end = state.view_range_end.unwrap_or(query_end);
                    (end - start).num_milliseconds().max(1) as f64 / 1000.0
                } else {
                    state.duration_hours * 3600.0
                };
                pan_timeline_window(state, ev.dx as f64 / 120.0 * window_seconds / 20.0);
            } else {
                let factor = if ev.dy < 0.0 { 0.82 } else { 1.22 };
                let frac = ((ev.x - plot_x) / plot_w.max(1.0)).clamp(0.0, 1.0) as f64;
                zoom_timeline_window(state, factor, frac);
            }
            true
        })
        .on_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            let state = &mut s.pages.timeline;
            let event_focused = tx
                .focused()
                .is_some_and(|key| key.starts_with("timeline-hit-"));
            if event_focused && ev.key != Key::Escape {
                return false;
            }
            let window_seconds = if !state.last_duration_mode
                && let (Some(query_start), Some(query_end)) = (state.range_start, state.range_end)
            {
                let start = state.view_range_start.unwrap_or(query_start);
                let end = state.view_range_end.unwrap_or(query_end);
                (end - start).num_milliseconds().max(1) as f64 / 1000.0
            } else {
                state.duration_hours * 3600.0
            };
            let step = window_seconds / 10.0;
            match ev.key {
                Key::Left => pan_timeline_window(state, -step),
                Key::Right => pan_timeline_window(state, step),
                Key::Up => zoom_timeline_window(state, 0.82, 0.5),
                Key::Down => zoom_timeline_window(state, 1.22, 0.5),
                Key::Escape => {
                    state.selected_event = None;
                    state.selected_event_key = None;
                    state.hover_event = None;
                }
                _ => return false,
            }
            true
        })
}

fn timeline_inspector(rows: &[TimelineRow], state: &State, t: AwTheme, locale: &str) -> El {
    let selected = find_selected_timeline_event(rows, state.selected_event_key.as_deref());
    let mut panel = col()
        .key("timeline-inspector-panel")
        .w_full()
        .mt(14.0)
        .pt(12.0)
        .pb(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border_light)
        .gap(8.0);
    let mut header = row().w_full().items_center().gap(10.0).child(
        text(crate::i18n::tr(locale, "timeline.inspector"))
            .font(type_::section())
            .color(t.text),
    );
    if let Some(sel) = selected.as_ref() {
        header = header.child(text("·").font(type_::body()).color(t.quiet));
        header = header.child(
            text(timeline_event_context(sel.row, sel.event, locale))
                .font(type_::label())
                .color(t.text_muted),
        );
    }
    header = header.child(spacer());
    if selected.is_some() {
        header = header.child(
            ui::pressable(
                "timeline-selection-clear",
                crate::i18n::tr(locale, "timeline.clearSelection"),
            )
            .h(28.0)
            .px(8.0)
            .center_y()
            .radius(ui::RADIUS_CONTROL)
            .hover_fill(t.surface_muted)
            .press_fill(t.recess)
            .focus_ring(2.0, 2.0, t.primary)
            .child(
                text(crate::i18n::tr(locale, "timeline.clearSelection"))
                    .font(type_::label())
                    .color(t.primary),
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.pages.timeline.selected_event = None;
                s.pages.timeline.selected_event_key = None;
            }),
        );
    }
    panel = panel.child(header);

    if let Some(sel) = selected {
        let event = sel.event;
        let row_info = sel.row;
        let is_group = !event.group_members.is_empty();
        let color = timeline_event_display_color(row_info, event, t);
        let title = if is_group {
            event.title.clone()
        } else {
            timeline_event_inspector_title(row_info, event, locale)
        };
        let duration_seconds = if is_group {
            event
                .group_members
                .iter()
                .map(|member| event_seconds(&member.event))
                .sum()
        } else {
            event_seconds(&event.event)
        };
        let mut body = row().w_full().items_start().gap(16.0).flex_wrap();
        let mut main = col().grow(1.0).shrink().min_w(260.0).gap(8.0);
        main = main.child(
            row()
                .w_full()
                .items_start()
                .gap(10.0)
                .child(el().size(12.0, 12.0).mt(5.0).fill(color).border(
                    1.0,
                    if color == t.recess {
                        t.border
                    } else {
                        Color::TRANSPARENT
                    },
                ))
                .child(
                    text(title)
                        .font(type_::h4())
                        .color(t.text)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
        let mut metrics = row().w_full().flex_wrap().items_start().gap(22.0);
        let detail_cell = |label: &str, value: String, figure: bool| -> El {
            let mut cell = col().gap(1.0);
            cell = cell.child(text(label.to_string()).font(type_::label()).color(t.quiet));
            cell = cell.child(
                text(value)
                    .font(if figure {
                        type_::figure_small()
                    } else {
                        type_::body()
                    })
                    .color(t.text),
            );
            cell
        };
        metrics = metrics
            .child(detail_cell(
                crate::i18n::tr(locale, "timeline.time"),
                localized_timeline_time_span(
                    event.event.timestamp,
                    event_end(&event.event),
                    locale,
                ),
                false,
            ))
            .child(detail_cell(
                crate::i18n::tr(locale, "ui.eventEditor.duration"),
                crate::model::format_duration_compact(duration_seconds, locale),
                true,
            ))
            .child(detail_cell(
                crate::i18n::tr(locale, "timeline.source"),
                event.bucket_id.clone(),
                false,
            ));
        if is_group {
            metrics = metrics.child(detail_cell(
                crate::i18n::tr(locale, "timeline.row"),
                timeline_row_label(row_info, locale),
                false,
            ));
        }
        main = main.child(metrics);

        if is_group {
            let mut totals: Vec<(String, f64)> = Vec::new();
            for member in &event.group_members {
                let member_title = timeline_event_inspector_title(row_info, member, locale);
                if let Some((_, total)) = totals
                    .iter_mut()
                    .find(|(existing, _)| *existing == member_title)
                {
                    *total += event_seconds(&member.event);
                } else {
                    totals.push((member_title, event_seconds(&member.event)));
                }
            }
            totals.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            let mut breakdown = col().w_full().gap(0.0).mt(2.0);
            breakdown = breakdown.child(
                text(crate::i18n::tr(locale, "ui.timeline.groupBreakdown"))
                    .font(type_::label())
                    .color(t.quiet),
            );
            for (member_title, seconds) in totals {
                breakdown = breakdown.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(12.0)
                        .py(3.0)
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                        .child(
                            text(member_title)
                                .font(type_::body())
                                .color(t.text)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            text(crate::model::format_duration_compact(seconds, locale))
                                .font(type_::figure_small())
                                .color(t.text_muted),
                        ),
                );
            }
            main = main.child(breakdown);
        }
        body = body.child(main);

        let mut actions = col().items_end().gap(8.0);
        let mut has_actions = false;
        if is_group {
            if let Some(group_id) = event.group_id.clone() {
                has_actions = true;
                actions = actions.child(button(
                    "timeline-inspector-expand",
                    crate::i18n::tr(locale, "ui.timeline.expandGroup"),
                    false,
                    t,
                    move |s, _| {
                        if !s.pages.timeline.expanded_groups.contains(&group_id) {
                            s.pages.timeline.expanded_groups.push(group_id.clone());
                        }
                        s.pages.timeline.selected_event = None;
                        s.pages.timeline.selected_event_key = None;
                    },
                ));
            }
        } else if row_info.bucket_type != "categorized"
            && let Some(event_id) = event.event.id
        {
            has_actions = true;
            let bucket_id = event.bucket_id.clone();
            actions = actions.child(button(
                "timeline-inspector-edit",
                crate::i18n::tr(locale, "ui.eventEditor.editTitle"),
                true,
                t,
                move |s, _| {
                    load_event_draft(s, &bucket_id, event_id);
                },
            ));
        }
        if has_actions {
            body = body.child(actions);
        }
        panel = panel.child(body);
        panel = panel.child(
            text(crate::i18n::tr(locale, "timeline.keyboardHint"))
                .font(type_::label())
                .color(t.quiet)
                .wrap(),
        );
    } else if let Some(hover) = &state.hover_event {
        panel = panel.child(
            el().key("timeline-hover-details")
                .role("status")
                .w_full()
                .child(
                    text(hover.clone())
                        .font(type_::label())
                        .color(t.text)
                        .wrap(),
                ),
        );
        panel = panel.child(
            text(crate::i18n::tr(locale, "timeline.selectHint"))
                .font(type_::label())
                .color(t.quiet)
                .wrap(),
        );
    } else {
        panel = panel.child(
            text(crate::i18n::tr(locale, "timeline.noSelection"))
                .font(type_::strong())
                .color(t.text_muted),
        );
        panel = panel.child(
            text(crate::i18n::tr(locale, "timeline.selectHint"))
                .font(type_::label())
                .color(t.quiet)
                .wrap(),
        );
    }
    panel
}

fn filter_select_row(
    label: &'static str,
    value: String,
    key: &'static str,
    options: Vec<(String, String)>,
    selected: String,
    t: AwTheme,
    on_pick: impl Fn(&mut AppState, Option<&str>, &mut Tx) + 'static,
) -> El {
    row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text(label).font(type_::body()).color(t.text).w(82.0))
        .child(select_menu(
            key, value, 220.0, options, selected, t, on_pick,
        ))
}

fn filter_panel(
    core: &CoreData,
    s: &AppState,
    hosts: &[String],
    clients: &[String],
    t: AwTheme,
    locale: &str,
) -> El {
    let state = &s.pages.timeline;
    let all_label = crate::i18n::tr(locale, "ui.timeline.all");
    let host_value = if state.host_index == 0 {
        all_label.into()
    } else {
        hosts
            .get(state.host_index - 1)
            .cloned()
            .unwrap_or_else(|| all_label.into())
    };
    let client_value = if state.client_index == 0 {
        all_label.into()
    } else {
        clients
            .get(state.client_index - 1)
            .cloned()
            .unwrap_or_else(|| all_label.into())
    };
    let duration_value = if state.duration_index == 0 {
        all_label.into()
    } else {
        FILTER_DURATIONS
            .get(state.duration_index - 1)
            .map(|v| filter_duration_label(*v, locale))
            .unwrap_or_else(|| all_label.into())
    };
    let category_options = all_category_options(&core.settings);

    let mut panel = col()
        .key("timeline-filters-panel")
        .w_full()
        .mt(8.0)
        .padding(12.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, t.border_light)
        .gap(9.0);
    let mut host_options = vec![("0".to_string(), all_label.to_string())];
    host_options.extend(
        hosts
            .iter()
            .enumerate()
            .map(|(index, host)| ((index + 1).to_string(), host.clone())),
    );
    panel = panel.child(filter_select_row(
        crate::i18n::tr(locale, "ui.timeline.host"),
        host_value,
        "timeline-filter-host",
        host_options,
        state.host_index.to_string(),
        t,
        |s, picked, _tx| {
            if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                s.pages.timeline.host_index = index;
                load_timeline_server_queries(s);
            }
        },
    ));
    let mut client_options = vec![("0".to_string(), all_label.to_string())];
    client_options.extend(
        clients
            .iter()
            .enumerate()
            .map(|(index, client)| ((index + 1).to_string(), client.clone())),
    );
    panel = panel.child(filter_select_row(
        crate::i18n::tr(locale, "ui.timeline.client"),
        client_value,
        "timeline-filter-client",
        client_options,
        state.client_index.to_string(),
        t,
        |s, picked, _tx| {
            if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                s.pages.timeline.client_index = index;
                load_timeline_server_queries(s);
            }
        },
    ));
    let mut duration_options = vec![("0".to_string(), all_label.to_string())];
    duration_options.extend(FILTER_DURATIONS.iter().enumerate().map(|(index, seconds)| {
        (
            (index + 1).to_string(),
            filter_duration_label(*seconds, locale),
        )
    }));
    panel = panel.child(filter_select_row(
        crate::i18n::tr(locale, "ui.timeline.duration"),
        duration_value,
        "timeline-filter-duration",
        duration_options,
        state.duration_index.to_string(),
        t,
        |s, picked, _tx| {
            if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                s.pages.timeline.duration_index = index;
                load_timeline_server_queries(s);
            }
        },
    ));
    panel = panel.child(checkbox_row(
        "timeline-filter-afk",
        crate::i18n::tr(locale, "timeline.filterAfk"),
        state.filter_afk,
        t,
        |s, _| {
            s.pages.timeline.filter_afk = !s.pages.timeline.filter_afk;
            load_timeline_server_queries(s);
        },
    ));
    panel = panel.child(checkbox_row(
        "timeline-merge-app",
        crate::i18n::tr(locale, "timeline.mergeByApp"),
        state.merge_similar,
        t,
        |s, _| {
            s.pages.timeline.merge_similar = !s.pages.timeline.merge_similar;
            load_timeline_server_queries(s);
        },
    ));
    let category_select_value = if state.filter_categories.is_empty() {
        all_label
    } else {
        crate::i18n::tr(locale, "ui.workReport.addCategory")
    };
    let category_select_options = category_options
        .iter()
        .enumerate()
        .map(|(index, path)| (index.to_string(), path.join(" > ")))
        .collect::<Vec<_>>();
    panel = panel.child(
        row()
            .w_full()
            .center_y()
            .gap(8.0)
            .child(
                text(crate::i18n::tr(locale, "ui.timeline.categories"))
                    .font(type_::body())
                    .color(t.text)
                    .w(82.0),
            )
            .child(select_menu(
                "timeline-filter-categories",
                category_select_value,
                220.0,
                category_select_options,
                "",
                t,
                move |s, picked, _tx| {
                    if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok())
                        && let Some(cat) = category_options.get(index)
                        && !s.pages.timeline.filter_categories.contains(cat)
                    {
                        s.pages.timeline.filter_categories.push(cat.clone());
                        load_timeline_server_queries(s);
                    }
                },
            )),
    );
    if !state.filter_categories.is_empty() {
        let mut selected = row().center_y().gap(5.0);
        for (index, cat) in state.filter_categories.iter().enumerate() {
            selected = selected.child(
                row()
                    .center_y()
                    .h(22.0)
                    .px(7.0)
                    .radius(2.0)
                    .fill(t.primary_soft)
                    .border(1.0, t.primary.alpha(0.35))
                    .child(text(cat.join(" > ")).font(type_::label()).color(t.text))
                    .child(text(" ×").font(type_::label()).color(t.text_muted))
                    .key(format!("timeline-filter-category-{index}"))
                    .role("button")
                    .label(format!(
                        "{} {}",
                        crate::i18n::tr(locale, "ui.workReport.removeCategory"),
                        cat.join(" > ")
                    ))
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        if index < s.pages.timeline.filter_categories.len() {
                            s.pages.timeline.filter_categories.remove(index);
                            load_timeline_server_queries(s);
                        }
                    }),
            );
        }
        panel = panel.child(selected);
    }
    panel
}

fn fnv_feed(hash: &mut u64, value: u64) {
    for byte in value.to_le_bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x100000001b3);
    }
}

fn timeline_rows_key(rows: &[TimelineRow], start: DateTime<Utc>, end: DateTime<Utc>) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    fnv_feed(&mut hash, start.timestamp_millis() as u64);
    fnv_feed(&mut hash, end.timestamp_millis() as u64);
    for row in rows {
        fnv_feed(&mut hash, row.events.len() as u64);
        for byte in row.id.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for event in &row.events {
            fnv_feed(&mut hash, event.event.timestamp.timestamp_millis() as u64);
            fnv_feed(&mut hash, event.event.duration.num_milliseconds() as u64);
            fnv_feed(&mut hash, event.event.id.unwrap_or(-1) as u64);
        }
    }
    format!("{hash:016x}")
}

fn event_list(
    rows: &[TimelineRow],
    state: &State,
    rows_key: &str,
    range_start: DateTime<Utc>,
    range_end: DateTime<Utc>,
    t: AwTheme,
    locale: &str,
) -> El {
    let mut flat = rows
        .iter()
        .filter(|row| row.bucket_type != "categorized")
        .flat_map(|row| row.events.iter().cloned())
        .collect::<Vec<_>>();
    flat.sort_by(|a, b| {
        a.event
            .timestamp
            .cmp(&b.event.timestamp)
            .then_with(|| a.bucket_id.cmp(&b.bucket_id))
    });
    let total = flat.len();
    // TimelineEventList resets its 100-row page whenever the filtered bucket set changes.
    // Keep the key in state only after the user explicitly expands; before that a changed
    // filter/range naturally falls back to the first page.
    let effective_limit = if state.list_key == rows_key {
        state.list_limit
    } else {
        100
    };
    let shown = total.min(effective_limit);
    let mut table = col().key("timeline-event-list").w_full().mt(10.0).gap(0.0);
    table = table.child(
        row()
            .w_full()
            .py(6.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .child(
                text(crate::i18n::tr(locale, "ui.eventEditor.start"))
                    .font(type_::label())
                    .color(t.text)
                    .w(155.0),
            )
            .child(
                text(crate::i18n::tr(locale, "ui.eventEditor.end"))
                    .font(type_::label())
                    .color(t.text)
                    .w(155.0),
            )
            .child(
                text(crate::i18n::tr(locale, "ui.eventEditor.duration"))
                    .font(type_::label())
                    .color(t.text)
                    .w(80.0),
            )
            .child(
                text(crate::i18n::tr(locale, "ui.eventEditor.bucket"))
                    .font(type_::label())
                    .color(t.text)
                    .w(210.0),
            )
            .child(
                text(crate::i18n::tr(locale, "extraViews.search.title"))
                    .font(type_::label())
                    .color(t.text)
                    .grow(1.0),
            ),
    );
    for row_event in flat.iter().take(shown) {
        // Mirrors timelineListRows: prefer a distinct title, then a distinct URL,
        // and only fall back to a compact data summary when the bucket has no label.
        let detail = crate::model::data_string(&row_event.event, "title")
            .filter(|title| !title.is_empty() && *title != row_event.title)
            .map(str::to_string)
            .or_else(|| {
                crate::model::data_string(&row_event.event, "url")
                    .filter(|url| !url.is_empty() && *url != row_event.title)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| {
                if !row_event.title.is_empty() {
                    return String::new();
                }
                let summary = row_event
                    .event
                    .data
                    .iter()
                    .map(|(key, value)| match value {
                        serde_json::Value::String(text) => format!("{key}: {text}"),
                        other => format!("{key}: {other}"),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                if summary.chars().count() > 120 {
                    format!("{}…", summary.chars().take(119).collect::<String>())
                } else {
                    summary
                }
            });
        let clipped_start = row_event.event.timestamp <= range_start;
        let end = event_end(&row_event.event);
        let clipped_end = end >= range_end;
        let start_text = format!(
            "{}{}",
            if clipped_start { "≤ " } else { "" },
            format_datetime(row_event.event.timestamp)
        );
        let end_text = format!(
            "{}{}",
            if clipped_end { "≥ " } else { "" },
            format_datetime(end)
        );
        let duration_text = format!(
            "{}{}",
            if clipped_start || clipped_end {
                "≥ "
            } else {
                ""
            },
            crate::model::format_duration_compact(event_seconds(&row_event.event), locale)
        );
        let mut title_cell = row().grow(1.0).center_y();
        if !row_event.title.is_empty() {
            title_cell = title_cell.child(
                text(row_event.title.clone())
                    .font(rune::tok::TextStyle::new(14.0, 700.0).lh(21.0))
                    .color(t.text)
                    .truncate(),
            );
        }
        if !detail.is_empty() {
            title_cell = title_cell.child(
                text(format!(
                    "{}{detail}",
                    if row_event.title.is_empty() {
                        ""
                    } else {
                        " — "
                    }
                ))
                .font(type_::label())
                .color(t.text_muted)
                .truncate(),
            );
        }
        table = table.child(
            row()
                .w_full()
                .py(5.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(text(start_text).font(type_::label()).color(t.text).w(155.0))
                .child(text(end_text).font(type_::label()).color(t.text).w(155.0))
                .child(
                    text(duration_text)
                        .font(type_::label())
                        .color(t.text)
                        .w(80.0)
                        .align(rune::Align::End),
                )
                .child(
                    text(format!("{} ({})", row_event.bucket_id, row_event.hostname))
                        .font(type_::label())
                        .color(t.text)
                        .w(210.0)
                        .truncate(),
                )
                .child(title_cell),
        );
    }
    table = table.child(
        row()
            .w_full()
            .center_y()
            .mt(8.0)
            .gap(8.0)
            .child({
                let shown_text = shown.to_string();
                let total_text = total.to_string();
                text(crate::i18n::interpolate(
                    crate::i18n::tr(locale, "ui.timeline.listShowing"),
                    &[("shown", &shown_text), ("total", &total_text)],
                ))
                .font(type_::label())
                .color(t.text_muted)
            })
            .child(if shown < total {
                let rows_key = rows_key.to_string();
                button(
                    "timeline-list-show-more",
                    crate::i18n::tr(locale, "ui.timeline.showMore"),
                    false,
                    t,
                    move |s, _| {
                        if s.pages.timeline.list_key == rows_key {
                            s.pages.timeline.list_limit += 100;
                        } else {
                            s.pages.timeline.list_key = rows_key.clone();
                            s.pages.timeline.list_limit = 200;
                        }
                    },
                )
            } else {
                el().w(1.0).h(1.0)
            }),
    );
    table
}

fn load_range_events(s: &mut AppState, start: DateTime<Utc>, end: DateTime<Utc>) {
    let server_url = s.server_url.clone();
    let bucket_ids = s
        .core_ready()
        .map(|core| core.buckets.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    {
        let state = &mut s.pages.timeline;
        state.range_events_by_bucket.clear();
        state.range_events_start = None;
        state.range_events_end = None;
        state.range_events_error = None;
    }
    s.pages.timeline.range_events_loader.request(
        (server_url, bucket_ids, start, end),
        |(server_url, bucket_ids, start, end)| {
            let mut events_by_bucket = HashMap::new();
            let mut errors = Vec::new();
            for bucket_id in bucket_ids {
                match crate::api::fetch_events_for_range(&server_url, &bucket_id, start, end, None)
                {
                    Ok(events) => {
                        events_by_bucket.insert(bucket_id, events);
                    }
                    Err(err) => errors.push(format!("{bucket_id}: {err}")),
                }
            }
            (start, end, events_by_bucket, errors)
        },
    );
}

fn cancel_edit_loading(s: &mut AppState) {
    s.pages.timeline.edit_load_loader.cancel();
    s.pages.timeline.edit_loading = false;
}

fn cancel_edit_loading_tx(s: &mut AppState, _tx: &mut Tx) {
    cancel_edit_loading(s);
}

/// Window-level Timeline event editor overlay.
pub fn modal_overlay(s: &AppState, t: AwTheme) -> Option<El> {
    let locale = crate::effective_locale(s);
    let locale = locale.as_str();
    let state = &s.pages.timeline;
    let mut overlay = None;

    if let Some(draft) = &state.edit {
        overlay = Some(timeline_editor_modal(
            draft,
            state.edit_busy,
            state.edit_datetime_picker,
            t,
            locale,
        ));
    } else if state.edit_loading {
        overlay = Some(crate::pages::event_editor::loading_modal(
            "timeline-editor-loading-scrim",
            "timeline-editor-loading-dialog",
            "timeline-editor-loading-close",
            locale,
            t,
            cancel_edit_loading,
            cancel_edit_loading_tx,
        ));
    }

    overlay
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let locale = locale.as_str();
    // Browser-native date/time inputs follow the host locale and hour-cycle,
    // not ActivityWatch's selected interface language.
    let browser_locale = cx.locale().unwrap_or("").to_string();
    let browser_hour_cycle = cx.system_hour_cycle();
    let kit = crate::theme::control_kit();
    let mut control_overlays = Vec::new();
    let state = &s.pages.timeline;
    let Some(core) = (match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }) else {
        return page_card("page-timeline-loading", t)
            .gap(0.0)
            .child(ui::page_header(
                crate::i18n::tr(locale, "timeline.title"),
                None,
                el(),
                t,
            ))
            .child(
                text(crate::i18n::tr(locale, "common.loading"))
                    .font(type_::body())
                    .color(t.text_muted)
                    .mt(20.0),
            );
    };

    // The queried interval never moves when vis-timeline is panned or zoomed,
    // and upstream input-timeinterval does not advance Last duration on every
    // render. The fixed emitted interval is stored by control handlers; the
    // now-based expression is only a first-frame fallback before mount.
    let fallback_end = natural_timeline_end(core);
    let mut query_end = state.last_range_end.unwrap_or(fallback_end);
    let mut query_start = state.last_range_start.unwrap_or_else(|| {
        query_end - Duration::milliseconds((state.duration_hours * 3600_000.0) as i64)
    });
    if !state.last_duration_mode
        && let (Some(range_start), Some(range_end)) = (state.range_start, state.range_end)
    {
        query_start = range_start;
        query_end = range_end;
    }
    let (view_start, view_end) = if !state.last_duration_mode {
        (
            state.view_range_start.unwrap_or(query_start),
            state.view_range_end.unwrap_or(query_end),
        )
    } else if let (Some(view_start), Some(view_end)) =
        (state.view_range_start, state.view_range_end)
    {
        (view_start, view_end)
    } else {
        let view_end =
            query_end - Duration::milliseconds((state.pan_offset_seconds * 1000.0) as i64);
        (
            view_end - Duration::milliseconds((state.duration_hours * 3600_000.0) as i64),
            view_end,
        )
    };
    let (rows, hosts, clients, total_events) = collect_rows(core, state, query_start, query_end);
    // Grouping is a VisTimeline-only display transform. List mode receives the same ungrouped
    // filtered buckets upstream, so keep a separate visual copy.
    let mut visual_rows = rows.clone();
    let granularity =
        crate::pages::settings::categories::effective_f64(s, "timelineGroupGranularity", 0.0);
    apply_event_grouping(
        &mut visual_rows,
        granularity,
        &state.expanded_groups,
        locale,
    );
    let has_unrecorded = rows_have_unrecorded(&rows, view_start, view_end);
    let has_afk_idle = rows_have_afk_idle(&rows);
    let filter_bits = [
        if state.host_index > 0 {
            hosts.get(state.host_index - 1).cloned()
        } else {
            None
        },
        if state.client_index > 0 {
            clients.get(state.client_index - 1).cloned()
        } else {
            None
        },
        if state.duration_index > 0 {
            FILTER_DURATIONS
                .get(state.duration_index - 1)
                .map(|v| filter_duration_label(*v, locale))
        } else {
            None
        },
        if state.filter_afk {
            Some(crate::i18n::tr(locale, "ui.timeline.afkFiltered").into())
        } else {
            None
        },
        if state.merge_similar {
            Some(crate::i18n::tr(locale, "ui.timeline.mergedByApp").into())
        } else {
            None
        },
        if !state.filter_categories.is_empty() {
            let count = state.filter_categories.len().to_string();
            Some(crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.timeline.categoriesCount"),
                &[("count", &count)],
            ))
        } else {
            None
        },
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let filter_summary = if filter_bits.is_empty() {
        crate::i18n::tr(locale, "ui.timeline.none").into()
    } else {
        filter_bits.join(", ")
    };
    let range_analysis = analyze_timeline_range(state);

    let range_text = format!(
        "{} – {}",
        localized_timeline_endpoint(view_start, &locale),
        localized_timeline_endpoint(view_end, &locale)
    );
    let subtitle = if state.last_duration_mode {
        format!(
            "{} · {range_text}",
            localized_last_duration(state.duration_hours, locale)
        )
    } else {
        range_text.clone()
    };
    let mut root = page_card("page-timeline", t).gap(0.0);
    root = root.child(ui::page_header(
        crate::i18n::tr(locale, "timeline.title"),
        Some(subtitle),
        el(),
        t,
    ));

    // input-timeinterval port: the mode/range grid is flush left while Refresh and
    // the update timestamp form a separate right-aligned column, as upstream.
    let mode_buttons = row()
        .center_y()
        .gap(4.0)
        .child(button(
            "timeline-mode-last",
            crate::i18n::tr(locale, "timeline.durationMode"),
            state.last_duration_mode,
            t,
            |s, _| {
                s.pages.timeline.last_duration_mode = true;
                refresh_last_duration_range(s);
                if let Some((start, end)) = current_timeline_query_range(s) {
                    load_range_events(s, start, end);
                }
                load_timeline_server_queries(s);
            },
        ))
        .child(button(
            "timeline-mode-range",
            crate::i18n::tr(locale, "ui.timeInterval.dateRange"),
            !state.last_duration_mode,
            t,
            |s, _| {
                s.pages.timeline.last_duration_mode = false;
                // The upstream radio only emits when the edited range inputs
                // are valid. Empty input does not fall back to the prior
                // applied custom range or reload the page.
                if s.pages.timeline.range_start_date.value().is_some()
                    && let Some((start, end)) = apply_timeline_range_inputs(&mut s.pages.timeline)
                {
                    load_range_events(s, start, end);
                    load_timeline_server_queries(s);
                }
            },
        ));
    let mut refresh_column = col().items_end().child(icon_button_dark(
        "timeline-refresh",
        &SYNC_ICON,
        crate::i18n::tr(locale, "ui.timeInterval.refresh"),
        false,
        t,
        |s, _| {
            if s.pages.timeline.last_duration_mode {
                s.force_refresh = true;
                refresh_last_duration_range(s);
                if let Some((start, end)) = current_timeline_query_range(s) {
                    load_range_events(s, start, end);
                }
                load_timeline_server_queries(s);
            } else if let Some((start, end)) = apply_timeline_range_inputs(&mut s.pages.timeline) {
                // InputTimeInterval.refresh re-emits the current edited
                // input. Valid-but-unapplied dates therefore apply even
                // without pressing Apply; invalid input emits nothing.
                s.force_refresh = true;
                load_range_events(s, start, end);
                load_timeline_server_queries(s);
            }
        },
    ));
    if let Some(updated) = state.interval_last_update {
        refresh_column = refresh_column.child(
            text(format!(
                "{}: {}",
                crate::i18n::tr(locale, "ui.timeInterval.lastUpdate"),
                crate::pages::bucket_detail::upstream_friendly_time(updated)
            ))
            .font(type_::small())
            .color(t.text_muted)
            .mt(4.0),
        );
    }
    let mut range_controls = row().center_y().gap(4.0);
    if state.last_duration_mode {
        for hours in DURATIONS {
            range_controls = range_controls.child(button_light(
                format!("timeline-duration-{hours}"),
                duration_label(hours),
                (state.duration_hours - hours).abs() < 0.001,
                t,
                move |s, _| {
                    s.pages.timeline.duration_hours = hours;
                    s.pages.timeline.pan_offset_seconds = 0.0;
                    s.pages.timeline.last_duration_mode = true;
                    refresh_last_duration_range(s);
                    if let Some((start, end)) = current_timeline_query_range(s) {
                        load_range_events(s, start, end);
                    }
                    load_timeline_server_queries(s);
                },
            ));
        }
    } else {
        let mut start_date_control = DateField::new(&state.range_start_date)
            .key("timeline-range-start-date")
            .label(crate::i18n::tr(locale, "ui.timeInterval.startDate"))
            .locale(&browser_locale)
            .width(Some(112.0))
            .height(31.0)
            .text_style(type_::label())
            .on_edit(|s: &mut AppState| &mut s.pages.timeline.range_start_date);
        if let Some(end) = state.range_end_date.value() {
            start_date_control = start_date_control.max(end);
        }
        range_controls = range_controls
            .child(start_date_control.build(&kit, &mut control_overlays))
            .child(el().w(4.0))
            .child(
                TimeField::new(&state.range_start_time)
                    .key("timeline-range-start-time")
                    .label(crate::i18n::tr(locale, "ui.timeInterval.startTime"))
                    .hour_cycle(browser_hour_cycle)
                    .width(Some(92.0))
                    .height(31.0)
                    .text_style(type_::label())
                    .on_edit(|s: &mut AppState| &mut s.pages.timeline.range_start_time)
                    .build(&kit),
            )
            .child(el().w(4.0))
            .child({
                let mut end_date_control = DateField::new(&state.range_end_date)
                    .key("timeline-range-end-date")
                    .label(crate::i18n::tr(locale, "ui.timeInterval.endDate"))
                    .locale(&browser_locale)
                    .width(Some(112.0))
                    .height(31.0)
                    .text_style(type_::label())
                    .on_edit(|s: &mut AppState| &mut s.pages.timeline.range_end_date);
                if let Some(start) = state.range_start_date.value() {
                    end_date_control = end_date_control.min(start);
                }
                end_date_control.build(&kit, &mut control_overlays)
            })
            .child(el().w(4.0))
            .child(
                TimeField::new(&state.range_end_time)
                    .key("timeline-range-end-time")
                    .label(crate::i18n::tr(locale, "ui.timeInterval.endTime"))
                    .hour_cycle(browser_hour_cycle)
                    .width(Some(92.0))
                    .height(31.0)
                    .text_style(type_::label())
                    .on_edit(|s: &mut AppState| &mut s.pages.timeline.range_end_time)
                    .build(&kit),
            )
            .child(el().w(6.0))
            .child(button_dark_enabled(
                "timeline-apply-range",
                crate::i18n::tr(locale, "ui.timeInterval.apply"),
                range_analysis.range.is_some(),
                t,
                |s, _| {
                    if let Some((start, end)) = apply_timeline_range_inputs(&mut s.pages.timeline) {
                        s.pages.timeline.last_duration_mode = false;
                        load_range_events(s, start, end);
                        load_timeline_server_queries(s);
                    }
                },
            ));
    }
    let settings_row = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(mode_buttons)
        .child(range_controls);
    let mut interval_rows = col().w_full().gap(6.0).child(settings_row);

    if !state.last_duration_mode {
        let mut shifts = row()
            .center_y()
            .gap(4.0)
            .child(text("Shift").font(type_::label()).color(t.quiet));
        for (label, days) in [("-1w", -7), ("-1d", -1), ("+1d", 1), ("+1w", 7)] {
            shifts = shifts.child(button(
                format!("timeline-shift-{label}"),
                label,
                false,
                t,
                move |s, _| {
                    if let Some((start, end)) = shift_timeline_inputs(&mut s.pages.timeline, days) {
                        load_range_events(s, start, end);
                        load_timeline_server_queries(s);
                    }
                },
            ));
        }
        shifts = shifts.child(button(
            "timeline-shift-today",
            crate::i18n::tr(locale, "common.today"),
            false,
            t,
            |s, _| {
                if let Some((start, end)) = set_timeline_today(&mut s.pages.timeline) {
                    load_range_events(s, start, end);
                    load_timeline_server_queries(s);
                }
            },
        ));
        interval_rows = interval_rows.child(shifts);
    }
    if !state.last_duration_mode {
        let mut warnings = Vec::new();
        if range_analysis.invalid {
            warnings.push(crate::i18n::tr(locale, "ui.timeInterval.invalidRange").to_string());
        }
        if range_analysis.unresolvable {
            warnings.push(crate::i18n::tr(locale, "ui.timeInterval.unresolvableTime").to_string());
        }
        if range_analysis.too_long {
            warnings.push(crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.timeInterval.tooLong"),
                &[("days", "31")],
            ));
        }
        for warning in warnings {
            root = root.child(warning_alert(warning, t).mt(8.0));
        }
    }
    root = root.child(
        row()
            .w_full()
            .mt(12.0)
            .items_start()
            .gap(12.0)
            .flex_wrap()
            .child(interval_rows.grow(1.0).shrink().min_w(0.0))
            .child(refresh_column),
    );
    if let Some(error) = &state.range_events_error {
        root = root.child(
            warning_alert(
                crate::i18n::interpolate(
                    crate::i18n::tr(locale, "ui.timeline.bucketLoadError"),
                    &[("error", error.as_str())],
                ),
                t,
            )
            .mt(8.0),
        );
    }

    let swimlane_label = match state.swimlane {
        Swimlane::None => crate::i18n::tr(locale, "ui.timeline.none"),
        Swimlane::Category => crate::i18n::tr(locale, "ui.timeline.groupByCategory"),
        Swimlane::BucketType => crate::i18n::tr(locale, "ui.timeline.groupByBucketType"),
    };
    let filter_label = format!(
        "{}: {filter_summary}",
        crate::i18n::tr(locale, "ui.timeline.filters")
    );
    let mut filter_text = text(filter_label.clone())
        .font(type_::control())
        .color(t.text_muted);
    if filter_label.chars().count() > 28 {
        filter_text = filter_text.w(220.0).truncate();
    }
    let filter_chip = row()
        .key("timeline-filters-toggle")
        .role("button")
        .label(filter_label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .h(32.0)
        .px(9.0)
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .border(1.0, t.border)
        .focus_ring(2.0, 2.0, t.primary)
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(icon(&FILTER_ICON, 14.0).color(t.text_muted))
                .child(filter_text),
        )
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.pages.timeline.filters_open = !s.pages.timeline.filters_open;
        });
    let view_buttons = row()
        .center_y()
        .gap(4.0)
        .child(button(
            "timeline-view-timeline",
            crate::i18n::tr(locale, "timeline.title"),
            state.view_mode == TimelineViewMode::Timeline,
            t,
            |s, _| {
                s.pages.timeline.view_mode = TimelineViewMode::Timeline;
            },
        ))
        .child(button(
            "timeline-view-list",
            crate::i18n::tr(locale, "ui.timeline.list"),
            state.view_mode == TimelineViewMode::List,
            t,
            |s, _| {
                s.pages.timeline.view_mode = TimelineViewMode::List;
            },
        ));
    let kebab = el()
        .key("timeline-swimlanes")
        .role("button")
        .label(format!(
            "{}: {swimlane_label}",
            crate::i18n::tr(locale, "ui.timeline.displayOptions")
        ))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w(32.0)
        .h(32.0)
        .center()
        .radius(ui::RADIUS_CONTROL)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(text("⋮").font(type_::body()).color(t.text_muted))
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.pages.timeline.swimlane_menu_open = !s.pages.timeline.swimlane_menu_open;
        });
    let count_text = total_events.to_string();
    let events_label = crate::i18n::interpolate(
        crate::i18n::tr(locale, "timeline.eventsCount"),
        &[("count", &count_text)],
    );
    let toolbar = row()
        .w_full()
        .mt(10.0)
        .center_y()
        .gap(8.0)
        .flex_wrap()
        .child(filter_chip)
        .child(view_buttons)
        .child(kebab)
        .child(small_chip(events_label, t))
        .child(spacer());
    root = root.child(toolbar);
    if state.swimlane_menu_open {
        let mut menu = row().mt(6.0).gap(4.0);
        for (lane, label) in [
            (Swimlane::None, crate::i18n::tr(locale, "ui.timeline.none")),
            (
                Swimlane::Category,
                crate::i18n::tr(locale, "ui.timeline.groupByCategory"),
            ),
            (
                Swimlane::BucketType,
                crate::i18n::tr(locale, "ui.timeline.groupByBucketType"),
            ),
        ] {
            menu = menu.child(button(
                format!("timeline-swimlane-{label}"),
                label,
                state.swimlane == lane,
                t,
                move |s, _| {
                    s.pages.timeline.swimlane = lane;
                    s.pages.timeline.swimlane_menu_open = false;
                    load_timeline_server_queries(s);
                },
            ));
        }
        root = root.child(ui::disclosure_motion(menu));
    }

    if state.filters_open {
        root = root.child(ui::disclosure_motion(filter_panel(
            core, s, &hosts, &clients, t, locale,
        )));
    }
    if total_events == 0 {
        root = root.child(warning_alert(crate::i18n::tr(locale, "timeline.noEvents"), t).mt(8.0));
    }
    if state.category_events_error.is_some() {
        root = root.child(
            warning_alert(
                "Categorized timeline unavailable. Raw bucket events are still shown.",
                t,
            )
            .mt(8.0),
        );
    }

    if state.view_mode == TimelineViewMode::List {
        let rows_key = timeline_rows_key(&rows, query_start, query_end);
        root = root.child(event_list(
            &rows,
            state,
            &rows_key,
            query_start,
            query_end,
            t,
            locale,
        ));
    } else {
        if !state.expanded_groups.is_empty() {
            root = root.child(button(
                "timeline-collapse-groups",
                crate::i18n::tr(locale, "ui.timeline.collapseGroups"),
                false,
                t,
                |s, _| s.pages.timeline.expanded_groups.clear(),
            ));
        }
        // vis-timeline is fluid. Measure the card content width and rebuild the
        // vector canvas at that width once layout reports it.
        let fallback_width = 1090.0;
        let visual_width = if state.visual_width > 10.0 {
            state.visual_width
        } else {
            fallback_width
        };
        if !rows.is_empty() && (has_unrecorded || has_afk_idle) {
            let mut legend = row()
                .w_full()
                .mt(10.0)
                .center_y()
                .justify_end()
                .gap(14.0)
                .flex_wrap();
            if has_unrecorded {
                legend = legend.child(ui::gap_key(
                    crate::i18n::tr(locale, "timeline.unrecorded"),
                    t,
                ));
            }
            if has_afk_idle {
                legend = legend.child(timeline_idle_key(locale, t));
            }
            root = root.child(legend);
        }
        let visual_frame = el()
            .key("timeline-visual-frame")
            .w_full()
            .child(timeline_canvas(
                &visual_rows,
                view_start,
                view_end,
                state.swimlane,
                state.selected_event_key.as_deref(),
                state.hover_event.is_some(),
                visual_width,
                t,
                locale,
            ))
            .on_layout(|s: &mut AppState, [_x, _y, w, _h]| {
                if (s.pages.timeline.visual_width - w).abs() > 0.5 {
                    s.pages.timeline.visual_width = w;
                }
            });
        // vis-timeline still renders its axis/grid when the query is empty.
        root = root.child(visual_frame.mt(10.0));
        root = root.child(timeline_inspector(&visual_rows, state, t, locale));
        if crate::pages::settings::categories::effective_bool(s, "devmode", false) {
            root = root.child(
                calendar::calendar_view(
                    core,
                    &rows,
                    &hosts,
                    &clients,
                    state,
                    visual_width,
                    t,
                    locale,
                )
                .mt(14.0),
            );
        }
        root = root.child(
            row()
                .w_full()
                .mt(8.0)
                .gap(16.0)
                .flex_wrap()
                .center_y()
                .child(
                    text(crate::i18n::tr(locale, "ui.timeline.bucketsNoEvents"))
                        .font(type_::small().italic())
                        .color(t.text_muted),
                ),
        );
    }
    for overlay in control_overlays {
        root = root.child(overlay);
    }
    root.on_mount(|s: &mut AppState, _tx: &mut Tx| {
        if !s.pages.timeline.duration_configured {
            s.pages.timeline.duration_hours = crate::pages::settings::categories::effective_f64(
                s,
                "durationDefault",
                4.0 * 3600.0,
            ) / 3600.0;
            s.pages.timeline.duration_configured = true;
        }
        if s.pages.timeline.last_duration_mode {
            refresh_last_duration_range(s);
        }
        if let Some((start, end)) = current_timeline_query_range(s) {
            load_range_events(s, start, end);
        }
        load_timeline_server_queries(s);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds_ts(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    fn set_date(state: &mut DateFieldState, text: &str) {
        *state = if text.is_empty() {
            DateFieldState::empty()
        } else {
            let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("test date");
            DateFieldState::new(Some(date_value_from_naive(date)))
        };
    }

    fn set_time(state: &mut TimeFieldState, text: &str) {
        *state = if text.is_empty() {
            TimeFieldState::empty()
        } else {
            let time = NaiveTime::parse_from_str(text, "%H:%M").expect("test time");
            TimeFieldState::new(Some(time_value_from_naive(time)))
        };
    }

    fn date_text(state: &DateFieldState) -> String {
        state
            .value()
            .map(|value| naive_date_from_value(value).format("%Y-%m-%d").to_string())
            .unwrap_or_default()
    }

    fn time_text(state: &TimeFieldState) -> String {
        state
            .value()
            .map(|value| naive_time_from_value(value).format("%H:%M").to_string())
            .unwrap_or_default()
    }

    #[test]
    fn range_input_status_distinguishes_empty_invalid_too_long_and_valid() {
        let mut state = State::default();
        assert!(analyze_timeline_range(&state).empty);

        set_date(&mut state.range_start_date, "2026-10-17");
        set_date(&mut state.range_end_date, "2026-10-16");
        assert!(analyze_timeline_range(&state).invalid);

        set_date(&mut state.range_end_date, "2026-11-18");
        assert!(analyze_timeline_range(&state).too_long);

        set_date(&mut state.range_end_date, "2026-10-17");
        set_time(&mut state.range_start_time, "09:30");
        set_time(&mut state.range_end_time, "09:30");
        assert!(analyze_timeline_range(&state).invalid);

        set_time(&mut state.range_end_time, "17:45");
        let analysis = analyze_timeline_range(&state);
        assert!(analysis.range.is_some());
    }

    #[test]
    fn independent_range_warnings_can_combine_unresolvable_and_too_long() {
        let start_date = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let end_date = NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
        let fallback_start = Utc.timestamp_opt(1_000_000, 0).single().unwrap();
        let fallback_end = fallback_start + Duration::days(33);
        let analysis = analyze_resolved_timeline_range(
            start_date,
            end_date,
            None,
            None,
            Some((fallback_start, fallback_end)),
            true,
        );

        assert!(analysis.unresolvable);
        assert!(analysis.too_long);
        assert!(!analysis.invalid);
        assert_eq!(analysis.range, None);
    }

    #[test]
    fn applying_range_inputs_updates_selection_and_invalid_input_is_rejected() {
        let mut state = State::default();
        set_date(&mut state.range_start_date, "2026-10-17");
        set_date(&mut state.range_end_date, "2026-10-17");
        set_time(&mut state.range_start_time, "09:30");
        set_time(&mut state.range_end_time, "17:45");

        let valid = apply_timeline_range_inputs(&mut state).expect("valid exact range");
        assert_eq!(state.range_start, Some(valid.0));
        assert_eq!(state.range_end, Some(valid.1));
        assert!(analyze_timeline_range(&state).range.is_some());
        assert!(state.interval_last_update.is_some());
        assert_eq!(
            valid.1 - valid.0,
            Duration::hours(8) + Duration::minutes(15)
        );

        let applied = (state.range_start, state.range_end);
        let update = state.interval_last_update;
        set_time(&mut state.range_end_time, "08:45");
        assert_eq!(apply_timeline_range_inputs(&mut state), None);
        assert_eq!((state.range_start, state.range_end), applied);
        assert_eq!(state.interval_last_update, update);
    }

    #[test]
    fn today_control_writes_both_dates_and_preserves_time_inputs() {
        let mut state = State::default();
        set_time(&mut state.range_start_time, "09:30");
        set_time(&mut state.range_end_time, "17:45");
        let today = crate::clock::now_local()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();

        let range = set_timeline_today(&mut state).expect("valid today range");

        assert_eq!(date_text(&state.range_start_date), today);
        assert_eq!(date_text(&state.range_end_date), today);
        assert_eq!(time_text(&state.range_start_time), "09:30");
        assert_eq!(time_text(&state.range_end_time), "17:45");
        assert_eq!(state.range_start, Some(range.0));
        assert_eq!(state.range_end, Some(range.1));
    }

    #[test]
    fn shift_controls_use_edited_inputs_without_inventing_empty_ranges() {
        let mut state = State::default();
        let prior_start = crate::clock::now_utc() - Duration::hours(4);
        let prior_end = crate::clock::now_utc();
        state.range_start = Some(prior_start);
        state.range_end = Some(prior_end);

        assert_eq!(shift_timeline_inputs(&mut state, 1), None);
        assert_eq!(date_text(&state.range_start_date), "");
        assert_eq!(date_text(&state.range_end_date), "");
        assert_eq!(state.range_start, Some(prior_start));
        assert_eq!(state.range_end, Some(prior_end));

        set_date(&mut state.range_end_date, "2026-10-17");
        assert_eq!(shift_timeline_inputs(&mut state, 1), None);
        assert_eq!(date_text(&state.range_start_date), "");
        assert_eq!(date_text(&state.range_end_date), "2026-10-17");
    }

    #[test]
    fn shift_controls_preserve_optional_end_and_time_inputs() {
        let mut state = State::default();
        set_date(&mut state.range_start_date, "2026-10-17");
        set_time(&mut state.range_start_time, "09:30");
        set_time(&mut state.range_end_time, "17:45");

        let shifted = shift_timeline_inputs(&mut state, -7).expect("valid shifted range");

        assert_eq!(date_text(&state.range_start_date), "2026-10-10");
        assert_eq!(date_text(&state.range_end_date), "");
        assert_eq!(time_text(&state.range_start_time), "09:30");
        assert_eq!(time_text(&state.range_end_time), "17:45");
        assert_eq!(state.range_start, Some(shifted.0));
        assert_eq!(state.range_end, Some(shifted.1));

        set_date(&mut state.range_end_date, "2026-10-11");
        assert!(shift_timeline_inputs(&mut state, 7).is_some());
        assert_eq!(date_text(&state.range_start_date), "2026-10-17");
        assert_eq!(date_text(&state.range_end_date), "2026-10-18");
    }

    #[test]
    fn timeline_range_uses_native_style_segmented_date_time_controls() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Timeline;
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.timeline.last_duration_mode = false;
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| view(s, cx, crate::theme::theme(false)),
            (1100.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        for key in [
            "timeline-range-start-date-month",
            "timeline-range-start-date-day",
            "timeline-range-start-date-year",
            "timeline-range-start-date-picker",
            "timeline-range-start-time-hour",
            "timeline-range-start-time-minute",
            "timeline-range-end-date-month",
            "timeline-range-end-date-picker",
            "timeline-range-end-time-hour",
        ] {
            assert!(
                rt.find(key).is_some(),
                "missing segmented control part {key}"
            );
        }
    }

    #[test]
    fn apply_button_is_disabled_until_range_inputs_are_valid() {
        fn mount(valid: bool) -> rune::Runtime<AppState> {
            let mut app = AppState::new("http://server".into());
            app.route = crate::routes::Route::Timeline;
            app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
            app.pages.timeline.last_duration_mode = false;
            if valid {
                set_date(&mut app.pages.timeline.range_start_date, "2026-10-17");
                set_date(&mut app.pages.timeline.range_end_date, "2026-10-17");
            }
            let mut rt = rune::Runtime::new(
                app,
                |s: &AppState, cx: &mut Cx<AppState>| view(s, cx, crate::theme::theme(false)),
                (1100.0, 900.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.frame(0.016);
            rt
        }

        fn apply_focusable(rt: &rune::Runtime<AppState>) -> bool {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some("timeline-apply-range"))
                .expect("apply button")
                .focusable
        }

        assert!(!apply_focusable(&mount(false)));
        assert!(apply_focusable(&mount(true)));
    }

    #[test]
    fn editor_draft_uses_local_offset_and_keeps_upstream_negative_duration() {
        let timestamp = DateTime::parse_from_rfc3339("2024-06-15T13:45:30+00:00")
            .expect("timestamp")
            .with_timezone(&Utc);
        let event = Event {
            id: Some(11),
            timestamp,
            duration: Duration::seconds(90),
            data: serde_json::Map::new(),
        };
        let mut draft = draft_from_event("bucket", &event);
        assert!(!draft.start.text.ends_with('Z'));
        assert_eq!(
            parse_edit_datetime(&draft.start.text, "invalid").expect("local-offset start parses"),
            timestamp
        );

        draft.start.replace_text("2024-06-15T14:00:00+00:00");
        draft.end.replace_text("2024-06-15T13:59:58+00:00");
        let built = build_edit_event(&draft, "invalid", "invalid").expect("reversed draft builds");
        assert_eq!(built.duration, Duration::seconds(-2));
        assert_eq!(friendly_duration(-2.0, "en"), "-2s");
    }

    #[test]
    fn friendly_duration_uses_upstream_localized_units() {
        assert_eq!(friendly_duration(3723.0, "en"), "1h 2m 3s");
        assert_eq!(friendly_duration(3723.0, "de"), "1Std. 2Min. 3Sek.");
        assert_eq!(friendly_duration(3723.0, "ja"), "1時間 2分 3秒");
    }

    #[test]
    fn editor_numeric_and_nested_fields_follow_vue_event_editor() {
        let nested = serde_json::json!({"nested": [1, 2]});
        let draft = EditDraft {
            bucket_id: "bucket".into(),
            event_id: 3,
            start: TextEdit::new("2024-01-01T12:00:00+00:00"),
            end: TextEdit::new("2024-01-01T12:00:05+00:00"),
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
            data_fields: vec![
                ("count".into(), TextEdit::new("3.5"), serde_json::json!(1)),
                ("bad".into(), TextEdit::new("abc"), serde_json::json!(2)),
                ("nested".into(), TextEdit::new("changed"), nested.clone()),
            ],
            error: None,
            ready: true,
        };
        let event = build_edit_event(&draft, "invalid", "invalid").expect("event");
        assert_eq!(event.data.get("count"), Some(&serde_json::json!(3.5)));
        assert_eq!(event.data.get("bad"), Some(&serde_json::json!("abc")));
        assert_eq!(event.data.get("nested"), Some(&nested));
    }

    #[test]
    fn editor_duration_truncates_fractional_seconds_like_moment_diff() {
        for (end, expected) in [
            ("2024-01-01T12:00:05.750+00:00", 5),
            ("2024-01-01T11:59:55.250+00:00", -5),
        ] {
            let draft = EditDraft {
                bucket_id: "bucket".into(),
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
            let event = build_edit_event(&draft, "invalid", "invalid").expect("event");
            assert_eq!(event.duration, Duration::seconds(expected));
        }
    }

    #[test]
    fn merge_similar_requires_a_nonempty_app_like_upstream() {
        let row = |offset: i64, app: Option<&str>| RowEvent {
            bucket_id: "window".into(),
            bucket_type: "currentwindow".into(),
            hostname: "host".into(),
            event: Event {
                id: None,
                timestamp: seconds_ts(offset),
                duration: Duration::seconds(10),
                data: app
                    .map(|app| serde_json::json!({"app": app}).as_object().unwrap().clone())
                    .unwrap_or_default(),
            },
            category: vec!["Uncategorized".into()],
            color: Color::WHITE,
            title: String::new(),
            group_id: None,
            group_members: Vec::new(),
        };

        let merged = merge_similar(vec![row(0, Some("Code")), row(15, Some("Code"))]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].event.duration, Duration::seconds(25));

        for missing in [None, Some("")] {
            let merged = merge_similar(vec![row(0, missing), row(15, missing)]);
            assert_eq!(merged.len(), 2, "missing/empty app values must not merge");
        }
    }

    #[test]
    fn merge_category_intervals_merges_touching_equals_and_strips_payload() {
        let at = seconds_ts(0);
        let events = vec![
            Event::new(
                at,
                Duration::seconds(60),
                serde_json::json!({"$category": ["Work"], "app": "Code"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
            Event::new(
                at + Duration::seconds(60),
                Duration::seconds(30),
                serde_json::json!({"$category": ["Work"], "title": "secret"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
            Event::new(
                at + Duration::seconds(91),
                Duration::seconds(30),
                serde_json::json!({"$category": ["Work"]})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        ];
        let merged = merge_category_interval_events(&events);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].duration, Duration::seconds(90));
        assert_eq!(merged[0].data.len(), 1);
        assert_eq!(merged[1].timestamp, at + Duration::seconds(91));
    }

    #[test]
    fn unmatched_ranges_do_not_fall_back_to_shared_activity_cache() {
        let mut core = crate::fixtures::core_fixture();
        let bucket_id = "aw-watcher-window_oracle-host";
        let core_event = Event::new(
            seconds_ts(3600),
            Duration::seconds(60),
            serde_json::json!({"app": "Cached"})
                .as_object()
                .unwrap()
                .clone(),
        );
        core.events_by_bucket
            .insert(bucket_id.into(), vec![core_event]);

        let mut state = State::default();
        let start = seconds_ts(0);
        let end = seconds_ts(24 * 3600);
        state.range_events_start = Some(start);
        state.range_events_end = Some(end);
        state.range_events_by_bucket.insert(
            bucket_id.into(),
            vec![Event::new(
                start,
                Duration::seconds(120),
                serde_json::json!({"app": "Range"})
                    .as_object()
                    .unwrap()
                    .clone(),
            )],
        );

        let exact = effective_event_map(&core, &state, start, end);
        assert_eq!(
            events_from_map(exact, bucket_id)[0].duration,
            Duration::seconds(120)
        );
        let unmatched = effective_event_map(&core, &state, start, end - Duration::seconds(1));
        assert!(events_from_map(unmatched, bucket_id).is_empty());
    }

    #[test]
    fn custom_range_pan_moves_viewport_inside_query_without_editing_inputs() {
        let mut state = State::default();
        state.last_duration_mode = false;
        state.range_start = Some(seconds_ts(0));
        state.range_end = Some(seconds_ts(24 * 3600));
        state.view_range_start = Some(seconds_ts(3600));
        state.view_range_end = Some(seconds_ts(23 * 3600));
        set_date(&mut state.range_start_date, "2024-01-01");
        pan_timeline_window(&mut state, 4.0 * 3600.0);
        assert_eq!(state.range_start, Some(seconds_ts(0)));
        assert_eq!(state.range_end, Some(seconds_ts(24 * 3600)));
        assert_eq!(date_text(&state.range_start_date), "2024-01-01");
        assert_eq!(state.view_range_start, Some(seconds_ts(2 * 3600)));
        assert_eq!(state.view_range_end, Some(seconds_ts(24 * 3600)));
    }

    #[test]
    fn custom_range_zoom_out_restores_full_queried_interval() {
        let mut state = State::default();
        state.last_duration_mode = false;
        state.range_start = Some(seconds_ts(0));
        state.range_end = Some(seconds_ts(24 * 3600));
        state.view_range_start = Some(seconds_ts(6 * 3600));
        state.view_range_end = Some(seconds_ts(18 * 3600));
        zoom_timeline_window(&mut state, 4.0, 0.5);
        assert_eq!(state.view_range_start, Some(seconds_ts(0)));
        assert_eq!(state.view_range_end, Some(seconds_ts(24 * 3600)));
    }

    #[test]
    fn last_duration_zoom_is_viewport_only_and_preserves_duration_selector() {
        let mut state = State::default();
        state.last_duration_mode = true;
        state.duration_hours = 4.0;
        zoom_timeline_window(&mut state, 0.5, 0.5);
        assert_eq!(state.duration_hours, 4.0);
    }

    #[test]
    fn duration_filter_applies_before_afk_intersection_like_upstream() {
        let mut core = crate::fixtures::core_fixture();
        let window_id = "aw-watcher-window_oracle-host";
        let afk_id = "aw-watcher-afk_oracle-host";
        let start = "2026-12-10T10:00:00Z"
            .parse::<chrono::DateTime<Utc>>()
            .unwrap();
        let end = start + chrono::Duration::minutes(1);
        let mut window_data = serde_json::Map::new();
        window_data.insert("app".into(), "Code".into());
        window_data.insert("title".into(), "main.rs".into());
        let window_event = aw_models::Event::new(start, chrono::Duration::seconds(10), window_data);
        let mut afk_data = serde_json::Map::new();
        afk_data.insert("status".into(), "not-afk".into());
        let afk_event = aw_models::Event::new(
            start + chrono::Duration::seconds(4),
            chrono::Duration::seconds(1),
            afk_data,
        );
        let mut state = State::default();
        state.filter_afk = true;
        state.duration_index = 2;
        state.range_events_start = Some(start);
        state.range_events_end = Some(end);
        state
            .range_events_by_bucket
            .insert(window_id.into(), vec![window_event]);
        state
            .range_events_by_bucket
            .insert(afk_id.into(), vec![afk_event]);

        let (rows, _, _, _) = collect_rows(&core, &state, start, end);
        let window_row = rows
            .iter()
            .find(|row| row.id == window_id)
            .expect("window row");
        assert_eq!(window_row.events.len(), 1);
        assert_eq!(window_row.events[0].event.duration.num_seconds(), 1);
    }

    #[test]
    fn gap_coverage_uses_unfiltered_source_intervals() {
        let mut core = crate::fixtures::core_fixture();
        let window_id = "aw-watcher-window_oracle-host";
        let afk_id = "aw-watcher-afk_oracle-host";
        let start = "2026-12-10T10:00:00Z"
            .parse::<chrono::DateTime<Utc>>()
            .unwrap();
        let range_end = start + chrono::Duration::seconds(60);
        let long_event = aw_models::Event::new(
            start,
            chrono::Duration::seconds(30),
            serde_json::json!({"app": "Code", "title": "main.rs"})
                .as_object()
                .unwrap()
                .clone(),
        );
        let short_event = aw_models::Event::new(
            start + chrono::Duration::seconds(50),
            chrono::Duration::seconds(3),
            serde_json::json!({"app": "Code", "title": "short.rs"})
                .as_object()
                .unwrap()
                .clone(),
        );
        let afk_event = aw_models::Event::new(
            start,
            chrono::Duration::seconds(10),
            serde_json::json!({"status": "not-afk"})
                .as_object()
                .unwrap()
                .clone(),
        );
        let mut state = State::default();
        state.duration_index = 2; // minimum 5 s hides the 3 s event
        state.filter_afk = true; // display clips the long event to 10 s
        state.range_events_start = Some(start);
        state.range_events_end = Some(range_end);
        state
            .range_events_by_bucket
            .insert(window_id.into(), vec![long_event, short_event]);
        state
            .range_events_by_bucket
            .insert(afk_id.into(), vec![afk_event]);

        let (rows, _, _, _) = collect_rows(&core, &state, start, range_end);
        let window_row = rows.iter().find(|row| row.id == window_id).unwrap();
        assert_eq!(window_row.events.len(), 1);
        assert_eq!(window_row.events[0].event.duration.num_seconds(), 10);
        assert_eq!(
            window_row.coverage,
            vec![
                (start, start + chrono::Duration::seconds(30)),
                (
                    start + chrono::Duration::seconds(50),
                    start + chrono::Duration::seconds(53)
                )
            ]
        );
    }

    #[test]
    fn filter_duration_labels_use_upstream_catalog_copy() {
        assert_eq!(filter_duration_label(2.0, "en"), "2+ secs");
        assert_eq!(filter_duration_label(120.0, "en"), "2+ mins");
        assert_eq!(filter_duration_label(7200.0, "en"), "2+ hrs");
        assert_eq!(filter_duration_label(30.0, "de"), "30+ Sek.");
        assert_eq!(filter_duration_label(7200.0, "ja"), "2時間以上");
    }

    #[test]
    fn category_filter_options_include_sorted_ancestor_paths() {
        let settings = serde_json::json!({
            "classes": [{
                "name": ["Custom", "Deep", "Leaf"],
                "rule": {"type": "regex", "regex": "leaf"}
            }]
        });
        let options = viz::all_category_options(&settings);
        assert!(options.contains(&vec!["Custom".to_string()]));
        assert!(options.contains(&vec!["Custom".to_string(), "Deep".to_string()]));
        assert!(options.contains(&vec![
            "Custom".to_string(),
            "Deep".to_string(),
            "Leaf".to_string()
        ]));
        let labels = options
            .iter()
            .map(|path| path.join(" > "))
            .collect::<Vec<_>>();
        let mut sorted = labels.clone();
        sorted.sort();
        assert_eq!(labels, sorted);
    }
    #[test]
    fn editor_outside_click_cancels_like_upstream() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Timeline;
        app.pages.timeline.edit = Some(EditDraft {
            bucket_id: "aw-watcher-window_host".into(),
            event_id: 12,
            start: TextEdit::new("2024-06-15 13:45"),
            end: TextEdit::new("2024-06-15 14:45"),
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
            data_fields: vec![
                (
                    "title".into(),
                    TextEdit::new("work"),
                    serde_json::json!("old"),
                ),
                (
                    "nested".into(),
                    TextEdit::new("{}"),
                    serde_json::json!({"x": 1}),
                ),
            ],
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
        assert!(rt.find("timeline-editor-dialog").is_some());
        assert!(rt.find("timeline-editor-close").is_some());
        let key_input = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("timeline-edit-key-title"))
            .expect("key input");
        assert_eq!(key_input.rect[2], 231.0);
        assert_eq!(key_input.rect[3], 32.0);
        assert!(rt.find("timeline-edit-data-title").is_some());
        assert!(rt.find("timeline-edit-unsupported-nested").is_some());
        assert!(rt.find("timeline-edit-data-nested").is_none());
        let dialog = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("timeline-editor-dialog"))
            .expect("event editor dialog");
        assert_eq!(dialog.rect[2], 500.0);
        assert_eq!(dialog.role, "dialog");
        assert_eq!(
            dialog.label.as_deref(),
            Some(crate::i18n::tr("en", "ui.eventEditor.editTitle"))
        );
        assert!(dialog.focusable);
        assert!(rt.find("timeline-edit-datetime-popup").is_none());
        let start_shell = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("timeline-edit-start-datetime-shell"))
            .expect("datetime input shell");
        assert_eq!(start_shell.rect[2], 183.0);
        assert_eq!(start_shell.rect[3], 30.0);
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("timeline-editor-dialog").is_none());
        assert!(rt.state.pages.timeline.edit.is_none());
    }

    #[test]
    fn saved_event_patches_cached_custom_range_row() {
        let mut state = State::default();
        let mut event = Event::new(
            crate::clock::now_utc(),
            Duration::seconds(4),
            serde_json::Map::new(),
        );
        event.id = Some(7);
        state
            .range_events_by_bucket
            .insert("bucket".into(), vec![event.clone()]);

        let mut saved = event.clone();
        saved
            .data
            .insert("title".into(), serde_json::json!("edited"));
        apply_saved_event_to_cache(&mut state, "bucket", &saved);

        assert_eq!(
            state.range_events_by_bucket["bucket"][0].data.get("title"),
            Some(&serde_json::json!("edited"))
        );
    }

    #[test]
    fn starting_mutation_clears_prior_error() {
        let mut app = AppState::new("http://server".into());
        app.pages.timeline.edit = Some(EditDraft {
            bucket_id: "bucket".into(),
            event_id: 3,
            start: TextEdit::default(),
            end: TextEdit::default(),
            data_fields: Vec::new(),
            error: Some("Network Error".into()),
            ready: true,
            ..Default::default()
        });
        let draft = app.pages.timeline.edit.clone().expect("draft");
        start_edit_mutation(&mut app, "bucket", draft, EditMutation::Delete(3), false);
        assert_eq!(app.pages.timeline.edit.as_ref().expect("draft").error, None);
    }

    #[test]
    fn editor_load_failure_hides_form_and_offers_refresh() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Timeline;
        app.pages.timeline.edit = Some(EditDraft {
            bucket_id: "bucket".into(),
            event_id: 12,
            start: TextEdit::default(),
            end: TextEdit::default(),
            data_fields: Vec::new(),
            error: Some("Network Error".into()),
            ready: false,
            ..Default::default()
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
        assert!(rt.find("timeline-event-refresh").is_some());
        assert!(rt.find("timeline-edit-start-datetime-input").is_none());
        assert!(rt.find("timeline-event-save").is_none());
        assert!(rt.find("timeline-event-delete").is_none());
    }

    #[test]
    fn editor_loading_modal_matches_editor_chrome_and_cancels() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Timeline;
        app.pages.timeline.edit_loading = true;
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
        let dialog = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("timeline-editor-loading-dialog"))
            .expect("loading dialog");
        assert_eq!(dialog.role, "dialog");
        assert_eq!(dialog.rect[2], 500.0);
        assert!(dialog.focusable);
        assert!(rt.find("timeline-editor-loading-close").is_some());
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(!rt.state.pages.timeline.edit_loading);
    }

    #[test]
    fn editor_data_inputs_disable_while_busy() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Timeline;
        app.pages.timeline.edit = Some(EditDraft {
            bucket_id: "aw-watcher-window_host".into(),
            event_id: 12,
            start: TextEdit::new("2024-06-15 13:45"),
            end: TextEdit::new("2024-06-15 14:45"),
            authoritative_timestamp: DateTime::from_timestamp(0, 0).expect("unix epoch"),
            authoritative_duration: Duration::zero(),
            initial_start: String::new(),
            initial_end: String::new(),
            start_committed: false,
            end_committed: false,
            data_fields: vec![
                (
                    "title".into(),
                    TextEdit::new("work"),
                    serde_json::json!("old"),
                ),
                (
                    "running".into(),
                    TextEdit::new("true"),
                    serde_json::json!(true),
                ),
            ],
            error: None,
            ready: true,
        });
        app.pages.timeline.edit_busy = true;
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
        assert!(rt.find("timeline-editor-close").is_none());
        let input = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("timeline-edit-data-title"))
            .expect("busy string input");
        assert!(input.disabled);
        let checkbox = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("timeline-edit-bool-running"))
            .expect("busy checkbox");
        assert!(checkbox.disabled);
        assert!(!checkbox.focusable);
        let save = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("timeline-event-save"))
            .expect("busy save button");
        assert!(save.disabled);
        assert!(!save.focusable);
    }
    #[test]
    fn timeline_click_selects_inspector_and_escape_clears_before_editing() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Timeline;
        let mut core = crate::fixtures::core_fixture();
        for events in core.events_by_bucket.values_mut() {
            for (index, event) in events.iter_mut().enumerate() {
                event.id = Some(index as i64 + 1);
            }
        }
        let end = core.day_end;
        let start = end - Duration::hours(24);
        let range_events = core.events_by_bucket.clone();
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                let t = crate::theme::theme(false);
                let mut root = view(s, cx, t);
                if let Some(overlay) = modal_overlay(s, t) {
                    root = root.child(overlay);
                }
                root
            },
            (1280.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        {
            let state = &mut rt.state.pages.timeline;
            state.duration_configured = true;
            state.last_duration_mode = true;
            state.duration_hours = 24.0;
            state.last_range_start = Some(start);
            state.last_range_end = Some(end);
            state.view_range_start = None;
            state.view_range_end = None;
            state.range_events_loader.cancel();
            state.range_events_start = Some(start);
            state.range_events_end = Some(end);
            state.range_events_by_bucket = range_events;
            state.category_loader.cancel();
            state.category_query_key = None;
        }
        rt.frame(0.016);
        rt.invalidate();
        rt.frame(0.016);
        let event_key = rt
            .elements()
            .into_iter()
            .find(|element| {
                element.key.as_deref().is_some_and(|key| {
                    key.starts_with("timeline-hit-aw-watcher-window_oracle-host-0-")
                })
            })
            .expect("window event hit target")
            .key
            .expect("event key");
        let other_key = rt
            .elements()
            .into_iter()
            .find_map(|element| {
                let key = element.key?;
                (key.starts_with("timeline-hit-") && key != event_key).then_some(key)
            })
            .expect("another event hit target");
        let help_for = |rt: &rune::Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .expect("event hit target")
                .help
        };
        let rect_for = |rt: &rune::Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .expect("event hit target")
                .rect
        };
        let overlay_help = |rt: &rune::Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some("timeline-visualization"))
                .expect("timeline overlay")
                .help
        };
        assert!(help_for(&rt, &event_key).is_some());
        let event_rect = rect_for(&rt, &event_key);
        rt.pointer_move(
            event_rect[0] + event_rect[2] / 2.0,
            event_rect[1] + event_rect[3] / 2.0,
        );
        rt.frame(0.016);
        assert!(rt.state.pages.timeline.hover_event.is_some());
        assert!(
            overlay_help(&rt).is_none(),
            "overlay scroll hint must yield to the event tooltip"
        );
        rt.click(&event_key);
        rt.frame(0.016);
        assert_eq!(
            rt.state.pages.timeline.selected_event_key.as_deref(),
            Some(event_key.as_str())
        );
        assert!(
            help_for(&rt, &event_key).is_none(),
            "selected event must not repeat its inspector details in a hover tooltip"
        );
        assert!(
            overlay_help(&rt).is_none(),
            "selected event hover must not fall through to the scroll hint"
        );
        assert!(
            help_for(&rt, &other_key).is_some(),
            "unselected events keep their hover preview tooltip"
        );
        let other_rect = rect_for(&rt, &other_key);
        rt.pointer_move(
            other_rect[0] + other_rect[2] / 2.0,
            other_rect[1] + other_rect[3] / 2.0,
        );
        rt.frame(0.016);
        assert!(
            help_for(&rt, &other_key).is_some(),
            "moving to another event preserves its hover preview"
        );
        assert_eq!(
            rt.state.pages.timeline.selected_event_key.as_deref(),
            Some(event_key.as_str())
        );
        rt.pointer_move(20.0, 20.0);
        rt.frame(0.016);
        assert!(rt.state.pages.timeline.hover_event.is_none());
        assert!(overlay_help(&rt).is_some());
        assert!(rt.find("timeline-inspector-panel").is_some());
        assert!(rt.find("timeline-inspector-edit").is_some());
        assert!(rt.find("timeline-editor-dialog").is_none());
        let inspector_text: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect();
        assert!(
            inspector_text
                .iter()
                .any(|text| text == "Code — activitywatch-rune - main.rs")
        );
        assert!(inspector_text.iter().any(|text| text == "1h 2m"));

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert!(rt.state.pages.timeline.selected_event_key.is_none());
        assert!(rt.find("timeline-inspector-edit").is_none());
        assert!(rt.find("timeline-editor-dialog").is_none());

        rt.click(&event_key);
        rt.frame(0.016);
        rt.click("timeline-inspector-edit");
        rt.frame(0.016);
        assert!(rt.state.pages.timeline.edit_loading);
        assert!(rt.find("timeline-editor-loading-dialog").is_some());
        assert!(rt.find("timeline-editor-dialog").is_none());
    }

    #[test]
    fn selected_event_time_span_localizes_same_day_and_keeps_cross_day_seconds() {
        let local_ts = |y, m, d, h, min, s| {
            Local
                .with_ymd_and_hms(y, m, d, h, min, s)
                .single()
                .expect("local timestamp")
                .with_timezone(&Utc)
        };
        let same_day = localized_timeline_time_span(
            local_ts(2026, 12, 25, 7, 30, 0),
            local_ts(2026, 12, 25, 8, 32, 0),
            "en",
        );
        assert!(same_day.contains("December 25, 2026"), "{same_day}");
        assert!(same_day.contains("07:30–08:32"), "{same_day}");
        assert!(!same_day.contains("2026-12-25"), "{same_day}");
        let with_seconds = localized_timeline_time_span(
            local_ts(2026, 12, 25, 7, 30, 5),
            local_ts(2026, 12, 25, 8, 32, 9),
            "en",
        );
        assert!(with_seconds.contains("07:30:05–08:32:09"), "{with_seconds}");
        let cross_day = localized_timeline_time_span(
            local_ts(2026, 12, 25, 23, 50, 0),
            local_ts(2026, 12, 26, 0, 30, 5),
            "en",
        );
        assert!(cross_day.contains("December 25, 2026"), "{cross_day}");
        assert!(cross_day.contains("December 26, 2026"), "{cross_day}");
        assert!(cross_day.contains("23:50:00"), "{cross_day}");
        assert!(cross_day.contains("00:30:05"), "{cross_day}");
        assert!(!cross_day.contains("2026-12-25"), "{cross_day}");
    }

    #[test]
    fn last_duration_subtitle_uses_plain_localized_language() {
        assert_eq!(localized_last_duration(24.0, "en"), "Last 24 hours");
        assert_eq!(localized_last_duration(24.0, "de"), "Letzte 24 Stunden");
        assert_eq!(localized_last_duration(1.0, "en"), "Last hour");
        assert_eq!(localized_last_duration(0.25, "en"), "Last 15 minutes");
        assert_eq!(localized_last_duration(48.0, "en"), "Last 48 hours");
    }

    #[test]
    fn dense_canvas_is_one_roving_tab_stop_and_keyboard_reaches_inspector_and_returns() {
        let start = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let end = start + Duration::days(1);
        let mut events = Vec::new();
        for index in 0..2886usize {
            let ts = start + Duration::seconds((index as i64 * 20) % 86_000);
            let mut event = Event::new(ts, Duration::seconds(15), serde_json::Map::new());
            event.id = Some(index as i64 + 1);
            events.push(RowEvent {
                bucket_id: "aw-watcher-window_host".into(),
                bucket_type: "currentwindow".into(),
                hostname: "host".into(),
                event,
                category: vec!["Work".into()],
                color: crate::theme::rgb(46, 117, 86),
                title: format!("Event {index}"),
                group_id: None,
                group_members: Vec::new(),
            });
        }
        let rows = vec![TimelineRow {
            id: "row".into(),
            label: "Window".into(),
            bucket_type: "currentwindow".into(),
            events,
            coverage: vec![(start, end)],
        }];
        thread_local! {
            static DENSE_ROWS: std::cell::RefCell<Option<(Vec<TimelineRow>, DateTime<Utc>, DateTime<Utc>)>> =
                const { std::cell::RefCell::new(None) };
        }
        DENSE_ROWS.with(|slot| {
            *slot.borrow_mut() = Some((rows, start, end));
        });
        fn dense_view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
            let (rows, start, end) = DENSE_ROWS.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|(rows, start, end)| (rows.clone(), *start, *end))
                    .expect("dense rows")
            });
            let t = crate::theme::theme(false);
            col()
                .w_full()
                .h_full()
                .child(el().key("before-focus").focusable(true).size(80.0, 20.0))
                .child(timeline_canvas(
                    &rows,
                    start,
                    end,
                    Swimlane::None,
                    s.pages.timeline.selected_event_key.as_deref(),
                    s.pages.timeline.hover_event.is_some(),
                    1280.0,
                    t,
                    "en",
                ))
                .child(timeline_inspector(&rows, &s.pages.timeline, t, "en"))
                .child(el().key("after-focus").focusable(true).size(80.0, 20.0))
        }
        let app = AppState::new("http://server".into());
        let mut rt =
            rune::Runtime::new(app, dense_view, (1280.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.016);
        let hit_keys = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with("timeline-hit-"))
            .collect::<Vec<_>>();
        assert_eq!(hit_keys.len(), 2886);

        let focused_key = |rt: &rune::Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|element| element.focused)
                .and_then(|element| element.key)
        };
        let press = |rt: &mut rune::Runtime<AppState>, key: rune::Key| {
            rt.key(rune::KeyEvent {
                key,
                mods: rune::Mods::default(),
            });
            rt.frame(0.016);
        };

        rt.update(|_, tx| tx.focus("timeline-visualization", true));
        rt.frame(0.016);
        press(&mut rt, rune::Key::Tab);
        let first_hit = focused_key(&rt).expect("event hit receives focus from group");
        assert!(first_hit.starts_with("timeline-hit-"), "{first_hit}");
        press(&mut rt, rune::Key::Tab);
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("after-focus"),
            "Tab leaves the dense canvas after one group stop"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Tab,
            mods: rune::Mods {
                shift: true,
                ..rune::Mods::default()
            },
        });
        rt.frame(0.016);
        assert_eq!(focused_key(&rt).as_deref(), Some(first_hit.as_str()));

        press(&mut rt, rune::Key::Enter);
        let selected = rt
            .state
            .pages
            .timeline
            .selected_event_key
            .clone()
            .expect("Enter selects focused event");
        assert_eq!(selected, first_hit);
        assert!(rt.find("timeline-inspector-edit").is_some());
        press(&mut rt, rune::Key::Tab);
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("timeline-selection-clear")
        );
        press(&mut rt, rune::Key::Tab);
        assert_eq!(focused_key(&rt).as_deref(), Some("timeline-inspector-edit"));
        for _ in 0..2 {
            rt.key(rune::KeyEvent {
                key: rune::Key::Tab,
                mods: rune::Mods {
                    shift: true,
                    ..rune::Mods::default()
                },
            });
            rt.frame(0.016);
        }
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some(selected.as_str()),
            "Shift+Tab returns from inspector actions to the selected event"
        );
        press(&mut rt, rune::Key::Escape);
        assert!(rt.state.pages.timeline.selected_event_key.is_none());
    }

    #[test]
    fn natural_timeline_end_preserves_history_metadata_for_future_day_events() {
        let mut core = crate::fixtures::core_fixture();
        core.events_by_bucket.clear();
        let window = "aw-watcher-window_oracle-host";
        let now = crate::clock::now_utc();
        let future_start = now + Duration::hours(1);
        let future_end = future_start + Duration::minutes(30);
        core.events_by_bucket.insert(
            window.into(),
            vec![Event::new(
                future_start,
                Duration::minutes(30),
                serde_json::json!({"app": "Code"})
                    .as_object()
                    .unwrap()
                    .clone(),
            )],
        );
        core.buckets.get_mut(window).unwrap().metadata.start = Some(now - Duration::days(10));

        let before = crate::clock::now_utc();
        let end = natural_timeline_end(&core);
        assert!(
            end >= before && end <= crate::clock::now_utc(),
            "end should remain near now when bucket history predates the selected day: {end:?}"
        );

        core.buckets.get_mut(window).unwrap().metadata.start = None;
        assert_eq!(natural_timeline_end(&core), future_end);
    }
}
