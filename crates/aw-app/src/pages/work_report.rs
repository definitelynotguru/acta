use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{Datelike, Local, SecondsFormat, Utc};
use rune::{Cx, El, Latest, col, el, row, text};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::shell::{page_card, page_title, section_title};
use crate::theme::{AwTheme, rgb};

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{
    download_button, help_text, save_text_file_localized, select_menu_fill, select_menu_fill_md,
    small_heading, sync_button, table_header, table_row, work_report_duration,
};

#[derive(Clone, serde::Serialize)]
pub struct DayRow {
    date: String,
    duration: f64,
    sessions: usize,
    #[serde(rename = "avgSession")]
    avg_session: f64,
    events: Vec<serde_json::Value>,
}

/// One completed work-report calculation. The input snapshot travels with the
/// rows so exports describe the calculation that produced them, matching
/// upstream's `calculationParameters` behavior even if the controls change later.
pub struct WorkReportOutput {
    rows: Vec<DayRow>,
    categories: Vec<Vec<String>>,
    break_minutes: i64,
    date_range: usize,
    hosts: Vec<String>,
    timeperiods: Vec<String>,
    expanded_categories: Vec<Vec<String>>,
    raw_events: Vec<serde_json::Value>,
}

pub struct State {
    /// Selected hostnames, in upstream's multi-select. `hosts_initialized`
    /// distinguishes the initial select-all-supported default from a deliberate
    /// empty selection.
    pub selected_hosts: Vec<String>,
    /// Last non-Shift multi-select click target, matching the browser's range anchor.
    pub host_selection_anchor: Option<String>,
    pub hosts_initialized: bool,
    /// Selected category paths. Selecting a parent includes its descendants in
    /// the query, exactly like upstream.
    pub selected_categories: Vec<Vec<String>>,
    pub break_minutes: i64,
    /// Measured width of the flexible native range input. The initial value is
    /// the desktop Bootstrap width; layout updates it for narrower windows.
    break_slider_width: f32,
    pub date_range: usize,
    rows: Vec<DayRow>,
    loading: bool,
    export_categories: Vec<Vec<String>>,
    export_break_minutes: i64,
    export_date_range: usize,
    export_json: String,
    /// Background work-report query. Answers are `(input key, result)`.
    pub loader: Latest<(String, Result<WorkReportOutput, String>)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected_hosts: Vec::new(),
            host_selection_anchor: None,
            hosts_initialized: false,
            selected_categories: vec![vec!["Work".into()]],
            break_minutes: 5,
            break_slider_width: 202.0,
            date_range: 0,
            rows: Vec::new(),
            loading: false,
            export_categories: vec![vec!["Work".into()]],
            export_break_minutes: 5,
            export_date_range: 0,
            export_json: String::new(),
            loader: Latest::default(),
        }
    }
}

fn host_buckets(core: &crate::model::CoreData, host: &str) -> Option<(String, String)> {
    let mut window = None;
    let mut afk = None;
    for bucket in core.buckets.values() {
        if productivity_ui::bucket_host(bucket) == host {
            if bucket._type == "currentwindow"
                && !bucket.id.starts_with("aw-watcher-android")
                && window.is_none()
            {
                window = Some(bucket.id.clone());
            }
            if bucket._type == "afkstatus" && afk.is_none() {
                afk = Some(bucket.id.clone());
            }
        }
    }
    Some((window?, afk?))
}

fn classes_for_query(settings: &serde_json::Value) -> serde_json::Value {
    serde_json::to_value(crate::api::classes_for_query_from_settings(settings))
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}
fn periods_for_today(
    date_range: usize,
    today: chrono::NaiveDate,
    start_of_day: &str,
    start_of_week: &str,
) -> Vec<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)> {
    let start = match date_range {
        1 => today - chrono::Duration::days(29),
        2 => crate::model::period_start_date(today, "week", start_of_week),
        3 => today.with_day(1).unwrap_or(today),
        _ => today - chrono::Duration::days(6),
    };
    let days = (today - start).num_days().max(0) + 1;
    (0..days)
        .filter_map(|i| {
            productivity_ui::day_start_end(start + chrono::Duration::days(i), start_of_day)
        })
        .collect()
}

fn periods(
    date_range: usize,
    settings: &serde_json::Value,
) -> Vec<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)> {
    let start_of_day = productivity_ui::start_of_day_setting(settings);
    let start_of_week = productivity_ui::start_of_week_setting(settings);
    let today = productivity_ui::today_with_offset(chrono::Local::now(), &start_of_day);
    periods_for_today(date_range, today, &start_of_day, &start_of_week)
}

fn summarize_sessions(events: &[Event], break_seconds: f64) -> (f64, usize) {
    if events.is_empty() {
        return (0.0, 0);
    }
    let mut sorted = events.to_vec();
    sorted.sort_by_key(|event| event.timestamp);
    let mut bridged = 0.0;
    let mut sessions = 1;
    let mut session_end = sorted[0].timestamp + sorted[0].duration;
    for event in sorted.iter().skip(1) {
        let gap = (event.timestamp - session_end).num_milliseconds() as f64 / 1000.0;
        if gap > break_seconds {
            sessions += 1;
        } else if gap > 0.0 {
            bridged += gap;
        }
        session_end = session_end.max(event.timestamp + event.duration);
    }
    (bridged, sessions)
}

fn all_category_paths(settings: &serde_json::Value) -> Vec<Vec<String>> {
    let mut paths = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (parts, _) in crate::api::effective_categories_from_settings(settings) {
        for len in 1..=parts.len() {
            let path = parts[..len].to_vec();
            let key =
                serde_json::Value::Array(path.iter().map(|part| json!(part)).collect()).to_string();
            if seen.insert(key) {
                paths.push(path);
            }
        }
    }
    paths
}

fn expand_selected_categories(
    settings: &serde_json::Value,
    selected_categories: &[Vec<String>],
) -> Vec<Vec<String>> {
    let is_descendant = |selected: &[String], category: &[String]| {
        category.len() >= selected.len()
            && selected
                .iter()
                .enumerate()
                .all(|(index, part)| category.get(index) == Some(part))
    };
    let mut expanded = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for category in all_category_paths(settings) {
        if selected_categories
            .iter()
            .any(|selected| is_descendant(selected, &category))
        {
            let key = serde_json::Value::Array(category.iter().map(|part| json!(part)).collect())
                .to_string();
            if seen.insert(key) {
                expanded.push(category);
            }
        }
    }
    for selected in selected_categories {
        let key =
            serde_json::Value::Array(selected.iter().map(|part| json!(part)).collect()).to_string();
        if seen.insert(key) {
            expanded.push(selected.clone());
        }
    }
    expanded
}

fn paths_not_covered_by_selection(
    paths: &[Vec<String>],
    selected_categories: &[Vec<String>],
) -> Vec<Vec<String>> {
    paths
        .iter()
        .filter(|path| {
            !selected_categories.iter().any(|selected| {
                selected.len() <= path.len()
                    && selected
                        .iter()
                        .enumerate()
                        .all(|(index, part)| path.get(index) == Some(part))
            })
        })
        .cloned()
        .collect()
}

fn work_report_addable_categories(
    settings: &serde_json::Value,
    selected_categories: &[Vec<String>],
) -> Vec<Vec<String>> {
    let paths = all_category_paths(settings);
    paths_not_covered_by_selection(&paths, selected_categories)
}

fn period_strings(timeperiods: &[(chrono::DateTime<Utc>, chrono::DateTime<Utc>)]) -> Vec<String> {
    timeperiods
        .iter()
        .map(|(start, end)| {
            format!(
                "{}/{}",
                start
                    .with_timezone(&Local)
                    .to_rfc3339_opts(SecondsFormat::Secs, false),
                end.with_timezone(&Local)
                    .to_rfc3339_opts(SecondsFormat::Secs, false)
            )
        })
        .collect()
}

#[derive(Debug)]
struct PreparedReport {
    key: String,
    server_url: String,
    query: String,
    timeperiods: Vec<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)>,
    break_minutes: i64,
    selected_categories: Vec<Vec<String>>,
    expanded_categories: Vec<Vec<String>>,
    date_range: usize,
    hosts: Vec<String>,
    timeperiod_strings: Vec<String>,
}

fn report_input_key(
    server_url: &str,
    selected_hosts: &[String],
    selected_categories: &[Vec<String>],
    break_minutes: i64,
    date_range: usize,
    query: &str,
    timeperiods: &[(chrono::DateTime<Utc>, chrono::DateTime<Utc>)],
) -> String {
    json!({
        "serverUrl": server_url,
        "hosts": selected_hosts,
        "categories": selected_categories,
        "breakTime": break_minutes,
        "dateRange": date_range,
        "query": query,
        "timeperiods": timeperiods
            .iter()
            .map(|(start, end)| [start.timestamp_millis(), end.timestamp_millis()])
            .collect::<Vec<_>>(),
    })
    .to_string()
}

/// Validate the controls and prepare the comparatively cheap query inputs on the
/// UI thread. Validation failure is synchronous exactly as upstream's preflight
/// checks are; only the server round-trip and row aggregation move to `Latest`.
fn prepare_calculation(s: &AppState) -> Result<PreparedReport, String> {
    let locale = crate::effective_locale(s);
    let state = &s.pages.work_report;
    let core = s
        .core_ready()
        .ok_or_else(|| crate::i18n::tr(&locale, "common.requestFailed").to_string())?;
    if state.selected_hosts.is_empty() {
        return Err(crate::i18n::tr(&locale, "common.selectHost").to_string());
    }
    if state.selected_categories.is_empty() {
        return Err(crate::i18n::tr(&locale, "extraViews.workReport.selectCategoryError").into());
    }
    let mut host_buckets_selected = Vec::new();
    let mut unsupported = Vec::new();
    for host in &state.selected_hosts {
        if let Some(pair) = host_buckets(core, host) {
            host_buckets_selected.push((host.clone(), pair));
        } else {
            unsupported.push(host.clone());
        }
    }
    if host_buckets_selected.is_empty() {
        return Err(crate::i18n::interpolate(
            crate::i18n::tr(&locale, "ui.workReport.unsupportedHosts"),
            &[("hosts", &unsupported.join(", "))],
        ));
    }
    let categories = classes_for_query(&core.settings)
        .to_string()
        .replace("\\\\", "\\");
    let expanded = expand_selected_categories(&core.settings, &state.selected_categories);
    let filter =
        serde_json::Value::Array(expanded.iter().map(|path| json!(path)).collect()).to_string();
    let mut query = String::new();
    for (index, (_host, (window, afk))) in host_buckets_selected.iter().enumerate() {
        query.push_str(&format!(
            "events_{index} = flood(query_bucket({window:?}));\nnot_afk_{index} = flood(query_bucket({afk:?}));\nnot_afk_{index} = filter_keyvals(not_afk_{index}, \"status\", [\"not-afk\"]);\nevents_{index} = filter_period_intersect(events_{index}, not_afk_{index});\nevents_{index} = categorize(events_{index}, {categories});\nevents_{index} = filter_keyvals(events_{index}, \"$category\", {filter});\n"
        ));
    }
    query.push_str("events = [];\n");
    for index in 0..host_buckets_selected.len() {
        query.push_str(&format!(
            "events = union_no_overlap(events, events_{index});\n"
        ));
    }
    query.push_str(
        "duration = sum_durations(events);\nRETURN = {\"events\": events, \"duration\": duration};",
    );
    let timeperiods = periods(state.date_range, &core.settings);
    let timeperiod_strings = period_strings(&timeperiods);
    let key = report_input_key(
        &s.server_url,
        &state.selected_hosts,
        &state.selected_categories,
        state.break_minutes,
        state.date_range,
        &query,
        &timeperiods,
    );
    Ok(PreparedReport {
        key,
        server_url: s.server_url.clone(),
        query,
        timeperiods,
        break_minutes: state.break_minutes,
        selected_categories: state.selected_categories.clone(),
        expanded_categories: expanded,
        date_range: state.date_range,
        hosts: host_buckets_selected
            .iter()
            .map(|(host, _)| host.clone())
            .collect(),
        timeperiod_strings,
    })
}

/// Fingerprint of the work-report inputs as they currently stand. Central
/// polling compares this with the key carried by a worker answer before applying it.
pub(crate) fn current_input_key(s: &AppState) -> Option<String> {
    prepare_calculation(s).ok().map(|prepared| prepared.key)
}

fn execute_report(input: PreparedReport) -> Result<WorkReportOutput, String> {
    let results = client_for(&input.server_url)?
        .query(&input.query, input.timeperiods.clone())
        .map_err(|err| err.to_string())?;
    let raw_events = results.clone();
    let mut rows = Vec::new();
    for ((start, _), result) in input.timeperiods.iter().zip(results.into_iter()) {
        let event_values = result
            .get("events")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let events =
            serde_json::from_value::<Vec<Event>>(serde_json::Value::Array(event_values.clone()))
                .unwrap_or_default();
        let base = result
            .get("duration")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let (bridged, sessions) = summarize_sessions(&events, (input.break_minutes * 60) as f64);
        let duration = base + bridged;
        rows.push(DayRow {
            date: start.with_timezone(&Local).format("%Y-%m-%d").to_string(),
            duration,
            sessions,
            avg_session: if sessions > 0 {
                duration / sessions as f64
            } else {
                0.0
            },
            events: event_values,
        });
    }
    Ok(WorkReportOutput {
        rows,
        categories: input.selected_categories,
        break_minutes: input.break_minutes,
        date_range: input.date_range,
        hosts: input.hosts,
        timeperiods: input.timeperiod_strings,
        expanded_categories: input.expanded_categories,
        raw_events,
    })
}

/// Apply upstream's mounted-page default once bucket metadata is available:
/// select every supported host. Returning whether this frame changed state lets
/// the central loader pump repaint as soon as asynchronously loaded buckets arrive.
pub(crate) fn ensure_hosts_initialized(s: &mut AppState) -> bool {
    if s.pages.work_report.hosts_initialized {
        return false;
    }
    let supported = s.core_ready().map(|core| {
        productivity_ui::work_report_host_options(core)
            .into_iter()
            .filter(|option| !option.disabled)
            .map(|option| option.value)
            .collect::<Vec<_>>()
    });
    let Some(supported) = supported.filter(|hosts| !hosts.is_empty()) else {
        return false;
    };
    let state = &mut s.pages.work_report;
    state.selected_hosts = supported;
    state.hosts_initialized = true;
    true
}

fn calculate(s: &mut AppState) {
    // Upstream `loadData` returns immediately when a calculation is already in
    // flight. The button is disabled as well; this guard covers every other path.
    if s.pages.work_report.loading {
        return;
    }
    ensure_hosts_initialized(s);
    let input_validation_pending = s.pages.work_report.selected_hosts.is_empty()
        || s.pages.work_report.selected_categories.is_empty();
    let partial_hosts = if input_validation_pending {
        None
    } else {
        s.core_ready().and_then(|core| {
            let mut supported = Vec::new();
            let mut unsupported = Vec::new();
            for host in &s.pages.work_report.selected_hosts {
                if host_buckets(core, host).is_some() {
                    supported.push(host.clone());
                } else {
                    unsupported.push(host.clone());
                }
            }
            (!unsupported.is_empty() && !supported.is_empty()).then_some((unsupported, supported))
        })
    };
    if let Some((unsupported, supported)) = partial_hosts {
        let locale = crate::effective_locale(s);
        crate::browser_alert(crate::i18n::interpolate(
            crate::i18n::tr(&locale, "ui.workReport.skippingHosts"),
            &[
                ("unsupported", &unsupported.join(", ")),
                ("supported", &supported.join(", ")),
            ],
        ));
        s.pages.work_report.selected_hosts = supported;
    }
    match prepare_calculation(s) {
        Ok(input) => {
            let key = input.key.clone();
            let state = &mut s.pages.work_report;
            state.loading = true;
            state
                .loader
                .request((key, input), |(key, input)| (key, execute_report(input)));
        }
        Err(error) => {
            let state = &mut s.pages.work_report;
            // A failed validation supersedes any older in-flight calculation. Work
            // Report queries are read-only, so cancellation cannot roll back a mutation.
            state.loader.cancel();
            state.loading = false;
            crate::browser_alert(error);
        }
    }
}

fn date_range_name(date_range: usize) -> &'static str {
    match date_range {
        1 => "last30d",
        2 => "thisWeek",
        3 => "thisMonth",
        _ => "last7d",
    }
}

fn work_report_export_json(output: &WorkReportOutput) -> String {
    let categories = output
        .categories
        .iter()
        .map(|path| {
            serde_json::Value::Array(path.iter().map(|part| json!(part)).collect()).to_string()
        })
        .collect::<Vec<_>>();
    let total_duration = output.rows.iter().map(|day| day.duration).sum::<f64>();
    let total_sessions = output.rows.iter().map(|day| day.sessions).sum::<usize>();
    let avg_session_length = if total_sessions > 0 {
        total_duration / total_sessions as f64
    } else {
        0.0
    };
    serde_json::to_string_pretty(&json!({
        "parameters": {
            "categories": categories,
            "breakTime": output.break_minutes,
            "dateRange": date_range_name(output.date_range),
            "hosts": output.hosts,
            "timeperiods": output.timeperiods,
            "expandedCategories": output.expanded_categories,
        },
        "summary": {
            "totalDuration": total_duration,
            "totalSessions": total_sessions,
            "avgSessionLength": avg_session_length,
        },
        "daily": output.rows,
        "rawEvents": output.raw_events,
    }))
    .unwrap_or_else(|_| "{}".into())
}

/// Apply one loader answer from central polling. Answers whose full input key
/// no longer matches the live inputs are discarded without touching the last
/// successfully published rows.
pub(crate) fn apply_result(
    s: &mut AppState,
    key: String,
    result: Result<WorkReportOutput, String>,
) {
    let current_key = current_input_key(s);
    let locale = crate::effective_locale(s);
    let state = &mut s.pages.work_report;
    state.loading = false;
    if current_key.as_deref() != Some(key.as_str()) {
        return;
    }
    match result {
        Ok(output) => {
            state.export_json = work_report_export_json(&output);
            state.export_categories = output.categories;
            state.export_break_minutes = output.break_minutes;
            state.export_date_range = output.date_range;
            state.rows = output.rows;
        }
        Err(_error) => {
            crate::browser_alert(crate::i18n::tr(&locale, "ui.workReport.loadError"));
        }
    }
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.work_report;
    let host_options = s
        .core_ready()
        .map(productivity_ui::work_report_host_options)
        .unwrap_or_default();
    let mut categories: Vec<Vec<String>> = vec![
        vec!["Work".into()],
        vec!["Comms".into()],
        vec!["Media".into()],
        vec!["Uncategorized".into()],
    ];
    if let Some(core) = s.core_ready() {
        categories = all_category_paths(&core.settings);
    }
    // Hide categories already covered by a selected ancestor; upstream does
    // the same because descendants are included automatically.
    let addable_categories =
        paths_not_covered_by_selection(&categories, &state.selected_categories);
    let category_menu: Vec<(String, String)> = addable_categories
        .iter()
        .enumerate()
        .map(|(index, category)| (index.to_string(), category.join(" > ")))
        .collect();
    let category_values = addable_categories.clone();
    let rows = state.rows.clone();
    let loading = state.loading;
    let total_duration_for_export = rows.iter().map(|day| day.duration).sum::<f64>();
    let total_sessions_for_export: usize = rows.iter().map(|day| day.sessions).sum();
    let avg_for_export = if total_sessions_for_export > 0 {
        total_duration_for_export / total_sessions_for_export as f64
    } else {
        0.0
    };
    let mut export_csv = String::from("Date,Duration (hours),Sessions,Avg Session (minutes)\n");
    for day in &rows {
        export_csv.push_str(&format!(
            "{},{:.2},{},{:.1}\n",
            day.date,
            day.duration / 3600.0,
            day.sessions,
            day.avg_session / 60.0
        ));
    }
    export_csv.push_str(&format!(
        "\nTotal,{:.2},{},{:.1}",
        total_duration_for_export / 3600.0,
        total_sessions_for_export,
        avg_for_export / 60.0
    ));
    let export_json = state.export_json.clone();

    let export_csv_locale = locale.clone();
    let export_json_locale = locale.clone();
    let mut page = page_card("page-work_report", t)
        .child(page_title(crate::i18n::tr(&locale, "workReport.title"), t))
        .child(
            row()
                .w_full()
                .items_start()
                .gap(30.0)
                .mt(16.0)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .pb(16.0)
                        .child(small_heading(
                            crate::i18n::tr(&locale, "ui.workReport.hosts"),
                            t,
                        ))
                        .child({
                            let mut list = col().w_full();
                            let host_values = host_options
                                .iter()
                                .map(|option| option.value.clone())
                                .collect::<Vec<_>>();
                            let host_enabled = host_options
                                .iter()
                                .map(|option| !option.disabled)
                                .collect::<Vec<_>>();
                            for (index, option) in host_options.iter().enumerate() {
                                let row_options = host_values.clone();
                                let host_name = option.value.clone();
                                let host_label = option.label.clone();
                                let disabled = option.disabled;
                                let selected = state.selected_hosts.iter().any(|h| h == &host_name);
                                let drag_options = row_options.clone();
                                let drag_enabled = host_enabled.clone();
                                let click_enabled = host_enabled.clone();
                                let drag_host = host_name.clone();
                                list = list.child(
                                    el().key(format!("work-host-{index}"))
                                        .w_full()
                                        .h(24.0)
                                        .px(6.0)
                                        .center_y()
                                        .role("button")
                                        .label(format!("Toggle host {host_name}"))
                                        .focusable(!disabled)
                                        .focus_on_press()
                                        .press_on_return()
                                        .press_on_down()
                                        .fill(if selected {
                                            rgb(222, 222, 222)
                                        } else {
                                            t.surface
                                        })
                                        .cursor(if disabled {
                                            rune::Cursor::Default
                                        } else {
                                            rune::Cursor::Pointer
                                        })
                                        .child(
                                            text(host_label).font(type_::body()).color(
                                                if disabled { t.text_muted } else { t.text },
                                            ),
                                        )
                                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                                            if disabled {
                                                return;
                                            }
                                            let state = &mut s.pages.work_report;
                                            productivity_ui::multiselect_click_with_enabled(
                                                &row_options,
                                                &click_enabled,
                                                &mut state.selected_hosts,
                                                &mut state.host_selection_anchor,
                                                &host_name,
                                                tx.mods().cmd,
                                                tx.mods().shift,
                                            );
                                        })
                                        .on_drag(
                                            move |s: &mut AppState, drag: &mut rune::Drag, tx: &mut rune::Tx| {
                                                if disabled
                                                    || drag.cancelled()
                                                    || tx.mods().cmd
                                                    || tx.mods().shift
                                                {
                                                    return;
                                                }
                                                let state = &mut s.pages.work_report;
                                                productivity_ui::multiselect_drag_with_enabled(
                                                    &drag_options,
                                                    &drag_enabled,
                                                    &mut state.selected_hosts,
                                                    &mut state.host_selection_anchor,
                                                    &drag_host,
                                                    drag.y,
                                                    24.0,
                                                );
                                            },
                                        ),
                                );
                            }
                            col()
                                .w_full()
                                .h(90.75)
                                .px(12.0)
                                .py(6.0)
                                .radius(4.0)
                                .border(1.0, t.border)
                                .fill(t.surface)
                                .child(list)
                        })
                        .child(
                            help_text(crate::i18n::tr(&locale, "ui.workReport.selectDevices"), t)
                                .mt(4.0),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .pb(16.0)
                        .child(small_heading(
                            crate::i18n::tr(&locale, "ui.workReport.categories"),
                            t,
                        ))
                        .child(select_menu_fill(
                            "work-category-select",
                            crate::i18n::tr(
                                &locale,
                                if state.selected_categories.is_empty() {
                                    "ui.workReport.selectCategory"
                                } else {
                                    "ui.workReport.addCategory"
                                },
                            ),
                            category_menu,
                            "",
                            t,
                            move |s: &mut AppState, picked, _tx| {
                                if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok())
                                {
                                    if let Some(category) = category_values.get(index) {
                                        if !s
                                            .pages
                                            .work_report
                                            .selected_categories
                                            .contains(category)
                                        {
                                            s.pages
                                                .work_report
                                                .selected_categories
                                                .push(category.clone());
                                        }
                                    }
                                }
                            },
                        ))
                        .child({
                            let mut badges = row().gap(4.0).center_y().flex_wrap().mt(13.0);
                            for (index, path) in state.selected_categories.iter().enumerate() {
                                let label = path.join(" > ");
                                badges = badges.child(
                                    el().key(format!("work-category-badge-{index}"))
                                        .role("button")
                                        .label(format!(
                                            "{} {label}",
                                            crate::i18n::tr(
                                                &locale,
                                                "ui.workReport.removeCategory"
                                            )
                                        ))
                                        .focusable(true)
                                        .focus_on_press()
                                        .press_on_return()
                                        .cursor(rune::Cursor::Pointer)
                                        .h(20.0)
                                        .px(6.0)
                                        .radius(3.0)
                                        .fill(rgb(23, 162, 184))
                                        .center()
                                        .child(
                                            text(format!("{label} ×"))
                                                .font(type_::small())
                                                .color(rune::Color::WHITE),
                                        )
                                        .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                                            if index < s.pages.work_report.selected_categories.len()
                                            {
                                                s.pages
                                                    .work_report
                                                    .selected_categories
                                                    .remove(index);
                                            }
                                        }),
                                );
                            }
                            badges
                        })
                        .child(
                            help_text(crate::i18n::tr(&locale, "ui.workReport.subcategories"), t)
                                .mt(8.0),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .pb(16.0)
                        .child(small_heading(
                            crate::i18n::tr(&locale, "ui.workReport.breakTime"),
                            t,
                        ))
                        .child(
                            row()
                                .h(24.0)
                                .center_y()
                                .gap(8.0)
                                .child(
                                    el().grow(1.0)
                                        .shrink()
                                        .min_w(0.0)
                                        .h(22.4)
                                        .key("work-break-slider")
                                        .role("slider")
                                        .label("Break time in minutes")
                                        .range_value(state.break_minutes as f64, 0.0, 30.0)
                                        .focusable(true)
                                        .focus_on_press()
                                        .on_drawn_layout(|s: &mut AppState, rect| {
                                            if (s.pages.work_report.break_slider_width - rect[2])
                                                .abs()
                                                > 0.1
                                            {
                                                s.pages.work_report.break_slider_width = rect[2];
                                            }
                                        })
                                        .on_step(|s: &mut AppState, steps, _tx: &mut rune::Tx| {
                                            s.pages.work_report.break_minutes =
                                                (s.pages.work_report.break_minutes + steps as i64)
                                                    .clamp(0, 30);
                                        })
                                        .on_set_value(
                                            |s: &mut AppState, value, _tx: &mut rune::Tx| {
                                                s.pages.work_report.break_minutes =
                                                    value.round().clamp(0.0, 30.0) as i64;
                                            },
                                        )
                                        .child(
                                            el().absolute(0.0, 9.0)
                                                .w_full()
                                                .h(4.0)
                                                .radius(2.0)
                                                .fill(rgb(210, 210, 210)),
                                        )
                                        .child({
                                            let x = state.break_slider_width
                                                * (state.break_minutes.clamp(0, 30) as f32 / 30.0)
                                                - 8.0;
                                            el().absolute(x.max(0.0), 3.0)
                                                .size(16.0, 16.0)
                                                .radius(8.0)
                                                .fill(t.primary)
                                        }),
                                )
                                .child(
                                    text(format!("{} min", state.break_minutes))
                                        .font(type_::label())
                                        .color(t.text)
                                        .w(40.0),
                                ),
                        )
                        .child(
                            help_text(crate::i18n::tr(&locale, "ui.workReport.breakHelp"), t)
                                .mt(4.0),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .pb(16.0)
                        .child(small_heading(
                            crate::i18n::tr(&locale, "ui.workReport.dateRange"),
                            t,
                        ))
                        .child(select_menu_fill_md(
                            "work-range-select",
                            [
                                crate::i18n::tr(&locale, "common.last7d"),
                                crate::i18n::tr(&locale, "common.last30d"),
                                crate::i18n::tr(&locale, "common.thisWeek"),
                                crate::i18n::tr(&locale, "common.thisMonth"),
                            ][state.date_range.min(3)],
                            vec![
                                ("0".into(), crate::i18n::tr(&locale, "common.last7d").into()),
                                (
                                    "1".into(),
                                    crate::i18n::tr(&locale, "common.last30d").into(),
                                ),
                                (
                                    "2".into(),
                                    crate::i18n::tr(&locale, "common.thisWeek").into(),
                                ),
                                (
                                    "3".into(),
                                    crate::i18n::tr(&locale, "common.thisMonth").into(),
                                ),
                            ],
                            state.date_range.min(3).to_string(),
                            t,
                            |s: &mut AppState, picked, _tx| {
                                if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok())
                                {
                                    s.pages.work_report.date_range = index;
                                }
                            },
                        )),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .mt(24.0)
                .child(sync_button(
                    "work-calculate",
                    crate::i18n::tr(&locale, "ui.workReport.calculate"),
                    t,
                    !loading,
                    |s: &mut AppState, _tx| calculate(s),
                ))
                .child(download_button(
                    "work-export-csv",
                    crate::i18n::tr(&locale, "ui.workReport.exportCsv"),
                    !rows.is_empty(),
                    move |_s, tx| {
                        save_text_file_localized(
                            tx,
                            "work_time_report.csv",
                            "csv",
                            export_csv.clone(),
                            &export_csv_locale,
                        )
                    },
                ))
                .child(download_button(
                    "work-export-json",
                    format!("{} JSON", crate::i18n::tr(&locale, "common.export")),
                    !rows.is_empty(),
                    move |_s, tx| {
                        save_text_file_localized(
                            tx,
                            "work_time_report.json",
                            "json",
                            export_json.clone(),
                            &export_json_locale,
                        )
                    },
                )),
        );

    if loading {
        page = page.child(
            text(crate::i18n::tr(&locale, "workReport.loading"))
                .font(type_::body())
                .color(t.text_muted)
                .mt(12.0),
        );
    }
    if !rows.is_empty() && !loading {
        page = page
            .child(
                section_title(crate::i18n::tr(&locale, "ui.workReport.dailyBreakdown"), t)
                    .mt(18.0)
                    .mb(6.0),
            )
            .child(table_header(
                &[
                    (crate::i18n::tr(&locale, "ui.workReport.date"), 220.0, false),
                    (
                        crate::i18n::tr(&locale, "ui.workReport.workTime"),
                        180.0,
                        true,
                    ),
                    (
                        crate::i18n::tr(&locale, "ui.workReport.sessions"),
                        140.0,
                        true,
                    ),
                    (
                        crate::i18n::tr(&locale, "ui.workReport.avgSession"),
                        160.0,
                        true,
                    ),
                ],
                t,
            ));
        let mut total_duration = 0.0;
        let mut total_sessions = 0;
        for row_data in &rows {
            total_duration += row_data.duration;
            total_sessions += row_data.sessions;
            let duration_text = work_report_duration(&locale, row_data.duration);
            let average_text = work_report_duration(&locale, row_data.avg_session);
            let sessions_text = row_data.sessions.to_string();
            page = page.child(table_row(
                format!("work-day-{}", row_data.date),
                &[
                    (&row_data.date, 220.0, false),
                    (&duration_text, 180.0, true),
                    (&sessions_text, 140.0, true),
                    (&average_text, 160.0, true),
                ],
                t,
            ));
        }
        let avg = if total_sessions > 0 {
            total_duration / total_sessions as f64
        } else {
            0.0
        };
        let total_duration_text = work_report_duration(&locale, total_duration);
        let total_sessions_text = total_sessions.to_string();
        let avg_text = work_report_duration(&locale, avg);
        page = page.child(table_row(
            "work-total".into(),
            &[
                (crate::i18n::tr(&locale, "ui.billing.total"), 220.0, false),
                (&total_duration_text, 180.0, true),
                (&total_sessions_text, 140.0, true),
                (&avg_text, 160.0, true),
            ],
            t,
        ));
    }
    let supported_hosts = host_options
        .iter()
        .filter(|option| !option.disabled)
        .map(|option| option.value.clone())
        .collect::<Vec<_>>();
    page.on_mount(move |s: &mut AppState, _tx: &mut rune::Tx| {
        let state = &mut s.pages.work_report;
        if !state.hosts_initialized && !supported_hosts.is_empty() {
            state.selected_hosts = supported_hosts.clone();
            state.hosts_initialized = true;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        DayRow, WorkReportOutput, apply_result, periods_for_today, prepare_calculation,
        summarize_sessions,
    };
    use aw_models::Event;
    use serde_json::json;

    #[test]
    fn session_summary_bridges_short_gaps_and_counts_long_gaps() {
        let start = chrono::Utc::now();
        let event = |offset, duration| {
            Event::new(
                start + chrono::Duration::seconds(offset),
                chrono::Duration::seconds(duration),
                serde_json::Map::new(),
            )
        };
        let (bridged, sessions) =
            summarize_sessions(&[event(0, 60), event(100, 60), event(1000, 60)], 300.0);
        assert_eq!(bridged, 40.0);
        assert_eq!(sessions, 2);
    }

    #[test]
    fn work_report_days_use_offset_today_and_configured_week_start() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let periods = periods_for_today(2, today, "04:30", "Sunday");
        assert_eq!(periods.len(), 4);
        assert_eq!(
            periods[0]
                .0
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-12-06 04:30"
        );
        assert_eq!(
            periods[3]
                .1
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-12-10 04:30"
        );
    }

    fn output(rows: Vec<DayRow>) -> WorkReportOutput {
        WorkReportOutput {
            rows,
            categories: vec![vec!["Comms".into()]],
            break_minutes: 9,
            date_range: 2,
            hosts: vec!["oracle-host".into()],
            timeperiods: Vec::new(),
            expanded_categories: vec![vec!["Comms".into()]],
            raw_events: Vec::new(),
        }
    }

    fn app_with_pending_request() -> (crate::AppState, String) {
        let mut app = crate::AppState::default();
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.work_report.hosts_initialized = true;
        app.pages.work_report.selected_hosts = vec!["oracle-host".into()];
        let prepared = prepare_calculation(&app).unwrap();
        app.pages.work_report.loading = true;
        (app, prepared.key)
    }

    #[test]
    fn apply_result_publishes_fresh_rows_and_export_input_snapshot() {
        let (mut app, key) = app_with_pending_request();
        apply_result(
            &mut app,
            key,
            Ok(output(vec![DayRow {
                date: "2026-12-10".into(),
                duration: 3600.0,
                sessions: 2,
                avg_session: 1800.0,
                events: Vec::new(),
            }])),
        );
        let state = &app.pages.work_report;
        assert_eq!(state.rows.len(), 1);
        assert_eq!(state.export_categories, vec![vec!["Comms".to_string()]]);
        assert_eq!(state.export_break_minutes, 9);
        assert!(!state.loading);
    }

    #[test]
    fn apply_result_discards_answer_when_inputs_changed_while_pending() {
        let (mut app, key) = app_with_pending_request();
        app.pages.work_report.break_minutes = 6;
        apply_result(
            &mut app,
            key,
            Ok(output(vec![DayRow {
                date: "2026-12-10".into(),
                duration: 3600.0,
                sessions: 1,
                avg_session: 3600.0,
                events: Vec::new(),
            }])),
        );
        let state = &app.pages.work_report;
        assert!(state.rows.is_empty());
        assert_eq!(state.export_break_minutes, 5);
        assert!(!state.loading);
    }

    #[test]
    fn apply_result_discards_answer_when_refreshed_core_inputs_changed() {
        let (mut app, key) = app_with_pending_request();
        if let crate::model::Load::Ready(core) = &mut app.core {
            core.settings["startOfDay"] = json!("05:00");
        }
        apply_result(&mut app, key, Ok(output(Vec::new())));
        assert!(app.pages.work_report.rows.is_empty());
    }

    fn bucket(id: &str, kind: &str, hostname: &str) -> aw_models::Bucket {
        aw_models::Bucket {
            bid: None,
            id: id.into(),
            _type: kind.into(),
            client: "test".into(),
            hostname: hostname.into(),
            created: None,
            data: serde_json::Map::new(),
            metadata: aw_models::BucketMetadata::default(),
            events: None,
            last_updated: None,
        }
    }

    #[test]
    fn query_failure_uses_blocking_load_alert_and_keeps_prior_rows() {
        let (mut app, key) = app_with_pending_request();
        apply_result(
            &mut app,
            key.clone(),
            Ok(output(vec![DayRow {
                date: "2026-12-10".into(),
                duration: 3600.0,
                sessions: 1,
                avg_session: 3600.0,
                events: Vec::new(),
            }])),
        );
        let rows_before = app.pages.work_report.rows.clone();
        let _ = crate::take_browser_alerts();

        apply_result(&mut app, key, Err("network".into()));

        assert_eq!(
            crate::take_browser_alerts(),
            ["Error loading data. See console for details."]
        );
        assert_eq!(app.pages.work_report.rows.len(), rows_before.len());
        assert_eq!(app.pages.work_report.rows[0].date, rows_before[0].date);
        assert_eq!(
            app.pages.work_report.rows[0].duration,
            rows_before[0].duration
        );
    }

    #[test]
    fn host_options_follow_upstream_bucket_order_and_disable_incomplete_hosts() {
        let mut core = crate::fixtures::core_fixture();
        core.buckets.clear();
        for (id, kind, host) in [
            ("00-afk", "afkstatus", "zed"),
            ("00-window", "currentwindow", "zed"),
            ("01-window", "currentwindow", "middle"),
            ("zz-afk", "afkstatus", "alpha"),
            ("zz-window", "currentwindow", "alpha"),
        ] {
            core.buckets.insert(id.into(), bucket(id, kind, host));
        }

        let options = super::productivity_ui::work_report_host_options(&core);
        let rows = options
            .iter()
            .map(|option| {
                (
                    option.value.as_str(),
                    option.label.as_str(),
                    option.disabled,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                ("zed", "zed", false),
                ("middle", "middle (requires aw-watcher-afk)", true),
                ("alpha", "alpha", false),
            ]
        );
    }

    #[test]
    fn host_multiselect_clicks_match_browser_modifier_semantics() {
        let options = || {
            ["a", "b", "c", "d", "e"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let click = |selected: &mut Vec<String>,
                     anchor: &mut Option<String>,
                     value: &str,
                     additive: bool,
                     range: bool| {
            super::productivity_ui::multiselect_click(
                &options(),
                selected,
                anchor,
                value,
                additive,
                range,
            );
        };
        fn names(selected: &[String]) -> Vec<&str> {
            selected.iter().map(String::as_str).collect()
        }

        let mut selected = Vec::new();
        let mut anchor = None;
        click(&mut selected, &mut anchor, "b", false, false);
        assert_eq!(names(&selected), ["b"]);
        click(&mut selected, &mut anchor, "d", false, false);
        assert_eq!(names(&selected), ["d"]);

        let mut selected = Vec::new();
        let mut anchor = None;
        click(&mut selected, &mut anchor, "b", false, false);
        click(&mut selected, &mut anchor, "d", true, false);
        click(&mut selected, &mut anchor, "c", true, false);
        assert_eq!(names(&selected), ["b", "d", "c"]);
        click(&mut selected, &mut anchor, "c", true, false);
        assert_eq!(names(&selected), ["b", "d"]);

        let mut selected = Vec::new();
        let mut anchor = None;
        click(&mut selected, &mut anchor, "b", false, false);
        click(&mut selected, &mut anchor, "e", false, true);
        assert_eq!(names(&selected), ["b", "c", "d", "e"]);
        click(&mut selected, &mut anchor, "a", false, true);
        assert_eq!(names(&selected), ["a", "b"]);

        // With programmatically preselected options, Shift uses the first
        // selected option as the initial browser anchor.
        let mut selected = options();
        let mut anchor = None;
        click(&mut selected, &mut anchor, "c", false, true);
        assert_eq!(names(&selected), ["a", "b", "c"]);

        // Additive deselection still moves the browser's range anchor.
        let mut selected = Vec::new();
        let mut anchor = None;
        click(&mut selected, &mut anchor, "b", false, false);
        click(&mut selected, &mut anchor, "d", true, false);
        click(&mut selected, &mut anchor, "d", true, false);
        assert_eq!(names(&selected), ["b"]);
        click(&mut selected, &mut anchor, "a", false, true);
        assert_eq!(names(&selected), ["a", "b", "c", "d"]);
    }

    #[test]
    fn host_multiselect_ranges_skip_disabled_options_like_the_browser() {
        let options = || {
            ["a", "b", "c", "d"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let enabled = [true, true, false, true];
        fn names(selected: &[String]) -> Vec<&str> {
            selected.iter().map(String::as_str).collect()
        }

        let mut selected = Vec::new();
        let mut anchor = None;
        super::productivity_ui::multiselect_click_with_enabled(
            &options(),
            &enabled,
            &mut selected,
            &mut anchor,
            "a",
            false,
            false,
        );
        super::productivity_ui::multiselect_click_with_enabled(
            &options(),
            &enabled,
            &mut selected,
            &mut anchor,
            "d",
            false,
            true,
        );
        assert_eq!(names(&selected), ["a", "b", "d"]);

        super::productivity_ui::multiselect_drag_with_enabled(
            &options(),
            &enabled,
            &mut selected,
            &mut anchor,
            "a",
            24.0,
            24.0,
        );
        assert_eq!(names(&selected), ["a", "b"]);
        super::productivity_ui::multiselect_drag_with_enabled(
            &options(),
            &enabled,
            &mut selected,
            &mut anchor,
            "a",
            72.0,
            24.0,
        );
        assert_eq!(names(&selected), ["a", "b", "d"]);
    }

    #[test]
    fn host_multiselect_drag_matches_browser_rows() {
        let options = || {
            ["a", "b", "c", "d", "e"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        fn names(selected: &[String]) -> Vec<&str> {
            selected.iter().map(String::as_str).collect()
        }

        // Browser-native rows select on mousedown, extend contiguously while
        // dragging in either direction, contract when reversing, and keep the
        // last valid range while the pointer is outside the option list.
        let mut selected = Vec::new();
        let mut anchor = None;
        super::productivity_ui::multiselect_click(
            &options(),
            &mut selected,
            &mut anchor,
            "b",
            false,
            false,
        );
        super::productivity_ui::multiselect_drag(
            &options(),
            &mut selected,
            &mut anchor,
            "b",
            48.0,
            24.0,
        );
        assert_eq!(names(&selected), ["b", "c", "d"]);
        super::productivity_ui::multiselect_drag(
            &options(),
            &mut selected,
            &mut anchor,
            "b",
            24.0,
            24.0,
        );
        assert_eq!(names(&selected), ["b", "c"]);
        super::productivity_ui::multiselect_drag(
            &options(),
            &mut selected,
            &mut anchor,
            "b",
            500.0,
            24.0,
        );
        assert_eq!(names(&selected), ["b", "c"]);
        super::productivity_ui::multiselect_drag(
            &options(),
            &mut selected,
            &mut anchor,
            "b",
            0.0,
            24.0,
        );
        assert_eq!(names(&selected), ["b"]);

        super::productivity_ui::multiselect_click(
            &options(),
            &mut selected,
            &mut anchor,
            "d",
            false,
            false,
        );
        super::productivity_ui::multiselect_drag(
            &options(),
            &mut selected,
            &mut anchor,
            "d",
            -48.0,
            24.0,
        );
        assert_eq!(names(&selected), ["b", "c", "d"]);
    }

    fn multi_host_core() -> crate::model::CoreData {
        let mut core = crate::fixtures::core_fixture();
        core.buckets.clear();
        core.events_by_bucket.clear();
        core.hostname = "host-a".into();
        for host in ["host-a", "host-b", "host-c"] {
            for (kind, client) in [
                ("currentwindow", "aw-watcher-window"),
                ("afkstatus", "aw-watcher-afk"),
            ] {
                let suffix = if kind == "currentwindow" {
                    "window"
                } else {
                    "afk"
                };
                let id = format!("aw-watcher-{suffix}_{host}");
                core.buckets.insert(
                    id.clone(),
                    aw_models::Bucket {
                        bid: None,
                        id,
                        _type: kind.into(),
                        client: client.into(),
                        hostname: host.into(),
                        created: None,
                        data: serde_json::Map::new(),
                        metadata: aw_models::BucketMetadata::default(),
                        events: None,
                        last_updated: None,
                    },
                );
            }
        }
        core.buckets.insert(
            "aw-watcher-window_host-u".into(),
            bucket("aw-watcher-window_host-u", "currentwindow", "host-u"),
        );
        core
    }

    #[test]
    fn native_host_rows_select_on_mouse_down_and_drag_contiguously() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(multi_host_core());
        app.pages.work_report.hosts_initialized = true;
        app.route = crate::Route::WorkReport;
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut rune::Cx<crate::AppState>| crate::view(s, cx),
            (1280.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        fn rect(rt: &rune::Runtime<crate::AppState>, key: &str) -> [f32; 4] {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect
        }
        fn selected(rt: &rune::Runtime<crate::AppState>) -> Vec<String> {
            rt.state.pages.work_report.selected_hosts.clone()
        }
        let row0 = rect(&rt, "work-host-0");
        let row1 = rect(&rt, "work-host-1");
        let row2 = rect(&rt, "work-host-2");
        let x = row0[0] + 20.0;
        let y0 = row0[1] + row0[3] / 2.0;
        let y1 = row1[1] + row1[3] / 2.0;
        let y2 = row2[1] + row2[3] / 2.0;

        rt.pointer_move(x, y0);
        rt.pointer_down(x, y0);
        rt.frame(0.016);
        assert_eq!(selected(&rt), ["host-a"], "selection happens on mouse down");

        rt.pointer_move(x, y2);
        rt.frame(0.016);
        assert_eq!(selected(&rt), ["host-a", "host-b", "host-c"]);
        rt.pointer_move(x, y1);
        rt.frame(0.016);
        assert_eq!(selected(&rt), ["host-a", "host-b"]);
        rt.pointer_move(x, y2 + 200.0);
        rt.frame(0.016);
        assert_eq!(
            selected(&rt),
            ["host-a", "host-b"],
            "outside keeps the last valid range"
        );
        rt.pointer_move(x, y0);
        rt.frame(0.016);
        assert_eq!(selected(&rt), ["host-a"]);
        rt.pointer_up(x, y0);
        rt.frame(0.016);
        assert_eq!(selected(&rt), ["host-a"]);

        let disabled_row = rect(&rt, "work-host-3");
        let disabled_y = disabled_row[1] + disabled_row[3] / 2.0;
        rt.pointer_move(x, disabled_y);
        rt.pointer_down(x, disabled_y);
        rt.frame(0.016);
        rt.pointer_up(x, disabled_y);
        rt.frame(0.016);
        assert_eq!(
            selected(&rt),
            ["host-a"],
            "disabled incomplete hosts are not selectable"
        );
        assert!(
            rt.elements().iter().any(|element| {
                element.text.as_deref() == Some("host-u (requires aw-watcher-afk)")
            }),
            "disabled host uses upstream explanatory label"
        );

        rt.pointer_move(x, y0);
        rt.pointer_down(x, y0);
        rt.frame(0.016);
        rt.pointer_move(x, disabled_y);
        rt.frame(0.016);
        rt.pointer_up(x, disabled_y);
        rt.frame(0.016);
        assert_eq!(
            selected(&rt),
            ["host-a", "host-b", "host-c"],
            "dragged ranges skip the disabled host like Chrome"
        );
    }

    #[test]
    fn calculate_alerts_and_trims_partially_unsupported_hosts_like_upstream() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(multi_host_core());
        app.pages.work_report.hosts_initialized = true;
        app.pages.work_report.selected_hosts = vec!["host-a".into(), "host-u".into()];
        let _ = crate::take_browser_alerts();

        super::calculate(&mut app);

        assert_eq!(
            crate::take_browser_alerts(),
            ["Skipping hosts without aw-watcher-afk buckets: host-u. Work Report will use: host-a"]
        );
        assert_eq!(app.pages.work_report.selected_hosts, ["host-a"]);
        app.pages.work_report.loader.cancel();
    }

    #[test]
    fn empty_category_validation_happens_before_trimming_unsupported_hosts() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(multi_host_core());
        app.pages.work_report.hosts_initialized = true;
        app.pages.work_report.selected_hosts = vec!["host-a".into(), "host-u".into()];
        app.pages.work_report.selected_categories.clear();
        let _ = crate::take_browser_alerts();

        super::calculate(&mut app);

        assert_eq!(
            crate::take_browser_alerts(),
            ["Select at least one category."]
        );
        assert_eq!(app.pages.work_report.selected_hosts, ["host-a", "host-u"]);
    }

    #[test]
    fn calculate_uses_blocking_alerts_not_inline_errors_for_validation() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(multi_host_core());
        app.pages.work_report.hosts_initialized = true;
        app.pages.work_report.selected_hosts = vec!["host-u".into()];
        let _ = crate::take_browser_alerts();

        super::calculate(&mut app);

        assert_eq!(
            crate::take_browser_alerts(),
            [
                "The selected hosts are missing aw-watcher-afk buckets and can't be included in Work Report: host-u"
            ]
        );
        assert!(!app.pages.work_report.loading);

        app.pages.work_report.selected_hosts.clear();
        let _ = crate::take_browser_alerts();
        super::calculate(&mut app);
        assert_eq!(
            crate::take_browser_alerts(),
            ["Please select at least one host."]
        );
    }

    #[test]
    fn supported_hosts_initialize_after_core_data_arrives() {
        let mut app = crate::AppState::new("http://server".into());
        assert!(!super::ensure_hosts_initialized(&mut app));
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        assert!(super::ensure_hosts_initialized(&mut app));
        assert_eq!(app.pages.work_report.selected_hosts, vec!["oracle-host"]);
        assert!(app.pages.work_report.hosts_initialized);
    }

    #[test]
    fn controls_match_upstream_native_layout_and_icons() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.work_report.hosts_initialized = true;
        app.pages.work_report.selected_hosts = vec!["oracle-host".into()];
        app.route = crate::Route::WorkReport;
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut rune::Cx<crate::AppState>| crate::view(s, cx),
            (1280.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let elements = rt.elements();
        let rect = |key: &str| {
            elements
                .iter()
                .find(|element| element.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect
        };
        for (key, expected) in [
            ("work-host-0", [107.0, 175.6, 226.0, 24.0]),
            ("work-category-select", [375.0, 169.6, 250.0, 31.0]),
            ("work-break-slider", [655.0, 170.4, 202.0, 22.4]),
            ("work-range-select", [935.0, 169.6, 250.0, 38.0]),
            ("work-calculate", [95.0, 344.6, 197.33, 38.0]),
        ] {
            let actual = rect(key);
            for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
                // Button width is font-metric dependent across headless/GPU text
                // stacks; its upstream position and height are the stable contract.
                if key == "work-calculate" && index == 2 {
                    continue;
                }
                assert!(
                    (actual - expected).abs() < 0.6,
                    "{key} rect {actual:?} != {expected:?}",
                    actual = actual,
                    expected = expected
                );
            }
        }
        assert!(
            elements
                .iter()
                .all(|element| element.key.as_deref() != Some("work-break-minus")
                    && element.key.as_deref() != Some("work-break-plus")),
            "upstream's range input has no separate minus/plus buttons"
        );
        assert!(
            elements
                .iter()
                .any(|element| element.text.as_deref() == Some("oracle-host")),
            "native multi-select options do not include checkbox glyphs: {:?}",
            elements
                .iter()
                .filter_map(|element| element.text.as_deref())
                .filter(|text| text.contains("oracle-host"))
                .collect::<Vec<_>>()
        );
        assert!(
            elements
                .iter()
                .any(|element| element.text.as_deref() == Some("Calculate Work Time")),
            "the sync icon is vector chrome, not text pasted into the label"
        );
    }

    #[test]
    fn category_dropdown_preserves_upstream_category_store_order() {
        let settings = json!({
            "classes": [
                {"name":["Work","Email"],"rule":{"type":null}},
                {"name":["Media"],"rule":{"type":null}}
            ]
        });
        let expected: Vec<Vec<String>> = vec![
            vec!["Work".into()],
            vec!["Work".into(), "Email".into()],
            vec!["Media".into()],
        ];
        assert_eq!(
            super::work_report_addable_categories(&settings, &[]),
            expected
        );
        let expected_selected: Vec<Vec<String>> = vec![vec!["Media".into()]];
        assert_eq!(
            super::work_report_addable_categories(&settings, &[vec!["Work".into()]]),
            expected_selected
        );
    }

    #[test]
    fn category_dropdown_uses_active_category_sets_including_ruleless_categories() {
        let settings = json!({
            "active_set_ids": ["primary"],
            "category_sets": [{"id":"primary","categories":[
                {"name":["Work","Email"],"rule":{"type":"regex","regex":"mail"}},
                {"name":["Media"],"rule":{"type":null}}
            ]}],
            "classes": []
        });
        let expected: Vec<Vec<String>> = vec![
            vec!["Work".into()],
            vec!["Work".into(), "Email".into()],
            vec!["Media".into()],
        ];
        assert_eq!(
            super::work_report_addable_categories(&settings, &[]),
            expected
        );
    }

    #[test]
    fn export_json_uses_upstream_shape_and_input_snapshot() {
        let output = super::WorkReportOutput {
            rows: vec![super::DayRow {
                date: "2026-12-01".into(),
                duration: 120.0,
                sessions: 1,
                avg_session: 120.0,
                events: vec![
                    json!({"timestamp":"2026-12-01T04:30:00+00:00","duration":120.0,"data":{"app":"Code"}}),
                ],
            }],
            categories: vec![vec!["Work".into()]],
            break_minutes: 5,
            date_range: 2,
            hosts: vec!["oracle-host".into()],
            timeperiods: vec!["2026-12-01T04:30:00+05:30/2026-12-02T04:30:00+05:30".into()],
            expanded_categories: vec![vec!["Work".into(), "Programming".into()]],
            raw_events: vec![json!({"duration":120.0,"events":[]})],
        };
        let exported: serde_json::Value =
            serde_json::from_str(&super::work_report_export_json(&output)).unwrap();
        assert_eq!(
            exported["parameters"]["categories"],
            json!([serde_json::json!(["Work"]).to_string()])
        );
        assert_eq!(exported["parameters"]["breakTime"], json!(5));
        assert_eq!(exported["parameters"]["dateRange"], json!("thisWeek"));
        assert_eq!(exported["parameters"]["hosts"], json!(["oracle-host"]));
        assert_eq!(
            exported["parameters"]["timeperiods"],
            json!(["2026-12-01T04:30:00+05:30/2026-12-02T04:30:00+05:30"])
        );
        assert_eq!(
            exported["parameters"]["expandedCategories"],
            json!([["Work", "Programming"]])
        );
        assert_eq!(exported["daily"][0]["avgSession"], json!(120.0));
        assert_eq!(exported["daily"][0]["events"].as_array().unwrap().len(), 1);
        assert_eq!(
            exported["rawEvents"],
            json!([{"duration":120.0,"events":[]}])
        );
    }

    #[test]
    fn report_duration_units_come_from_upstream_catalog() {
        assert_eq!(
            super::productivity_ui::work_report_duration("de", 3661.0),
            "1Std. 1Min."
        );
        assert_eq!(
            super::productivity_ui::work_report_duration("en", 0.0),
            "0:00"
        );
    }

    #[test]
    fn preparation_validates_hosts_synchronously_and_keys_all_inputs() {
        let mut app = crate::AppState::default();
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.work_report.hosts_initialized = true;
        assert_eq!(
            prepare_calculation(&app).unwrap_err(),
            "Please select at least one host."
        );

        app.pages.work_report.selected_hosts = vec!["oracle-host".into()];
        let first = prepare_calculation(&app).unwrap();
        assert!(first.query.contains("union_no_overlap"));
        app.pages.work_report.break_minutes = 6;
        let second = prepare_calculation(&app).unwrap();
        assert_ne!(first.key, second.key);
    }
}
