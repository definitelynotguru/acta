use std::cell::RefCell;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{Datelike, Local, TimeZone, Utc};
use rune::{Cx, El, col, el, row, text};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::model::format_duration;
use crate::shell::{page_card, page_title, section_title};
use crate::theme::{AwTheme, rgb};

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{
    alert, button, help_text, outline_button, save_text_file, select_menu, small_heading,
    table_header, table_row,
};

#[derive(Clone, serde::Serialize)]
struct DayRow {
    date: String,
    duration: f64,
    sessions: usize,
    avg_session: f64,
}

pub struct State {
    /// Selected hostnames, in upstream's multi-select. `hosts_initialized`
    /// distinguishes the initial select-all-supported default from a deliberate
    /// empty selection.
    pub selected_hosts: Vec<String>,
    pub hosts_initialized: bool,
    /// Selected category paths. Selecting a parent includes its descendants in
    /// the query, exactly like upstream.
    pub selected_categories: Vec<Vec<String>>,
    pub break_minutes: i64,
    pub date_range: usize,
    rows: RefCell<Vec<DayRow>>,
    error: RefCell<String>,
    loading: RefCell<bool>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected_hosts: Vec::new(),
            hosts_initialized: false,
            selected_categories: vec![vec!["Work".into()]],
            break_minutes: 5,
            date_range: 0,
            rows: RefCell::new(Vec::new()),
            error: RefCell::new(String::new()),
            loading: RefCell::new(false),
        }
    }
}

fn host_buckets(core: &crate::model::CoreData, host: &str) -> Option<(String, String)> {
    let mut window = None;
    let mut afk = None;
    for bucket in core.buckets.values() {
        if bucket.hostname == host {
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
    let classes = settings
        .get("classes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for class in classes {
        let name = class
            .get("name")
            .cloned()
            .unwrap_or_else(|| json!(["Uncategorized"]));
        let rule = class
            .get("rule")
            .cloned()
            .unwrap_or_else(|| json!({"type":"none"}));
        out.push(json!([name, rule]));
    }
    serde_json::Value::Array(out)
}

fn start_of_day_offset(settings: &serde_json::Value) -> chrono::Duration {
    let text = settings
        .get("startOfDay")
        .and_then(|value| value.as_str())
        .unwrap_or("04:00");
    let mut parts = text.split(':');
    let hours = parts
        .next()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(4);
    let minutes = parts
        .next()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    chrono::Duration::hours(hours.clamp(0, 23)) + chrono::Duration::minutes(minutes.clamp(0, 59))
}

fn day_start_end(
    date: chrono::NaiveDate,
    offset: chrono::Duration,
) -> Option<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)> {
    let midnight = Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0)?)
        .single()?
        .with_timezone(&Utc);
    let start = midnight + offset;
    Some((start, start + chrono::Duration::days(1)))
}

fn periods(
    date_range: usize,
    offset: chrono::Duration,
) -> Vec<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)> {
    let today = Local::now().date_naive();
    let start = match date_range {
        1 => today - chrono::Duration::days(29),
        2 => today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64),
        3 => today.with_day(1).unwrap_or(today),
        _ => today - chrono::Duration::days(6),
    };
    let days = (today - start).num_days().max(0) + 1;
    (0..days)
        .filter_map(|i| day_start_end(start + chrono::Duration::days(i), offset))
        .collect()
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

fn calculate(s: &mut AppState) {
    if !s.pages.work_report.hosts_initialized {
        let supported = s.core_ready().map(|core| {
            core.hostnames()
                .into_iter()
                .filter(|host| host_buckets(core, host).is_some())
                .collect::<Vec<_>>()
        });
        if let Some(supported) = supported.filter(|hosts| !hosts.is_empty()) {
            s.pages.work_report.selected_hosts = supported;
            s.pages.work_report.hosts_initialized = true;
        }
    }
    let state = &s.pages.work_report;
    state.loading.replace(true);
    state.error.borrow_mut().clear();
    let result = (|| -> Result<Vec<DayRow>, String> {
        let core = s
            .core_ready()
            .ok_or_else(|| "The request failed.".to_string())?;
        if state.selected_hosts.is_empty() {
            return Err("Please select at least one host.".to_string());
        }
        if state.selected_categories.is_empty() {
            return Err("Select at least one category.".into());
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
            return Err(format!(
                "The selected hosts are missing aw-watcher-afk buckets and can't be included in Work Report: {}",
                unsupported.join(", ")
            ));
        }
        let categories = classes_for_query(&core.settings)
            .to_string()
            .replace("\\\\", "\\");
        // Auto-expand selected parents to all descendants with rules. The
        // selected root itself is included even when it has no direct rule.
        let mut expanded = state.selected_categories.clone();
        if let Some(classes) = core.settings.get("classes").and_then(|v| v.as_array()) {
            for class in classes {
                let Some(path_value) = class.get("name").and_then(|v| v.as_array()) else {
                    continue;
                };
                let path: Vec<String> = path_value
                    .iter()
                    .filter_map(|part| part.as_str().map(str::to_string))
                    .collect();
                if path.is_empty() || expanded.contains(&path) {
                    continue;
                }
                if state.selected_categories.iter().any(|selected| {
                    selected.len() < path.len()
                        && selected
                            .iter()
                            .enumerate()
                            .all(|(index, part)| path.get(index) == Some(part))
                }) {
                    expanded.push(path);
                }
            }
        }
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
        query.push_str("duration = sum_durations(events);\nRETURN = {\"events\": events, \"duration\": duration};");
        let timeperiods = periods(state.date_range, start_of_day_offset(&core.settings));
        let results = client_for(&s.server_url)?
            .query(&query, timeperiods.clone())
            .map_err(|err| err.to_string())?;
        let mut rows = Vec::new();
        for ((start, _), result) in timeperiods.iter().zip(results.into_iter()) {
            let events = result
                .get("events")
                .cloned()
                .and_then(|v| serde_json::from_value::<Vec<Event>>(v).ok())
                .unwrap_or_default();
            let base = result
                .get("duration")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let (bridged, sessions) =
                summarize_sessions(&events, (state.break_minutes * 60) as f64);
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
            });
        }
        Ok(rows)
    })();
    match result {
        Ok(rows) => *state.rows.borrow_mut() = rows,
        Err(err) => *state.error.borrow_mut() = err,
    }
    state.loading.replace(false);
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let state = &s.pages.work_report;
    let hosts = s
        .core_ready()
        .map(|core| {
            core.hostnames()
                .into_iter()
                .filter(|host| host_buckets(core, host).is_some())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let host_options: Vec<&'static str> = hosts
        .iter()
        .map(|h| Box::leak(h.clone().into_boxed_str()) as &'static str)
        .collect();
    let host_options = if host_options.is_empty() {
        vec!["unknown"]
    } else {
        host_options
    };
    let mut categories: Vec<Vec<String>> = vec![
        vec!["Work".into()],
        vec!["Comms".into()],
        vec!["Media".into()],
        vec!["Uncategorized".into()],
    ];
    if let Some(core) = s.core_ready() {
        if let Some(classes) = core.settings.get("classes").and_then(|v| v.as_array()) {
            categories = classes
                .iter()
                .filter_map(|class| {
                    class.get("name")?.as_array().map(|parts| {
                        parts
                            .iter()
                            .filter_map(|part| part.as_str().map(str::to_string))
                            .collect::<Vec<_>>()
                    })
                })
                .filter(|path| !path.is_empty())
                .collect();
        }
    }
    // Hide categories already covered by a selected ancestor; upstream does
    // the same because descendants are included automatically.
    let addable_categories: Vec<Vec<String>> = categories
        .iter()
        .filter(|path| {
            !state.selected_categories.iter().any(|selected| {
                selected.len() <= path.len()
                    && selected
                        .iter()
                        .enumerate()
                        .all(|(index, part)| path.get(index) == Some(part))
            })
        })
        .cloned()
        .collect();
    let category_menu: Vec<(String, String)> = addable_categories
        .iter()
        .enumerate()
        .map(|(index, category)| (index.to_string(), category.join(" > ")))
        .collect();
    let category_values = addable_categories.clone();
    let rows = state.rows.borrow().clone();
    let error = state.error.borrow().clone();
    let loading = *state.loading.borrow();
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
    let export_json = serde_json::to_string_pretty(&json!({
        "parameters": {"categories": state.selected_categories, "breakTime": state.break_minutes, "dateRange": state.date_range},
        "summary": {"totalDuration": total_duration_for_export, "totalSessions": total_sessions_for_export, "avgSessionLength": avg_for_export},
        "daily": rows,
    })).unwrap_or_else(|_| "{}".into());

    let mut page = page_card("page-work_report", t)
        .child(page_title("Work Time Report", t))
        .child(row().w_full().items_start().gap(24.0).mt(8.0)
            .child(col().w(190.0).gap(4.0)
                .child(small_heading("Hosts", t))
                .child({
                    let mut list = col().w_full();
                    for (index, host) in host_options.iter().enumerate() {
                        let host_name = (*host).to_string();
                        let selected = state.selected_hosts.iter().any(|h| h == &host_name);
                        list = list.child(
                            el().key(format!("work-host-{index}")).w_full().h(24.0).px(6.0).center_y()
                                .role("button")
                                .label(format!("Toggle host {host_name}"))
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .fill(if selected { rgb(222, 222, 222) } else { t.surface })
                                .cursor(rune::Cursor::Pointer)
                                .child(text(format!("{} {}", if selected { "☑" } else { "☐" }, *host)).font(type_::BODY).color(t.text))
                                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                                    let selected_hosts = &mut s.pages.work_report.selected_hosts;
                                    if let Some(position) = selected_hosts.iter().position(|h| h == &host_name) {
                                        selected_hosts.remove(position);
                                    } else {
                                        selected_hosts.push(host_name.clone());
                                    }
                                })
                        );
                    }
                    el().w_full().h(70.0).radius(4.0).border(1.0, t.border).fill(t.surface).child(list)
                })
                .child(help_text("Select devices to include", t)))
            .child(col().w(250.0).gap(4.0)
                .child(small_heading("Categories", t))
                .child(select_menu(
                    "work-category-select",
                    "Add category...",
                    250.0,
                    category_menu,
                    "",
                    t,
                    move |s: &mut AppState, picked, _tx| {
                        if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                            if let Some(category) = category_values.get(index) {
                                if !s.pages.work_report.selected_categories.contains(category) {
                                    s.pages.work_report.selected_categories.push(category.clone());
                                }
                            }
                        }
                    },
                ))
                .child({
                    let mut badges = row().gap(4.0).center_y().flex_wrap();
                    for (index, path) in state.selected_categories.iter().enumerate() {
                        let label = path.join(" > ");
                        badges = badges.child(
                            el().key(format!("work-category-badge-{index}"))
                                .role("button")
                                .label(format!("Remove category {label}"))
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(rune::Cursor::Pointer)
                                .h(20.0).px(6.0).radius(3.0).fill(rgb(23, 162, 184)).center()
                                .child(text(format!("{label} ×")).font(type_::SMALL).color(rune::Color::WHITE))
                                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                                    if index < s.pages.work_report.selected_categories.len() {
                                        s.pages.work_report.selected_categories.remove(index);
                                    }
                                })
                        );
                    }
                    badges
                })
                .child(help_text("Subcategories are included automatically (e.g. \"Work\" also covers \"Work > Programming\").", t)))
            .child(col().w(210.0).gap(4.0)
                .child(small_heading("Break Time", t))
                .child(row().h(28.0).center_y().gap(6.0)
                    .child(text("−").font(type_::BODY).color(t.text)
                        .key("work-break-minus")
                        .role("button")
                        .label("Decrease break time")
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(rune::Cursor::Pointer)
                        .px(5.0)
                        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
                            s.pages.work_report.break_minutes = (s.pages.work_report.break_minutes - 1).max(0);
                        }))
                    .child(
                        el().w(130.0).h(28.0)
                            .key("work-break-slider")
                            .role("slider")
                            .label("Break time in minutes")
                            .range_value(state.break_minutes as f64, 0.0, 30.0)
                            .focusable(true)
                            .focus_on_press()
                            .on_step(|s: &mut AppState, steps, _tx: &mut rune::Tx| {
                                s.pages.work_report.break_minutes =
                                    (s.pages.work_report.break_minutes + steps as i64).clamp(0, 30);
                            })
                            .on_set_value(|s: &mut AppState, value, _tx: &mut rune::Tx| {
                                s.pages.work_report.break_minutes = value.round().clamp(0.0, 30.0) as i64;
                            })
                            .child(el().absolute(0.0, 12.0).size(130.0, 4.0).radius(2.0).fill(rgb(210, 210, 210)))
                            .child({
                                let x = 130.0 * (state.break_minutes.clamp(0, 30) as f32 / 30.0) - 8.0;
                                el().absolute(x.max(0.0), 6.0).size(16.0, 16.0).radius(8.0).fill(t.primary)
                            })
                    )
                    .child(text("+").font(type_::BODY).color(t.text)
                        .key("work-break-plus")
                        .role("button")
                        .label("Increase break time")
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(rune::Cursor::Pointer)
                        .px(5.0)
                        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
                            s.pages.work_report.break_minutes = (s.pages.work_report.break_minutes + 1).min(30);
                        }))
                    .child(text(format!("{} min", state.break_minutes)).font(type_::LABEL).color(t.text)))
                .child(help_text("Gaps shorter than this will be counted as work time", t)))
            .child(col().w(200.0).gap(4.0)
                .child(small_heading("Date Range", t))
                .child(select_menu(
                    "work-range-select",
                    ["Last 7 days", "Last 30 days", "This week", "This month"][state.date_range.min(3)],
                    200.0,
                    vec![("0".into(), "Last 7 days".into()), ("1".into(), "Last 30 days".into()), ("2".into(), "This week".into()), ("3".into(), "This month".into())],
                    state.date_range.min(3).to_string(),
                    t,
                    |s: &mut AppState, picked, _tx| {
                        if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                            s.pages.work_report.date_range = index;
                        }
                    },
                ))))
        .child(row().gap(8.0).mt(12.0)
            .child(button("work-calculate", "⟳ Calculate Work Time", t.primary, true, t, |s: &mut AppState, _tx| calculate(s)))
            .child(outline_button("work-export-csv", "⇩ Export CSV", !rows.is_empty(), t, move |_s, tx| save_text_file(tx, "work_time_report.csv", "csv", export_csv.clone())))
            .child(outline_button("work-export-json", "⇩ Export JSON", !rows.is_empty(), t, move |_s, tx| save_text_file(tx, "work_time_report.json", "json", export_json.clone()))));

    if loading {
        page = page.child(
            text("Loading...")
                .font(type_::BODY)
                .color(t.text_muted)
                .mt(12.0),
        );
    }
    if !error.is_empty() {
        page = page.child(alert("danger", error, t));
    }
    if !rows.is_empty() && !loading {
        page = page
            .child(section_title("Daily Breakdown", t).mt(18.0).mb(6.0))
            .child(table_header(
                &[
                    ("Date", 220.0, false),
                    ("Work Time", 180.0, true),
                    ("Sessions", 140.0, true),
                    ("Avg Session", 160.0, true),
                ],
                t,
            ));
        let mut total_duration = 0.0;
        let mut total_sessions = 0;
        for row_data in &rows {
            total_duration += row_data.duration;
            total_sessions += row_data.sessions;
            page = page.child(table_row(
                format!("work-day-{}", row_data.date),
                &[
                    (&row_data.date, 220.0, false),
                    (&format_duration(row_data.duration), 180.0, true),
                    (&row_data.sessions.to_string(), 140.0, true),
                    (&format_duration(row_data.avg_session), 160.0, true),
                ],
                t,
            ));
        }
        let avg = if total_sessions > 0 {
            total_duration / total_sessions as f64
        } else {
            0.0
        };
        page = page.child(table_row(
            "work-total".into(),
            &[
                ("Total", 220.0, false),
                (&format_duration(total_duration), 180.0, true),
                (&total_sessions.to_string(), 140.0, true),
                (&format_duration(avg), 160.0, true),
            ],
            t,
        ));
    }
    let supported_hosts = hosts.clone();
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
    use super::{day_start_end, start_of_day_offset, summarize_sessions};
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
    fn work_report_days_use_configured_start_of_day_offset() {
        let offset = start_of_day_offset(&json!({"startOfDay":"04:30"}));
        assert_eq!(
            offset,
            chrono::Duration::hours(4) + chrono::Duration::minutes(30)
        );
        let date = chrono::Local::now().date_naive();
        let (start, end) = day_start_end(date, offset).unwrap();
        assert_eq!(end - start, chrono::Duration::days(1));
    }
}
