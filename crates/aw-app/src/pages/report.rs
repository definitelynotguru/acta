use std::cell::RefCell;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use rune::{Cx, El, Latest, TextEdit, col, el, row, spacer, text};
use rune_kit::{Kit, Spinner};
use serde_json::json;

use crate::AppState;
use crate::api::{client_for, local_day_range};
use crate::model::{data_string, event_seconds, format_duration};
use crate::shell::{page_card, page_title, section_title};
use crate::theme::AwTheme;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{
    alert, button, choice_row, field_label, hairline_el, input, outline_button, save_text_file,
    select_menu, table_header, table_row,
};

pub(crate) type ReportLoad = (String, Result<(Vec<Event>, u128), String>);

pub struct State {
    pub pattern: TextEdit,
    pub start: TextEdit,
    pub end: TextEdit,
    pub show_options: bool,
    pub filter_afk: bool,
    pub host_index: usize,
    /// 0 = existing categories, 1 = custom regular expression.
    pub mode_index: usize,
    /// Selected category paths, matching upstream's tags control.
    pub selected_categories: Vec<Vec<String>>,
    /// 0 event list, 1 timeline, 2 summary, 3 raw JSON.
    pub vis_method: usize,
    pub summary_key: TextEdit,
    result: RefCell<Vec<Event>>,
    error: RefCell<String>,
    query_ms: RefCell<Option<u128>>,
    /// Latest canonical report query. The answer key is a fingerprint of every
    /// control and core input that shaped the request, so central polling can
    /// discard it when the user edited the report inputs while it was running.
    pub loader: Latest<ReportLoad>,
    pub generating: bool,
}

impl Default for State {
    fn default() -> Self {
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        Self {
            pattern: TextEdit::default(),
            start: { TextEdit::new(today.clone()) },
            end: { TextEdit::new(today) },
            show_options: false,
            filter_afk: true,
            host_index: 0,
            mode_index: 0,
            selected_categories: Vec::new(),
            vis_method: 0,
            summary_key: TextEdit::new("title"),
            result: RefCell::new(Vec::new()),
            error: RefCell::new(String::new()),
            query_ms: RefCell::new(None),
            loader: Latest::default(),
            generating: false,
        }
    }
}

fn parse_day(day: &str, end: bool) -> Option<chrono::DateTime<Utc>> {
    let date = NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?;
    let naive = if end {
        date.and_hms_opt(23, 59, 59)?
    } else {
        date.and_hms_opt(0, 0, 0)?
    };
    Some(
        Local
            .from_local_datetime(&naive)
            .single()?
            .with_timezone(&Utc),
    )
}

fn host_buckets(core: &crate::model::CoreData, host: &str) -> Option<(String, String)> {
    let mut window = None;
    let mut afk = None;
    for bucket in core.buckets.values() {
        if bucket.hostname != host {
            continue;
        }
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
    Some((window?, afk.unwrap_or_default()))
}

fn input_key_with_core(s: &AppState, core: &crate::model::CoreData) -> Option<String> {
    let state = &s.pages.report;
    let hosts = core.hostnames();
    let host = hosts
        .get(state.host_index)
        .or_else(|| hosts.first())
        .cloned()
        .unwrap_or_default();
    let (window_bucket, afk_bucket) = host_buckets(core, &host)?;
    let classes = if state.mode_index == 1 {
        serde_json::Value::Null
    } else {
        core.settings
            .get("classes")
            .cloned()
            .unwrap_or(serde_json::Value::Null)
    };
    Some(
        json!({
            "server_url": s.server_url.as_str(),
            "host_index": state.host_index,
            "host": host,
            "window_bucket": window_bucket,
            "afk_bucket": afk_bucket,
            "start": state.start.text.as_str(),
            "end": state.end.text.as_str(),
            "filter_afk": state.filter_afk,
            "mode_index": state.mode_index,
            "pattern": state.pattern.text.as_str(),
            "selected_categories": &state.selected_categories,
            "classes": classes,
        })
        .to_string(),
    )
}

/// Fingerprint of the report inputs as they currently stand. Central polling
/// compares this with the key carried by a worker answer before applying it.
pub(crate) fn current_input_key(s: &AppState) -> Option<String> {
    input_key_with_core(s, s.core_ready()?)
}

#[derive(Debug)]
struct PreparedReport {
    key: String,
    server_url: String,
    query: String,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

fn prepare_report(s: &AppState) -> Result<PreparedReport, String> {
    let state = &s.pages.report;
    let Some(core) = s.core_ready() else {
        return Err("The request failed.".into());
    };
    let hosts = core.hostnames();
    let host = hosts
        .get(state.host_index)
        .or_else(|| hosts.first())
        .cloned()
        .unwrap_or_default();
    let Some((window_bucket, afk_bucket)) = host_buckets(core, &host) else {
        return Err("No window-watcher bucket found for the selected host.".into());
    };
    let (fallback_start, fallback_end) = local_day_range(Local::now());
    let start = parse_day(&state.start.text, false).unwrap_or(fallback_start);
    let end = parse_day(&state.end.text, true).unwrap_or(fallback_end);
    if end <= start {
        return Err("Report end must be after its start.".into());
    }
    // `SelectCategoriesOrPattern` either emits the custom regex as a synthetic
    // `searched` category, or emits every selected category plus descendants
    // that actually have regex rules. The filter then uses all emitted paths.
    let (rules_value, filter_paths) = if state.mode_index == 1 {
        let pattern = state.pattern.text.trim().to_string();
        if pattern.is_empty() {
            return Err("Choose a category or enter a regular expression.".into());
        }
        (
            json!([[["searched"], {"type":"regex","regex":pattern}]]),
            vec![vec!["searched".to_string()]],
        )
    } else {
        let mut specs = crate::pages::settings::categories::parse_classes(
            core.settings
                .get("classes")
                .unwrap_or(&serde_json::Value::Null),
        );
        if specs.is_empty() {
            specs = crate::pages::settings::categories::default_classes();
        }
        let selected = specs
            .into_iter()
            .filter(|cat| {
                !cat.rule_none
                    && state.selected_categories.iter().any(|path| {
                        !path.is_empty()
                            && path.len() <= cat.name.len()
                            && path
                                .iter()
                                .enumerate()
                                .all(|(i, part)| cat.name[i] == *part)
                    })
            })
            .collect::<Vec<_>>();
        if selected.is_empty() {
            return Err("Choose a category or enter a regular expression.".into());
        }
        let rules = selected
            .iter()
            .map(|cat| {
                json!([
                    cat.name.clone(),
                    cat.to_json()
                        .get("rule")
                        .cloned()
                        .unwrap_or(json!({"type":"none"}))
                ])
            })
            .collect::<Vec<_>>();
        let paths = selected
            .iter()
            .map(|cat| cat.name.clone())
            .collect::<Vec<_>>();
        (json!(rules), paths)
    };
    let categories = rules_value.to_string().replace("\\\\", "\\");
    let filter_categories = json!(filter_paths).to_string();
    let mut query = format!("events = flood(query_bucket({:?}));\n", window_bucket);
    if state.filter_afk && !afk_bucket.is_empty() {
        query.push_str(&format!(
            "not_afk = flood(query_bucket({:?}));\nnot_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);\nevents = filter_period_intersect(events, not_afk);\n",
            afk_bucket
        ));
    }
    query.push_str(&format!(
        "events = categorize(events, {categories});\nevents = filter_keyvals(events, \"$category\", {filter_categories});\nRETURN = events;"
    ));
    Ok(PreparedReport {
        key: input_key_with_core(s, core).unwrap_or_default(),
        server_url: s.server_url.clone(),
        query,
        start,
        end,
    })
}

fn generate_report(s: &mut AppState) {
    {
        let state = &s.pages.report;
        state.error.borrow_mut().clear();
        state.query_ms.borrow_mut().take();
    }
    let prepared = match prepare_report(s) {
        Ok(prepared) => prepared,
        Err(message) => {
            let state = &mut s.pages.report;
            state.loader.cancel();
            state.generating = false;
            *state.error.borrow_mut() = message;
            return;
        }
    };
    s.pages.report.generating = true;
    s.pages.report.loader.request(
        (
            prepared.server_url,
            prepared.key,
            prepared.query,
            prepared.start,
            prepared.end,
        ),
        |(server_url, key, query, start, end)| {
            let started = std::time::Instant::now();
            let result = client_for(&server_url)
                .and_then(|client| {
                    client
                        .query(&query, vec![(start, end)])
                        .map_err(|err| err.to_string())
                })
                .map(|mut values| {
                    let mut events = values
                        .pop()
                        .and_then(|value| serde_json::from_value::<Vec<Event>>(value).ok())
                        .unwrap_or_default();
                    // Upstream displays newest events first (`orderBy timestamp desc`).
                    events.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
                    (events, started.elapsed().as_millis())
                });
            (key, result)
        },
    );
}

/// Apply one worker answer on the UI thread. Answers whose inputs no longer
/// match the page controls are dropped, but still end the generating state:
/// the superseded network answer itself can never be rolled back or reused.
pub(crate) fn apply_result(
    s: &mut AppState,
    key: String,
    result: Result<(Vec<Event>, u128), String>,
) {
    let current_key = current_input_key(s);
    let state = &mut s.pages.report;
    state.generating = false;
    if current_key.as_deref() != Some(key.as_str()) {
        return;
    }
    match result {
        Ok((events, query_ms)) => {
            *state.result.borrow_mut() = events;
            *state.query_ms.borrow_mut() = Some(query_ms);
            state.error.borrow_mut().clear();
        }
        Err(err) => {
            state.result.borrow_mut().clear();
            *state.error.borrow_mut() = err;
        }
    }
}

fn event_row(index: usize, event: &Event, t: AwTheme) -> El {
    let title = data_string(event, "title").unwrap_or("").to_string();
    let app = data_string(event, "app").unwrap_or("unknown").to_string();
    let time = event
        .timestamp
        .with_timezone(&Local)
        .format("%H:%M:%S")
        .to_string();
    table_row(
        format!("report-event-{index}"),
        &[
            (&time, 105.0, false),
            (&app, 150.0, false),
            (&title, 620.0, false),
            (&format_duration(event_seconds(event)), 90.0, true),
        ],
        t,
    )
}

fn csv_cell(value: &str) -> String {
    // Upstream neutralizes formula-like cells even after leading spreadsheet
    // whitespace (`CSV_FORMULA_PATTERN = /^[ \t\r\n]*[=+\-@]/`). Window titles
    // are untrusted, so this is part of export behavior rather than formatting.
    let formula_like = value
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '=' | '+' | '-' | '@'));
    let neutral = if formula_like {
        format!("'{value}")
    } else {
        value.to_string()
    };
    format!("\"{}\"", neutral.replace('"', "\"\""))
}

fn category_csv_value(event: &Event) -> String {
    // JavaScript `String(array)` joins entries with commas and does not include
    // brackets. PapaParse then quotes the cell when needed.
    event
        .data
        .get("$category")
        .and_then(|value| value.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.as_str())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default()
}

fn report_csv(events: &[Event]) -> String {
    let mut out = String::from("timestamp,duration,category,app,title\n");
    for event in events {
        let category = category_csv_value(event);
        out.push_str(
            &[
                event.timestamp.to_rfc3339(),
                event_seconds(event).to_string(),
                csv_cell(&category),
                csv_cell(data_string(event, "app").unwrap_or("")),
                csv_cell(data_string(event, "title").unwrap_or("")),
            ]
            .join(","),
        );
        out.push('\n');
    }
    out
}

fn summary_totals(events: &[Event], key: &str) -> Vec<(String, f64)> {
    let mut totals = std::collections::BTreeMap::<String, f64>::new();
    for event in events {
        let value = event
            .data
            .get(key)
            .map(|value| match value {
                serde_json::Value::String(text) => text.clone(),
                serde_json::Value::Null => "(missing)".into(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "(missing)".into());
        *totals.entry(value).or_default() += event_seconds(event);
    }
    let mut rows = totals.into_iter().collect::<Vec<_>>();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    rows
}

fn timeline_color(text: &str) -> rune::Color {
    const PALETTE: &[(u8, u8, u8)] = &[
        (13, 110, 253),
        (25, 135, 84),
        (220, 53, 69),
        (255, 133, 27),
        (111, 66, 193),
        (32, 201, 151),
    ];
    let hash = text.bytes().fold(0usize, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as usize)
    });
    let (r, g, b) = PALETTE[hash % PALETTE.len()];
    crate::theme::rgb(r, g, b)
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let state = &s.pages.report;
    let hosts = s
        .core_ready()
        .map(|core| core.hostnames())
        .unwrap_or_default();
    let _has_pattern = !state.pattern.text.trim().is_empty();
    let events = state.result.borrow().clone();
    let error = state.error.borrow().clone();
    let query_ms = *state.query_ms.borrow();
    let export_json = serde_json::to_string_pretty(&events).unwrap_or_else(|_| "[]".into());
    let export_csv = report_csv(&events);
    let mut category_specs = crate::pages::settings::categories::default_classes();
    if let Some(core) = s.core_ready() {
        let parsed = crate::pages::settings::categories::parse_classes(
            &core
                .settings
                .get("classes")
                .cloned()
                .unwrap_or(serde_json::Value::Null),
        );
        if !parsed.is_empty() {
            category_specs = parsed;
        }
    }
    let category_paths: Vec<Vec<String>> = category_specs
        .iter()
        .map(|category| category.name.clone())
        .collect();
    let category_menu: Vec<(String, String)> = category_paths
        .iter()
        .enumerate()
        .map(|(index, path)| (index.to_string(), path.join(" > ")))
        .collect();
    let category_paths_for_pick = category_paths.clone();
    let filter_control: El = if state.mode_index == 1 {
        input(
            "report-pattern",
            &state.pattern,
            "Regular expression",
            758.0,
            t,
            |s: &mut AppState| &mut s.pages.report.pattern,
        )
    } else {
        select_menu(
            "report-category-select",
            "Choose a tag...",
            758.0,
            category_menu,
            "",
            t,
            move |s: &mut AppState, picked, _tx| {
                if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                    if let Some(path) = category_paths_for_pick.get(index) {
                        if !s.pages.report.selected_categories.contains(path) {
                            s.pages.report.selected_categories.push(path.clone());
                        }
                    }
                }
            },
        )
    };
    let can_generate = if state.mode_index == 1 {
        !state.pattern.text.trim().is_empty()
    } else {
        !state.selected_categories.is_empty()
    };

    let mut page = page_card("page-report", t)
        .child(page_title("Report", t))
        .child(
            text("Generate a report of time spent on a certain category of device activity.")
                .font(type_::BODY)
                .color(t.text)
                .mt(4.0),
        )
        .child(alert(
            "warning",
            "This feature is still in early development.",
            t,
        ));

    if !error.is_empty() {
        page = page.child(alert("danger", error, t));
    }

    page = page
        .child(
            select_menu(
                "report-category-mode",
                if state.mode_index == 1 {
                    "Use a custom regular expression"
                } else {
                    "Use existing categories"
                },
                850.0,
                vec![
                    ("categories".into(), "Use existing categories".into()),
                    ("regex".into(), "Use a custom regular expression".into()),
                ],
                if state.mode_index == 1 {
                    "regex"
                } else {
                    "categories"
                },
                t,
                |s: &mut AppState, picked, _tx| {
                    s.pages.report.mode_index = if picked == Some("regex") { 1 } else { 0 };
                },
            )
            .mt(4.0),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .mt(8.0)
                .child(filter_control)
                .child(button(
                    "report-generate",
                    "⌕ Generate",
                    t.success,
                    can_generate,
                    t,
                    |s: &mut AppState, _tx| generate_report(s),
                )),
        );

    if state.mode_index == 0 && !state.selected_categories.is_empty() {
        let mut badges = row().gap(5.0).center_y().mt(6.0);
        for (index, path) in state.selected_categories.iter().enumerate() {
            let label = path.join(" > ");
            badges = badges.child(
                el().key(format!("report-category-tag-{index}"))
                    .role("button")
                    .label(format!("Remove {label}"))
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(rune::Cursor::Pointer)
                    .px(7.0)
                    .py(4.0)
                    .radius(3.0)
                    .fill(crate::theme::rgb(23, 162, 184))
                    .child(
                        text(format!("{label} ×"))
                            .font(type_::LABEL)
                            .color(rune::Color::WHITE),
                    )
                    .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                        if index < s.pages.report.selected_categories.len() {
                            s.pages.report.selected_categories.remove(index);
                        }
                    }),
            );
        }
        page = page.child(badges);
    }

    let hostname = hosts
        .get(state.host_index)
        .or_else(|| hosts.first())
        .cloned()
        .unwrap_or_else(|| "unknown".into());
    page = page.child(
        row()
            .w_full()
            .mt(5.0)
            .center_y()
            .child(
                text(format!("Hostname: {hostname}"))
                    .font(type_::LABEL)
                    .color(t.text_muted),
            )
            .child(spacer())
            .child(
                text(if state.show_options {
                    "▴ Hide options"
                } else {
                    "▾ Show options"
                })
                .font(type_::LABEL)
                .color(t.text)
                .key("report-toggle-options")
                .role("button")
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(rune::Cursor::Pointer)
                .px(4.0)
                .py(3.0)
                .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
                    s.pages.report.show_options = !s.pages.report.show_options
                }),
            ),
    );

    if state.show_options {
        let host_options: Vec<&str> = hosts.iter().map(String::as_str).collect();
        // Rune has no native select element in this revision; host choices are shown
        // as equivalent segmented controls.
        let leaked: Vec<&'static str> = host_options
            .iter()
            .map(|v| Box::leak(v.to_string().into_boxed_str()) as &'static str)
            .collect();
        let options = if leaked.is_empty() {
            vec!["unknown"]
        } else {
            leaked
        };
        page = page.child(section_title("Options", t).mt(10.0)).child(
            row()
                .w_full()
                .items_start()
                .gap(24.0)
                .mt(8.0)
                .child(
                    col()
                        .gap(6.0)
                        .child(field_label("Host", None, t))
                        .child(choice_row(
                            "report-host",
                            &options,
                            state.host_index.min(options.len().saturating_sub(1)),
                            t,
                            |index, s, _tx| s.pages.report.host_index = index,
                        )),
                )
                .child(
                    col()
                        .gap(6.0)
                        .child(field_label("Start", None, t))
                        .child(input(
                            "report-start",
                            &state.start,
                            "YYYY-MM-DD",
                            140.0,
                            t,
                            |s: &mut AppState| &mut s.pages.report.start,
                        )),
                )
                .child(
                    col()
                        .gap(6.0)
                        .child(field_label("End", None, t))
                        .child(input(
                            "report-end",
                            &state.end,
                            "YYYY-MM-DD",
                            140.0,
                            t,
                            |s: &mut AppState| &mut s.pages.report.end,
                        )),
                )
                .child(
                    col()
                        .gap(6.0)
                        .child(field_label("Filter AFK", None, t))
                        .child(outline_button(
                            "report-filter-afk",
                            if state.filter_afk {
                                "☑ Enabled"
                            } else {
                                "☐ Disabled"
                            },
                            true,
                            t,
                            |s: &mut AppState, _tx| {
                                s.pages.report.filter_afk = !s.pages.report.filter_afk
                            },
                        )),
                ),
        );
    }

    if state.generating {
        let kit = Kit::neutral(false);
        page = page.child(
            row()
                .center_y()
                .gap(6.0)
                .mt(8.0)
                .child(Spinner::new().size(16.0).color(t.text).build(&kit))
                .child(text("Searching...").font(type_::BODY).color(t.text)),
        );
    }

    if !events.is_empty() {
        let seconds = query_ms
            .map(|ms| format!("{:.2}", ms as f64 / 1000.0))
            .unwrap_or_else(|| "0.00".into());
        page = page
            .child(hairline_el(t))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        text(format!(
                            "Found {} events in {seconds} seconds",
                            events.len()
                        ))
                        .font(type_::BODY)
                        .color(t.text),
                    )
                    .child(spacer())
                    .child(text("Export as:").font(type_::LABEL).color(t.text_muted))
                    .child(outline_button(
                        "report-export-csv",
                        "CSV",
                        true,
                        t,
                        move |_s, tx| save_text_file(tx, "events.csv", "csv", export_csv.clone()),
                    ))
                    .child(outline_button(
                        "report-export-json",
                        "JSON",
                        true,
                        t,
                        move |_s, tx| {
                            save_text_file(tx, "events.json", "json", export_json.clone())
                        },
                    )),
            )
            .child(hairline_el(t))
            .child(select_menu(
                "report-vis-method",
                ["Event list", "Timeline", "Summary", "Raw JSON"][state.vis_method.min(3)],
                300.0,
                vec![
                    ("0".into(), "Event list".into()),
                    ("1".into(), "Timeline".into()),
                    ("2".into(), "Summary".into()),
                    ("3".into(), "Raw JSON".into()),
                ],
                state.vis_method.min(3).to_string(),
                t,
                |s: &mut AppState, picked, _tx| {
                    if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                        s.pages.report.vis_method = index.min(3);
                    }
                },
            ));
        match state.vis_method.min(3) {
            1 => {
                let start = events.iter().map(|event| event.timestamp).min();
                let end = events
                    .iter()
                    .map(|event| event.timestamp + event.duration)
                    .max();
                if let (Some(start), Some(end)) = (start, end) {
                    let span = (end - start).num_milliseconds().max(1) as f32;
                    let mut lane = el().w_full().h(64.0).fill(t.surface_muted).radius(4.0);
                    for event in events.iter().take(500) {
                        let x = 850.0
                            * ((event.timestamp - start).num_milliseconds().max(0) as f32 / span);
                        let width = (850.0 * (event_seconds(event) as f32 * 1000.0 / span))
                            .max(2.0)
                            .min(850.0 - x.min(849.0));
                        let label = data_string(event, "app").unwrap_or("unknown").to_string();
                        lane = lane.child(
                            el().absolute(x.min(848.0), 8.0)
                                .size(width, 48.0)
                                .radius(2.0)
                                .fill(timeline_color(&label))
                                .label(format!(
                                    "{label}, {}, starting {}",
                                    format_duration(event_seconds(event)),
                                    event.timestamp.with_timezone(&Local).format("%H:%M:%S")
                                )),
                        );
                    }
                    page = page.child(lane.mt(8.0)).child(
                        text(
                            "Timeline lane: position and width represent event time and duration.",
                        )
                        .font(type_::SMALL)
                        .color(t.text_muted)
                        .mt(4.0),
                    );
                }
            }
            2 => {
                page = page.child(
                    row()
                        .center_y()
                        .gap(8.0)
                        .mt(8.0)
                        .child(text("Data key").font(type_::LABEL).color(t.text_muted))
                        .child(input(
                            "report-summary-key",
                            &state.summary_key,
                            "title",
                            260.0,
                            t,
                            |s: &mut AppState| &mut s.pages.report.summary_key,
                        )),
                );
                let rows = summary_totals(&events, state.summary_key.text.trim());
                page = page.child(table_header(
                    &[("Value", 760.0, false), ("Duration", 150.0, true)],
                    t,
                ));
                for (index, (value, seconds)) in rows.iter().take(100).enumerate() {
                    page = page.child(table_row(
                        format!("report-summary-{index}"),
                        &[
                            (value.as_str(), 760.0, false),
                            (&format_duration(*seconds), 150.0, true),
                        ],
                        t,
                    ));
                }
            }
            3 => {
                page = page.child(
                    el().w_full()
                        .mt(8.0)
                        .padding(10.0)
                        .fill(t.surface_muted)
                        .radius(4.0)
                        .child(
                            text(
                                serde_json::to_string_pretty(&events)
                                    .unwrap_or_else(|_| "[]".into()),
                            )
                            .font(type_::MONO_CAPTION)
                            .color(t.text)
                            .w_full()
                            .wrap(),
                        ),
                );
            }
            _ => {
                page = page.child(table_header(
                    &[
                        ("Time", 105.0, false),
                        ("App", 150.0, false),
                        ("Title", 620.0, false),
                        ("Duration", 90.0, true),
                    ],
                    t,
                ));
                for (index, event) in events.iter().take(500).enumerate() {
                    page = page.child(event_row(index, event, t));
                }
                if events.len() > 500 {
                    page = page.child(
                        text(format!(
                            "Showing the 500 most recent events of {} total.",
                            events.len()
                        ))
                        .font(type_::LABEL)
                        .color(t.text_muted)
                        .mt(6.0),
                    );
                }
            }
        }
        page = page.child(hairline_el(t)).child(
            row()
                .gap(5.0)
                .center_y()
                .child(
                    text("Didn't find what you were looking for? Add a week to the search:")
                        .font(type_::BODY)
                        .color(t.text),
                )
                .child(outline_button(
                    "report-add-week",
                    "+1 week",
                    true,
                    t,
                    |s: &mut AppState, _tx| {
                        if let Some(date) =
                            NaiveDate::parse_from_str(s.pages.report.start.text.trim(), "%Y-%m-%d")
                                .ok()
                        {
                            s.pages.report.start.replace_text(
                                (date - chrono::Duration::days(7))
                                    .format("%Y-%m-%d")
                                    .to_string(),
                            );
                            generate_report(s);
                        }
                    },
                )),
        );
    } else if query_ms.is_some() {
        page = page.child(hairline_el(t)).child(
            row()
                .gap(5.0)
                .center_y()
                .child(
                    text("Didn't find what you were looking for? Add a week to the search:")
                        .font(type_::BODY)
                        .color(t.text),
                )
                .child(outline_button(
                    "report-add-week-empty",
                    "+1 week",
                    true,
                    t,
                    |s: &mut AppState, _tx| {
                        if let Some(date) =
                            NaiveDate::parse_from_str(s.pages.report.start.text.trim(), "%Y-%m-%d")
                                .ok()
                        {
                            s.pages.report.start.replace_text(
                                (date - chrono::Duration::days(7))
                                    .format("%Y-%m-%d")
                                    .to_string(),
                            );
                            generate_report(s);
                        }
                    },
                )),
        );
    }

    page
}

#[cfg(test)]
mod tests {
    use super::{
        apply_result, category_csv_value, csv_cell, current_input_key, prepare_report, report_csv,
    };
    use aw_models::Event;
    use serde_json::json;

    fn fixture_app() -> crate::AppState {
        let mut app = crate::AppState::new("http://127.0.0.1:5600".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app
    }

    #[test]
    fn csv_formula_neutralization_includes_leading_spreadsheet_whitespace() {
        assert_eq!(csv_cell("=cmd"), "\"'=cmd\"");
        assert_eq!(csv_cell(" \t+cmd"), "\"' \t+cmd\"");
        assert_eq!(csv_cell("ordinary"), "\"ordinary\"");
    }

    #[test]
    fn report_csv_formats_category_like_upstream_string_array() {
        let event = Event::new(
            chrono::Utc::now(),
            chrono::Duration::seconds(42),
            json!({"app":"code","title":"x","$category":["Work","Programming"]})
                .as_object()
                .unwrap()
                .clone(),
        );
        assert_eq!(category_csv_value(&event), "Work,Programming");
        let csv = report_csv(&[event]);
        assert!(csv.contains("\"Work,Programming\""));
    }

    #[test]
    fn input_key_tracks_report_control_changes() {
        let mut app = fixture_app();
        let key = current_input_key(&app).unwrap();
        assert_eq!(key, current_input_key(&app).unwrap());
        app.pages.report.filter_afk = false;
        assert_ne!(key, current_input_key(&app).unwrap());
        app.pages.report.filter_afk = true;
        assert_eq!(key, current_input_key(&app).unwrap());
        app.pages
            .report
            .start
            .replace_text("2000-01-01".to_string());
        assert_ne!(key, current_input_key(&app).unwrap());
    }

    #[test]
    fn apply_result_discards_answer_after_inputs_change() {
        let mut app = fixture_app();
        let stale_key = current_input_key(&app).unwrap();
        app.pages.report.generating = true;
        app.pages.report.filter_afk = false;
        let event = Event::new(
            chrono::Utc::now(),
            chrono::Duration::seconds(42),
            json!({"app":"code","title":"x"})
                .as_object()
                .unwrap()
                .clone(),
        );
        apply_result(&mut app, stale_key, Ok((vec![event.clone()], 12)));
        assert!(!app.pages.report.generating);
        assert!(app.pages.report.result.borrow().is_empty());
        assert!(app.pages.report.query_ms.borrow().is_none());

        let current_key = current_input_key(&app).unwrap();
        apply_result(&mut app, current_key, Ok((vec![event], 12)));
        assert_eq!(app.pages.report.result.borrow().len(), 1);
        assert_eq!(*app.pages.report.query_ms.borrow(), Some(12));
    }

    #[test]
    fn prepare_custom_regex_query_preserves_expansion_afk_and_period_validation() {
        let mut app = fixture_app();
        app.pages.report.mode_index = 1;
        app.pages
            .report
            .pattern
            .replace_text("Work|Code".to_string());
        let prepared = prepare_report(&app).unwrap();
        assert!(prepared.query.contains("filter_period_intersect"));
        assert!(prepared.query.contains("[\"searched\"]"));
        assert!(prepared.query.contains("\"regex\":\"Work|Code\""));

        app.pages
            .report
            .start
            .replace_text("2000-01-02".to_string());
        app.pages.report.end.replace_text("2000-01-01".to_string());
        assert_eq!(
            prepare_report(&app).unwrap_err(),
            "Report end must be after its start."
        );
    }
}
