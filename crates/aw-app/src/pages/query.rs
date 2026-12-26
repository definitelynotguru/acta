pub mod controls;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::select_menu_fill_md;

use std::cell::{Cell, RefCell};

use crate::theme::awtype as type_;
#[cfg(test)]
use chrono::DateTime;
use chrono::{Datelike, Local, NaiveDate, TimeZone, Utc};
use rune::tok::TextStyle;
use rune::{
    Cursor, Cx, El, Icon, Key, Latest, ScrollSpec, TextEdit, Tx, col, el, icon, row, text,
    text_input,
};
use rune_kit::{DateField, DateFieldState, DateValue, Kit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::shell::page_card;
use crate::theme::AwTheme;
use crate::ui;
use controls::{
    AW_CALENDAR, AW_CLOCK, AW_TAGS, AW_TRASH, ButtonKind, SelectableTimelineTarget,
    SelectableTimelineViewport, alert, button, editor_box, field_box, field_box_fill, form_label,
    icon_button, icon_chip, interactive_selectable_timeline_chart, localized_summary_chart,
    rgb_custom, rule, small_button, small_secondary_button,
};

pub const DEFAULT_QUERY: &str = r#"afk_events = query_bucket(find_bucket("aw-watcher-afk_"));
window_events = query_bucket(find_bucket("aw-watcher-window_"));
window_events = filter_period_intersect(window_events, filter_keyvals(afk_events, "status", ["not-afk"]));
merged_events = merge_events_by_keys(window_events, ["app", "title"]);
merged_events = categorize(merged_events, __CATEGORIES__);
RETURN = sort_by_duration(merged_events);"#;

pub fn date_value(date: NaiveDate) -> Option<DateValue> {
    DateValue::new(date.year(), date.month() as u8, date.day() as u8)
}

pub fn naive_date(value: DateValue) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(value.year(), value.month() as u32, value.day() as u32)
}

pub fn parse_date_field(
    value: Option<DateValue>,
    locale: &str,
) -> Result<chrono::DateTime<Utc>, String> {
    let invalid_date = crate::i18n::tr(locale, "ui.query.invalidDate");
    let Some(value) = value else {
        return Err(crate::i18n::tr(locale, "ui.query.invalidDateIncomplete").into());
    };
    let date = naive_date(value).ok_or_else(|| invalid_date.to_string())?;
    let naive = date
        .and_hms_opt(0, 0, 0)
        .ok_or_else(|| invalid_date.to_string())?;
    Local
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.with_timezone(&Utc))
        .ok_or_else(|| crate::i18n::tr(locale, "ui.query.unresolvableDate").to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedQuery {
    pub id: String,
    pub name: String,
    pub query_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_day_offset: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_day_offset: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_offset: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_offset: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SavedQueryMutationAction {
    Create { created_id: String },
    Update,
    Rename,
    Delete { target_id: String },
}

#[derive(Clone, Debug)]
pub(crate) struct SavedQueryMutationAnswer {
    pub mutation_id: u64,
    pub action: SavedQueryMutationAction,
    pub previous_queries: Vec<SavedQuery>,
    pub attempted_queries: Vec<SavedQuery>,
    pub confirmed_queries: Vec<SavedQuery>,
    pub result: Result<(), String>,
}

struct SavedQueryMutationRequest {
    mutation_id: u64,
    action: SavedQueryMutationAction,
    server_url: String,
    write_error: &'static str,
    previous_queries: Vec<SavedQuery>,
    attempted_queries: Vec<SavedQuery>,
}

pub struct State {
    pub query_code: TextEdit,
    /// Browser textarea-style vertical resize height, including padding and border.
    pub editor_height: f32,
    pub startdate: DateFieldState,
    pub enddate: DateFieldState,
    pub event_type: String,
    pub events: Option<Value>,
    pub error: String,
    pub query_loader: Latest<(Option<Value>, String)>,
    pub saved_query_error: String,
    pub selected_saved_query_id: String,
    pub saved_queries: RefCell<Vec<SavedQuery>>,
    pub(crate) saved_query_mutation_loader: Latest<SavedQueryMutationAnswer>,
    pub(crate) saved_query_pending: bool,
    saved_query_mutation_serial: u64,
    pub saved_loaded: Cell<bool>,
    pub vis_method: String,
    pub selectable_timeline: SelectableTimelineViewport,
    pub summary_key: TextEdit,
    pub event_list_expanded: bool,
    pub event_list_limit: usize,
    pub show_save_panel: bool,
    pub save_query_name: TextEdit,
    pub save_query_draft: Option<SavedQuery>,
    pub show_rename_panel: bool,
    pub rename_query_name: TextEdit,
    pub rename_query_target: Option<SavedQuery>,
    pub confirm_update: bool,
    pub confirm_delete: bool,
    pub delete_query_target: Option<SavedQuery>,
}

impl Default for State {
    fn default() -> Self {
        let today = crate::clock::now_local().date_naive();
        let tomorrow = today + chrono::Duration::days(1);
        Self {
            query_code: TextEdit::new(DEFAULT_QUERY),
            editor_height: 254.0,
            startdate: DateFieldState::new(date_value(today)),
            enddate: DateFieldState::new(date_value(tomorrow)),
            event_type: "currentwindow".into(),
            events: Some(json!([])),
            error: String::new(),
            query_loader: Latest::default(),
            saved_query_error: String::new(),
            selected_saved_query_id: String::new(),
            saved_queries: RefCell::new(Vec::new()),
            saved_query_mutation_loader: Latest::default(),
            saved_query_pending: false,
            saved_query_mutation_serial: 0,
            saved_loaded: Cell::new(false),
            vis_method: "eventlist".into(),
            selectable_timeline: SelectableTimelineViewport::default(),
            summary_key: TextEdit::new("title"),
            event_list_expanded: false,
            event_list_limit: 100,
            show_save_panel: false,
            save_query_name: TextEdit::new(""),
            save_query_draft: None,
            show_rename_panel: false,
            rename_query_name: TextEdit::new(""),
            rename_query_target: None,
            confirm_update: false,
            confirm_delete: false,
            delete_query_target: None,
        }
    }
}

/// Apply the initial state QueryExplorer.vue computes in `data()` when the
/// route is entered. Rune page state is persistent, so central navigation calls
/// this only when the route actually changes.
pub(crate) fn apply_route_query(s: &mut AppState, query: Option<&str>) {
    let fresh = State::default();
    let state = &mut s.pages.query;
    // QueryExplorer increments query_request in beforeDestroy. A request that
    // was started before leaving must not be able to populate the remounted page.
    state.query_loader.cancel();
    state.query_code = match query.filter(|query| !query.is_empty()) {
        Some(query) => TextEdit::new(query),
        None => fresh.query_code,
    };
    state.startdate = fresh.startdate;
    state.enddate = fresh.enddate;
    state.event_type = fresh.event_type;
    state.events = fresh.events;
    state.error.clear();
    state.saved_query_error.clear();
    state.selected_saved_query_id.clear();
    state.vis_method = fresh.vis_method;
    state.selectable_timeline = fresh.selectable_timeline;
    state.event_list_expanded = fresh.event_list_expanded;
    state.event_list_limit = fresh.event_list_limit;
    state.show_save_panel = false;
    state.save_query_draft = None;
    state.show_rename_panel = false;
    state.rename_query_target = None;
    state.confirm_update = false;
    state.confirm_delete = false;
    state.delete_query_target = None;
}

pub fn querystr_to_array(querystr: &str) -> Vec<String> {
    crate::canonical_queries::querystr_to_array(querystr)
}

pub fn parse_day(value: &str) -> Result<chrono::DateTime<Utc>, String> {
    let date = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .map_err(|_| format!("Invalid date '{value}'. Use YYYY-MM-DD."))?;
    let naive = date
        .and_hms_opt(0, 0, 0)
        .ok_or_else(|| format!("Invalid date '{value}'"))?;
    Local
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.with_timezone(&Utc))
        .ok_or_else(|| format!("The date '{value}' cannot be resolved in local time."))
}

fn locale_compare_approx(a: &str, b: &str) -> std::cmp::Ordering {
    crate::collation::upstream_locale_compare(a, b)
}

fn compare_saved_queries(a: &SavedQuery, b: &SavedQuery) -> std::cmp::Ordering {
    locale_compare_approx(&a.name, &b.name).then_with(|| locale_compare_approx(&a.id, &b.id))
}

fn sorted_saved_queries(state: &State) -> Vec<SavedQuery> {
    let mut queries = state.saved_queries.borrow().clone();
    queries.sort_by(compare_saved_queries);
    queries
}

fn load_saved_queries_if_needed(s: &AppState) {
    let state = &s.pages.query;
    // Mirror the already-polled reactive settings snapshot rather than issuing
    // a synchronous settings request while composing the view.
    let Some(core) = s.core_ready() else {
        return;
    };
    state.saved_loaded.set(true);
    // A pending preset write is the newest local intent. Like upstream's
    // pendingValues overlay, do not let an older settings snapshot replace it
    // before the mutation's authoritative answer arrives.
    if state.saved_query_pending {
        return;
    }
    if let Some(value) = core.settings.get("saved_queries") {
        if let Ok(mut queries) = serde_json::from_value::<Vec<SavedQuery>>(value.clone()) {
            queries.sort_by(compare_saved_queries);
            *state.saved_queries.borrow_mut() = queries;
        }
    }
}

fn sort_saved_query_list(mut queries: Vec<SavedQuery>) -> Vec<SavedQuery> {
    queries.sort_by(compare_saved_queries);
    queries
}

fn saved_queries_json_eq(a: &[SavedQuery], b: &[SavedQuery]) -> bool {
    serde_json::to_value(a).unwrap_or(Value::Null) == serde_json::to_value(b).unwrap_or(Value::Null)
}

fn set_local_saved_queries(s: &mut AppState, queries: Vec<SavedQuery>) {
    let queries = sort_saved_query_list(queries);
    *s.pages.query.saved_queries.borrow_mut() = queries.clone();
    if let crate::Load::Ready(core) = &mut s.core {
        core.settings["saved_queries"] = json!(queries);
    }
}

fn read_saved_queries(
    client: &aw_client_rust::blocking::AwClient,
) -> Result<Vec<SavedQuery>, String> {
    let value = client
        .get_setting("saved_queries")
        .map_err(|err| err.to_string())?;
    if value.is_null() {
        return Err("saved_queries is not set".into());
    }
    serde_json::from_value(value).map_err(|err| err.to_string())
}

#[cfg(test)]
const SAVED_QUERY_WRITE_ERROR: &str = "Failed to save query presets.";

/// Write the preset list and resolve the ambiguity of a failed write the way
/// upstream does: read the server back before deciding whether the attempted
/// list actually landed. The pre-write list is only the offline fallback; it
/// is never treated as proof that the server rolled back.
fn persist_saved_queries_remote(
    server_url: &str,
    write_error: &'static str,
    previous_queries: &[SavedQuery],
    attempted_queries: &[SavedQuery],
) -> (Vec<SavedQuery>, Result<(), String>) {
    let client = match crate::api::client_for(server_url) {
        Ok(client) => client,
        Err(err) => {
            log::warn!("failed to save query presets: {err}");
            return (previous_queries.to_vec(), Err(write_error.into()));
        }
    };
    let write_result = client
        .set_setting("saved_queries", &json!(attempted_queries))
        .map_err(|err| err.to_string());
    match &write_result {
        Ok(()) => {
            // Upstream's settings save reloads after the POST. A successful
            // reload is authoritative even if a concurrent external writer
            // changed the preset list after our write.
            if let Ok(confirmed) = read_saved_queries(&client) {
                return (sort_saved_query_list(confirmed), Ok(()));
            }
        }
        Err(err) => log::warn!("failed to save query presets: {err}"),
    }

    // Either the write or its follow-up reload failed. The write may still
    // have reached the server, so confirm by reading the key back before
    // reporting failure. This deliberately is not a rollback of cancellation.
    match read_saved_queries(&client) {
        Ok(confirmed) if saved_queries_json_eq(&confirmed, attempted_queries) => {
            (sort_saved_query_list(confirmed), Ok(()))
        }
        Ok(confirmed) => (sort_saved_query_list(confirmed), Err(write_error.into())),
        Err(err) => {
            log::warn!("failed to read back query presets: {err}");
            (previous_queries.to_vec(), Err(write_error.into()))
        }
    }
}

fn perform_saved_query_mutation(request: SavedQueryMutationRequest) -> SavedQueryMutationAnswer {
    let (confirmed_queries, result) = persist_saved_queries_remote(
        &request.server_url,
        request.write_error,
        &request.previous_queries,
        &request.attempted_queries,
    );
    SavedQueryMutationAnswer {
        mutation_id: request.mutation_id,
        action: request.action,
        previous_queries: request.previous_queries,
        attempted_queries: request.attempted_queries,
        confirmed_queries,
        result,
    }
}

fn start_saved_query_mutation(
    s: &mut AppState,
    action: SavedQueryMutationAction,
    attempted_queries: Vec<SavedQuery>,
) {
    if s.pages.query.saved_query_pending {
        return;
    }
    let write_error = crate::i18n::tr(&crate::effective_locale(s), "ui.query.saveError");
    let previous_queries = sort_saved_query_list(s.pages.query.saved_queries.borrow().clone());
    let attempted_queries = sort_saved_query_list(attempted_queries);
    s.pages.query.saved_query_error.clear();
    // Settings updates are optimistic upstream. Publish the intent now, then
    // let the worker's confirmed read-back reconcile failures or races.
    set_local_saved_queries(s, attempted_queries.clone());
    let mutation_id = s.pages.query.saved_query_mutation_serial.wrapping_add(1);
    s.pages.query.saved_query_mutation_serial = mutation_id;
    s.pages.query.saved_query_pending = true;
    s.pages.query.saved_query_mutation_loader.request(
        SavedQueryMutationRequest {
            mutation_id,
            action,
            server_url: s.server_url.clone(),
            write_error,
            previous_queries,
            attempted_queries,
        },
        perform_saved_query_mutation,
    );
}

/// Central polling entry point for completed saved-query preset writes. The
/// answer carries the exact input and output lists; if a newer settings input
/// replaced the optimistic list, the server answer is intentionally not
/// patched over it. UI completion still follows only a successful mutation.
pub(crate) fn apply_saved_query_mutation(s: &mut AppState, answer: SavedQueryMutationAnswer) {
    if answer.mutation_id != s.pages.query.saved_query_mutation_serial {
        return;
    }
    if *s.pages.query.saved_queries.borrow() == answer.attempted_queries {
        set_local_saved_queries(s, answer.confirmed_queries.clone());
    }
    let succeeded = answer.result.is_ok();
    {
        let state = &mut s.pages.query;
        state.saved_query_pending = false;
        match answer.result {
            Ok(()) => {
                state.saved_query_error.clear();
                match answer.action {
                    SavedQueryMutationAction::Create { created_id } => {
                        if state.selected_saved_query_id.is_empty() {
                            state.selected_saved_query_id = created_id;
                        }
                    }
                    SavedQueryMutationAction::Delete { target_id } => {
                        if state.selected_saved_query_id == target_id {
                            state.selected_saved_query_id.clear();
                        }
                    }
                    SavedQueryMutationAction::Update | SavedQueryMutationAction::Rename => {}
                }
            }
            Err(error) => state.saved_query_error = error,
        }
    }
    if succeeded {
        close_panels(s);
    }
    // Upstream's settings save finishes with a reload. The mutation worker has
    // already read back this key, but a core refresh that overlapped the write
    // can otherwise land afterwards and briefly restore the pre-write list.
    s.force_refresh = true;
}

fn day_offset(_saved: &SavedQuery, day: Option<i64>, legacy: Option<i64>, default: i64) -> i64 {
    day.or_else(|| legacy.map(|hours| (hours as f64 / 24.0).round() as i64))
        .unwrap_or(default)
}

pub fn load_selected_query(s: &mut AppState) {
    let selected_id = s.pages.query.selected_saved_query_id.clone();
    let Some(saved) = s
        .pages
        .query
        .saved_queries
        .borrow()
        .iter()
        .find(|q| q.id == selected_id)
        .cloned()
    else {
        return;
    };
    let today = crate::clock::now_local().date_naive();
    let start_offset = day_offset(&saved, saved.start_day_offset, saved.start_offset, 0);
    let end_offset = day_offset(&saved, saved.end_day_offset, saved.end_offset, -1);
    s.pages
        .query
        .query_code
        .replace_text(saved.query_code.clone());
    s.pages.query.event_type = saved
        .event_type
        .clone()
        .unwrap_or_else(|| "currentwindow".into());
    s.pages
        .query
        .startdate
        .set_value(date_value(today - chrono::Duration::days(start_offset)));
    s.pages
        .query
        .enddate
        .set_value(date_value(today - chrono::Duration::days(end_offset)));
    s.pages.query.saved_query_error.clear();
}

fn build_saved_query(s: &AppState, id: String, name: String) -> SavedQuery {
    let today = crate::clock::now_local().date_naive();
    let start = s
        .pages
        .query
        .startdate
        .value()
        .and_then(naive_date)
        .unwrap_or(today);
    let end = s
        .pages
        .query
        .enddate
        .value()
        .and_then(naive_date)
        .unwrap_or(today);
    SavedQuery {
        id,
        name: name.trim().into(),
        query_code: s.pages.query.query_code.text.clone(),
        start_day_offset: Some((today - start).num_days()),
        end_day_offset: Some((today - end).num_days()),
        start_offset: None,
        end_offset: None,
        event_type: Some(s.pages.query.event_type.clone()),
    }
}

fn default_saved_query_name(query_code: &str) -> String {
    query_code
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(60).collect())
        .unwrap_or_else(|| format!("Query {}", crate::clock::now_local().format("%Y-%m-%d")))
}

fn build_saved_query_id(name: &str, existing: &[String]) -> String {
    let mut base = String::new();
    let mut dash = false;
    for ch in name.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            base.push(ch);
            dash = false;
        } else if !dash && !base.is_empty() {
            base.push('-');
            dash = true;
        }
    }
    while base.ends_with('-') {
        base.pop();
    }
    if base.is_empty() {
        base = "saved-query".into();
    }
    let mut candidate = base.clone();
    let mut suffix = 2;
    while existing.iter().any(|id| id == &candidate) {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

fn expand_categories_once<T: serde::Serialize>(query: &str, categories: &[T]) -> String {
    // JavaScript's string-pattern replace substitutes only the first match.
    let replacement = serde_json::to_string(categories).unwrap_or_else(|_| "[]".into());
    query.replacen("__CATEGORIES__", &replacement, 1)
}

pub fn execute_query(s: &mut AppState) {
    let locale = crate::effective_locale(s);
    let mut query = s.pages.query.query_code.text.clone();
    if query.contains("__CATEGORIES__") {
        let categories = s
            .core_ready()
            .map(|core| crate::api::classes_for_query_from_settings(&core.settings))
            .or_else(|| {
                crate::api::client_for(&s.server_url)
                    .and_then(|client| crate::api::get_settings_json(&client))
                    .ok()
                    .map(|settings| crate::api::classes_for_query_from_settings(&settings))
            })
            .unwrap_or_default();
        if categories.is_empty() {
            s.pages.query.query_loader.cancel();
            s.pages.query.error = crate::i18n::tr(&locale, "ui.query.noCategories").into();
            return;
        }
        query = expand_categories_once(&query, &categories);
    }
    let (start, end) = match (
        parse_date_field(s.pages.query.startdate.value(), &locale),
        parse_date_field(s.pages.query.enddate.value(), &locale),
    ) {
        (Ok(start), Ok(end)) => (start, end),
        (Err(err), _) | (_, Err(err)) => {
            s.pages.query.query_loader.cancel();
            s.pages.query.error = err;
            return;
        }
    };
    // Upstream posts querystr_to_array's statements directly. Newlines inside
    // a statement are significant because `#` comments end at them and string
    // literals may span lines, so they must not be folded or fragmented.
    let statements = querystr_to_array(&query);
    // Upstream keeps the previous result visible while the replacement query
    // is in flight and after a failed request; only a successful answer swaps it.
    s.pages.query.error.clear();
    let server_url = s.server_url.clone();
    let request_error = crate::i18n::tr(&locale, "ui.query.requestError");
    s.pages.query.query_loader.request(
        (server_url, statements, start, end, request_error),
        |(server_url, statements, start, end, request_error)| match crate::api::query_statements(
            &server_url,
            statements,
            vec![(start, end)],
        ) {
            Ok(mut data) => (
                Some(if data.is_empty() {
                    Value::Null
                } else {
                    data.remove(0)
                }),
                String::new(),
            ),
            Err(err) => (
                None,
                if err.is_empty() {
                    request_error.into()
                } else {
                    err
                },
            ),
        },
    );
}

pub fn is_event_like(value: &Value) -> bool {
    value.as_object().is_some_and(|event| {
        let valid_timestamp = event
            .get("timestamp")
            .and_then(Value::as_str)
            .is_some_and(|timestamp| chrono::DateTime::parse_from_rfc3339(timestamp).is_ok());
        let valid_duration = event
            .get("duration")
            .and_then(Value::as_f64)
            .is_some_and(f64::is_finite);
        valid_timestamp && valid_duration && event.get("data").is_some_and(Value::is_object)
    })
}

/// Upstream `friendlytime` for an ISO/RFC3339 event timestamp.
pub fn friendly_event_time(timestamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .map(|dt| crate::pages::buckets::util::friendly_time(dt.with_timezone(&Utc)))
        .unwrap_or_else(|_| timestamp.into())
}

pub fn event_friendly_duration(event: &Value, locale: &str) -> String {
    crate::pages::buckets::util::friendly_duration(value_duration(event), locale)
}

/// Upstream `getTitleAttr` for the synthetic `{type: "search"}` bucket used by
/// `aw-selectable-eventview`: prefer a string `title`, then a sole string data value.
pub(crate) fn selectable_timeline_events(events: &[Value]) -> Vec<&Value> {
    // VisTimeline indexes every supplied event, dropping only its default
    // one-second-or-shorter rows and invalid timestamps. Query/Search do not
    // apply Report's separate 500-event slice.
    events
        .iter()
        .filter(|event| {
            event
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(|timestamp| chrono::DateTime::parse_from_rfc3339(timestamp).ok())
                .is_some()
                && value_duration(event) > 1.0
        })
        .collect()
}

pub fn search_timeline_title(event: &Value) -> String {
    if let Some(title) = data_string(event, "title") {
        return title.into();
    }
    let Some(data) = event.get("data").and_then(Value::as_object) else {
        return String::new();
    };
    if data.len() == 1 {
        if let Some(value) = data.values().next().and_then(Value::as_str) {
            return js_utf16_prefix(value, 50);
        }
    }
    String::new()
}

/// Plain-text form of the upstream search-bucket timeline tooltip: start,
/// stop, duration and the compact event data JSON.
pub fn search_timeline_tooltip(event: &Value, locale: &str) -> String {
    let timestamp = event.get("timestamp").and_then(Value::as_str).unwrap_or("");
    let duration = value_duration(event);
    let (start, stop) = chrono::DateTime::parse_from_rfc3339(timestamp)
        .map(|start| {
            let start = start.with_timezone(&Local);
            let stop = start + chrono::Duration::milliseconds((duration * 1000.0) as i64);
            if start.date_naive() == stop.date_naive() {
                (
                    start.format("%H:%M:%S").to_string(),
                    stop.format("%H:%M:%S").to_string(),
                )
            } else {
                (
                    start.format("%Y-%m-%d %H:%M:%S").to_string(),
                    stop.format("%Y-%m-%d %H:%M:%S").to_string(),
                )
            }
        })
        .unwrap_or_else(|_| (timestamp.into(), String::new()));
    let data = event
        .get("data")
        .map(|data| serde_json::to_string(data).unwrap_or_else(|_| "{}".into()))
        .unwrap_or_else(|| "{}".into());
    format!(
        "Start: {start}\nStop: {stop}\nDuration: {}\nData: {data}",
        crate::pages::buckets::util::friendly_duration(duration, locale)
    )
}

/// Render a data value the way Vue 2's `_s` interpolation displays it in the
/// event list: strings bare, null empty, arrays/plain objects as two-space JSON,
/// and other scalars compactly.
pub fn render_event_data_value(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(_) | Value::Object(_) => {
            collapse_json_whitespace(&crate::json_order::upstream_json_value_pretty(value))
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// HTML collapses the indentation whitespace in Vue's two-space JSON rendering
/// to ordinary spaces. Keep whitespace inside quoted JSON strings untouched.
fn collapse_json_whitespace(json: &str) -> String {
    let mut out = String::new();
    let mut in_string = false;
    let mut escaped = false;
    let mut pending_space = false;
    for ch in json.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if in_string && ch == '\\' {
            out.push(ch);
            escaped = true;
        } else if ch == '"' {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(ch);
            in_string = !in_string;
        } else if !in_string && ch.is_whitespace() {
            pending_space = true;
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(ch);
        }
    }
    out
}

/// JavaScript string indexing counts UTF-16 code units. Rust strings cannot
/// represent the lone surrogate produced when a slice cuts through a non-BMP
/// character, so keep only complete scalar values within the same unit limit;
/// this is exact for BMP text and the closest representable behavior at a
/// surrogate boundary.
fn js_utf16_prefix(value: &str, max_units: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for ch in value.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        units += len;
        out.push(ch);
    }
    out
}

fn js_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(js_to_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Convert a summary value the way assigning it to SVG text content does in
/// upstream (`ToString`, not Vue interpolation).
pub fn summary_event_data_text(value: &Value) -> String {
    js_to_string(value)
}

fn event_array(value: &Value) -> Option<&Vec<Value>> {
    value
        .as_array()
        .filter(|events| events.iter().all(is_event_like))
}

fn format_query_result(value: &Value) -> String {
    if let Some(s) = value.as_str() {
        s.to_string()
    } else {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".into())
    }
}

fn value_duration(value: &Value) -> f64 {
    value.get("duration").and_then(Value::as_f64).unwrap_or(0.0)
}

fn data_string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get("data")?.get(key)?.as_str()
}

fn event_list_mobile_width(width: f32) -> bool {
    width <= 575.98
}

fn wrapping_icon_chip(icon: &'static rune::Icon, label: String, t: AwTheme) -> El {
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
        .shrink()
        .min_w(0.0)
        .child(rune::icon(icon, 12.0).color(t.text))
        .child(
            text(label)
                .font(type_::label())
                .color(t.text)
                .wrap_anywhere(),
        )
}

fn event_list(
    events: &[Value],
    state: &State,
    locale: &str,
    viewport_width: f32,
    t: AwTheme,
) -> El {
    let total = events.len();
    let shown = total.min(state.event_list_limit);
    let mobile = event_list_mobile_width(viewport_width);
    let mut list = col().role("list").w_full().gap(0.0);
    for (index, event) in events.iter().take(shown).enumerate() {
        let timestamp = event.get("timestamp").and_then(Value::as_str).unwrap_or("");
        let when = friendly_event_time(timestamp);
        let base_row = row()
            .role("listitem")
            .w_full()
            .gap(4.0)
            .py(4.0)
            .px(4.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light);
        let mut row_el = if mobile {
            base_row.flex_wrap()
        } else {
            base_row
        };
        if mobile {
            row_el = row_el
                .child(wrapping_icon_chip(&AW_CALENDAR, when, t).help(timestamp))
                .child(wrapping_icon_chip(
                    &AW_CLOCK,
                    event_friendly_duration(event, locale),
                    t,
                ));
        } else {
            row_el = row_el
                .child(icon_chip(&AW_CALENDAR, when, t).help(timestamp))
                .child(icon_chip(
                    &AW_CLOCK,
                    event_friendly_duration(event, locale),
                    t,
                ));
        }
        if let Some(data) = event.get("data").and_then(Value::as_object) {
            for (key, value) in crate::json_order::upstream_json_entries(data) {
                let rendered = render_event_data_value(value);
                if mobile {
                    row_el = row_el.child(wrapping_icon_chip(
                        &AW_TAGS,
                        format!("{key}: {rendered}"),
                        t,
                    ));
                } else {
                    row_el = row_el.child(icon_chip(&AW_TAGS, format!("{key}: {rendered}"), t));
                }
            }
        }
        list = list.child(row_el.key(format!("event-row-{index}")));
    }
    // Upstream's collapsed list is 25em high; expanding it removes the fixed
    // height and lets the page, not the list viewport, scroll.
    let mut list_viewport = col().key("query-event-list-scroll").w_full();
    if total == 0 {
        list_viewport = list_viewport.child(ui::empty_state(
            "query-events-empty",
            crate::i18n::tr(locale, "ui.query.noEvents"),
            None,
            t,
        ));
    } else if state.event_list_expanded {
        list_viewport = list_viewport.scroll_x();
    } else {
        list_viewport = list_viewport.h(400.0).scroll_xy();
    }
    let mut body = if total == 0 {
        col().w_full().child(list_viewport)
    } else {
        col().w_full().child(list_viewport.child(list))
    };
    if total > shown {
        let count = (total - shown).min(100).to_string();
        let show_more = crate::i18n::interpolate(
            crate::i18n::tr(locale, "ui.eventList.showMore"),
            &[("count", &count)],
        );
        body = body.child(row().w_full().center().py(7.0).child(small_button(
            "query-show-more",
            show_more,
            t,
            |s, _| s.pages.query.event_list_limit += 100,
        )));
    }
    col()
        .w_full()
        .radius(ui::RADIUS_OVERLAY)
        .border(1.0, t.border)
        .fill(t.surface)
        .child(
            row()
                .w_full()
                .px(12.0)
                .py(9.0)
                .center_y()
                .gap(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(
                    text(crate::i18n::tr(locale, "ui.eventList.title"))
                        .font(type_::section())
                        .color(t.text),
                )
                .child(
                    text(crate::i18n::interpolate(
                        crate::i18n::tr(locale, "ui.eventList.showing"),
                        &[("shown", &shown.to_string()), ("total", &total.to_string())],
                    ))
                    .font(type_::label())
                    .color(t.text_muted),
                )
                .child(rune::spacer())
                .child(small_secondary_button(
                    "query-expand-events",
                    crate::i18n::tr(
                        locale,
                        if state.event_list_expanded {
                            "ui.eventList.condense"
                        } else {
                            "ui.eventList.expand"
                        },
                    ),
                    t,
                    |s, _| s.pages.query.event_list_expanded = !s.pages.query.event_list_expanded,
                )),
        )
        .child(body)
}

#[derive(Clone, Debug)]
struct SummaryCategory {
    path: Vec<String>,
    regex: Option<String>,
    ignore_case: bool,
    color: Option<rune::Color>,
    rank: i32,
}

fn parse_summary_categories(values: &[Value]) -> Vec<SummaryCategory> {
    values
        .iter()
        .filter_map(|value| {
            let path = value
                .get("name")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .filter(|path: &Vec<String>| !path.is_empty())?;
            let rule = value.get("rule");
            let regex = rule
                .filter(|rule| rule.get("type").and_then(Value::as_str) == Some("regex"))
                .and_then(|rule| rule.get("regex"))
                .and_then(Value::as_str)
                .filter(|regex| !regex.is_empty())
                .map(str::to_string);
            let explicit_rank = rule
                .and_then(|rule| rule.get("priority").or_else(|| rule.get("weight")))
                .and_then(Value::as_f64)
                .filter(|rank| rank.is_finite() && rank.fract() == 0.0)
                .map(|rank| rank as i32);
            Some(SummaryCategory {
                rank: explicit_rank.unwrap_or(path.len() as i32 * 10),
                path,
                regex,
                ignore_case: rule
                    .and_then(|rule| rule.get("ignore_case"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                color: value
                    .get("data")
                    .and_then(|data| data.get("color"))
                    .and_then(Value::as_str)
                    .and_then(query_css_color),
            })
        })
        .collect::<Vec<_>>()
}

fn create_missing_summary_parents(cats: &[SummaryCategory]) -> Vec<SummaryCategory> {
    let mut out = cats.to_vec();
    let mut known = cats
        .iter()
        .map(|cat| cat.path.clone())
        .collect::<std::collections::HashSet<_>>();
    let mut index = 0;
    while index < out.len() {
        let mut parent = out[index].path.clone();
        index += 1;
        while parent.pop().is_some() && !parent.is_empty() {
            if known.insert(parent.clone()) {
                out.push(SummaryCategory {
                    path: parent.clone(),
                    regex: None,
                    ignore_case: false,
                    color: None,
                    rank: parent.len() as i32 * 10,
                });
            }
            if out.last().is_some_and(|cat| cat.path == parent) {
                continue;
            }
            break;
        }
    }
    out
}

/// Effective category store contents for summary colors: active sets merged in
/// priority order when present, otherwise the legacy flat `classes` list or
/// install defaults. This mirrors upstream `loadCategories` closely enough for
/// the desktop server-settings source; compile-time preset category sets are a
/// web embedder feature and do not exist in this local shell.
fn summary_categories(settings: Option<&Value>) -> Vec<SummaryCategory> {
    let default_values = crate::pages::timeline::viz::default_categories()
        .into_iter()
        .map(|cat| SummaryCategory {
            rank: cat.path.len() as i32 * 10,
            path: cat.path,
            regex: cat.regex,
            ignore_case: cat.ignore_case,
            color: cat.color,
        })
        .collect::<Vec<_>>();

    let mut cats = settings
        .and_then(|settings| {
            let sets = settings.get("category_sets")?.as_array()?;
            if sets.is_empty() {
                return None;
            }
            let mut active_ids = settings
                .get("active_set_ids")
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if active_ids.is_empty() {
                if let Some(first) = sets
                    .first()
                    .and_then(|set| set.get("id"))
                    .and_then(Value::as_str)
                {
                    active_ids.push(first.to_string());
                }
            }
            let mut ordered = Vec::new();
            for id in active_ids {
                if let Some(set) = sets
                    .iter()
                    .find(|set| set.get("id").and_then(Value::as_str) == Some(id.as_str()))
                {
                    ordered.push(set);
                }
            }
            if ordered.is_empty() {
                if let Some(first) = sets.first() {
                    ordered.push(first);
                }
            }
            let hidden = ordered
                .first()
                .and_then(|set| set.get("tombstones"))
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<std::collections::HashSet<_>>()
                })
                .unwrap_or_default();
            let mut seen = std::collections::HashSet::new();
            let mut merged = Vec::new();
            for (index, set) in ordered.iter().enumerate() {
                let Some(values) = set.get("categories").and_then(Value::as_array) else {
                    continue;
                };
                for cat in parse_summary_categories(values) {
                    let key = serde_json::to_string(&cat.path).unwrap_or_default();
                    if !seen.contains(&key) && (index == 0 || !hidden.contains(&key)) {
                        seen.insert(key);
                        merged.push(cat);
                    }
                }
            }
            Some(merged)
        })
        .or_else(|| {
            settings
                .and_then(|settings| settings.get("classes"))
                .and_then(Value::as_array)
                .map(|values| parse_summary_categories(values))
        })
        .unwrap_or(default_values.clone());

    // `loadClasses` migrates pre-palette default colors while preserving
    // user-chosen non-default colors.
    let legacy_colors = [
        ("Work", "#0F0"),
        ("Media", "#F33"),
        ("Media>Games", "#F80"),
        ("Media>Video", "#F33"),
        ("Media>Social Media", "#FCC400"),
        ("Media>Music", "#A8FC00"),
        ("Comms", "#9FF"),
    ];
    for cat in &mut cats {
        let key = cat.path.join(">");
        let is_legacy = legacy_colors.iter().any(|(path, legacy)| {
            *path == key && cat.color.is_some_and(|color| color_eq_hex(color, legacy))
        });
        if is_legacy {
            if let Some(default) = default_values
                .iter()
                .find(|default| default.path == cat.path)
            {
                cat.color = default.color;
            }
        }
    }
    create_missing_summary_parents(&cats)
}

/// Exact custom names and UTF-16 hash behavior of upstream `getColorFromString`.
/// The shared timeline helper is close but has a few stale custom colors.
pub fn query_color_from_string(value: &str) -> rune::Color {
    let key = value.to_lowercase();
    let rgb = crate::theme::rgb;
    match key.as_str() {
        "afk" => return rgb(238, 238, 238),
        "not-afk" => return rgb(119, 255, 102),
        "hibernating" => return rgb(221, 221, 102),
        "google-chrome" => return rgb(106, 167, 254),
        "chromium" => return rgb(136, 204, 255),
        "firefox" => return rgb(255, 153, 68),
        "spotify" => return rgb(85, 255, 170),
        "alacritty" => return rgb(255, 221, 136),
        "vue" => return rgb(85, 221, 153),
        "python" => return rgb(51, 102, 153),
        "javascript" => return rgb(255, 102, 187),
        "localhost" => return rgb(204, 204, 204),
        "github.com" => return rgb(238, 187, 255),
        "stackoverflow.com" => return rgb(248, 174, 116),
        "google.com" | "google.se" => return rgb(0, 170, 255),
        "messenger.com" | "facebook.com" => return rgb(116, 143, 201),
        "uncategorized" => return rgb(204, 204, 204),
        _ => {}
    }
    let mut hash = 0i32;
    for unit in key.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as i32);
    }
    let scale = [
        rgb(144, 202, 249),
        rgb(255, 224, 130),
        rgb(239, 154, 154),
        rgb(165, 214, 167),
    ];
    scale[(hash % 20).unsigned_abs() as usize % scale.len()]
}

fn color_from_srgb_channels(r: f64, g: f64, b: f64, a: f64) -> rune::Color {
    let channel = |value: f64| rune::color::srgb_decode((value.clamp(0.0, 255.0) / 255.0) as f32);
    rune::Color {
        r: channel(r),
        g: channel(g),
        b: channel(b),
        a: a.clamp(0.0, 1.0) as f32,
    }
}

fn query_hex_color(value: &str) -> Option<rune::Color> {
    // The upstream Color library accepts CSS shorthand hex as well as long
    // hex. Expand 3/4 digit forms before using the shared six-digit parser.
    let raw = value.trim().strip_prefix('#')?;
    if !raw.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let expanded = match raw.len() {
        3 | 4 => raw.chars().flat_map(|ch| [ch, ch]).collect::<String>(),
        6 | 8 => raw.to_string(),
        _ => return None,
    };
    let channel = |index: usize| {
        u8::from_str_radix(&expanded[index..index + 2], 16)
            .ok()
            .map(f64::from)
    };
    let alpha = if expanded.len() == 8 {
        channel(6)? / 255.0
    } else {
        1.0
    };
    Some(color_from_srgb_channels(
        channel(0)?,
        channel(2)?,
        channel(4)?,
        alpha,
    ))
}

// The keyword table used by upstream's `color-string` dependency. Keep the
// exact gray/grey aliases and rebeccapurple entries rather than approximating
// them with a small ad-hoc subset.
const CSS_NAMED_COLORS: &[(&str, [u8; 3])] = &[
    ("aliceblue", [240, 248, 255]),
    ("antiquewhite", [250, 235, 215]),
    ("aqua", [0, 255, 255]),
    ("aquamarine", [127, 255, 212]),
    ("azure", [240, 255, 255]),
    ("beige", [245, 245, 220]),
    ("bisque", [255, 228, 196]),
    ("black", [0, 0, 0]),
    ("blanchedalmond", [255, 235, 205]),
    ("blue", [0, 0, 255]),
    ("blueviolet", [138, 43, 226]),
    ("brown", [165, 42, 42]),
    ("burlywood", [222, 184, 135]),
    ("cadetblue", [95, 158, 160]),
    ("chartreuse", [127, 255, 0]),
    ("chocolate", [210, 105, 30]),
    ("coral", [255, 127, 80]),
    ("cornflowerblue", [100, 149, 237]),
    ("cornsilk", [255, 248, 220]),
    ("crimson", [220, 20, 60]),
    ("cyan", [0, 255, 255]),
    ("darkblue", [0, 0, 139]),
    ("darkcyan", [0, 139, 139]),
    ("darkgoldenrod", [184, 134, 11]),
    ("darkgray", [169, 169, 169]),
    ("darkgreen", [0, 100, 0]),
    ("darkgrey", [169, 169, 169]),
    ("darkkhaki", [189, 183, 107]),
    ("darkmagenta", [139, 0, 139]),
    ("darkolivegreen", [85, 107, 47]),
    ("darkorange", [255, 140, 0]),
    ("darkorchid", [153, 50, 204]),
    ("darkred", [139, 0, 0]),
    ("darksalmon", [233, 150, 122]),
    ("darkseagreen", [143, 188, 143]),
    ("darkslateblue", [72, 61, 139]),
    ("darkslategray", [47, 79, 79]),
    ("darkslategrey", [47, 79, 79]),
    ("darkturquoise", [0, 206, 209]),
    ("darkviolet", [148, 0, 211]),
    ("deeppink", [255, 20, 147]),
    ("deepskyblue", [0, 191, 255]),
    ("dimgray", [105, 105, 105]),
    ("dimgrey", [105, 105, 105]),
    ("dodgerblue", [30, 144, 255]),
    ("firebrick", [178, 34, 34]),
    ("floralwhite", [255, 250, 240]),
    ("forestgreen", [34, 139, 34]),
    ("fuchsia", [255, 0, 255]),
    ("gainsboro", [220, 220, 220]),
    ("ghostwhite", [248, 248, 255]),
    ("gold", [255, 215, 0]),
    ("goldenrod", [218, 165, 32]),
    ("gray", [128, 128, 128]),
    ("green", [0, 128, 0]),
    ("greenyellow", [173, 255, 47]),
    ("grey", [128, 128, 128]),
    ("honeydew", [240, 255, 240]),
    ("hotpink", [255, 105, 180]),
    ("indianred", [205, 92, 92]),
    ("indigo", [75, 0, 130]),
    ("ivory", [255, 255, 240]),
    ("khaki", [240, 230, 140]),
    ("lavender", [230, 230, 250]),
    ("lavenderblush", [255, 240, 245]),
    ("lawngreen", [124, 252, 0]),
    ("lemonchiffon", [255, 250, 205]),
    ("lightblue", [173, 216, 230]),
    ("lightcoral", [240, 128, 128]),
    ("lightcyan", [224, 255, 255]),
    ("lightgoldenrodyellow", [250, 250, 210]),
    ("lightgray", [211, 211, 211]),
    ("lightgreen", [144, 238, 144]),
    ("lightgrey", [211, 211, 211]),
    ("lightpink", [255, 182, 193]),
    ("lightsalmon", [255, 160, 122]),
    ("lightseagreen", [32, 178, 170]),
    ("lightskyblue", [135, 206, 250]),
    ("lightslategray", [119, 136, 153]),
    ("lightslategrey", [119, 136, 153]),
    ("lightsteelblue", [176, 196, 222]),
    ("lightyellow", [255, 255, 224]),
    ("lime", [0, 255, 0]),
    ("limegreen", [50, 205, 50]),
    ("linen", [250, 240, 230]),
    ("magenta", [255, 0, 255]),
    ("maroon", [128, 0, 0]),
    ("mediumaquamarine", [102, 205, 170]),
    ("mediumblue", [0, 0, 205]),
    ("mediumorchid", [186, 85, 211]),
    ("mediumpurple", [147, 112, 219]),
    ("mediumseagreen", [60, 179, 113]),
    ("mediumslateblue", [123, 104, 238]),
    ("mediumspringgreen", [0, 250, 154]),
    ("mediumturquoise", [72, 209, 204]),
    ("mediumvioletred", [199, 21, 133]),
    ("midnightblue", [25, 25, 112]),
    ("mintcream", [245, 255, 250]),
    ("mistyrose", [255, 228, 225]),
    ("moccasin", [255, 228, 181]),
    ("navajowhite", [255, 222, 173]),
    ("navy", [0, 0, 128]),
    ("oldlace", [253, 245, 230]),
    ("olive", [128, 128, 0]),
    ("olivedrab", [107, 142, 35]),
    ("orange", [255, 165, 0]),
    ("orangered", [255, 69, 0]),
    ("orchid", [218, 112, 214]),
    ("palegoldenrod", [238, 232, 170]),
    ("palegreen", [152, 251, 152]),
    ("paleturquoise", [175, 238, 238]),
    ("palevioletred", [219, 112, 147]),
    ("papayawhip", [255, 239, 213]),
    ("peachpuff", [255, 218, 185]),
    ("peru", [205, 133, 63]),
    ("pink", [255, 192, 203]),
    ("plum", [221, 160, 221]),
    ("powderblue", [176, 224, 230]),
    ("purple", [128, 0, 128]),
    ("rebeccapurple", [102, 51, 153]),
    ("red", [255, 0, 0]),
    ("rosybrown", [188, 143, 143]),
    ("royalblue", [65, 105, 225]),
    ("saddlebrown", [139, 69, 19]),
    ("salmon", [250, 128, 114]),
    ("sandybrown", [244, 164, 96]),
    ("seagreen", [46, 139, 87]),
    ("seashell", [255, 245, 238]),
    ("sienna", [160, 82, 45]),
    ("silver", [192, 192, 192]),
    ("skyblue", [135, 206, 235]),
    ("slateblue", [106, 90, 205]),
    ("slategray", [112, 128, 144]),
    ("slategrey", [112, 128, 144]),
    ("snow", [255, 250, 250]),
    ("springgreen", [0, 255, 127]),
    ("steelblue", [70, 130, 180]),
    ("tan", [210, 180, 140]),
    ("teal", [0, 128, 128]),
    ("thistle", [216, 191, 216]),
    ("tomato", [255, 99, 71]),
    ("turquoise", [64, 224, 208]),
    ("violet", [238, 130, 238]),
    ("wheat", [245, 222, 179]),
    ("white", [255, 255, 255]),
    ("whitesmoke", [245, 245, 245]),
    ("yellow", [255, 255, 0]),
    ("yellowgreen", [154, 205, 50]),
];

fn split_css_function_args(inner: &str) -> Option<Vec<String>> {
    // color-string accepts both comma-separated and whitespace-separated
    // channels, including the legacy grammar's mixtures of the two. A slash
    // (or the pipe accepted by its separator character class) introduces the
    // alpha channel even when earlier channels used commas.
    let (channels, slash_alpha) = match inner.find(['/', '|']) {
        Some(index) => {
            let (channels, rest) = inner.split_at(index);
            let alpha = rest[1..].trim();
            if alpha.contains(['/', '|']) {
                return None;
            }
            (channels, Some(alpha))
        }
        None => (inner, None),
    };
    let mut parts = Vec::new();
    if channels.contains(',') {
        for segment in channels.split(',') {
            let segment = segment.trim();
            if segment.is_empty() {
                return None;
            }
            parts.extend(segment.split_whitespace().map(str::to_string));
        }
    } else {
        parts.extend(channels.split_whitespace().map(str::to_string));
    }
    if let Some(alpha) = slash_alpha {
        if alpha.is_empty() || alpha.split_whitespace().count() != 1 {
            return None;
        }
        parts.push(alpha.into());
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts)
}

fn css_alpha(part: Option<&str>, percent_allowed: bool) -> Option<f64> {
    let Some(part) = part else {
        return Some(1.0);
    };
    if let Some(percent) = part.strip_suffix('%') {
        if !percent_allowed {
            return None;
        }
        return percent.parse::<f64>().ok().map(|alpha| alpha * 0.01);
    }
    part.parse::<f64>().ok()
}

fn parse_rgb_function(inner: &str) -> Option<rune::Color> {
    let parts = split_css_function_args(inner)?;
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let percent = parts[0].ends_with('%');
    if parts[..3].iter().any(|part| part.ends_with('%') != percent) {
        return None;
    }
    let mut channels = [0.0; 3];
    for (index, part) in parts[..3].iter().enumerate() {
        channels[index] = if percent {
            part.strip_suffix('%')?
                .parse::<f64>()
                .ok()
                .map(|value| (value * 2.55).round())?
        } else {
            // color-string's integer rgb() grammar does not accept decimal
            // channels, even though its percentage form does.
            part.parse::<i64>().ok().map(|value| value as f64)?
        };
    }
    let alpha = css_alpha(parts.get(3).map(String::as_str), true)?;
    Some(color_from_srgb_channels(
        channels[0],
        channels[1],
        channels[2],
        alpha,
    ))
}

fn css_hue(part: &str) -> Option<f64> {
    let hue = part
        .strip_suffix("deg")
        .unwrap_or(part)
        .parse::<f64>()
        .ok()?;
    Some(hue.rem_euclid(360.0))
}

fn css_percent_channel(part: &str) -> Option<f64> {
    part.strip_suffix('%')?.parse::<f64>().ok()
}

fn parse_hsl_function(inner: &str) -> Option<(f64, f64, f64, f64)> {
    let parts = split_css_function_args(inner)?;
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    Some((
        css_hue(&parts[0])?,
        css_percent_channel(&parts[1])?.clamp(0.0, 100.0),
        css_percent_channel(&parts[2])?.clamp(0.0, 100.0),
        css_alpha(parts.get(3).map(String::as_str), false)?.clamp(0.0, 1.0),
    ))
}

fn hsl_to_rgb_channels(h: f64, s: f64, l: f64) -> [f64; 3] {
    let h = h / 360.0;
    let s = s / 100.0;
    let l = l / 100.0;
    if s == 0.0 {
        let value = l * 255.0;
        return [value, value, value];
    }
    let t2 = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let t1 = 2.0 * l - t2;
    let mut rgb = [0.0; 3];
    for (index, value) in rgb.iter_mut().enumerate() {
        let mut t3 = h + (1.0 - index as f64) / 3.0;
        if t3 < 0.0 {
            t3 += 1.0;
        }
        if t3 > 1.0 {
            t3 -= 1.0;
        }
        let channel = if 6.0 * t3 < 1.0 {
            t1 + (t2 - t1) * 6.0 * t3
        } else if 2.0 * t3 < 1.0 {
            t2
        } else if 3.0 * t3 < 2.0 {
            t1 + (t2 - t1) * (2.0 / 3.0 - t3) * 6.0
        } else {
            t1
        };
        *value = channel * 255.0;
    }
    rgb
}

fn hwb_to_rgb_channels(h: f64, wh: f64, bl: f64) -> [f64; 3] {
    let h = h / 360.0;
    let mut wh = wh / 100.0;
    let mut bl = bl / 100.0;
    let ratio = wh + bl;
    if ratio > 1.0 {
        wh /= ratio;
        bl /= ratio;
    }
    let index = (6.0 * h).floor() as i32;
    let v = 1.0 - bl;
    let mut f = 6.0 * h - index as f64;
    if index & 1 != 0 {
        f = 1.0 - f;
    }
    let n = wh + f * (v - wh);
    let (r, g, b) = match index {
        1 => (n, v, wh),
        2 => (wh, v, n),
        3 => (wh, n, v),
        4 => (n, wh, v),
        5 => (v, wh, n),
        _ => (v, n, wh),
    };
    [r * 255.0, g * 255.0, b * 255.0]
}

fn parse_hsl_color(inner: &str) -> Option<rune::Color> {
    let (h, s, l, alpha) = parse_hsl_function(inner)?;
    let [r, g, b] = hsl_to_rgb_channels(h, s, l);
    Some(color_from_srgb_channels(r, g, b, alpha))
}

fn parse_hwb_color(inner: &str) -> Option<rune::Color> {
    // Unlike hsl(), upstream color-string v1's hwb grammar requires commas.
    let parts = inner.split(',').map(str::trim).collect::<Vec<_>>();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let h = css_hue(parts[0])?;
    let wh = css_percent_channel(parts[1])?.clamp(0.0, 100.0);
    let bl = css_percent_channel(parts[2])?.clamp(0.0, 100.0);
    let alpha = css_alpha(parts.get(3).copied(), false)?.clamp(0.0, 1.0);
    let [r, g, b] = hwb_to_rgb_channels(h, wh, bl);
    Some(color_from_srgb_channels(r, g, b, alpha))
}

fn query_css_color(value: &str) -> Option<rune::Color> {
    let input = value.trim();
    if input.starts_with('#') {
        return query_hex_color(input);
    }
    if input == "transparent" {
        return Some(color_from_srgb_channels(0.0, 0.0, 0.0, 0.0));
    }
    if let Some(rgb) = CSS_NAMED_COLORS.iter().find(|(name, _)| *name == input) {
        return Some(color_from_srgb_channels(
            f64::from(rgb.1[0]),
            f64::from(rgb.1[1]),
            f64::from(rgb.1[2]),
            1.0,
        ));
    }
    let (function, inner) = input.split_once('(')?;
    let inner = inner.strip_suffix(')')?;
    match function {
        "rgb" | "rgba" => parse_rgb_function(inner),
        "hsl" | "hsla" => parse_hsl_color(inner),
        "hwb" => parse_hwb_color(inner),
        _ => None,
    }
}

/// Upstream `decodeURIComponent` with its URIError fallback: decode a complete
/// UTF-8 percent-encoded byte sequence, otherwise keep the original segment.
fn decode_uri_component(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return segment.into();
            }
            let hex = |byte: u8| -> Option<u8> {
                match byte {
                    b'0'..=b'9' => Some(byte - b'0'),
                    b'a'..=b'f' => Some(byte - b'a' + 10),
                    b'A'..=b'F' => Some(byte - b'A' + 10),
                    _ => None,
                }
            };
            let Some(high) = hex(bytes[index + 1]) else {
                return segment.into();
            };
            let Some(low) = hex(bytes[index + 2]) else {
                return segment.into();
            };
            decoded.push(high * 16 + low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).unwrap_or_else(|_| segment.into())
}

fn js_regex_text(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                // JavaScript's Array.prototype.toString renders null and
                // undefined elements as empty fields, unlike scalar null.
                Value::Null => String::new(),
                other => js_regex_text(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        other => js_to_string(other),
    }
}

fn color_eq_hex(color: rune::Color, hex: &str) -> bool {
    query_hex_color(hex).is_some_and(|expected| {
        (color.r - expected.r).abs() < 0.0001
            && (color.g - expected.g).abs() < 0.0001
            && (color.b - expected.b).abs() < 0.0001
    })
}

fn summary_category_color(path: &[String], cats: &[SummaryCategory]) -> rune::Color {
    // Upstream first requires the exact category to exist. It then walks one
    // parent at a time and stops at uncategorized if any parent is missing.
    let mut path = path.to_vec();
    loop {
        let Some(cat) = cats.iter().find(|cat| cat.path == path) else {
            return crate::theme::rgb(204, 204, 204);
        };
        if let Some(color) = cat.color {
            return color;
        }
        if path.pop().is_none() || path.is_empty() {
            return crate::theme::rgb(204, 204, 204);
        }
    }
}

fn regex_matches_category(cat: &SummaryCategory, subject: &str) -> bool {
    let Some(regex) = &cat.regex else {
        return false;
    };
    let flags = if cat.ignore_case { "(?mi)" } else { "(?m)" };
    regex::Regex::new(&format!("{flags}{regex}"))
        .ok()
        .is_some_and(|regex| regex.is_match(subject))
}

fn summary_fallback_color(
    subject: &str,
    cats: &[SummaryCategory],
    use_fallback: bool,
) -> rune::Color {
    let mut best = None;
    for cat in cats
        .iter()
        .filter(|cat| regex_matches_category(cat, subject))
    {
        // lodash `maxBy` keeps the first candidate on equal rank.
        if best.is_none_or(|current: &SummaryCategory| cat.rank > current.rank) {
            best = Some(cat);
        }
    }
    if let Some(cat) = best {
        summary_category_color(&cat.path, cats)
    } else if use_fallback {
        query_color_from_string(subject)
    } else {
        crate::theme::rgb(204, 204, 204)
    }
}

pub fn summary_event_color(event: &Value, key: &str, settings: Option<&Value>) -> rune::Color {
    let cats = summary_categories(settings);
    let color_key = event.get("data").and_then(|data| data.get(key));
    // Upstream treats any array-valued summary key as a category path and in
    // that branch ignores even an explicit `data.$color`.
    if let Some(array) = color_key.and_then(Value::as_array) {
        let path = array
            .iter()
            .map(|value| decode_uri_component(&js_regex_text(value)))
            .collect::<Vec<_>>();
        return summary_category_color(&path, &cats);
    }
    if let Some(color) = event
        .get("data")
        .and_then(|data| data.get("$color"))
        .and_then(Value::as_str)
        .and_then(query_css_color)
    {
        return color;
    }
    let use_fallback = settings
        .and_then(|settings| settings.get("useColorFallback"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // JavaScript RegExp.test coerces even pathological non-string values with
    // ToString. A missing key is the upstream `undefined` value, which is
    // distinct from both an empty string and JSON null.
    let subject = color_key
        .map(js_regex_text)
        .unwrap_or_else(|| "undefined".into());
    summary_fallback_color(&subject, &cats, use_fallback)
}

fn summary_view(
    events: &[Value],
    state: &State,
    settings: Option<&Value>,
    locale: &str,
    t: AwTheme,
) -> El {
    let key = state.summary_key.text.trim().to_string();
    let entries = events
        .iter()
        .map(|event| {
            let label = event
                .get("data")
                .and_then(|data| data.get(&key))
                .map(summary_event_data_text)
                .unwrap_or_default();
            let color = summary_event_color(event, &key, settings);
            (label, value_duration(event), color)
        })
        .collect::<Vec<_>>();
    col()
        .w_full()
        .gap(8.0)
        .child(field_box_fill(
            "query-summary-key-box",
            38.0,
            t,
            text_input(&state.summary_key, type_::body())
                .key("query-summary-key")
                .label(crate::i18n::tr(locale, "ui.eventView.dataKey"))
                .placeholder(
                    crate::i18n::tr(locale, "ui.eventView.dataKey"),
                    t.text_muted,
                )
                .single_line()
                .color(t.text)
                .on_edit(|s: &mut AppState| &mut s.pages.query.summary_key),
        ))
        .child(localized_summary_chart(
            "query-summary-chart",
            entries,
            crate::i18n::tr(locale, "visualizations.noData"),
            locale,
            t,
        ))
}

fn timeline_view(events: &[Value], state: &State, locale: &str, t: AwTheme) -> El {
    let mut parsed = selectable_timeline_events(events)
        .into_iter()
        .filter_map(|event| {
            let timestamp = event.get("timestamp").and_then(Value::as_str)?;
            let start = chrono::DateTime::parse_from_rfc3339(timestamp)
                .ok()?
                .timestamp_millis() as f64
                / 1000.0;
            let duration = value_duration(event);
            let title = search_timeline_title(event);
            let color = query_color_from_string(&title);
            Some((event, start, duration, title, color))
        })
        .collect::<Vec<_>>();
    parsed.sort_by(|a, b| a.1.total_cmp(&b.1));
    let min = parsed
        .iter()
        .map(|event| event.1)
        .fold(f64::INFINITY, f64::min);
    let max = parsed
        .iter()
        .map(|event| event.1 + event.2)
        .fold(f64::NEG_INFINITY, f64::max);
    let (fit_start, fit_end) = if parsed.is_empty() {
        (0.0, 1.0)
    } else {
        (min, max.max(min + 1.0))
    };
    let entries = parsed
        .iter()
        .map(|(event, start, duration, title, color)| {
            (
                title.clone(),
                search_timeline_tooltip(event, locale),
                *start,
                *duration,
                *color,
            )
        })
        .collect::<Vec<_>>();
    let view_start = state.selectable_timeline.start.unwrap_or(fit_start);
    let view_end = state.selectable_timeline.end.unwrap_or(fit_end);
    let start_label = chrono::DateTime::<Utc>::from_timestamp(view_start as i64, 0)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_default();
    let end_label = chrono::DateTime::<Utc>::from_timestamp(view_end as i64, 0)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_default();
    col().w_full().h(300.0).scroll(ScrollSpec::default()).child(
        interactive_selectable_timeline_chart(
            "query-timeline-chart",
            start_label,
            end_label,
            entries,
            fit_start,
            fit_end,
            state.selectable_timeline,
            crate::i18n::tr(locale, "visualizations.noData"),
            SelectableTimelineTarget::Query,
            t,
        ),
    )
}

fn result_view(
    state: &State,
    settings: Option<&Value>,
    value: Option<&Value>,
    locale: &str,
    viewport_width: f32,
    t: AwTheme,
    _kit: &Kit,
    _overlays: &mut Vec<El>,
) -> El {
    let vis_options = [
        (
            "eventlist",
            crate::i18n::tr(locale, "ui.eventView.eventList"),
        ),
        ("timeline", crate::i18n::tr(locale, "ui.eventView.timeline")),
        ("summary", crate::i18n::tr(locale, "ui.eventView.summary")),
        ("raw", crate::i18n::tr(locale, "ui.eventView.rawJson")),
    ];
    let mut tabs = row()
        .key("query-vis-select")
        .role("tablist")
        .gap(16.0)
        .mb(2.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light);
    for (id, label) in vis_options {
        let selected = state.vis_method == id;
        let id_string = id.to_string();
        tabs = tabs.child(ui::tab_button(
            format!("query-vis-method-{id}"),
            label,
            selected,
            t,
            move |s: &mut AppState, _tx| {
                s.pages.query.vis_method = id_string.clone();
            },
        ));
    }
    let mut out = col().w_full().gap(12.0).child(tabs);
    if let Some(value) = value {
        if let Some(events) = event_array(value) {
            out = out.child(match state.vis_method.as_str() {
                "timeline" => timeline_view(events, state, locale, t),
                "summary" => summary_view(events, state, settings, locale, t),
                "raw" => raw_result(value, t),
                _ => event_list(events, state, locale, viewport_width, t),
            });
        } else {
            out = out.child(raw_result(value, t));
        }
    } else {
        out = out.child(ui::empty_state(
            "query-empty",
            crate::i18n::tr(locale, "ui.query.selectSaved"),
            None,
            t,
        ));
    }
    out
}

fn raw_result(value: &Value, t: AwTheme) -> El {
    col()
        .key("query-raw-result")
        .w_full()
        .px(12.0)
        .py(10.0)
        .fill(t.surface_muted)
        .border(1.0, t.border_light)
        .radius(ui::RADIUS_CONTROL)
        .child(
            text(format_query_result(value))
                .font(type_::mono_small())
                .color(t.text_muted)
                .w_full()
                .wrap(),
        )
}

fn close_panels(s: &mut AppState) {
    s.pages.query.show_save_panel = false;
    s.pages.query.save_query_draft = None;
    s.pages.query.show_rename_panel = false;
    s.pages.query.rename_query_target = None;
    s.pages.query.confirm_update = false;
    s.pages.query.confirm_delete = false;
    s.pages.query.delete_query_target = None;
}

fn input_line(
    key: &'static str,
    edit: &TextEdit,
    width: f32,
    placeholder: &'static str,
    t: AwTheme,
) -> El {
    field_box(
        format!("{key}-box"),
        width,
        32.0,
        t,
        text_input(edit, type_::control())
            .key(key)
            .label(placeholder)
            .placeholder(placeholder, t.text_muted)
            .single_line()
            .color(t.text)
            .on_edit(move |s: &mut AppState| match key {
                "query-save-name" => &mut s.pages.query.save_query_name,
                _ => &mut s.pages.query.rename_query_name,
            }),
    )
}

/// Window-level saved-query dialogs.
pub fn modal_overlay(s: &AppState, t: AwTheme) -> Option<El> {
    let locale = crate::effective_locale(s);
    let state = &s.pages.query;
    if !state.confirm_update
        && !state.show_save_panel
        && !state.show_rename_panel
        && !state.confirm_delete
    {
        return None;
    }
    let saved_query_pending = state.saved_query_pending;
    let (selected_id, selected_name) = state
        .saved_queries
        .borrow()
        .iter()
        .find(|query| query.id == state.selected_saved_query_id)
        .map(|query| (query.id.clone(), query.name.clone()))
        .unwrap_or_else(|| (state.selected_saved_query_id.clone(), String::new()));
    let mut root = col()
        .key("query-modal-root")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

    if state.confirm_update {
        let update_id = selected_id.clone();
        let update_name = selected_name.clone();
        let actions = row()
            .w_full()
            .justify_end()
            .gap(7.0)
            .child(button(
                "query-cancel-update",
                "Cancel",
                ButtonKind::Secondary,
                saved_query_pending,
                t,
                |s, _| {
                    if !s.pages.query.saved_query_pending {
                        close_panels(s);
                    }
                },
            ))
            .child(button(
                "query-confirm-update",
                "Update",
                ButtonKind::Primary,
                saved_query_pending,
                t,
                move |s, _| {
                    if s.pages.query.saved_query_pending {
                        return;
                    }
                    let Some(draft) = s.pages.query.save_query_draft.clone() else {
                        close_panels(s);
                        return;
                    };
                    debug_assert_eq!(draft.id, update_id);
                    debug_assert_eq!(draft.name, update_name);
                    let queries = s
                        .pages
                        .query
                        .saved_queries
                        .borrow()
                        .iter()
                        .map(|q| {
                            if q.id == draft.id {
                                draft.clone()
                            } else {
                                q.clone()
                            }
                        })
                        .collect::<Vec<_>>();
                    start_saved_query_mutation(s, SavedQueryMutationAction::Update, queries);
                },
            ));
        root = root.child(panel(
            "Update Query",
            "Update Query",
            text(format!("Update saved query \"{selected_name}\"?"))
                .font(type_::body())
                .color(t.text)
                .wrap()
                .w_full(),
            actions,
            t,
            true,
        ));
    }
    if state.show_save_panel {
        let actions = row()
            .w_full()
            .justify_end()
            .gap(7.0)
            .child(button(
                "query-cancel-save",
                "Cancel",
                ButtonKind::Secondary,
                saved_query_pending,
                t,
                |s, _| {
                    if !s.pages.query.saved_query_pending {
                        close_panels(s);
                    }
                },
            ))
            .child(button(
                "query-confirm-save",
                crate::i18n::tr(&locale, "common.save"),
                ButtonKind::Primary,
                saved_query_pending,
                t,
                |s, _| {
                    if s.pages.query.saved_query_pending {
                        return;
                    }
                    let trimmed = s.pages.query.save_query_name.text.trim().to_string();
                    if trimmed.is_empty() {
                        let error_locale = crate::effective_locale(s);
                        s.pages.query.saved_query_error =
                            crate::i18n::tr(&error_locale, "ui.query.emptyName").into();
                        return;
                    }
                    let Some(draft) = s.pages.query.save_query_draft.clone() else {
                        close_panels(s);
                        return;
                    };
                    let existing = s
                        .pages
                        .query
                        .saved_queries
                        .borrow()
                        .iter()
                        .map(|q| q.id.clone())
                        .collect::<Vec<_>>();
                    let id = build_saved_query_id(&trimmed, &existing);
                    let draft = SavedQuery {
                        id: id.clone(),
                        name: trimmed,
                        ..draft
                    };
                    let mut queries = s.pages.query.saved_queries.borrow().clone();
                    queries.push(draft);
                    start_saved_query_mutation(
                        s,
                        SavedQueryMutationAction::Create { created_id: id },
                        queries,
                    );
                },
            ));
        let content = col()
            .w_full()
            .gap(6.0)
            .child(
                text(crate::i18n::tr(&locale, "ui.query.savedNameLabel"))
                    .font(type_::body())
                    .color(t.text),
            )
            .child(input_line(
                "query-save-name",
                &state.save_query_name,
                330.0,
                crate::i18n::tr(&locale, "ui.query.namePlaceholder"),
                t,
            ));
        root = root.child(panel(
            "Save Query",
            crate::i18n::tr(&locale, "ui.query.saveTitle"),
            content,
            actions,
            t,
            false,
        ));
    }
    if state.show_rename_panel {
        let rename_id = state
            .rename_query_target
            .as_ref()
            .map(|target| target.id.clone())
            .unwrap_or_else(|| selected_id.clone());
        let actions = row()
            .w_full()
            .justify_end()
            .gap(7.0)
            .child(button(
                "query-cancel-rename",
                "Cancel",
                ButtonKind::Secondary,
                saved_query_pending,
                t,
                |s, _| {
                    if !s.pages.query.saved_query_pending {
                        close_panels(s);
                    }
                },
            ))
            .child(button(
                "query-confirm-rename",
                crate::i18n::tr(&locale, "ui.query.rename"),
                ButtonKind::Primary,
                saved_query_pending,
                t,
                move |s, _| {
                    if s.pages.query.saved_query_pending {
                        return;
                    }
                    let trimmed = s.pages.query.rename_query_name.text.trim().to_string();
                    if trimmed.is_empty() {
                        let error_locale = crate::effective_locale(s);
                        s.pages.query.saved_query_error =
                            crate::i18n::tr(&error_locale, "ui.query.emptyName").into();
                        return;
                    }
                    let target = rename_id.clone();
                    let queries = s
                        .pages
                        .query
                        .saved_queries
                        .borrow()
                        .iter()
                        .map(|q| {
                            if q.id == target {
                                let mut q = q.clone();
                                q.name = trimmed.clone();
                                q
                            } else {
                                q.clone()
                            }
                        })
                        .collect::<Vec<_>>();
                    start_saved_query_mutation(s, SavedQueryMutationAction::Rename, queries);
                },
            ));
        let content = col()
            .w_full()
            .gap(6.0)
            .child(
                text(crate::i18n::tr(&locale, "ui.query.newNameLabel"))
                    .font(type_::body())
                    .color(t.text),
            )
            .child(input_line(
                "query-rename-name",
                &state.rename_query_name,
                330.0,
                crate::i18n::tr(&locale, "ui.query.namePlaceholder"),
                t,
            ));
        root = root.child(panel(
            "Rename Query",
            crate::i18n::tr(&locale, "ui.query.renameTitle"),
            content,
            actions,
            t,
            false,
        ));
    }
    if state.confirm_delete {
        let delete_target = state.delete_query_target.clone();
        let delete_id = delete_target
            .as_ref()
            .map(|target| target.id.clone())
            .unwrap_or_else(|| selected_id.clone());
        let delete_name = delete_target
            .as_ref()
            .map(|target| target.name.clone())
            .unwrap_or_else(|| selected_name.clone());
        let actions = row()
            .w_full()
            .justify_end()
            .gap(7.0)
            .child(button(
                "query-cancel-delete",
                "Cancel",
                ButtonKind::Secondary,
                saved_query_pending,
                t,
                |s, _| {
                    if !s.pages.query.saved_query_pending {
                        close_panels(s);
                    }
                },
            ))
            .child(button(
                "query-confirm-delete",
                "Delete",
                ButtonKind::Danger,
                saved_query_pending,
                t,
                move |s, _| {
                    if s.pages.query.saved_query_pending {
                        return;
                    }
                    let target = delete_id.clone();
                    let queries = s
                        .pages
                        .query
                        .saved_queries
                        .borrow()
                        .iter()
                        .filter(|q| q.id != target)
                        .cloned()
                        .collect::<Vec<_>>();
                    start_saved_query_mutation(
                        s,
                        SavedQueryMutationAction::Delete { target_id: target },
                        queries,
                    );
                },
            ));
        root = root.child(panel(
            "Delete Query",
            "Delete Query",
            text(format!(
                "Delete saved query \"{delete_name}\"? This cannot be undone."
            ))
            .font(type_::body())
            .color(t.text)
            .wrap()
            .w_full(),
            actions,
            t,
            true,
        ));
    }

    Some(root)
}

static RESIZE_HANDLE_ICON: Icon = Icon::svg(
    "query-resize-handle",
    r#"<svg viewBox="0 0 12 12"><path fill="none" stroke="currentColor" stroke-width="1" d="M2 10L10 2M6 10L10 6"/></svg>"#,
);

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    // Browser date inputs follow the host browser/system locale rather than the
    // user-selected ActivityWatch interface language.
    let browser_locale = cx.locale().unwrap_or("").to_string();
    let viewport_width = cx.window_size().0;
    let locale = crate::effective_locale(s);
    load_saved_queries_if_needed(s);
    let state = &s.pages.query;
    let saved_queries = sorted_saved_queries(state);
    let selected = saved_queries
        .iter()
        .find(|q| q.id == state.selected_saved_query_id)
        .cloned();
    let select_saved_label = crate::i18n::tr(&locale, "ui.query.selectSaved").to_string();
    let mut saved_menu: Vec<(String, String)> = vec![("".into(), select_saved_label.clone())];
    saved_menu.extend(saved_queries.iter().map(|q| (q.id.clone(), q.name.clone())));
    let saved_value = selected
        .as_ref()
        .map(|q| q.name.clone())
        .unwrap_or(select_saved_label);
    let selected_exists = selected.is_some();
    let saved_query_pending = state.saved_query_pending;

    let kit = crate::theme::control_kit();
    let mut overlays = Vec::new();

    let mut root = page_card("page-query", t)
        .gap(0.0)
        .child(ui::page_header(
            crate::i18n::tr(&locale, "query.title"),
            None,
            rune::spacer(),
            t,
        ))
        .child(
            row()
                .w_full()
                .flex_wrap()
                .items_baseline()
                .gap(3.0)
                .mt(8.0)
                .child(
                    text(crate::i18n::tr(&locale, "query.docsHelpPrefix"))
                        .font(type_::label())
                        .color(t.text_muted),
                )
                .child(
                    text(crate::i18n::tr(&locale, "query.docsHelpLink"))
                        .font(type_::label())
                        .color(t.primary)
                        .cursor(rune::Cursor::Pointer)
                        .role("link")
                        .label(crate::i18n::tr(&locale, "query.docsHelpLink"))
                        .focusable(true)
                        .press_on_return()
                        .focus_ring(2.0, 2.0, t.primary)
                        .on_press(|_s: &mut AppState, tx: &mut Tx| {
                            let _ = tx.open_url("https://docs.activitywatch.net/en/latest/examples/querying-data.html");
                        }),
                )
                .child(
                    text(crate::i18n::tr(&locale, "query.docsHelpSuffix"))
                        .font(type_::label())
                        .color(t.text_muted),
                ),
        );

    if !state.error.is_empty() {
        root = root.child(row().w_full().mt(10.0).child(alert(state.error.clone(), t)));
    }
    if !state.saved_query_error.is_empty() {
        root = root.child(
            row()
                .w_full()
                .mt(10.0)
                .child(alert(state.saved_query_error.clone(), t)),
        );
    }

    root = root.child(
        row()
            .w_full()
            .items_end()
            .flex_wrap()
            .gap(10.0)
            .mt(14.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(260.0)
                    .gap(0.0)
                    .child(form_label(
                        crate::i18n::tr(&locale, "ui.query.savedQueries"),
                        t,
                    ))
                    .child(select_menu_fill_md(
                        "query-saved-select",
                        saved_value,
                        saved_menu,
                        state.selected_saved_query_id.clone(),
                        t,
                        |s: &mut AppState, id, _tx| {
                            let Some(id) = id else {
                                return;
                            };
                            s.pages.query.selected_saved_query_id = id.to_string();
                            if !id.is_empty() {
                                load_selected_query(s);
                            }
                        },
                    )),
            )
            .child(
                row()
                    .gap(8.0)
                    .flex_wrap()
                    .child(button(
                        "query-save-current",
                        crate::i18n::tr(&locale, "ui.query.saveCurrent"),
                        ButtonKind::Success,
                        saved_query_pending,
                        t,
                        move |s, tx| {
                            if s.pages.query.saved_query_pending {
                                return;
                            }
                            close_panels(s);
                            let selected_id = s.pages.query.selected_saved_query_id.clone();
                            let (selected_id, selected_name) = s
                                .pages
                                .query
                                .saved_queries
                                .borrow()
                                .iter()
                                .find(|q| q.id == selected_id)
                                .map(|q| (q.id.clone(), q.name.clone()))
                                .unwrap_or_default();
                            // Bind the snapshot before confirmation, matching the upstream
                            // modal: later editor/date edits must not alter the saved draft.
                            let draft = build_saved_query(s, selected_id, selected_name);
                            if draft.id.is_empty() {
                                let draft_name = default_saved_query_name(&draft.query_code);
                                s.pages.query.saved_query_error.clear();
                                s.pages.query.save_query_draft = Some(draft);
                                s.pages.query.save_query_name.replace_text(draft_name);
                                s.pages.query.show_save_panel = true;
                                tx.focus_when_shown("query-save-name", false);
                            } else {
                                s.pages.query.save_query_draft = Some(draft);
                                s.pages.query.confirm_update = true;
                                tx.focus_when_shown("Update Query-dialog", false);
                            }
                        },
                    ))
                    .child(button(
                        "query-rename",
                        crate::i18n::tr(&locale, "ui.query.rename"),
                        ButtonKind::Secondary,
                        !selected_exists || saved_query_pending,
                        t,
                        move |s, tx| {
                            if s.pages.query.saved_query_pending {
                                return;
                            }
                            close_panels(s);
                            s.pages.query.saved_query_error.clear();
                            let id = s.pages.query.selected_saved_query_id.clone();
                            if let Some(saved) = s
                                .pages
                                .query
                                .saved_queries
                                .borrow()
                                .iter()
                                .find(|q| q.id == id)
                                .cloned()
                            {
                                s.pages
                                    .query
                                    .rename_query_name
                                    .replace_text(saved.name.clone());
                                s.pages.query.rename_query_target = Some(saved);
                                s.pages.query.show_rename_panel = true;
                                tx.focus_when_shown("query-rename-name", false);
                            }
                        },
                    ))
                    .child(icon_button(
                        "query-delete",
                        crate::i18n::tr(&locale, "common.delete"),
                        &AW_TRASH,
                        ButtonKind::Danger,
                        !selected_exists || saved_query_pending,
                        t,
                        move |s, tx| {
                            if s.pages.query.saved_query_pending {
                                return;
                            }
                            close_panels(s);
                            let id = s.pages.query.selected_saved_query_id.clone();
                            if let Some(saved) = s
                                .pages
                                .query
                                .saved_queries
                                .borrow()
                                .iter()
                                .find(|q| q.id == id)
                                .cloned()
                            {
                                s.pages.query.delete_query_target = Some(saved);
                                s.pages.query.confirm_delete = true;
                                tx.focus_when_shown("Delete Query-dialog", false);
                            }
                        },
                    )),
            ),
    );

    let today = date_value(crate::clock::now_local().date_naive()).expect("today is a valid date");
    let tomorrow = date_value(crate::clock::now_local().date_naive() + chrono::Duration::days(1))
        .expect("tomorrow is a valid date");
    root = root.child(
        row()
            .w_full()
            .flex_wrap()
            .items_end()
            .gap(10.0)
            .mt(12.0)
            .child(
                col()
                    .w(220.0)
                    .gap(0.0)
                    .child(form_label(crate::i18n::tr(&locale, "query.start"), t))
                    .child(
                        DateField::new(&state.startdate)
                            .key("query-start-date")
                            .label(crate::i18n::tr(&locale, "query.start"))
                            .locale(&browser_locale)
                            .width(Some(220.0))
                            .height(32.0)
                            .max(today)
                            .on_edit(|s: &mut AppState| &mut s.pages.query.startdate)
                            .build(&kit, &mut overlays),
                    ),
            )
            .child(
                col()
                    .w(220.0)
                    .gap(0.0)
                    .child(form_label(crate::i18n::tr(&locale, "query.end"), t))
                    .child(
                        DateField::new(&state.enddate)
                            .key("query-end-date")
                            .label(crate::i18n::tr(&locale, "query.end"))
                            .locale(&browser_locale)
                            .width(Some(220.0))
                            .height(32.0)
                            .max(tomorrow)
                            .on_edit(|s: &mut AppState| &mut s.pages.query.enddate)
                            .build(&kit, &mut overlays),
                    ),
            ),
    );

    root = root.child(
        editor_box(
            "query-editor-box",
            state.editor_height,
            t,
            text_input(&state.query_code, type_::mono())
                .key("query-editor")
                .label(crate::i18n::tr(&locale, "ui.query.run"))
                .color(t.text)
                .w_full()
                .h((state.editor_height - 14.0).max(20.0))
                .on_edit(|s: &mut AppState| &mut s.pages.query.query_code)
                .on_key(|s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx| {
                    if ev.key == Key::Enter && ev.mods.ctrl {
                        execute_query(s);
                        true
                    } else {
                        false
                    }
                }),
        )
        .child(
            el().key("query-editor-resize")
                .pin(None, None, Some(1.0), Some(1.0))
                .size(16.0, 16.0)
                .center()
                .hit()
                .cursor(Cursor::ResizeNwse)
                .a11y_hidden()
                .child(icon(&RESIZE_HANDLE_ICON, 12.0).color(t.text_muted))
                .on_drag(|s: &mut AppState, drag: &mut rune::Drag, _tx: &mut Tx| {
                    if drag.phase == rune::Phase::Down {
                        drag.data = s.pages.query.editor_height;
                    } else if !drag.cancelled() {
                        s.pages.query.editor_height = (drag.data + drag.dy).clamp(80.0, 2000.0);
                    }
                }),
        )
        .mt(12.0)
        .mb(8.0),
    );

    let count = state
        .events
        .as_ref()
        .and_then(event_array)
        .map(|events| events.len());
    root = root.child(
        row()
            .w_full()
            .center_y()
            .gap(12.0)
            .mt(8.0)
            .child(button(
                "query-run",
                crate::i18n::tr(&locale, "ui.query.run"),
                ButtonKind::Success,
                false,
                t,
                |s, _| execute_query(s),
            ))
            .child(if state.query_loader.is_busy() {
                text(crate::i18n::tr(&locale, "ui.query.running"))
                    .font(type_::label())
                    .color(t.text_muted)
            } else {
                text(
                    count
                        .map(|n| {
                            crate::i18n::interpolate(
                                crate::i18n::tr(&locale, "ui.query.eventCount"),
                                &[("count", &n.to_string())],
                            )
                        })
                        .unwrap_or_default(),
                )
                .font(type_::label())
                .color(t.text_muted)
            }),
    );
    root = root.child(rule(t).mt(12.0).mb(8.0));
    root = root.child(result_view(
        state,
        s.core_ready().map(|core| &core.settings),
        state.events.as_ref(),
        &locale,
        viewport_width,
        t,
        &kit,
        &mut overlays,
    ));
    for overlay in overlays {
        root = root.child(overlay);
    }
    root
}

fn panel(
    key: &'static str,
    title: &'static str,
    content: El,
    actions: El,
    t: AwTheme,
    centered: bool,
) -> El {
    ui::modal_scrim_motion(
        el().key(format!("{key}-scrim"))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(t.scrim),
    )
    .child(
        if centered {
            row()
                .w_full()
                .h_full()
                .px(12.0)
                .justify_center()
                .items_center()
        } else {
            row()
                .w_full()
                .h_full()
                .px(12.0)
                .justify_center()
                .items_start()
                .pt(28.0)
        }
        .child(
            ui::modal_motion(col().key(format!("{key}-dialog")).role("dialog"))
                .label(title)
                .focusable(true)
                .tab_index(-1)
                .modal(true, |s: &mut AppState| close_panels(s))
                .w_full()
                .max_w(480.0)
                .radius(ui::RADIUS_OVERLAY)
                .fill(t.surface)
                .border(1.0, t.border)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .px(16.0)
                        .py(12.0)
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                        .child(text(title).font(type_::h5()).color(t.text))
                        .child(
                            text("×")
                                .font(TextStyle::new(18.0, 400.0))
                                .color(t.text_muted)
                                .key(format!("{key}-close"))
                                .role("button")
                                .label("Close")
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(rune::Cursor::Pointer)
                                .px(4.0)
                                .on_press(|s: &mut AppState, _tx: &mut Tx| close_panels(s)),
                        ),
                )
                .child(col().w_full().padding(16.0).child(content))
                .child(
                    row()
                        .w_full()
                        .padding(12.0)
                        .border_sides([1.0, 0.0, 0.0, 0.0], t.border_light)
                        .child(actions),
                ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event() -> Value {
        json!({
            "timestamp": "2026-10-31T12:00:00Z",
            "duration": 10.0,
            "data": {"title": "Code"}
        })
    }

    fn assert_color_close(actual: rune::Color, expected: rune::Color) {
        for (actual, expected) in [
            (actual.r, expected.r),
            (actual.g, expected.g),
            (actual.b, expected.b),
            (actual.a, expected.a),
        ] {
            assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
        }
    }

    #[test]
    fn css_color_parser_matches_upstream_color_string_forms() {
        let red = query_hex_color("#ff0000").unwrap();
        for input in [
            "red",
            "#f00",
            "rgb(255, 0, 0)",
            "rgb(255 0 0)",
            "rgb(100%, 0%, 0%)",
            "hsl(0, 100%, 50%)",
            "hsl(360deg 100% 50%)",
            "hwb(0, 0%, 0%)",
        ] {
            assert_color_close(query_css_color(input).unwrap(), red);
        }
        assert_color_close(
            query_css_color("rebeccapurple").unwrap(),
            query_hex_color("#663399").unwrap(),
        );
        let translucent = query_css_color("rgba(255, 0, 0, 50%)").unwrap();
        assert!((translucent.a - 0.5).abs() < 0.0001);
        assert_eq!(query_css_color("transparent").unwrap().a, 0.0);
        assert!(query_css_color("not-a-css-color").is_none());

        let explicit = json!({"data": {"title": "x", "$color": "hsl(0, 100%, 50%)"}});
        assert_color_close(summary_event_color(&explicit, "title", None), red);
    }

    #[test]
    fn category_array_segments_are_percent_decoded_with_uri_error_fallback() {
        assert_eq!(decode_uri_component("Work%20Project"), "Work Project");
        assert_eq!(decode_uri_component("caf%C3%A9"), "café");
        assert_eq!(decode_uri_component("bad%zz"), "bad%zz");
        assert_eq!(decode_uri_component("bad%ff"), "bad%ff");

        let settings = json!({"classes": [
            {
                "name": ["Work Project"],
                "rule": {"type": "none"},
                "data": {"color": "red"}
            }
        ]});
        let event = json!({"data": {"cat": ["Work%20Project"]}});
        assert_color_close(
            summary_event_color(&event, "cat", Some(&settings)),
            query_hex_color("#ff0000").unwrap(),
        );

        let numeric_settings = json!({"classes": [
            {"name": ["42"], "rule": {"type": "none"}, "data": {"color": "red"}}
        ]});
        assert_color_close(
            summary_event_color(
                &json!({"data": {"cat": [42]}}),
                "cat",
                Some(&numeric_settings),
            ),
            query_hex_color("#ff0000").unwrap(),
        );
    }

    #[test]
    fn summary_regex_matching_uses_javascript_tostring_coercion() {
        fn matched_color(value: Value, regex: &str) -> rune::Color {
            let settings = json!({"classes": [
                {
                    "name": ["Matched"],
                    "rule": {"type": "regex", "regex": regex},
                    "data": {"color": "red"}
                }
            ]});
            summary_event_color(&json!({"data": {"title": value}}), "title", Some(&settings))
        }
        let red = query_hex_color("#ff0000").unwrap();
        assert_color_close(matched_color(Value::Null, "^null$"), red);
        assert_color_close(matched_color(json!(42), "^42$"), red);
        assert_color_close(matched_color(json!(true), "^true$"), red);
        assert_color_close(matched_color(json!({"x": 1}), "^\\[object Object\\]$"), red);

        let settings = json!({"classes": [
            {
                "name": ["Matched"],
                "rule": {"type": "regex", "regex": "^undefined$"},
                "data": {"color": "red"}
            }
        ]});
        assert_color_close(
            summary_event_color(&json!({"data": {}}), "missing", Some(&settings)),
            red,
        );
    }

    #[test]
    fn query_search_and_dev_upstream_i18n_keys_are_present() {
        for key in [
            "query.title",
            "query.docsHelpPrefix",
            "query.docsHelpLink",
            "query.docsHelpSuffix",
            "query.start",
            "query.end",
            "ui.query.savedQueries",
            "ui.query.selectSaved",
            "ui.query.saveCurrent",
            "ui.query.rename",
            "ui.query.run",
            "ui.query.saveTitle",
            "ui.query.savedNameLabel",
            "ui.query.namePlaceholder",
            "ui.query.renameTitle",
            "ui.query.newNameLabel",
            "ui.query.eventCount",
            "ui.query.saveError",
            "ui.query.updateConfirm",
            "ui.query.emptyName",
            "ui.query.deleteConfirm",
            "ui.query.noCategories",
            "ui.query.requestError",
            "ui.eventView.eventList",
            "ui.eventView.timeline",
            "ui.eventView.summary",
            "ui.eventView.rawJson",
            "ui.eventView.dataKey",
            "ui.eventList.title",
            "ui.eventList.showing",
            "ui.eventList.expand",
            "ui.eventList.condense",
            "ui.eventList.showMore",
            "visualizations.noData",
            "search.title",
            "search.searchBtn",
            "search.options",
            "search.notFound",
            "search.addWeek",
            "search.addWeekBtn",
            "ui.search.regexPlaceholder",
            "ui.search.hostname",
            "ui.search.showOptions",
            "ui.search.hideOptions",
            "ui.search.searching",
            "ui.queryOptions.hostname",
            "ui.queryOptions.toggles",
            "ui.queryOptions.excludeAfkHelp",
            "extraViews.search.windowEvents",
            "extraViews.search.browserEvents",
            "extraViews.search.timestamp",
            "extraViews.search.duration",
            "extraViews.search.title",
            "extraViews.search.noResults",
            "ui.dev.title",
            "ui.dev.intro",
            "ui.dev.empty",
            "common.cancel",
            "common.save",
            "common.delete",
        ] {
            assert_ne!(crate::i18n::tr("en", key), key, "missing catalog key {key}");
        }
        assert_eq!(
            crate::i18n::interpolate(
                crate::i18n::tr("en", "ui.eventList.showMore"),
                &[("count", "42")],
            ),
            "Show 42 more"
        );
    }

    #[test]
    fn saved_query_ordering_follows_common_localecompare_latin_rules() {
        let mut values = ["Z", "a", "A", "é", "e", "ä", "z"];
        values.sort_by(|a, b| locale_compare_approx(a, b));
        assert_eq!(values, ["a", "A", "ä", "e", "é", "z", "Z"]);
        assert_eq!(
            locale_compare_approx("az", "æ"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            locale_compare_approx("æ", "ae"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            locale_compare_approx("ß", "ss"),
            std::cmp::Ordering::Greater
        );
    }

    #[test]
    fn starting_a_new_query_keeps_prior_results_visible_until_success() {
        let mut app = AppState::new("http://server".into());
        app.pages.query.events = Some(json!([]));
        app.pages
            .query
            .query_code
            .replace_text("RETURN = [];".to_string());
        execute_query(&mut app);
        assert_eq!(app.pages.query.events, Some(json!([])));
        app.pages.query.query_loader.cancel();
    }

    #[test]
    fn categories_placeholder_replaces_only_the_first_occurrence_like_javascript() {
        let expanded = expand_categories_once(
            "a = __CATEGORIES__; b = __CATEGORIES__;",
            &[(vec!["Work".to_string()], json!({"type": "none"}))],
        );
        assert_eq!(
            expanded,
            r#"a = [[["Work"],{"type":"none"}]]; b = __CATEGORIES__;"#
        );
    }

    #[test]
    fn querystr_splits_semicolons_only_outside_double_quoted_strings() {
        let statements = querystr_to_array(
            "events = categorize(events, [{\"regex\": \"foo;bar\"}]);\nRETURN = events;",
        );
        assert_eq!(
            statements,
            vec![
                "events = categorize(events, [{\"regex\": \"foo;bar\"}]);",
                "RETURN = events;"
            ]
        );
    }

    #[test]
    fn querystr_keeps_escaped_quotes_inside_the_same_statement() {
        let statements =
            querystr_to_array("x = query_bucket(\"aw-\\\"quoted\\\";x\"); RETURN = x;");
        assert_eq!(
            statements,
            vec!["x = query_bucket(\"aw-\\\"quoted\\\";x\");", "RETURN = x;"]
        );
    }

    #[test]
    fn event_like_requires_valid_timestamp_finite_duration_and_object_data() {
        assert!(is_event_like(&event()));
        assert!(is_event_like(&json!({
            "timestamp": "2026-10-31T12:00:00+02:00",
            "duration": 0.0,
            "data": {}
        })));
        for value in [
            json!({"timestamp": "not a date", "duration": 10.0, "data": {}}),
            json!({"timestamp": "2026-10-31T12:00:00Z", "duration": "5", "data": {}}),
            json!({"timestamp": "2026-10-31T12:00:00Z", "duration": 10.0, "data": null}),
            json!({"timestamp": "2026-10-31T12:00:00Z", "duration": 10.0, "data": []}),
        ] {
            assert!(!is_event_like(&value), "{value}");
        }
    }

    #[test]
    fn saved_query_ids_slugify_and_avoid_collisions() {
        assert_eq!(build_saved_query_id("  My Query!  ", &[]), "my-query");
        assert_eq!(
            build_saved_query_id(
                "My Query",
                &["my-query".to_string(), "my-query-2".to_string()]
            ),
            "my-query-3"
        );
        assert_eq!(build_saved_query_id("!!!", &[]), "saved-query");
    }

    #[test]
    fn default_saved_query_name_uses_first_nonempty_line_limited_to_60_chars() {
        assert_eq!(
            default_saved_query_name("\n  RETURN = events;  "),
            "RETURN = events;"
        );
        assert_eq!(
            default_saved_query_name(&format!("{}\n", "x".repeat(80))).len(),
            60
        );
    }

    #[test]
    fn legacy_hour_offsets_resolve_as_rounded_day_offsets() {
        let saved = SavedQuery {
            id: "q".into(),
            name: "q".into(),
            query_code: String::new(),
            start_day_offset: None,
            end_day_offset: None,
            start_offset: Some(36),
            end_offset: Some(-24),
            event_type: None,
        };
        assert_eq!(day_offset(&saved, None, saved.start_offset, 0), 2);
        assert_eq!(day_offset(&saved, None, saved.end_offset, -1), -1);
        assert_eq!(day_offset(&saved, Some(4), saved.start_offset, 0), 4);
    }

    #[test]
    fn event_data_values_render_like_vue_interpolation() {
        assert_eq!(render_event_data_value(&json!("hello")), "hello");
        assert_eq!(render_event_data_value(&json!(true)), "true");
        assert_eq!(
            render_event_data_value(&json!(["Work", "Programming"])),
            "[ \"Work\", \"Programming\" ]"
        );
        assert_eq!(render_event_data_value(&json!({"a": 1})), "{ \"a\": 1 }");
        assert_eq!(
            summary_event_data_text(&json!(["Work", "Programming"])),
            "Work,Programming"
        );
        assert_eq!(render_event_data_value(&Value::Null), "");
    }

    #[test]
    fn event_list_mobile_width_matches_upstream_bootstrap_xs_boundary() {
        assert!(event_list_mobile_width(575.98));
        assert!(event_list_mobile_width(575.0));
        assert!(!event_list_mobile_width(575.99));
        assert!(!event_list_mobile_width(576.0));
    }

    #[test]
    fn fallback_colors_include_upstream_custom_names() {
        assert_eq!(
            query_color_from_string("chromium"),
            query_hex_color("#8CF").unwrap()
        );
        assert_eq!(
            query_color_from_string("stackoverflow.com"),
            query_hex_color("#F8AE74").unwrap()
        );
        assert_eq!(
            query_color_from_string("messenger.com"),
            query_hex_color("#748FC9").unwrap()
        );
    }

    #[test]
    fn selectable_timeline_filters_short_events_without_truncating_results() {
        let base = "2026-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let events = (0..302)
            .map(|index| {
                json!({
                    "timestamp": (base + chrono::Duration::seconds(index)).to_rfc3339(),
                    "duration": if index == 0 { 1.0 } else { 1.1 },
                    "data": {"title": format!("event {index}")},
                })
            })
            .collect::<Vec<_>>();

        assert_eq!(selectable_timeline_events(&events).len(), 301);
        assert!(selectable_timeline_events(&events[1..]).len() == 301);
    }

    #[test]
    fn search_timeline_title_matches_generic_upstream_fallbacks() {
        assert_eq!(
            search_timeline_title(&json!({"data": {"title": "Window title", "app": "Code"}})),
            "Window title"
        );
        assert_eq!(
            search_timeline_title(&json!({"data": {"app": "Code", "url": "https://x"}})),
            ""
        );
        let long = "x".repeat(60);
        assert_eq!(
            search_timeline_title(&json!({"data": {"only": long}})).len(),
            50
        );
        let non_bmp = format!("{}😀{}", "x".repeat(48), "y".repeat(20));
        assert_eq!(
            search_timeline_title(&json!({"data": {"only": non_bmp}}))
                .encode_utf16()
                .count(),
            50
        );
        assert_eq!(
            js_utf16_prefix(&format!("{}😀", "x".repeat(49)), 50),
            "x".repeat(49)
        );
    }

    #[test]
    fn summary_colors_follow_explicit_category_and_fallback_rules() {
        let explicit = json!({"data": {"$color": "#112233", "title": "x"}});
        assert_eq!(
            summary_event_color(&explicit, "title", None),
            crate::pages::timeline::viz::hex_color("#112233").unwrap()
        );

        let categorized = json!({"data": {"cat": ["Work", "Programming"]}});
        assert_eq!(
            summary_event_color(&categorized, "cat", None),
            crate::pages::timeline::viz::hex_color("#4ADE80").unwrap()
        );

        let explicit_and_array = json!({"data": {
            "$color": "#112233",
            "cat": ["Work", "Programming"]
        }});
        assert_eq!(
            summary_event_color(&explicit_and_array, "cat", None),
            crate::pages::timeline::viz::hex_color("#4ADE80").unwrap()
        );

        let custom_settings = json!({"classes": [
            {
                "name": ["Work"],
                "rule": {"type": "regex", "regex": "custom"},
                "data": {"color": "#123456"}
            },
            {"name": ["Work", "Programming"], "rule": {"type": "none"}}
        ]});
        assert_eq!(
            summary_event_color(&categorized, "cat", Some(&custom_settings)),
            crate::pages::timeline::viz::hex_color("#123456").unwrap()
        );

        let legacy_settings = json!({"classes": [
            {
                "name": ["Work"],
                "rule": {"type": "regex", "regex": "custom"},
                "data": {"color": "#0F0"}
            },
            {"name": ["Work", "Programming"], "rule": {"type": "none"}}
        ]});
        assert_eq!(
            summary_event_color(&categorized, "cat", Some(&legacy_settings)),
            crate::pages::timeline::viz::hex_color("#4ADE80").unwrap()
        );

        let unmatched = json!({"data": {"title": "definitely unmatched"}});
        let settings = json!({"useColorFallback": false});
        assert_eq!(
            summary_event_color(&unmatched, "title", Some(&settings)),
            crate::pages::timeline::viz::hex_color("#CCCCCC").unwrap()
        );
    }

    fn saved_query(id: &str, name: &str) -> SavedQuery {
        SavedQuery {
            id: id.into(),
            name: name.into(),
            query_code: "RETURN = [];".into(),
            start_day_offset: Some(0),
            end_day_offset: Some(-1),
            start_offset: None,
            end_offset: None,
            event_type: Some("currentwindow".into()),
        }
    }

    fn mutation_answer(
        mutation_id: u64,
        action: SavedQueryMutationAction,
        previous_queries: Vec<SavedQuery>,
        attempted_queries: Vec<SavedQuery>,
        confirmed_queries: Vec<SavedQuery>,
        result: Result<(), String>,
    ) -> SavedQueryMutationAnswer {
        SavedQueryMutationAnswer {
            mutation_id,
            action,
            previous_queries,
            attempted_queries,
            confirmed_queries,
            result,
        }
    }

    #[test]
    fn saved_query_settings_shape_omits_absent_optional_offsets() {
        let value = json!([saved_query("q", "Query")]);
        assert_eq!(
            value,
            json!([{
                "id": "q",
                "name": "Query",
                "query_code": "RETURN = [];",
                "start_day_offset": 0,
                "end_day_offset": -1,
                "event_type": "currentwindow"
            }])
        );
    }

    #[test]
    fn successful_create_answer_selects_created_query_and_closes_panel() {
        let mut s = AppState::default();
        let created = saved_query("created", "Created");
        let attempted = vec![created.clone()];
        *s.pages.query.saved_queries.borrow_mut() = attempted.clone();
        s.pages.query.saved_query_pending = true;
        s.pages.query.saved_query_mutation_serial = 7;
        s.pages.query.show_save_panel = true;
        s.pages.query.save_query_draft = Some(created.clone());

        apply_saved_query_mutation(
            &mut s,
            mutation_answer(
                7,
                SavedQueryMutationAction::Create {
                    created_id: "created".into(),
                },
                Vec::new(),
                attempted,
                vec![created],
                Ok(()),
            ),
        );

        assert!(!s.pages.query.saved_query_pending);
        assert!(!s.pages.query.show_save_panel);
        assert!(s.pages.query.save_query_draft.is_none());
        assert_eq!(s.pages.query.selected_saved_query_id, "created");
        assert!(s.pages.query.saved_query_error.is_empty());
    }

    #[test]
    fn failed_answer_restores_confirmed_list_and_keeps_panel_open() {
        let mut s = AppState::default();
        let previous = vec![saved_query("old", "Old")];
        let attempted = vec![saved_query("old", "Renamed")];
        *s.pages.query.saved_queries.borrow_mut() = attempted.clone();
        s.pages.query.saved_query_pending = true;
        s.pages.query.saved_query_mutation_serial = 3;
        s.pages.query.show_rename_panel = true;

        apply_saved_query_mutation(
            &mut s,
            mutation_answer(
                3,
                SavedQueryMutationAction::Rename,
                previous.clone(),
                attempted,
                previous.clone(),
                Err(SAVED_QUERY_WRITE_ERROR.into()),
            ),
        );

        assert!(!s.pages.query.saved_query_pending);
        assert!(s.pages.query.show_rename_panel);
        assert_eq!(s.pages.query.saved_queries.borrow().clone(), previous);
        assert_eq!(s.pages.query.saved_query_error, SAVED_QUERY_WRITE_ERROR);
    }

    #[test]
    fn answer_does_not_patch_over_replaced_saved_query_inputs() {
        let mut s = AppState::default();
        let previous = vec![saved_query("old", "Old")];
        let attempted = vec![saved_query("old", "Renamed")];
        let replacement = vec![saved_query("other", "Other")];
        *s.pages.query.saved_queries.borrow_mut() = replacement.clone();
        s.pages.query.saved_query_pending = true;
        s.pages.query.saved_query_mutation_serial = 4;

        apply_saved_query_mutation(
            &mut s,
            mutation_answer(
                4,
                SavedQueryMutationAction::Rename,
                previous.clone(),
                attempted,
                previous,
                Err(SAVED_QUERY_WRITE_ERROR.into()),
            ),
        );

        assert_eq!(s.pages.query.saved_queries.borrow().clone(), replacement);
    }

    #[test]
    fn stale_mutation_answer_is_discarded_without_clearing_new_pending_work() {
        let mut s = AppState::default();
        s.pages.query.saved_query_pending = true;
        s.pages.query.saved_query_mutation_serial = 8;

        apply_saved_query_mutation(
            &mut s,
            mutation_answer(
                7,
                SavedQueryMutationAction::Update,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Ok(()),
            ),
        );

        assert!(s.pages.query.saved_query_pending);
    }
    #[test]
    fn expand_event_list_button_uses_upstream_solid_secondary_style() {
        let app = AppState::new("http://server".into());
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| view(s, cx, crate::theme::theme(false)),
            (1100.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let expand = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("query-expand-events"))
            .expect("expand button");
        assert_eq!(expand.fill, crate::theme::theme(false).surface_muted);
    }

    #[test]
    fn selectable_timeline_wheel_zooms_around_pointer() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Query { query: None };
        app.pages.query.vis_method = "timeline".into();
        app.pages.query.events = Some(json!([
            {"timestamp":"2026-01-01T00:00:00Z","duration":3600.0,"data":{"title":"one"}},
            {"timestamp":"2026-01-01T02:00:00Z","duration":3600.0,"data":{"title":"two"}}
        ]));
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
        let chart = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("query-timeline-chart"))
            .expect("timeline chart")
            .rect;
        let x = chart[0] + chart[2] / 2.0;
        let y = chart[1] + 30.0;

        rt.wheel_event(rune::WheelEvent::new(0.0, -40.0).at(x, y));
        rt.frame(0.016);

        let viewport = rt.state.pages.query.selectable_timeline;
        let start = viewport.start.expect("zoom start");
        let end = viewport.end.expect("zoom end");
        assert!(end - start < 10800.0, "window={}", end - start);
        assert!(start > 1767225600.0 - 1.0, "start={start}");
    }

    #[test]
    fn query_date_fields_follow_system_browser_locale_order() {
        fn mount(language: &str) -> rune::Runtime<AppState> {
            let app = AppState::new("http://server".into());
            let mut rt = rune::Runtime::new(
                app,
                |s: &AppState, cx: &mut Cx<AppState>| view(s, cx, crate::theme::theme(false)),
                (1100.0, 900.0),
                rune::Env::new(true, 1.0),
            );
            rt.set_languages([language]);
            rt.frame(0.0);
            rt.frame(0.016);
            rt
        }
        fn x(rt: &rune::Runtime<AppState>, key: &str) -> f32 {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect[0]
        }

        let us = mount("en-US");
        assert!(x(&us, "query-start-date-month") < x(&us, "query-start-date-day"));
        let gb = mount("en-GB");
        assert!(x(&gb, "query-start-date-day") < x(&gb, "query-start-date-month"));
    }

    #[test]
    fn query_editor_resizes_vertically_from_native_handle() {
        let app = AppState::new("http://server".into());
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| view(s, cx, crate::theme::theme(false)),
            (1100.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        fn rect(rt: &rune::Runtime<AppState>, key: &str) -> [f32; 4] {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect
        }
        let initial_box = rect(&rt, "query-editor-box");
        assert!((initial_box[3] - 254.0).abs() < 0.6);
        let handle = rect(&rt, "query-editor-resize");
        let x = handle[0] + handle[2] / 2.0;
        let y = handle[1] + handle[3] / 2.0;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x, y + 48.0);
        rt.frame(0.016);
        rt.pointer_up(x, y + 48.0);
        rt.frame(0.016);
        assert!((rt.state.pages.query.editor_height - 302.0).abs() < 0.6);
        assert!((rect(&rt, "query-editor-box")[3] - 302.0).abs() < 0.6);
        assert!((rect(&rt, "query-editor")[3] - 288.0).abs() < 0.6);
    }

    #[test]
    fn delete_query_modal_outside_click_cancels_like_upstream() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Query { query: None };
        app.pages.query.confirm_delete = true;
        app.pages.query.delete_query_target = Some(SavedQuery {
            id: "query-id".into(),
            name: "Saved".into(),
            query_code: "RETURN = [];".into(),
            start_day_offset: None,
            end_day_offset: None,
            start_offset: None,
            end_offset: None,
            event_type: None,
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
        assert!(rt.find("Delete Query-dialog").is_some());
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("Delete Query-dialog").is_none());
        assert!(!rt.state.pages.query.confirm_delete);
    }
}
