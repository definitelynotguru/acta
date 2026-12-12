use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{Datelike, Local, TimeZone, Utc};
use rune::{Cx, El, Latest, TextEdit, col, el, row, text};
use serde_json::json;

use crate::AppState;
use crate::model::event_seconds;
use crate::shell::{page_card, page_title};
use crate::theme::{AwTheme, rgb};

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{
    alert, download_button, help_text, input, input_fill, localized_duration,
    save_text_file_localized, select_menu_fill, select_menu_fill_md, small_heading, sync_button,
    table_header, table_row,
};

#[derive(Clone)]
pub(crate) struct BillingRow {
    category: String,
    depth: usize,
    duration: f64,
}

pub(crate) struct BillingData {
    rows: Vec<BillingRow>,
    total_duration: f64,
    period: String,
}

struct BillingQueryInput {
    key: String,
    server_url: String,
    host_buckets: Vec<(String, String)>,
    categories: String,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
}

pub struct State {
    pub selected_hosts: Vec<String>,
    /// Last non-Shift multi-select click target, matching the browser's range anchor.
    pub host_selection_anchor: Option<String>,
    pub hosts_initialized: bool,
    pub date_range: usize,
    pub default_rate: TextEdit,
    pub rate_overrides: BTreeMap<String, TextEdit>,
    rows: RefCell<Vec<BillingRow>>,
    total_duration: RefCell<f64>,
    error: RefCell<String>,
    loading: RefCell<bool>,
    period: RefCell<String>,
    pub(crate) loader: Latest<(String, Result<BillingData, String>)>,
}

impl Default for State {
    fn default() -> Self {
        let default_rate = TextEdit::new("0");
        Self {
            selected_hosts: Vec::new(),
            host_selection_anchor: None,
            hosts_initialized: false,
            date_range: 0,
            default_rate,
            rate_overrides: BTreeMap::new(),
            rows: RefCell::new(Vec::new()),
            total_duration: RefCell::new(0.0),
            error: RefCell::new(String::new()),
            loading: RefCell::new(false),
            period: RefCell::new(String::new()),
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
    let classes = settings
        .get("classes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    serde_json::Value::Array(
        classes
            .into_iter()
            .map(|class| {
                json!([
                    class
                        .get("name")
                        .cloned()
                        .unwrap_or_else(|| json!(["Uncategorized"])),
                    class
                        .get("rule")
                        .cloned()
                        .unwrap_or_else(|| json!({"type":"none"}))
                ])
            })
            .collect(),
    )
}

fn local_time(date: chrono::NaiveDate, end: bool) -> Option<chrono::DateTime<Utc>> {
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

fn period(date_range: usize) -> Option<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)> {
    let today = Local::now().date_naive();
    let start_date = match date_range {
        1 => today - chrono::Duration::days(29),
        2 => today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64),
        3 => today - chrono::Duration::days(6),
        _ => today.with_day(1).unwrap_or(today),
    };
    Some((local_time(start_date, false)?, local_time(today, true)?))
}

fn billing_input_key(
    server_url: &str,
    host_buckets: &[(String, String)],
    date_range: usize,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
    categories: &str,
) -> String {
    json!([
        server_url,
        host_buckets,
        date_range,
        start.timestamp_millis(),
        end.timestamp_millis(),
        categories,
    ])
    .to_string()
}

/// Apply upstream's mounted-page default once bucket metadata is available:
/// select every supported host.
pub(crate) fn ensure_hosts_initialized(s: &mut AppState) -> bool {
    if s.pages.billing.hosts_initialized {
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
    s.pages.billing.selected_hosts = supported;
    s.pages.billing.hosts_initialized = true;
    true
}

fn prepare_query_input(s: &AppState) -> Result<BillingQueryInput, String> {
    let locale = crate::effective_locale(s);
    let core = s
        .core_ready()
        .ok_or_else(|| crate::i18n::tr(&locale, "common.requestFailed").to_string())?;
    let state = &s.pages.billing;
    if state.selected_hosts.is_empty() {
        return Err(crate::i18n::tr(&locale, "common.selectHost").into());
    }
    let mut host_buckets_selected = Vec::new();
    let mut unsupported = Vec::new();
    for host in &state.selected_hosts {
        if let Some(pair) = host_buckets(core, host) {
            host_buckets_selected.push(pair);
        } else {
            unsupported.push(host.clone());
        }
    }
    if host_buckets_selected.is_empty() {
        return Err(crate::i18n::interpolate(
            crate::i18n::tr(&locale, "ui.billing.noSupportedHosts"),
            &[("hosts", &unsupported.join(", "))],
        ));
    }
    let categories = classes_for_query(&core.settings)
        .to_string()
        .replace("\\\\", "\\");
    let (start, end) = period(state.date_range).ok_or_else(|| "Invalid date range".to_string())?;
    let key = billing_input_key(
        &s.server_url,
        &host_buckets_selected,
        state.date_range,
        start,
        end,
        &categories,
    );
    Ok(BillingQueryInput {
        key,
        server_url: s.server_url.clone(),
        host_buckets: host_buckets_selected,
        categories,
        start,
        end,
    })
}

fn build_query(host_buckets_selected: &[(String, String)], categories: &str) -> String {
    let mut query = String::new();
    for (index, (window, afk)) in host_buckets_selected.iter().enumerate() {
        query.push_str(&format!(
            "events_{index} = flood(query_bucket({window:?}));\nnot_afk_{index} = flood(query_bucket({afk:?}));\nnot_afk_{index} = filter_keyvals(not_afk_{index}, \"status\", [\"not-afk\"]);\nevents_{index} = filter_period_intersect(events_{index}, not_afk_{index});\nevents_{index} = categorize(events_{index}, {categories});\n"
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
    query
}

fn run_query(input: BillingQueryInput) -> Result<BillingData, String> {
    let query = build_query(&input.host_buckets, &input.categories);
    let results = crate::api::query(&input.server_url, &query, vec![(input.start, input.end)])?;
    let result = results.into_iter().next().unwrap_or_else(|| json!({}));
    let events = result
        .get("events")
        .cloned()
        .and_then(|v| serde_json::from_value::<Vec<Event>>(v).ok())
        .unwrap_or_default();
    let mut totals: BTreeMap<String, (usize, f64)> = BTreeMap::new();
    for event in &events {
        let parts = event
            .data
            .get("$category")
            .and_then(|v| v.as_array())
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| vec!["Uncategorized".into()]);
        let key = parts.join(" > ");
        let entry = totals
            .entry(key)
            .or_insert((parts.len().saturating_sub(1), 0.0));
        entry.1 += event_seconds(event);
    }
    let rows = totals
        .into_iter()
        .map(|(category, (depth, duration))| BillingRow {
            category,
            depth,
            duration,
        })
        .collect::<Vec<_>>();
    let total_duration = result
        .get("duration")
        .and_then(|v| v.as_f64())
        .unwrap_or_else(|| rows.iter().map(|r| r.duration).sum());
    let period = format!(
        "{} – {}",
        input.start.with_timezone(&Local).format("%b %-d"),
        input.end.with_timezone(&Local).format("%b %-d, %Y")
    );
    Ok(BillingData {
        rows,
        total_duration,
        period,
    })
}

fn execute_query(input: BillingQueryInput) -> (String, Result<BillingData, String>) {
    let key = input.key.clone();
    (key, run_query(input))
}

/// Apply a worker answer only when its input fingerprint still matches the
/// controls and core data. Rates are deliberately outside that fingerprint:
/// they reprice the same queried rows live and never invalidate the server query.
pub(crate) fn apply_result(s: &mut AppState, key: String, result: Result<BillingData, String>) {
    let current_key = prepare_query_input(s).ok().map(|input| input.key);
    let locale = crate::effective_locale(s);
    let state = &mut s.pages.billing;
    if current_key.as_deref() == Some(key.as_str()) {
        match result {
            Ok(data) => {
                let row_categories = data
                    .rows
                    .iter()
                    .map(|row| row.category.clone())
                    .collect::<Vec<_>>();
                *state.rows.borrow_mut() = data.rows;
                *state.total_duration.borrow_mut() = data.total_duration;
                *state.period.borrow_mut() = data.period;
                for category in row_categories {
                    state
                        .rate_overrides
                        .entry(category)
                        .or_insert_with(|| TextEdit::new(""));
                }
            }
            Err(err) => {
                *state.error.borrow_mut() = crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "ui.billing.loadError"),
                    &[("error", &err)],
                );
            }
        }
    }
    state.loading.replace(false);
}

fn cancel_pending_query(state: &mut State) {
    state.loader.cancel();
    state.loading.replace(false);
}

fn calculate(s: &mut AppState) {
    if *s.pages.billing.loading.borrow() || s.pages.billing.loader.is_busy() {
        return;
    }
    ensure_hosts_initialized(s);
    let input = match prepare_query_input(s) {
        Ok(input) => input,
        Err(err) => {
            let state = &mut s.pages.billing;
            state.loader.cancel();
            state.loading.replace(false);
            *state.error.borrow_mut() = err;
            return;
        }
    };
    let state = &s.pages.billing;
    state.loading.replace(true);
    state.error.borrow_mut().clear();
    state.loader.request(input, execute_query);
}

fn parse_rate(text: &str) -> f64 {
    text.trim().parse::<f64>().unwrap_or(0.0).max(0.0)
}

fn effective_rate(state: &State, category: &str, default_rate: f64) -> f64 {
    state
        .rate_overrides
        .get(category)
        .filter(|edit| !edit.text.trim().is_empty())
        .map(|edit| parse_rate(&edit.text))
        .unwrap_or(default_rate)
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.billing;
    let host_options = s
        .core_ready()
        .map(productivity_ui::work_report_host_options)
        .unwrap_or_default();
    let rows = state.rows.borrow().clone();
    let error = state.error.borrow().clone();
    let loading = *state.loading.borrow();
    let total_duration = *state.total_duration.borrow();
    let period_label = state.period.borrow().clone();
    let rate = parse_rate(&state.default_rate.text);
    let total_amount = rows
        .iter()
        .map(|row| row.duration / 3600.0 * effective_rate(state, &row.category, rate))
        .sum::<f64>();
    let mut export_csv = String::from("# Billable Hours Export\n");
    export_csv.push_str(&format!(
        "# Period: {}\n",
        period_label.replace(" – ", " to ")
    ));
    export_csv.push_str("\nCategory,Hours,Rate ($/h),Amount ($)\n");
    for row_data in &rows {
        let row_rate = effective_rate(state, &row_data.category, rate);
        let amount = row_data.duration / 3600.0 * row_rate;
        export_csv.push_str(&format!(
            "\"{}\",{:.2},{},{}\n",
            row_data.category.replace('"', "\"\""),
            row_data.duration / 3600.0,
            if row_rate > 0.0 {
                format!("{row_rate:.2}")
            } else {
                String::new()
            },
            if amount > 0.0 {
                format!("{amount:.2}")
            } else {
                String::new()
            }
        ));
    }
    export_csv.push_str(&format!(
        "\n\"TOTAL\",{:.2},,{}",
        total_duration / 3600.0,
        if total_amount > 0.0 {
            format!("{total_amount:.2}")
        } else {
            String::new()
        }
    ));

    let export_locale = locale.clone();
    let mut page = page_card("page-billing", t)
        .child(page_title(crate::i18n::tr(&locale, "ui.billing.title"), t))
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
                            crate::i18n::tr(&locale, "ui.billing.hosts"),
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
                                    el().key(format!("billing-host-{index}"))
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
                                            {
                                                let state = &mut s.pages.billing;
                                                productivity_ui::multiselect_click_with_enabled(
                                                    &row_options,
                                                    &click_enabled,
                                                    &mut state.selected_hosts,
                                                    &mut state.host_selection_anchor,
                                                    &host_name,
                                                    tx.mods().cmd,
                                                    tx.mods().shift,
                                                );
                                            }
                                            cancel_pending_query(&mut s.pages.billing);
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
                                                {
                                                    let state = &mut s.pages.billing;
                                                    productivity_ui::multiselect_drag_with_enabled(
                                                        &drag_options,
                                                        &drag_enabled,
                                                        &mut state.selected_hosts,
                                                        &mut state.host_selection_anchor,
                                                        &drag_host,
                                                        drag.y,
                                                        24.0,
                                                    );
                                                }
                                                cancel_pending_query(&mut s.pages.billing);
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
                            help_text(crate::i18n::tr(&locale, "ui.billing.selectDevices"), t)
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
                            crate::i18n::tr(&locale, "ui.billing.dateRange"),
                            t,
                        ))
                        .child(select_menu_fill_md(
                            "billing-range-select",
                            [
                                crate::i18n::tr(&locale, "common.thisMonth"),
                                crate::i18n::tr(&locale, "common.last30d"),
                                crate::i18n::tr(&locale, "common.thisWeek"),
                                crate::i18n::tr(&locale, "common.last7d"),
                            ][state.date_range.min(3)],
                            vec![
                                (
                                    "0".into(),
                                    crate::i18n::tr(&locale, "common.thisMonth").into(),
                                ),
                                (
                                    "1".into(),
                                    crate::i18n::tr(&locale, "common.last30d").into(),
                                ),
                                (
                                    "2".into(),
                                    crate::i18n::tr(&locale, "common.thisWeek").into(),
                                ),
                                ("3".into(), crate::i18n::tr(&locale, "common.last7d").into()),
                            ],
                            state.date_range.min(3).to_string(),
                            t,
                            |s: &mut AppState, picked, _tx| {
                                if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok())
                                {
                                    s.pages.billing.date_range = index;
                                    cancel_pending_query(&mut s.pages.billing);
                                }
                            },
                        )),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .pb(16.0)
                        .child(small_heading(
                            crate::i18n::tr(&locale, "ui.billing.hourlyRate"),
                            t,
                        ))
                        .child(
                            row()
                                .center_y()
                                .child(
                                    el().w(35.77)
                                        .h(38.0)
                                        .center()
                                        .border(1.0, t.border)
                                        .fill(t.surface_muted)
                                        .child(text("$").font(type_::body()).color(t.text_muted)),
                                )
                                .child(
                                    input_fill(
                                        "billing-rate",
                                        &state.default_rate,
                                        "0.00",
                                        t,
                                        |s: &mut AppState| &mut s.pages.billing.default_rate,
                                    )
                                    .ml(-1.0),
                                ),
                        )
                        .child(
                            help_text(crate::i18n::tr(&locale, "ui.billing.defaultRateHelp"), t)
                                .mt(4.0),
                        ),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .mt(24.0)
                .child(sync_button(
                    "billing-calculate",
                    crate::i18n::tr(&locale, "ui.billing.calculate"),
                    t,
                    !loading,
                    |s: &mut AppState, _tx| calculate(s),
                ))
                .child(download_button(
                    "billing-export-csv",
                    crate::i18n::tr(&locale, "ui.billing.exportCsv"),
                    !rows.is_empty(),
                    move |_s, tx| {
                        save_text_file_localized(
                            tx,
                            "billable-hours.csv",
                            "csv",
                            export_csv.clone(),
                            &export_locale,
                        )
                    },
                )),
        );

    if loading {
        page = page.child(
            text(crate::i18n::tr(&locale, "common.loading"))
                .font(type_::body())
                .color(t.text_muted)
                .mt(12.0),
        );
    }
    if !error.is_empty() {
        page = page.child(alert("danger", error, t));
    }
    if !rows.is_empty() && !loading {
        let mut summary = format!(
            "{}: {period_label} · {}: {}",
            crate::i18n::tr(&locale, "ui.billing.period"),
            crate::i18n::tr(&locale, "ui.billing.total"),
            localized_duration(&locale, total_duration)
        );
        if rate > 0.0 {
            summary.push_str(&format!(
                " · {}: ${total_amount:.2}",
                crate::i18n::tr(&locale, "ui.billing.estimatedTotal")
            ));
        }
        page = page
            .child(
                text(summary)
                    .font(type_::label())
                    .color(t.text_muted)
                    .mt(12.0)
                    .mb(5.0),
            )
            .child(table_header(
                &[
                    (
                        crate::i18n::tr(&locale, "ui.billing.category"),
                        470.0,
                        false,
                    ),
                    (crate::i18n::tr(&locale, "ui.billing.hours"), 120.0, true),
                    (crate::i18n::tr(&locale, "ui.billing.rate"), 120.0, true),
                    (crate::i18n::tr(&locale, "ui.billing.amount"), 120.0, true),
                ],
                t,
            ));
        for (index, row_data) in rows.iter().enumerate() {
            let label = format!(
                "{}{}",
                if row_data.depth > 0 { "↳ " } else { "" },
                row_data.category
            );
            let hours = format!("{:.2}", row_data.duration / 3600.0);
            let row_rate = effective_rate(state, &row_data.category, rate);
            let rate_text = if row_rate > 0.0 {
                format!("{row_rate:.2}")
            } else {
                "0.00".into()
            };
            let amount = row_data.duration / 3600.0 * row_rate;
            let amount_text = if amount > 0.0 {
                format!("${amount:.2}")
            } else {
                "—".into()
            };
            let category_key = row_data.category.clone();
            let input_key: &'static str =
                Box::leak(format!("billing-row-rate-{index}").into_boxed_str());
            let rate_cell: El = if let Some(edit) = state.rate_overrides.get(&row_data.category) {
                input(input_key, edit, "0.00", 90.0, t, move |s: &mut AppState| {
                    s.pages
                        .billing
                        .rate_overrides
                        .entry(category_key.clone())
                        .or_insert_with(|| TextEdit::new(""))
                })
            } else {
                el().child(text(rate_text).font(type_::body()).color(t.text).w(90.0))
            };
            page = page.child(
                row()
                    .key(format!("billing-row-{index}"))
                    .w_full()
                    .h(42.0)
                    .center_y()
                    .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                    .child(text(label).font(type_::body()).color(t.text).w(470.0))
                    .child(text(hours).font(type_::body()).color(t.text).w(120.0))
                    .child(el().w(120.0).center_y().child(rate_cell))
                    .child(text(amount_text).font(type_::body()).color(t.text).w(120.0)),
            );
        }
        let hours = format!("{:.2}", total_duration / 3600.0);
        let amount = if total_amount > 0.0 {
            format!("${total_amount:.2}")
        } else {
            "—".into()
        };
        page = page.child(table_row(
            "billing-total".into(),
            &[
                (crate::i18n::tr(&locale, "ui.billing.total"), 470.0, false),
                (&hours, 120.0, true),
                ("—", 120.0, true),
                (&amount, 120.0, true),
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
        let state = &mut s.pages.billing;
        if !state.hosts_initialized && !supported_hosts.is_empty() {
            state.selected_hosts = supported_hosts.clone();
            state.hosts_initialized = true;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        BillingData, BillingRow, State, apply_result, build_query, effective_rate, parse_rate,
        prepare_query_input,
    };
    use crate::model::Load;
    use rune::TextEdit;

    #[test]
    fn supported_hosts_initialize_after_core_data_arrives() {
        let mut app = crate::AppState::new("http://server".into());
        assert!(!super::ensure_hosts_initialized(&mut app));
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        assert!(super::ensure_hosts_initialized(&mut app));
        assert_eq!(app.pages.billing.selected_hosts, vec!["oracle-host"]);
        assert!(app.pages.billing.hosts_initialized);
    }

    #[test]
    fn controls_match_upstream_native_layout_and_icons() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.billing.hosts_initialized = true;
        app.pages.billing.selected_hosts = vec!["oracle-host".into()];
        app.route = crate::Route::Billing;
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut rune::Cx<crate::AppState>| crate::view(s, cx),
            (1280.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let elements = rt.elements();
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
                .any(|element| element.text.as_deref() == Some("Calculate Hours")),
            "the sync icon is vector chrome, not text pasted into the label"
        );
    }

    #[test]
    fn rates_are_nonnegative_and_invalid_input_falls_back_to_zero() {
        assert_eq!(parse_rate("12.5"), 12.5);
        assert_eq!(parse_rate("bad"), 0.0);
        assert_eq!(parse_rate("-5"), 0.0);
    }

    #[test]
    fn category_rate_override_wins_over_default() {
        let mut state = State::default();
        state
            .rate_overrides
            .insert("Work".into(), TextEdit::new("75"));
        assert_eq!(effective_rate(&state, "Work", 50.0), 75.0);
        assert_eq!(effective_rate(&state, "Other", 50.0), 50.0);
    }

    #[test]
    fn query_generation_preserves_host_pair_and_category_steps() {
        let query = build_query(
            &[(
                "aw-watcher-window_host".into(),
                "aw-watcher-afk_host".into(),
            )],
            "[]",
        );
        assert!(query.contains("events_0 = flood(query_bucket(\"aw-watcher-window_host\"));"));
        assert!(query.contains("not_afk_0 = flood(query_bucket(\"aw-watcher-afk_host\"));"));
        assert!(query.contains("events_0 = categorize(events_0, []);"));
        assert!(query.contains("RETURN = {\"events\": events, \"duration\": duration};"));
    }

    fn billing_app() -> crate::AppState {
        let mut app = crate::AppState::default();
        app.core = Load::Ready(crate::fixtures::core_fixture());
        app.pages.billing.selected_hosts = vec!["oracle-host".into()];
        app.pages.billing.hosts_initialized = true;
        app
    }

    fn billing_data() -> BillingData {
        BillingData {
            rows: vec![BillingRow {
                category: "Work".into(),
                depth: 0,
                duration: 3600.0,
            }],
            total_duration: 3600.0,
            period: "test period".into(),
        }
    }

    #[test]
    fn matching_answer_applies_rows_and_rate_override_entries() {
        let mut app = billing_app();
        let input = prepare_query_input(&app).unwrap();
        app.pages.billing.loading.replace(true);
        apply_result(&mut app, input.key, Ok(billing_data()));
        assert_eq!(app.pages.billing.rows.borrow().len(), 1);
        assert_eq!(*app.pages.billing.total_duration.borrow(), 3600.0);
        assert!(app.pages.billing.rate_overrides.contains_key("Work"));
        assert!(!*app.pages.billing.loading.borrow());
    }

    #[test]
    fn answer_for_changed_inputs_is_discarded() {
        let mut app = billing_app();
        let input = prepare_query_input(&app).unwrap();
        app.pages.billing.selected_hosts.clear();
        app.pages.billing.loading.replace(true);
        apply_result(&mut app, input.key, Ok(billing_data()));
        assert!(app.pages.billing.rows.borrow().is_empty());
        assert!(!app.pages.billing.rate_overrides.contains_key("Work"));
        assert!(!*app.pages.billing.loading.borrow());
    }
}
