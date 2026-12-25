use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::theme::{AwTheme, awtype as type_, rgb};
use aw_models::Event;
use chrono::{DateTime, Duration, Local, Utc};
use rune::{
    Color, Cursor, Cx, El, Icon, Latest, LiveText, TextEdit, Tx, col, el, hairline, icon, row,
    spacer, text, text_input,
};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::model::event_seconds;
use crate::pages::buckets::util;
use crate::pages::event_editor_datetime::{self, EditorDateTimeField};
use crate::shell::{page_card, section_title};
use crate::ui;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{alert, outline_button};

const BUCKET_ID: &str = "aw-stopwatch";

static QUESTION_CIRCLE_ICON: Icon = Icon::svg(
    "question-circle",
    r#"<svg viewBox="0 0 512 512"><path d="M504 256c0 137-111 248-248 248s-248-111-248-248c0-136.9 111-248 248-248s248 111.1 248 248zM262.7 90c-54.5 0-89.3 23-116.5 63.8-3.5 5.3-2.4 12.4 2.7 16.3l34.7 26.3c5.2 3.9 12.6 3 16.7-2.1 17.9-22.7 30.1-35.8 57.3-35.8 20.4 0 45.7 13.1 45.7 33 0 15-12.4 22.7-32.5 34-23.5 13.2-54.7 29.6-54.7 70.7v4c0 6.6 5.4 12 12 12h56c6.6 0 12-5.4 12-12v-1.3c0-28.5 83.2-29.6 83.2-106.7 0-58-60.2-102-116.5-102zM256 338c-25.4 0-46 20.6-46 46 0 25.4 20.6 46 46 46s46-20.6 46-46c0-25.4-20.6-46-46-46z" fill="currentColor"/></svg>"#,
);
static PLAY_ICON: Icon = Icon::svg(
    "play",
    r#"<svg viewBox="0 0 448 512"><path d="M424.4 214.7c31.5 18.5 31.4 64.1 0 82.6l-352 208c-31.7 18.8-72.4-3.8-72.4-41.3v-416.1c0-41.8 43.8-58.2 72.4-41.3z" fill="currentColor"/></svg>"#,
);
static STOP_ICON: Icon = Icon::svg(
    "stop",
    r#"<svg viewBox="0 0 448 512"><path d="M400 32c26.5 0 48 21.5 48 48v352c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h352z" fill="currentColor"/></svg>"#,
);
static EDIT_ICON: Icon = Icon::svg(
    "edit",
    r#"<svg viewBox="0 0 576 512"><path d="M402.6 83.2l90.2 90.2c3.8 3.8 3.8 10 0 13.8l-218.4 218.4-92.8 10.3c-12.4 1.4-22.9-9.1-21.5-21.5l10.3-92.8 218.4-218.4c3.8-3.8 10-3.8 13.8 0zM564.6 60.3c15.2 15.2 15.2 39.9 0 55.2l-35.4 35.4c-3.8 3.8-10 3.8-13.8 0l-90.2-90.2c-3.8-3.8-3.8-10 0-13.8l35.4-35.4c15.3-15.2 40-15.2 55.2 0zM384 346.2c0-3.2 1.3-6.2 3.5-8.5l40-40c7.6-7.5 20.5-2.2 20.5 8.5v157.8c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h285.8c10.7 0 16.1 12.9 8.5 20.5l-40 40c-2.3 2.2-5.3 3.5-8.5 3.5h-229.8v320h320v-101.8z" fill="currentColor"/></svg>"#,
);

/// Draft for the same EventEditor.vue surface used by upstream stopwatch
/// entries. Values keep their original JSON type so editing does not turn
/// numbers/bools into strings.
#[derive(Clone)]
pub struct StopwatchEdit {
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

impl Default for StopwatchEdit {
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

impl event_editor_datetime::EditorDateTimeDraft for StopwatchEdit {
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

/// One row's ticking time text, upstream StopwatchEntry's `now` prop in
/// miniature: the timestamp and fixed duration the text derives from, plus
/// the `LiveText` a page-owned once-a-second thread keeps current. Rows bind
/// the `LiveText` with `El::live_text_reflow`, so the repaint path is Rune's
/// own live-value invalidation and needs no central timer wiring.
pub struct TickEntry {
    pub timestamp: DateTime<Utc>,
    pub running: bool,
    pub duration_secs: f64,
    pub locale: String,
    pub live: LiveText,
}

pub(crate) type StopwatchEvents = (Vec<Event>, bool, bool);
pub(crate) type StopwatchEventsAnswer = (usize, usize, bool, Result<StopwatchEvents, String>);
#[derive(Clone)]
pub(crate) enum StopwatchMutationSuccess {
    Save(Event),
    Delete(i64),
}

type StopwatchMutationAnswer = (bool, Result<StopwatchMutationSuccess, String>);
#[derive(Clone)]
pub(crate) enum StopwatchActionSuccess {
    Started,
    Stopped(Event),
}

type StopwatchActionAnswer = Result<StopwatchActionSuccess, String>;
type StopwatchPrefetchAnswer = (u64, Vec<(i64, Result<Option<Event>, String>)>);

pub struct State {
    pub label: TextEdit,
    events: RefCell<Vec<Event>>,
    event_cache: RefCell<HashMap<i64, Event>>,
    prefetch_pending: RefCell<HashSet<i64>>,
    pub event_prefetch_loader: Latest<StopwatchPrefetchAnswer>,
    prefetch_serial: Cell<u64>,
    error: RefCell<String>,
    loaded: Cell<bool>,
    loading: Cell<bool>,
    pub running_limit: Cell<usize>,
    pub history_limit: Cell<usize>,
    pub requested_running_limit: Cell<usize>,
    pub requested_history_limit: Cell<usize>,
    pub refreshing: Cell<bool>,
    pub events_loader: Latest<StopwatchEventsAnswer>,
    pub action_loader: Latest<StopwatchActionAnswer>,
    bucket_ready: Cell<bool>,
    pub has_more_running: Cell<bool>,
    pub has_more_history: Cell<bool>,
    pub edit: Option<StopwatchEdit>,
    pub edit_loading: bool,
    pub edit_loading_id: Option<i64>,
    pub edit_load_loader: Latest<(i64, Result<Option<Event>, String>)>,
    pub edit_busy: bool,
    pub edit_busy_backup: Option<StopwatchEdit>,
    pub edit_mutation_loader: Latest<StopwatchMutationAnswer>,
    pub(crate) edit_datetime_picker: Option<event_editor_datetime::EditorDateTimePickerState>,
    tick_entries: Arc<Mutex<BTreeMap<i64, TickEntry>>>,
    tick_thread_started: Cell<bool>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            label: TextEdit::default(),
            events: RefCell::new(Vec::new()),
            event_cache: RefCell::new(HashMap::new()),
            prefetch_pending: RefCell::new(HashSet::new()),
            event_prefetch_loader: Latest::default(),
            prefetch_serial: Cell::new(0),
            error: RefCell::new(String::new()),
            loaded: Cell::new(false),
            loading: Cell::new(true),
            running_limit: Cell::new(100),
            history_limit: Cell::new(100),
            requested_running_limit: Cell::new(100),
            requested_history_limit: Cell::new(100),
            refreshing: Cell::new(false),
            events_loader: Latest::default(),
            action_loader: Latest::default(),
            bucket_ready: Cell::new(false),
            has_more_running: Cell::new(false),
            has_more_history: Cell::new(false),
            edit: None,
            edit_loading: false,
            edit_loading_id: None,
            edit_load_loader: Latest::default(),
            edit_busy: false,
            edit_busy_backup: None,
            edit_mutation_loader: Latest::default(),
            edit_datetime_picker: None,
            tick_entries: Arc::new(Mutex::new(BTreeMap::new())),
            tick_thread_started: Cell::new(false),
        }
    }
}

fn ensure_bucket(server_url: &str) -> Result<(), String> {
    let client = client_for(server_url)?;
    // aw-client-js ensureBucket treats only 304 Not Modified as success: the
    // bucket already exists. Network and other server failures still reject.
    match client.create_bucket_simple(BUCKET_ID, "general.stopwatch") {
        Ok(()) => Ok(()),
        Err(err) if err.status() == Some(reqwest::StatusCode::NOT_MODIFIED) => Ok(()),
        Err(err) => Err(err.to_string()),
    }
}

fn parse_event_list(value: serde_json::Value) -> Result<Vec<Event>, String> {
    serde_json::from_value(value).map_err(|err| format!("invalid stopwatch query events: {err}"))
}

/// Upstream Stopwatch.vue's filtered sentinel query: running timers and
/// history are limited independently, with one extra row in each list solely
/// to determine whether its "Show more" button should render.
fn query_events(
    server_url: &str,
    running_limit: usize,
    history_limit: usize,
) -> Result<(Vec<Event>, bool, bool), String> {
    let client = client_for(server_url)?;
    let query = format!(
        "events = query_bucket({});\nRETURN = {{\n  \"running\": limit_events(filter_keyvals(events, \"running\", [true]), {}),\n  \"history\": limit_events(exclude_keyvals(events, \"running\", [true]), {})\n}};",
        serde_json::to_string(BUCKET_ID).unwrap_or_else(|_| "\"aw-stopwatch\"".into()),
        running_limit + 1,
        history_limit + 1,
    );
    let start = chrono::DateTime::parse_from_rfc3339("1677-09-22T00:00:00Z")
        .map_err(|err| err.to_string())?
        .with_timezone(&Utc);
    let end = chrono::DateTime::parse_from_rfc3339("2262-04-11T00:00:00Z")
        .map_err(|err| err.to_string())?
        .with_timezone(&Utc);
    let mut results = client
        .query(&query, vec![(start, end)])
        .map_err(|err| err.to_string())?;
    let first = results.pop().unwrap_or(serde_json::Value::Null);
    let running_all = parse_event_list(
        first
            .get("running")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([])),
    )?;
    let history_all = parse_event_list(
        first
            .get("history")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([])),
    )?;
    let has_more_running = running_all.len() > running_limit;
    let has_more_history = history_all.len() > history_limit;
    let mut events = running_all
        .into_iter()
        .take(running_limit)
        .collect::<Vec<_>>();
    events.extend(history_all.into_iter().take(history_limit));
    Ok((events, has_more_running, has_more_history))
}

fn next_running_page_limits(state: &State) -> (usize, usize) {
    (state.running_limit.get() + 100, state.history_limit.get())
}

fn next_history_page_limits(state: &State) -> (usize, usize) {
    (state.running_limit.get(), state.history_limit.get() + 100)
}

fn request_events(s: &mut AppState, running_limit: usize, history_limit: usize) {
    let state = &mut s.pages.stopwatch;
    state.refreshing.set(true);
    state.error.borrow_mut().clear();
    let ensure_bucket_once = !state.bucket_ready.get();
    state.events_loader.request(
        (
            s.server_url.clone(),
            running_limit,
            history_limit,
            ensure_bucket_once,
        ),
        |(server_url, running_limit, history_limit, ensure_bucket_once)| {
            let ensure_result = if ensure_bucket_once {
                ensure_bucket(&server_url)
            } else {
                Ok(())
            };
            let bucket_ready = ensure_result.is_ok();
            let result =
                ensure_result.and_then(|_| query_events(&server_url, running_limit, history_limit));
            (running_limit, history_limit, bucket_ready, result)
        },
    );
}

pub(crate) fn request_events_at_requested_limits(s: &mut AppState) {
    let running_limit = s.pages.stopwatch.requested_running_limit.get();
    let history_limit = s.pages.stopwatch.requested_history_limit.get();
    request_events(s, running_limit, history_limit);
}

pub(crate) fn ensure_events_loading(s: &mut AppState) {
    if s.pages.stopwatch.loaded.get()
        || s.pages.stopwatch.events_loader.is_busy()
        || !s.pages.stopwatch.loading.get()
    {
        return;
    }
    request_events_at_requested_limits(s);
}

/// Start/stop mutations upstream are independent promises. Their pending time
/// is not the `getEvents` refreshing state and their rejection is not rendered
/// as the page's load error.
pub(crate) fn request_start_action(s: &mut AppState, label: String) {
    s.pages.stopwatch.action_loader.request(
        (s.server_url.clone(), label),
        |(server_url, label)| {
            start_timer(&server_url, label).map(|_| StopwatchActionSuccess::Started)
        },
    );
}

pub(crate) fn request_stop_action(s: &mut AppState, event: Event) {
    let mut stopped = event.clone();
    stopped
        .data
        .insert("running".into(), serde_json::Value::Bool(false));
    stopped.duration = Utc::now() - event.timestamp;
    s.pages.stopwatch.action_loader.request(
        (s.server_url.clone(), stopped),
        |(server_url, stopped)| {
            client_for(&server_url)
                .and_then(|client| {
                    client
                        .insert_event(BUCKET_ID, &stopped)
                        .map_err(|err| err.to_string())
                })
                .map(|_| StopwatchActionSuccess::Stopped(stopped))
        },
    );
}

/// StopwatchEntry emits the confirmed stopped event before the parent's
/// follow-up `getEvents`, so the visible row changes immediately.
pub(crate) fn apply_action_success(state: &State, success: StopwatchActionSuccess) {
    if let StopwatchActionSuccess::Stopped(event) = success {
        state
            .event_cache
            .borrow_mut()
            .remove(&event.id.unwrap_or(0));
        if let Some(existing) = state
            .events
            .borrow_mut()
            .iter_mut()
            .find(|existing| existing.id == event.id)
        {
            *existing = event;
        }
    }
}

pub(crate) fn apply_events_answer(state: &State, answer: StopwatchEventsAnswer) -> bool {
    let (running_limit, history_limit, bucket_ready, result) = answer;
    if bucket_ready {
        state.bucket_ready.set(true);
    }
    let success = result.is_ok();
    match result {
        Ok((events, has_more_running, has_more_history)) => {
            state.event_cache.borrow_mut().clear();
            *state.events.borrow_mut() = events;
            state.running_limit.set(running_limit);
            state.history_limit.set(history_limit);
            state.has_more_running.set(has_more_running);
            state.has_more_history.set(has_more_history);
            state.error.borrow_mut().clear();
        }
        Err(_) => {
            *state.error.borrow_mut() = "Unable to load stopwatch timers. Please retry.".into();
        }
    }
    state.loading.set(false);
    state.loaded.set(true);
    state.refreshing.set(false);
    success
}

/// Mirror the parent Stopwatch.vue handlers: a successful editor mutation is
/// reflected in the visible rows immediately, before the follow-up refresh.
pub(crate) fn apply_mutation_success(state: &State, success: StopwatchMutationSuccess) {
    match success {
        StopwatchMutationSuccess::Save(event) => {
            state
                .event_cache
                .borrow_mut()
                .remove(&event.id.unwrap_or(0));
            if let Some(existing) = state
                .events
                .borrow_mut()
                .iter_mut()
                .find(|existing| existing.id == event.id)
            {
                *existing = event;
            }
        }
        StopwatchMutationSuccess::Delete(event_id) => {
            state.event_cache.borrow_mut().remove(&event_id);
            state
                .events
                .borrow_mut()
                .retain(|event| event.id != Some(event_id));
        }
    }
}

fn parallel_chunks_ordered<T, R>(
    items: Vec<T>,
    chunk_size: usize,
    map: impl Fn(T) -> R + Sync,
) -> Vec<R>
where
    T: Send,
    R: Send,
{
    let map = &map;
    let mut chunks: Vec<Vec<T>> = Vec::new();
    for item in items {
        if chunks.last().is_none_or(|chunk| chunk.len() == chunk_size) {
            chunks.push(Vec::new());
        }
        chunks.last_mut().expect("chunk").push(item);
    }

    let mut output = Vec::new();
    for chunk in chunks {
        std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for (index, item) in chunk.into_iter().enumerate() {
                handles.push((index, scope.spawn(move || map(item))));
            }
            let mut mapped = handles
                .into_iter()
                .map(|(index, handle)| (index, handle.join().expect("prefetch worker panicked")))
                .collect::<Vec<_>>();
            mapped.sort_by_key(|(index, _)| *index);
            output.extend(mapped.into_iter().map(|(_, value)| value));
        });
    }
    output
}

/// Upstream mounts one EventEditor per visible row, so every row starts an
/// authoritative event fetch before its edit button is pressed. Acta keeps the
/// successful results in a small latest-only cache and uses it to open the
/// modal in the same ready state upstream has once those hidden loads finish.
pub(crate) fn prefetch_event_drafts(s: &mut AppState) {
    let state = &mut s.pages.stopwatch;
    let ids = state
        .events
        .borrow()
        .iter()
        .filter_map(|event| event.id)
        .collect::<Vec<_>>();
    state.prefetch_serial.set(state.prefetch_serial.get() + 1);
    let serial = state.prefetch_serial.get();
    if ids.is_empty() {
        state.prefetch_pending.borrow_mut().clear();
        state.event_prefetch_loader.cancel();
        return;
    }
    {
        let mut pending = state.prefetch_pending.borrow_mut();
        pending.clear();
        pending.extend(ids.iter().copied());
    }
    state.event_prefetch_loader.request(
        (s.server_url.clone(), ids, serial),
        |(server_url, ids, serial)| {
            // Chromium's per-origin connection cap is six. The upstream page
            // issues one request per mounted row editor concurrently rather
            // than serially walking the list, while preserving row order here.
            let answers = parallel_chunks_ordered(ids, 6, |event_id| {
                (event_id, util::get_event(&server_url, BUCKET_ID, event_id))
            });
            (serial, answers)
        },
    )
}

pub(crate) fn edit_draft_from_load(
    event_id: i64,
    result: Result<Option<Event>, String>,
) -> StopwatchEdit {
    match result {
        Ok(Some(event)) => draft_from_event(&event),
        Ok(None) => StopwatchEdit {
            event_id,
            start: TextEdit::default(),
            end: TextEdit::default(),
            data_fields: Vec::new(),
            error: Some("Failed to load event: event no longer exists".into()),
            ready: false,
            ..Default::default()
        },
        Err(error) => StopwatchEdit {
            event_id,
            start: TextEdit::default(),
            end: TextEdit::default(),
            data_fields: Vec::new(),
            error: Some(error),
            ready: false,
            ..Default::default()
        },
    }
}

pub(crate) fn apply_prefetch_answer(state: &mut State, answer: StopwatchPrefetchAnswer) {
    let (serial, answers) = answer;
    if serial != state.prefetch_serial.get() {
        return;
    }
    let mut waiting_result = None;
    {
        let mut pending = state.prefetch_pending.borrow_mut();
        let mut cache = state.event_cache.borrow_mut();
        for (event_id, result) in answers {
            pending.remove(&event_id);
            if state.edit_loading && state.edit_loading_id == Some(event_id) {
                waiting_result = Some((event_id, result));
                continue;
            }
            if let Ok(Some(event)) = result {
                cache.insert(event_id, event);
            }
        }
    }
    if let Some((event_id, result)) = waiting_result {
        if let Ok(Some(event)) = &result {
            state
                .event_cache
                .borrow_mut()
                .insert(event_id, event.clone());
        }
        state.edit_loading = false;
        state.edit_loading_id = None;
        state.edit = Some(edit_draft_from_load(event_id, result));
    }
}

fn start_from_input(s: &mut AppState) {
    let label = s.pages.stopwatch.label.text.clone();
    // Upstream keeps the label in the input after starting, so a quick edit
    // of the text can seed the next timer.
    request_start_action(s, label);
}

fn start_timer(server_url: &str, label: String) -> Result<(), String> {
    let data = json!({ "running": true, "label": label })
        .as_object()
        .cloned()
        .unwrap_or_default();
    let event = Event::new(Utc::now(), chrono::Duration::zero(), data);
    client_for(server_url)?
        .heartbeat(BUCKET_ID, &event, 1.0)
        .map_err(|err| err.to_string())
}

fn is_running(event: &Event) -> bool {
    event
        .data
        .get("running")
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn label_of(event: &Event, locale: &str) -> String {
    event
        .data
        .get("label")
        .and_then(|value| value.as_str())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| crate::i18n::tr(locale, "ui.stopwatchEntry.noLabel"))
        .to_string()
}

/// The time portion of a row, upstream StopwatchEntry's two branches:
/// running timers read "Running for {duration} (Started {HH:MM})" with the
/// duration measured against the ticking now, stopped ones read
/// "Started {friendlytime} ({duration})" with their stored duration.
fn time_text(
    locale: &str,
    running: bool,
    timestamp: DateTime<Utc>,
    duration_secs: f64,
    now: DateTime<Utc>,
) -> String {
    if running {
        let duration = (now - timestamp).num_milliseconds() as f64 / 1000.0;
        let started = timestamp.with_timezone(&Local);
        format!(
            "{} {} ({} {})",
            crate::i18n::tr(locale, "ui.stopwatchEntry.runningFor"),
            util::friendly_duration(duration, locale),
            crate::i18n::tr(locale, "ui.stopwatchEntry.started"),
            started.format("%H:%M")
        )
    } else {
        format!(
            "{} {} ({})",
            crate::i18n::tr(locale, "ui.stopwatchEntry.started"),
            util::friendly_time(timestamp),
            util::friendly_duration(duration_secs, locale)
        )
    }
}

fn lock_ticks(
    map: &Arc<Mutex<BTreeMap<i64, TickEntry>>>,
) -> MutexGuard<'_, BTreeMap<i64, TickEntry>> {
    map.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One pass of upstream's `setInterval(() => (this.now = moment()), 1000)`:
/// rewrite every entry's text from the current time. `LiveText::set` is a
/// no-op when the text is unchanged, so stopped rows cost nothing most
/// seconds and only running rows repaint once a second.
fn tick_once(map: &Arc<Mutex<BTreeMap<i64, TickEntry>>>) {
    let now = Utc::now();
    let entries = lock_ticks(map);
    for entry in entries.values() {
        let text = time_text(
            &entry.locale,
            entry.running,
            entry.timestamp,
            entry.duration_secs,
            now,
        );
        entry.live.set(text);
    }
}

/// Keeps the shared tick entries in lockstep with the loaded event list:
/// entries appear for new rows, refresh their timestamp/duration in place
/// (so an edit shifts the ticking text), and vanish with their events.
/// Running or stopped, every row ticks, because upstream re-renders every
/// entry on each `now` tick and `friendlytime` ages with the clock too.
fn sync_ticks(state: &State, events: &[Event], locale: &str) {
    let now = Utc::now();
    let mut entries = lock_ticks(&state.tick_entries);
    let current = events
        .iter()
        .filter_map(|event| event.id)
        .collect::<std::collections::BTreeSet<_>>();
    entries.retain(|id, _| current.contains(id));
    for event in events {
        let Some(id) = event.id else { continue };
        let running = is_running(event);
        let duration_secs = event_seconds(event);
        match entries.entry(id) {
            std::collections::btree_map::Entry::Occupied(mut occupied) => {
                let entry = occupied.get_mut();
                entry.timestamp = event.timestamp;
                entry.running = running;
                entry.duration_secs = duration_secs;
                entry.locale.clear();
                entry.locale.push_str(locale);
            }
            std::collections::btree_map::Entry::Vacant(vacant) => {
                let live = LiveText::new(time_text(
                    locale,
                    running,
                    event.timestamp,
                    duration_secs,
                    now,
                ));
                vacant.insert(TickEntry {
                    timestamp: event.timestamp,
                    running,
                    duration_secs,
                    locale: locale.to_string(),
                    live,
                });
            }
        }
    }
}

/// Starts the page-owned clock thread on first use. It only ever touches the
/// shared tick entries, never app state, so no central shell/poll wiring is
/// needed: `LiveText` invalidation drives the once-a-second repaints.
fn ensure_tick_thread(state: &State) {
    if state.tick_thread_started.replace(true) {
        return;
    }
    let entries = Arc::clone(&state.tick_entries);
    std::thread::Builder::new()
        .name("aw-stopwatch-clock".into())
        .spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                tick_once(&entries);
            }
        })
        .expect("spawn stopwatch clock thread");
}

pub(crate) fn draft_from_event(event: &Event) -> StopwatchEdit {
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
    // Upstream EventEditor exposes start/end through `moment(...).format()`:
    // local wall time with the zone offset, not the UTC instant.
    let start = event.timestamp.with_timezone(&Local).to_rfc3339();
    let end = (event.timestamp + event.duration)
        .with_timezone(&Local)
        .to_rfc3339();
    StopwatchEdit {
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

fn parse_dt(text: &str) -> Result<chrono::DateTime<Utc>, String> {
    chrono::DateTime::parse_from_rfc3339(text.trim())
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|err| format!("Invalid datetime \"{text}\": {err}"))
}

fn build_event(draft: &StopwatchEdit) -> Result<Event, String> {
    let start_dirty = draft.start_committed || draft.start.text != draft.initial_start;
    let end_dirty = draft.end_committed || draft.end.text != draft.initial_end;
    let start = if start_dirty {
        parse_dt(&draft.start.text)?
    } else {
        draft.authoritative_timestamp
    };
    let end = if start_dirty || end_dirty {
        parse_dt(&draft.end.text)?
    } else {
        // Preserve the authoritative hidden end state when neither endpoint's
        // Vue setter ran; this value is only used by the conditional below.
        draft.authoritative_timestamp + draft.authoritative_duration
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
        duration: if start_dirty || end_dirty {
            crate::pages::event_editor::moment_diff_seconds(start, end)
        } else {
            draft.authoritative_duration
        },
        data,
    })
}

fn load_event_draft(s: &mut AppState, event_id: i64) {
    let state = &mut s.pages.stopwatch;
    state.edit = None;
    state.edit_datetime_picker = None;
    if let Some(event) = state.event_cache.borrow().get(&event_id).cloned() {
        state.edit_load_loader.cancel();
        state.edit_loading = false;
        state.edit_loading_id = None;
        state.edit = Some(draft_from_event(&event));
        return;
    }
    state.edit_loading = true;
    state.edit_loading_id = Some(event_id);
    if state.prefetch_pending.borrow().contains(&event_id) {
        state.edit_load_loader.cancel();
        return;
    }
    state.edit_load_loader.request(
        (s.server_url.clone(), event_id),
        |(server_url, event_id)| (event_id, util::get_event(&server_url, BUCKET_ID, event_id)),
    );
}

#[derive(Clone)]
enum StopwatchEditMutation {
    Save(Event),
    Delete(i64),
}

/// EventEditor mutations are asynchronous upstream: the draft remains visible
/// and inert while the request is pending, closes only after success, and is
/// restored with its error after failure. The worker also performs the
/// follow-up list refresh off the UI thread, but mutation success is kept
/// independent from refresh failure just as it is in the browser.
fn start_edit_mutation(
    s: &mut AppState,
    draft: StopwatchEdit,
    mutation: StopwatchEditMutation,
    is_save: bool,
) {
    let state = &mut s.pages.stopwatch;
    state.edit_busy = true;
    state.edit_datetime_picker = None;
    if let Some(edit) = state.edit.as_mut() {
        edit.error = None;
    }
    state.edit_busy_backup = Some(draft);
    state.edit_mutation_loader.request(
        (s.server_url.clone(), mutation, is_save),
        |(server_url, mutation, is_save)| {
            let mutation_result = match mutation {
                StopwatchEditMutation::Save(event) => {
                    util::save_event(&server_url, BUCKET_ID, &event)
                        .map(|_| StopwatchMutationSuccess::Save(event))
                }
                StopwatchEditMutation::Delete(event_id) => {
                    util::delete_event(&server_url, BUCKET_ID, event_id)
                        .map(|_| StopwatchMutationSuccess::Delete(event_id))
                }
            };
            (is_save, mutation_result)
        },
    );
}

fn large_label_input(edit: &TextEdit, placeholder: &'static str, t: AwTheme) -> El {
    text_input(edit, rune::tok::TextStyle::new(16.0, 400.0).lh(24.0))
        .color(t.text)
        .key("stopwatch-label-input")
        .role("textbox")
        .label(placeholder)
        .placeholder(placeholder, t.text_muted)
        .single_line()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(44.0)
        .px(12.0)
        .py(8.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .radius(ui::RADIUS_CONTROL)
        .focus_ring(2.0, 2.0, t.primary)
        .on_edit(|s: &mut AppState| &mut s.pages.stopwatch.label)
}

fn large_start_button(label: impl Into<String>, fill: Color, t: AwTheme) -> El {
    let label = label.into();
    let _ = fill;
    el().key("stopwatch-start")
        .role("button")
        .label(label.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(44.0)
        .px(14.0)
        .center()
        .radius(ui::RADIUS_CONTROL)
        .fill(t.primary)
        .hover_fill(t.primary.alpha(0.9))
        .press_fill(t.primary.alpha(0.82))
        .border(1.0, t.primary)
        .focus_ring(2.0, 2.0, t.primary)
        .border_layout()
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(icon(&PLAY_ICON, 13.0).color(t.on_selection))
                .child(
                    text(label)
                        .font(type_::control())
                        .color(t.on_selection),
                ),
        )
        .focus_on_press()
        .press_on_return()
        .on_press(|s: &mut AppState, _tx: &mut Tx| start_from_input(s))
}

fn small_outline_icon_button(
    key: String,
    label: String,
    glyph: &'static Icon,
    color: Color,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(8.0)
        .center()
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .border(1.0, t.border)
        .focus_ring(2.0, 2.0, t.primary)
        .border_layout()
        .child(
            row()
                .center_y()
                .gap(5.0)
                .child(icon(glyph, 12.0).color(t.text_muted))
                .child(text(label).font(type_::tab()).color(t.text_muted)),
        )
        .focus_on_press()
        .press_on_return()
        .on_press(on_press)
}

fn timer_row(
    event: Event,
    now: chrono::DateTime<Utc>,
    live: Option<LiveText>,
    locale: &str,
    t: AwTheme,
) -> El {
    let running = is_running(&event);
    let duration = if running {
        (now - event.timestamp).num_milliseconds() as f64 / 1000.0
    } else {
        event_seconds(&event)
    };
    let time_text_value = time_text(locale, running, event.timestamp, duration, now);
    let label = label_of(&event, locale);
    let event_for_stop = event.clone();
    let event_for_restart = event.clone();
    let event_id = event.id.unwrap_or(0);
    // Upstream StopwatchEntry is one flex line: bold label, a muted "|"
    // separator, the time sentence, then the action buttons flush right.
    let mut time_el = text(time_text_value).font(type_::body()).color(t.text);
    if let Some(live) = live {
        time_el = time_el.live_text_reflow(&live);
    }
    let action_button = if running {
        small_outline_icon_button(
            format!("stop-{event_id}"),
            crate::i18n::tr(locale, "ui.stopwatchEntry.stop").to_string(),
            &STOP_ICON,
            t.primary,
            t,
            move |s: &mut AppState, _tx: &mut Tx| {
                request_stop_action(s, event_for_stop.clone());
            },
        )
    } else {
        small_outline_icon_button(
            format!("restart-{event_id}"),
            crate::i18n::tr(locale, "ui.stopwatchEntry.startNew").to_string(),
            &PLAY_ICON,
            t.primary,
            t,
            move |s: &mut AppState, _tx: &mut Tx| {
                // Upstream passes `e.data.label` raw: an unlabeled timer
                // restarts with an empty label, not the "No label" display
                // fallback.
                let label = event_for_restart
                    .data
                    .get("label")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                request_start_action(s, label);
            },
        )
    };
    row()
        .key(format!("stopwatch-event-{event_id}"))
        .w_full()
        .center_y()
        .py(8.0)
        .px(8.0)
        .hover_fill(t.surface_muted)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center_y()
                .mr(8.0)
                .child(
                    text(label)
                        .font(type_::strong())
                        .color(t.text)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(text(" | ").font(type_::body()).color(t.quiet))
                .child(time_el.shrink().min_w(0.0).truncate()),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(action_button)
                .child(small_outline_icon_button(
                    format!("edit-{event_id}"),
                    crate::i18n::tr(locale, "ui.stopwatchEntry.edit").to_string(),
                    &EDIT_ICON,
                    rgb(52, 58, 64),
                    t,
                    move |s: &mut AppState, _tx: &mut Tx| load_event_draft(s, event_id),
                )),
        )
}

fn sw_meta_row(label: &'static str, value: impl Into<String>, mono: bool, t: AwTheme) -> El {
    row()
        .w_full()
        .center_y()
        .py(2.0)
        .child(
            text(label)
                .font(rune::tok::TextStyle {
                    weight: 700.0,
                    ..type_::body()
                })
                .color(t.text)
                .w(110.0),
        )
        .child(
            text(value.into())
                .font(if mono {
                    type_::body().mono()
                } else {
                    type_::body()
                })
                .color(t.text),
        )
}

fn sw_data_editor(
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
            .key(format!("stopwatch-edit-data-{key}"))
            .role("checkbox")
            .label(format!("{key} value"))
            .focusable(!busy)
            .disabled(busy)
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
                    if let Some(draft) = s.pages.stopwatch.edit.as_mut()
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
    if !matches!(
        original,
        serde_json::Value::String(_) | serde_json::Value::Number(_)
    ) {
        return crate::pages::event_editor::unsupported_value_input(
            "stopwatch-edit",
            key,
            231.0,
            t,
        );
    }
    crate::pages::event_editor::scalar_value_input(
        "stopwatch-edit",
        key,
        value_edit,
        231.0,
        matches!(original, serde_json::Value::Number(_)),
        busy,
        t,
        move |s: &mut AppState| {
            &mut s
                .pages
                .stopwatch
                .edit
                .as_mut()
                .expect("stopwatch edit draft")
                .data_fields[field_index]
                .1
        },
    )
}

fn editor_datetime_action(s: &mut AppState, action: event_editor_datetime::EditorDateTimeAction) {
    let busy = s.pages.stopwatch.edit_busy;
    event_editor_datetime::apply_action(
        s.pages.stopwatch.edit.as_mut(),
        &mut s.pages.stopwatch.edit_datetime_picker,
        busy,
        action,
    );
}

/// Full EventEditor.vue equivalent for stopwatch entries: timestamps, computed
/// duration, typed data fields, delete/cancel/save, and error persistence.
fn editor_modal(
    draft: &StopwatchEdit,
    busy: bool,
    picker: Option<event_editor_datetime::EditorDateTimePickerState>,
    locale: &str,
    t: AwTheme,
) -> El {
    let mut rows = col().px(16.0).py(12.0).gap(4.0);
    if let Some(err) = &draft.error {
        let mut alert = row()
            .w_full()
            .center_y()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(4.0)
            .fill(rgb(248, 215, 218))
            .border(1.0, rgb(245, 194, 199))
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
                "stopwatch-event-refresh",
                crate::i18n::tr(locale, "activity.refresh"),
                !busy,
                |s, _tx| {
                    let Some(event_id) =
                        s.pages.stopwatch.edit.as_ref().map(|draft| draft.event_id)
                    else {
                        return;
                    };
                    load_event_draft(s, event_id);
                },
            ));
        }
        rows = rows.child(alert);
    }
    if draft.ready {
        rows = rows.child(sw_meta_row(
            crate::i18n::tr(locale, "ui.eventEditor.bucket"),
            BUCKET_ID,
            true,
            t,
        ));
        rows = rows.child(sw_meta_row("ID", draft.event_id.to_string(), false, t));
        rows = rows.child(event_editor_datetime::datetime_input_row(
            "stopwatch-edit",
            crate::i18n::tr(locale, "ui.eventEditor.start"),
            EditorDateTimeField::Start,
            &draft.start,
            busy,
            t,
            editor_datetime_action,
        ));
        rows = rows.child(event_editor_datetime::datetime_input_row(
            "stopwatch-edit",
            crate::i18n::tr(locale, "ui.eventEditor.end"),
            EditorDateTimeField::End,
            &draft.end,
            busy,
            t,
            editor_datetime_action,
        ));
        let duration_text = match (parse_dt(&draft.start.text), parse_dt(&draft.end.text)) {
            (Ok(start), Ok(end)) => util::friendly_duration(
                crate::pages::event_editor::moment_diff_seconds(start, end).num_seconds() as f64,
                locale,
            ),
            _ => "?".into(),
        };
        rows = rows.child(sw_meta_row(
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
                        crate::pages::event_editor::key_input("stopwatch-edit", key, 231.0, t),
                    ))
                    .child(if original.is_boolean() {
                        crate::pages::event_editor::data_checkbox_cell(sw_data_editor(
                            field_index,
                            key,
                            value_edit,
                            original,
                            busy,
                            t,
                        ))
                    } else {
                        crate::pages::event_editor::data_input_cell(sw_data_editor(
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

    let buttons = row()
        .w_full()
        .justify_between()
        .px(16.0)
        .py(12.0)
        .child(crate::pages::event_editor::editor_button(
            "stopwatch-event-delete",
            crate::i18n::tr(locale, "common.delete"),
            &crate::pages::event_editor::TRASH_ICON,
            t.danger,
            rgb(200, 35, 51),
            !busy,
            |s, _tx| {
                if s.pages.stopwatch.edit_busy {
                    return;
                }
                let Some(draft) = s.pages.stopwatch.edit.clone() else {
                    return;
                };
                if !draft.ready {
                    return;
                }
                start_edit_mutation(
                    s,
                    draft.clone(),
                    StopwatchEditMutation::Delete(draft.event_id),
                    false,
                );
            },
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    crate::pages::event_editor::editor_button(
                        "stopwatch-event-cancel",
                        crate::i18n::tr(locale, "common.cancel"),
                        &crate::pages::event_editor::TIMES_ICON,
                        t.text_muted,
                        rgb(90, 98, 104),
                        !busy,
                        |s, _tx| {
                            if s.pages.stopwatch.edit_busy {
                                return;
                            }
                            s.pages.stopwatch.edit = None;
                            s.pages.stopwatch.edit_datetime_picker = None;
                        },
                    )
                    .autofocus(),
                )
                .child(crate::pages::event_editor::editor_button(
                    "stopwatch-event-save",
                    crate::i18n::tr(locale, "common.save"),
                    &crate::pages::event_editor::SAVE_ICON,
                    t.primary,
                    rgb(0, 105, 217),
                    !busy,
                    |s, _tx| {
                        if s.pages.stopwatch.edit_busy {
                            return;
                        }
                        let Some(draft) = s.pages.stopwatch.edit.clone() else {
                            return;
                        };
                        if !draft.ready {
                            return;
                        }
                        match build_event(&draft) {
                            Ok(event) => {
                                start_edit_mutation(
                                    s,
                                    draft,
                                    StopwatchEditMutation::Save(event),
                                    true,
                                );
                            }
                            Err(err) => {
                                let mut failed = draft;
                                failed.error = Some(err);
                                s.pages.stopwatch.edit = Some(failed);
                            }
                        }
                    },
                )),
        );

    let close = (!busy).then(|| {
        event_editor_datetime::modal_close_button(
            "stopwatch-editor-close",
            t,
            |s: &mut AppState, _tx: &mut Tx| {
                if !s.pages.stopwatch.edit_busy {
                    s.pages.stopwatch.edit = None;
                    s.pages.stopwatch.edit_datetime_picker = None;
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
    let mut dialog = col()
        .key("stopwatch-editor-dialog")
        .modal(true, |s: &mut AppState| {
            if !s.pages.stopwatch.edit_busy {
                s.pages.stopwatch.edit = None;
                s.pages.stopwatch.edit_datetime_picker = None;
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
            .child(hairline(t.border_light).w_full())
            .child(buttons);
    }

    let mut scrim = el()
        .key("stopwatch-editor-scrim")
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
            "stopwatch-edit",
            picker,
            false,
            editor_datetime_action,
        ));
    }
    scrim
}

fn live_for(state: &State, event_id: Option<i64>) -> Option<LiveText> {
    let id = event_id?;
    lock_ticks(&state.tick_entries)
        .get(&id)
        .map(|entry| entry.live.clone())
}

fn cancel_edit_loading(s: &mut AppState) {
    s.pages.stopwatch.edit_load_loader.cancel();
    s.pages.stopwatch.edit_loading = false;
    s.pages.stopwatch.edit_loading_id = None;
}

fn cancel_edit_loading_tx(s: &mut AppState, _tx: &mut Tx) {
    cancel_edit_loading(s);
}

/// Window-level Stopwatch event editor overlay.
pub fn modal_overlay(s: &AppState, t: AwTheme) -> Option<El> {
    let locale = crate::effective_locale(s);
    let state = &s.pages.stopwatch;
    if let Some(draft) = state.edit.as_ref() {
        return Some(editor_modal(
            draft,
            state.edit_busy,
            state.edit_datetime_picker,
            &locale,
            t,
        ));
    }
    if !state.edit_loading {
        return None;
    }
    Some(crate::pages::event_editor::loading_modal(
        "stopwatch-editor-loading-scrim",
        "stopwatch-editor-loading-dialog",
        "stopwatch-editor-loading-close",
        &locale,
        t,
        cancel_edit_loading,
        cancel_edit_loading_tx,
    ))
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.stopwatch;
    let events = state.events.borrow();
    sync_ticks(state, &events, &locale);
    ensure_tick_thread(state);
    let running = events
        .iter()
        .filter(|event| is_running(event))
        .take(state.running_limit.get())
        .cloned()
        .collect::<Vec<_>>();
    let stopped = events
        .iter()
        .filter(|event| !is_running(event))
        .take(state.history_limit.get())
        .cloned()
        .collect::<Vec<_>>();
    let error = state.error.borrow().clone();
    let loading = state.loading.get();
    let refreshing = state.refreshing.get();
    drop(events);

    let label_input = large_label_input(
        &state.label,
        crate::i18n::tr(&locale, "stopwatch.placeholder"),
        t,
    )
    .on_submit(|s: &mut AppState, _tx: &mut Tx| start_from_input(s));

    let about = icon(&ui::icons::INFO, 16.0)
        .color(t.quiet)
        .role("button")
        .label(crate::i18n::tr(&locale, "stopwatch.aboutTitle"))
        .help(crate::i18n::tr(&locale, "stopwatch.aboutBody"))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .focus_ring(2.0, 2.0, t.primary);
    let mut page = page_card("page-stopwatch", t)
        .gap(0.0)
        .child(ui::page_header(
            crate::i18n::tr(&locale, "stopwatch.title"),
            None,
            about,
            t,
        ))
        .child(
            row()
                .w_full()
                .mt(14.0)
                .center_y()
                .gap(8.0)
                .child(label_input)
                .child(large_start_button(
                    crate::i18n::tr(&locale, "stopwatch.start"),
                    t.primary,
                    t,
                )),
        );

    if !error.is_empty() {
        page = page.child(alert("danger", error, t)).child(outline_button(
            "stopwatch-retry",
            "Retry",
            !refreshing,
            t,
            |s: &mut AppState, _tx| {
                request_events_at_requested_limits(s);
            },
        ));
    }
    if loading {
        page = page.child(
            text(crate::i18n::tr(&locale, "common.loading"))
                .font(type_::body())
                .color(t.text_muted),
        );
    } else {
        page = page.child(section_title(crate::i18n::tr(&locale, "stopwatch.running"), t).mt(20.0));
        if running.is_empty() {
            page = page.child(
                text(crate::i18n::tr(&locale, "stopwatch.noRunning"))
                    .font(type_::body())
                    .color(t.text_muted)
                    .mt(6.0),
            );
        } else {
            let now = Utc::now();
            for event in running {
                let live = live_for(state, event.id);
                page = page.child(timer_row(event, now, live, &locale, t));
            }
        }
        if state.has_more_running.get() {
            page = page.child(row().w_full().mt(10.0).child(outline_button(
                "stopwatch-show-more-running",
                "Show more running timers",
                !refreshing,
                t,
                |s: &mut AppState, _tx| {
                    let (running_limit, history_limit) =
                        next_running_page_limits(&s.pages.stopwatch);
                    s.pages.stopwatch.requested_running_limit.set(running_limit);
                    request_events(s, running_limit, history_limit);
                },
            )));
        }
        if !stopped.is_empty() {
            page = page.child(
                section_title(crate::i18n::tr(&locale, "stopwatch.history"), t)
                    .mt(18.0)
                    .mb(4.0),
            );
            let mut grouped: BTreeMap<String, Vec<Event>> = BTreeMap::new();
            let now = Utc::now();
            for event in stopped {
                grouped
                    .entry(
                        event
                            .timestamp
                            .with_timezone(&Local)
                            .format("%Y-%m-%d")
                            .to_string(),
                    )
                    .or_default()
                    .push(event);
            }
            for (date, day_events) in grouped.iter().rev() {
                page = page.child(text(date).font(type_::label()).color(t.quiet).mt(12.0).mb(4.0));
                for event in day_events {
                    let live = live_for(state, event.id);
                    page = page.child(timer_row(event.clone(), now, live, &locale, t));
                }
            }
            if state.has_more_history.get() {
                page = page.child(row().w_full().mt(10.0).child(outline_button(
                    "stopwatch-show-more-history",
                    "Show more history",
                    !refreshing,
                    t,
                    |s: &mut AppState, _tx| {
                        let (running_limit, history_limit) =
                            next_history_page_limits(&s.pages.stopwatch);
                        s.pages.stopwatch.requested_history_limit.set(history_limit);
                        request_events(s, running_limit, history_limit);
                    },
                )));
            }
        }
    }

    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Timelike};

    #[test]
    fn query_event_json_deserializes() {
        let events = parse_event_list(serde_json::json!([
            {
                "id": 12,
                "timestamp": "2024-01-01T12:00:00Z",
                "duration": 2.5,
                "data": {"running": true, "label": "focus"}
            }
        ]))
        .expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, Some(12));
        assert!(is_running(&events[0]));
        assert_eq!(label_of(&events[0], "en"), "focus");
    }

    fn running_event(id: i64, started: DateTime<Utc>) -> Event {
        let mut event = Event::new(
            started,
            chrono::Duration::zero(),
            json!({ "running": true, "label": "focus" })
                .as_object()
                .cloned()
                .unwrap_or_default(),
        );
        event.id = Some(id);
        event
    }

    fn stopped_event(id: i64, started: DateTime<Utc>, secs: i64) -> Event {
        let mut event = Event::new(
            started,
            chrono::Duration::seconds(secs),
            json!({ "running": false, "label": "focus" })
                .as_object()
                .cloned()
                .unwrap_or_default(),
        );
        event.id = Some(id);
        event
    }

    #[test]
    fn running_time_text_counts_up_from_timestamp() {
        let started = Utc::now() - chrono::Duration::seconds(75);
        let now = Utc::now();
        let text = time_text("en", true, started, 0.0, now);
        assert!(
            text.starts_with("Running for 1m 1"),
            "unexpected running text: {text}"
        );
        assert!(text.contains("(Started "), "missing start time: {text}");
    }

    #[test]
    fn stopped_time_text_uses_stored_duration() {
        let started = Utc::now() - chrono::Duration::hours(2);
        let now = Utc::now();
        let text = time_text("en", false, started, 90.0, now);
        assert!(
            text.starts_with("Started ") && text.ends_with("(1m 30s)"),
            "unexpected stopped text: {text}"
        );
    }

    #[test]
    fn time_text_uses_upstream_locale_catalog() {
        let started = Utc::now() - chrono::Duration::seconds(75);
        let now = Utc::now();
        let text = time_text("es", true, started, 0.0, now);
        assert!(
            text.starts_with("En ejecución durante "),
            "unexpected localized running text: {text}"
        );
        assert!(
            text.contains("(Iniciado "),
            "missing localized start: {text}"
        );
    }

    #[test]
    fn tick_once_rewrites_running_text_and_leaves_stopped_alone() {
        let started = Utc::now() - chrono::Duration::seconds(3);
        let state = State::default();
        let events = vec![
            running_event(1, started),
            stopped_event(2, Utc::now() - chrono::Duration::hours(3), 5),
        ];
        sync_ticks(&state, &events, "en");
        tick_once(&state.tick_entries);
        let entries = lock_ticks(&state.tick_entries);
        let running_text = entries.get(&1).expect("running entry").live.get();
        assert!(
            running_text.starts_with("Running for "),
            "running tick text: {running_text}"
        );
        let stopped_text = entries.get(&2).expect("stopped entry").live.get();
        assert!(
            stopped_text.ends_with("(5s)"),
            "stopped tick text: {stopped_text}"
        );
    }

    #[test]
    fn sync_ticks_prunes_removed_events_and_keeps_live_identity() {
        let state = State::default();
        let started = Utc::now() - chrono::Duration::seconds(3);
        let events = vec![running_event(1, started), stopped_event(2, started, 5)];
        sync_ticks(&state, &events, "en");
        let first_live = lock_ticks(&state.tick_entries)
            .get(&1)
            .expect("entry")
            .live
            .get()
            .to_string();
        assert!(first_live.starts_with("Running for "));
        // After the timer stops, the entry survives in place but switches to
        // the stopped sentence; deleted events are pruned.
        let events = vec![stopped_event(1, started, 9)];
        sync_ticks(&state, &events, "en");
        let entries = lock_ticks(&state.tick_entries);
        assert_eq!(entries.len(), 1);
        let entry = entries.get(&1).expect("entry");
        assert!(!entry.running);
        assert_eq!(entry.duration_secs, 9.0);
    }

    #[test]
    fn sync_ticks_refreshes_timestamp_after_edit() {
        let state = State::default();
        let started = Utc::now() - chrono::Duration::seconds(3);
        sync_ticks(&state, &[running_event(1, started)], "en");
        let edited_start = started - chrono::Duration::minutes(10);
        sync_ticks(&state, &[running_event(1, edited_start)], "en");
        let entries = lock_ticks(&state.tick_entries);
        assert_eq!(entries.get(&1).expect("entry").timestamp, edited_start);
    }

    #[test]
    fn editor_preserves_running_bool_when_saving_label() {
        let draft = StopwatchEdit {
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
                (
                    "running".into(),
                    TextEdit::new("false"),
                    serde_json::json!(true),
                ),
                (
                    "label".into(),
                    TextEdit::new("changed"),
                    serde_json::json!("old"),
                ),
            ],
            error: None,
            ready: true,
        };
        let event = build_event(&draft).expect("event");
        assert_eq!(event.data.get("running"), Some(&serde_json::json!(false)));
        assert_eq!(event.data.get("label"), Some(&serde_json::json!("changed")));
        assert_eq!(event.duration, chrono::Duration::seconds(5));
    }

    #[test]
    fn editor_numeric_and_nested_fields_follow_vue_event_editor() {
        let nested = serde_json::json!({"nested": [1, 2]});
        let draft = StopwatchEdit {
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
        let event = build_event(&draft).expect("event");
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
            let draft = StopwatchEdit {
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
            let event = build_event(&draft).expect("event");
            assert_eq!(event.duration, chrono::Duration::seconds(expected));
        }
    }
    #[test]
    fn prefetched_event_opens_editor_immediately() {
        let mut app = AppState::new("http://server".into());
        let mut event = Event::new(
            Utc::now(),
            chrono::Duration::seconds(4),
            json!({"running": false, "label": "cached"})
                .as_object()
                .cloned()
                .unwrap(),
        );
        event.id = Some(7);
        app.pages
            .stopwatch
            .event_cache
            .borrow_mut()
            .insert(7, event.clone());

        load_event_draft(&mut app, 7);

        assert!(!app.pages.stopwatch.edit_loading);
        assert!(!app.pages.stopwatch.edit_load_loader.is_busy());
        let draft = app.pages.stopwatch.edit.as_ref().expect("cached draft");
        assert!(draft.ready);
        assert_eq!(draft.event_id, 7);
    }

    #[test]
    fn starting_editor_mutation_keeps_draft_open_and_busy() {
        let mut app = AppState::new("http://server".into());
        let draft = StopwatchEdit {
            event_id: 3,
            start: TextEdit::new("2024-01-01T12:00:00+00:00"),
            end: TextEdit::new("2024-01-01T12:00:05+00:00"),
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
        app.pages.stopwatch.edit = Some(draft.clone());
        start_edit_mutation(&mut app, draft, StopwatchEditMutation::Delete(3), false);
        assert!(app.pages.stopwatch.edit.is_some());
        assert!(app.pages.stopwatch.edit_busy);
        assert!(app.pages.stopwatch.edit_busy_backup.is_some());
        assert!(app.pages.stopwatch.edit_mutation_loader.is_busy());
    }

    fn datetime_harness_runtime() -> rune::Runtime<AppState> {
        let mut state = AppState::default();
        let start = Local
            .with_ymd_and_hms(2024, 6, 15, 13, 45, 30)
            .single()
            .expect("valid local datetime");
        let end = Local
            .with_ymd_and_hms(2024, 6, 15, 14, 45, 30)
            .single()
            .expect("valid local datetime");
        state.pages.stopwatch.edit = Some(StopwatchEdit {
            event_id: 12,
            start: TextEdit::new(event_editor_datetime::format_editor_datetime(start)),
            end: TextEdit::new(event_editor_datetime::format_editor_datetime(end)),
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
        rune::Runtime::new(
            state,
            datetime_harness_view,
            (500.0, 500.0),
            rune::Env::new(true, 1.0),
        )
    }

    fn datetime_harness_view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
        let state = &s.pages.stopwatch;
        let draft = state.edit.as_ref().expect("datetime harness draft");
        let mut root = col()
            .size(500.0, 500.0)
            .child(event_editor_datetime::datetime_input_row(
                "stopwatch-edit",
                "Start",
                EditorDateTimeField::Start,
                &draft.start,
                false,
                crate::theme::theme(false),
                editor_datetime_action,
            ));
        if let Some(picker) = state.edit_datetime_picker {
            root = root.child(event_editor_datetime::datetime_popup(
                "stopwatch-edit",
                picker,
                false,
                editor_datetime_action,
            ));
        }
        root
    }

    fn key(key: rune::Key) -> rune::KeyEvent {
        rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        }
    }

    #[test]
    fn editor_outside_click_cancels_like_upstream() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Stopwatch;
        app.pages.stopwatch.edit = Some(StopwatchEdit {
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
        assert!(rt.find("stopwatch-editor-dialog").is_some());
        assert!(rt.find("stopwatch-editor-close").is_some());
        assert!(rt.find("stopwatch-edit-key-title").is_some());
        assert!(rt.find("stopwatch-edit-data-title").is_some());
        assert!(rt.find("stopwatch-edit-unsupported-nested").is_some());
        assert!(rt.find("stopwatch-edit-data-nested").is_none());
        let dialog = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("stopwatch-editor-dialog"))
            .expect("event editor dialog");
        assert_eq!(dialog.rect[2], 500.0);
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("stopwatch-editor-dialog").is_none());
        assert!(rt.state.pages.stopwatch.edit.is_none());
    }

    #[test]
    fn initial_event_load_is_backgrounded() {
        let mut app = AppState::new("http://server".into());
        ensure_events_loading(&mut app);
        assert!(app.pages.stopwatch.events_loader.is_busy());
        assert!(app.pages.stopwatch.refreshing.get());
        assert!(app.pages.stopwatch.loading.get());
        assert!(!app.pages.stopwatch.loaded.get());
    }

    #[test]
    fn prefetch_chunk_mapping_is_concurrent_and_ordered() {
        let started = std::time::Instant::now();
        let answers = parallel_chunks_ordered((0..12).collect(), 6, |value| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            value * 2
        });
        assert_eq!(answers, (0..12).map(|value| value * 2).collect::<Vec<_>>());
        assert!(
            started.elapsed() < std::time::Duration::from_millis(150),
            "mapping was not concurrent: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn stop_action_does_not_enter_refresh_state_before_refresh() {
        let mut app = AppState::new("http://server".into());
        *app.pages.stopwatch.error.borrow_mut() = "old".into();
        app.pages.stopwatch.refreshing.set(false);
        let event = running_event(5, Utc::now() - chrono::Duration::seconds(20));

        request_stop_action(&mut app, event);

        assert!(app.pages.stopwatch.action_loader.is_busy());
        assert!(!app.pages.stopwatch.refreshing.get());
        assert_eq!(app.pages.stopwatch.error.borrow().as_str(), "old");
    }

    #[test]
    fn stop_action_success_patches_row_before_followup_refresh() {
        let state = State::default();
        let started = Utc::now() - chrono::Duration::seconds(20);
        let event = running_event(5, started);
        state.events.borrow_mut().push(event.clone());
        state.event_cache.borrow_mut().insert(5, event.clone());
        let mut stopped = event.clone();
        stopped.data.insert("running".into(), json!(false));
        stopped.duration = chrono::Duration::seconds(20);

        apply_action_success(&state, StopwatchActionSuccess::Stopped(stopped));

        let events = state.events.borrow();
        assert_eq!(events[0].data.get("running"), Some(&json!(false)));
        assert_eq!(events[0].duration, chrono::Duration::seconds(20));
        assert!(!state.event_cache.borrow().contains_key(&5));
    }

    #[test]
    fn show_more_retries_from_last_committed_limits() {
        let state = State::default();
        state.running_limit.set(100);
        state.history_limit.set(100);
        state.requested_running_limit.set(200);
        state.requested_history_limit.set(250);

        assert_eq!(next_running_page_limits(&state), (200, 100));
        assert_eq!(next_history_page_limits(&state), (100, 200));
    }

    #[test]
    fn successful_refresh_commits_requested_limits() {
        let state = State::default();
        state.requested_running_limit.set(200);
        state.requested_history_limit.set(300);
        apply_events_answer(&state, (200, 300, true, Ok((Vec::new(), true, false))));
        assert_eq!(state.running_limit.get(), 200);
        assert_eq!(state.history_limit.get(), 300);
        assert!(state.has_more_running.get());
        assert!(!state.has_more_history.get());
        assert!(!state.refreshing.get());
        assert!(state.bucket_ready.get());
    }

    #[test]
    fn load_event_draft_opens_loading_modal_before_answer() {
        let mut app = AppState::new("http://server".into());
        app.pages.stopwatch.edit = Some(StopwatchEdit {
            event_id: 1,
            start: TextEdit::default(),
            end: TextEdit::default(),
            data_fields: Vec::new(),
            error: None,
            ready: true,
            ..Default::default()
        });
        load_event_draft(&mut app, 12);
        assert!(app.pages.stopwatch.edit.is_none());
        assert!(app.pages.stopwatch.edit_loading);
        assert!(app.pages.stopwatch.edit_load_loader.is_busy());
    }

    #[test]
    fn pending_prefetch_open_waits_instead_of_duplicating_fetch() {
        let mut app = AppState::new("http://server".into());
        app.pages.stopwatch.prefetch_pending.borrow_mut().insert(12);

        load_event_draft(&mut app, 12);

        assert!(app.pages.stopwatch.edit_loading);
        assert_eq!(app.pages.stopwatch.edit_loading_id, Some(12));
        assert!(!app.pages.stopwatch.edit_load_loader.is_busy());
    }

    #[test]
    fn prefetch_answer_completes_waiting_editor_modal() {
        let mut state = State::default();
        state.prefetch_serial.set(3);
        state.prefetch_pending.borrow_mut().insert(12);
        state.edit_loading = true;
        state.edit_loading_id = Some(12);
        let mut event = Event::new(
            Utc::now(),
            chrono::Duration::seconds(4),
            serde_json::Map::new(),
        );
        event.id = Some(12);

        apply_prefetch_answer(&mut state, (3, vec![(12, Ok(Some(event)))]));

        assert!(!state.edit_loading);
        assert!(state.edit.as_ref().expect("draft").ready);
        assert!(!state.prefetch_pending.borrow().contains(&12));
    }

    #[test]
    fn mutation_success_optimistically_updates_visible_events() {
        let state = State::default();
        let mut old = Event::new(
            Utc::now(),
            chrono::Duration::seconds(4),
            json!({"running": false, "label": "old"})
                .as_object()
                .cloned()
                .unwrap(),
        );
        old.id = Some(7);
        state.events.borrow_mut().push(old.clone());

        let mut saved = old.clone();
        saved.data.insert("label".into(), json!("new"));
        apply_mutation_success(&state, StopwatchMutationSuccess::Save(saved.clone()));
        assert_eq!(
            state.events.borrow()[0].data.get("label"),
            Some(&json!("new"))
        );

        apply_mutation_success(&state, StopwatchMutationSuccess::Delete(7));
        assert!(state.events.borrow().is_empty());
    }

    #[test]
    fn starting_mutation_clears_prior_error() {
        let mut app = AppState::new("http://server".into());
        app.pages.stopwatch.edit = Some(StopwatchEdit {
            event_id: 3,
            start: TextEdit::default(),
            end: TextEdit::default(),
            data_fields: Vec::new(),
            error: Some("Network Error".into()),
            ready: true,
            ..Default::default()
        });
        let draft = app.pages.stopwatch.edit.clone().expect("draft");
        start_edit_mutation(&mut app, draft, StopwatchEditMutation::Delete(3), false);
        assert_eq!(
            app.pages.stopwatch.edit.as_ref().expect("draft").error,
            None
        );
    }

    #[test]
    fn editor_load_failure_hides_form_and_offers_refresh() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Stopwatch;
        app.pages.stopwatch.edit = Some(StopwatchEdit {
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
        assert!(rt.find("stopwatch-event-refresh").is_some());
        assert!(rt.find("stopwatch-edit-start-datetime-input").is_none());
        assert!(rt.find("stopwatch-event-save").is_none());
        assert!(rt.find("stopwatch-event-delete").is_none());
    }

    #[test]
    fn editor_loading_modal_matches_editor_chrome_and_cancels() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Stopwatch;
        app.pages.stopwatch.edit_loading = true;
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
            .find(|element| element.key.as_deref() == Some("stopwatch-editor-loading-dialog"))
            .expect("loading dialog");
        assert_eq!(dialog.role, "dialog");
        assert_eq!(dialog.rect[2], 500.0);
        assert!(dialog.focusable);
        assert!(rt.find("stopwatch-editor-loading-close").is_some());
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(!rt.state.pages.stopwatch.edit_loading);
    }

    #[test]
    fn editor_data_inputs_disable_while_busy() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Stopwatch;
        app.pages.stopwatch.edit = Some(StopwatchEdit {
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
        app.pages.stopwatch.edit_busy = true;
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
        assert!(rt.find("stopwatch-editor-close").is_none());
        let input = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("stopwatch-edit-data-title"))
            .expect("busy string input");
        assert!(input.disabled);
        let checkbox = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("stopwatch-edit-data-running"))
            .expect("busy checkbox");
        assert!(checkbox.disabled);
        assert!(!checkbox.focusable);
        let datetime = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("stopwatch-edit-start-datetime-input"))
            .expect("busy datetime input");
        assert!(datetime.disabled);
    }

    #[test]
    fn datetime_popup_pointer_flow_commits_only_on_final_ok() {
        let mut rt = datetime_harness_runtime();
        rt.frame(0.0);
        assert!(rt.find("stopwatch-edit-datetime-popup").is_none());

        rt.click("stopwatch-edit-start-datetime-input");
        assert!(rt.find("stopwatch-edit-datetime-popup").is_some());
        let original = rt
            .state
            .pages
            .stopwatch
            .edit
            .as_ref()
            .expect("draft")
            .start
            .text
            .clone();

        rt.click("stopwatch-edit-day-2024-06-20");
        assert_eq!(
            rt.state
                .pages
                .stopwatch
                .edit
                .as_ref()
                .expect("draft")
                .start
                .text,
            original,
            "date selection must stay ephemeral before the time step"
        );

        rt.click("stopwatch-edit-confirm");
        assert_eq!(
            rt.state
                .pages
                .stopwatch
                .edit_datetime_picker
                .expect("picker")
                .step,
            event_editor_datetime::EditorDateTimeStep::Time
        );
        rt.update(|s, tx| {
            let picker = s
                .pages
                .stopwatch
                .edit_datetime_picker
                .as_mut()
                .expect("picker");
            assert!(event_editor_datetime::apply_pending_scrolls(
                "stopwatch-edit",
                picker,
                tx
            ));
        });
        for _ in 0..20 {
            rt.frame(0.016);
        }
        rt.click("stopwatch-edit-hour-09");
        rt.click("stopwatch-edit-minute-40");
        rt.click("stopwatch-edit-confirm");

        assert!(rt.state.pages.stopwatch.edit_datetime_picker.is_none());
        let changed = parse_dt(
            &rt.state
                .pages
                .stopwatch
                .edit
                .as_ref()
                .expect("draft")
                .start
                .text,
        )
        .expect("committed datetime")
        .with_timezone(&Local);
        assert_eq!(changed.date_naive().to_string(), "2024-06-20");
        assert_eq!(changed.hour(), 9);
        assert_eq!(changed.minute(), 40);
    }

    #[test]
    fn datetime_popup_enter_still_advances_when_popup_control_has_focus() {
        let mut rt = datetime_harness_runtime();
        rt.frame(0.0);
        rt.click("stopwatch-edit-start-datetime-input");
        rt.click("stopwatch-edit-day-2024-06-20");

        rt.key(key(rune::Key::Enter));
        rt.key_up(key(rune::Key::Enter));
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .pages
                .stopwatch
                .edit_datetime_picker
                .expect("picker")
                .step,
            event_editor_datetime::EditorDateTimeStep::Time
        );

        rt.key(key(rune::Key::Enter));
        rt.key_up(key(rune::Key::Enter));
        rt.frame(0.016);
        assert!(rt.state.pages.stopwatch.edit_datetime_picker.is_none());
        assert!(
            rt.state
                .pages
                .stopwatch
                .edit
                .as_ref()
                .expect("draft")
                .start
                .text
                .starts_with("2024-06-20T")
        );
    }

    #[test]
    fn datetime_popup_escape_and_outside_click_cancel_without_closing_editor() {
        let mut rt = datetime_harness_runtime();
        rt.frame(0.0);
        rt.click("stopwatch-edit-start-datetime-input");
        assert!(rt.find("stopwatch-edit-datetime-popup").is_some());

        rt.key(key(rune::Key::Escape));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pages.stopwatch.edit_datetime_picker.is_none());
        assert!(rt.state.pages.stopwatch.edit.is_some());

        rt.click("stopwatch-edit-start-datetime-input");
        assert!(rt.find("stopwatch-edit-datetime-popup").is_some());
        rt.pointer_move(5.0, 5.0);
        rt.pointer_down(5.0, 5.0);
        rt.pointer_up(5.0, 5.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pages.stopwatch.edit_datetime_picker.is_none());
        assert!(rt.state.pages.stopwatch.edit.is_some());
    }

    #[test]
    fn datetime_popup_enter_advances_date_then_commits_time() {
        let mut rt = datetime_harness_runtime();
        rt.frame(0.0);
        rt.click("stopwatch-edit-start-datetime-input");
        rt.key(key(rune::Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state
                .pages
                .stopwatch
                .edit_datetime_picker
                .expect("picker")
                .step,
            event_editor_datetime::EditorDateTimeStep::Time
        );
        rt.key(key(rune::Key::Enter));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pages.stopwatch.edit_datetime_picker.is_none());
    }
}
