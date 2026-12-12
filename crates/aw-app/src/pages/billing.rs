use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{Datelike, Local, Utc};
use rune::{Color, Cx, El, Latest, TextEdit, col, el, row, text};
use serde_json::json;

use crate::AppState;
use crate::model::event_seconds;
use crate::shell::{page_card, page_title};
use crate::theme::{AwTheme, rgb};

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{
    alert, billing_duration, download_button, help_text, input, input_fill, number_input,
    number_input_fill, save_text_file_localized, select_menu_fill_md, small_heading, sync_button,
    table_header, table_row,
};

#[derive(Clone)]
pub(crate) struct BillingRow {
    key: String,
    category: String,
    label: String,
    depth: usize,
    duration: f64,
}

pub(crate) struct BillingData {
    rows: Vec<BillingRow>,
    total_duration: f64,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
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
    period_range: RefCell<Option<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)>>,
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
            period_range: RefCell::new(None),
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
fn period_for_today(
    date_range: usize,
    today: chrono::NaiveDate,
    start_of_day: &str,
    start_of_week: &str,
) -> Option<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)> {
    let start_date = match date_range {
        1 => today - chrono::Duration::days(29),
        2 => crate::model::period_start_date(today, "week", start_of_week),
        3 => today - chrono::Duration::days(6),
        _ => today.with_day(1).unwrap_or(today),
    };
    let (hour, minute) = crate::model::parse_start_of_day(start_of_day);
    let start = crate::model::local_wall_datetime(start_date, hour, minute)?;
    let end = crate::model::local_wall_datetime(today + chrono::Duration::days(1), hour, minute)?;
    Some((start, end))
}

fn period(
    date_range: usize,
    settings: &serde_json::Value,
) -> Option<(chrono::DateTime<Utc>, chrono::DateTime<Utc>)> {
    let start_of_day = productivity_ui::start_of_day_setting(settings);
    let start_of_week = productivity_ui::start_of_week_setting(settings);
    let today = productivity_ui::today_with_offset(Local::now(), &start_of_day);
    period_for_today(date_range, today, &start_of_day, &start_of_week)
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
    let (start, end) =
        period(state.date_range, &core.settings).ok_or_else(|| "Invalid date range".to_string())?;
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

fn aggregate_billing_rows(events: &[Event]) -> Vec<BillingRow> {
    let mut totals: std::collections::HashMap<String, (String, String, usize, f64)> =
        std::collections::HashMap::new();
    for event in events {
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
        let key =
            serde_json::Value::Array(parts.iter().map(|part| json!(part)).collect()).to_string();
        let category = parts.join(" > ");
        let label = parts.last().cloned().unwrap_or_default();
        let depth = parts.len().saturating_sub(1);
        let entry = totals.entry(key).or_insert((category, label, depth, 0.0));
        entry.3 += event_seconds(event);
    }
    let mut rows = totals
        .into_iter()
        .map(|(key, (category, label, depth, duration))| BillingRow {
            key,
            category,
            label,
            depth,
            duration,
        })
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| crate::collation::upstream_locale_compare(&a.key, &b.key));
    rows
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
    let rows = aggregate_billing_rows(&events);
    let total_duration = result
        .get("duration")
        .and_then(|v| v.as_f64())
        .unwrap_or_else(|| rows.iter().map(|r| r.duration).sum());
    Ok(BillingData {
        rows,
        total_duration,
        start: input.start,
        end: input.end,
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
                    .map(|row| row.key.clone())
                    .collect::<Vec<_>>();
                *state.rows.borrow_mut() = data.rows;
                *state.total_duration.borrow_mut() = data.total_duration;
                *state.period_range.borrow_mut() = Some((data.start, data.end));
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

fn billing_period_label(start: chrono::NaiveDate, end: chrono::NaiveDate, locale: &str) -> String {
    let start_month =
        crate::pages::event_editor_datetime::localized_short_month_name(start, locale);
    let end_month = crate::pages::event_editor_datetime::localized_short_month_name(end, locale);
    format!(
        "{} {} – {} {}, {}",
        start_month,
        start.day(),
        end_month,
        end.day(),
        end.year()
    )
}

fn neutralize_csv_formula(value: &str) -> String {
    if value
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .starts_with(['=', '+', '-', '@'])
    {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

fn billing_export_filename(start: chrono::DateTime<Utc>) -> String {
    format!(
        "billable-hours-{}.csv",
        start.with_timezone(&Local).format("%Y-%m")
    )
}

fn billing_csv(
    rows: &[BillingRow],
    total_duration: f64,
    total_amount: f64,
    rate_for: impl Fn(&BillingRow) -> f64,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
    generated: chrono::DateTime<Local>,
) -> String {
    let mut csv = format!(
        "# Billable Hours Export
# Period: {} to {}
# Generated: {}
",
        start.with_timezone(&Local).format("%Y-%m-%d"),
        end.with_timezone(&Local).format("%Y-%m-%d"),
        generated.format("%Y-%m-%d %H:%M")
    );
    let mut lines = vec!["Category,Hours,Rate ($/h),Amount ($)".to_string()];
    for row in rows {
        let rate = rate_for(row);
        let amount = row.duration / 3600.0 * rate;
        lines.push(
            [
                format!(
                    "\"{}\"",
                    neutralize_csv_formula(&row.category).replace('"', "\"\"")
                ),
                format!("{:.2}", row.duration / 3600.0),
                if rate > 0.0 {
                    format!("{rate:.2}")
                } else {
                    String::new()
                },
                if amount > 0.0 {
                    format!("{amount:.2}")
                } else {
                    String::new()
                },
            ]
            .join(","),
        );
    }
    lines.push(String::new());
    lines.push(
        [
            "\"TOTAL\"".into(),
            format!("{:.2}", total_duration / 3600.0),
            String::new(),
            if total_amount > 0.0 {
                format!("{total_amount:.2}")
            } else {
                String::new()
            },
        ]
        .join(","),
    );
    csv.push_str(&lines.join("\n"));
    csv
}

fn parse_rate(text: &str) -> f64 {
    text.trim().parse::<f64>().unwrap_or(f64::NAN)
}

fn effective_rate(state: &State, category: &str, default_rate: f64) -> f64 {
    // Upstream falls back through `defaultRate || 0`: unlike row overrides,
    // an unparsable/blank default is zero rather than NaN.
    let fallback = if default_rate.is_nan() {
        0.0
    } else {
        default_rate
    };
    let Some(edit) = state.rate_overrides.get(category) else {
        return fallback;
    };
    if edit.text.is_empty() {
        fallback
    } else {
        parse_rate(&edit.text)
    }
}

fn total_amount(rows: &[BillingRow], state: &State, default_rate: f64) -> f64 {
    rows.iter()
        .map(|row| row.duration / 3600.0 * effective_rate(state, &row.key, default_rate))
        .sum::<f64>()
}

fn format_amount(amount: f64) -> String {
    if amount == 0.0 || amount.is_nan() {
        "—".into()
    } else {
        format!("${amount:.2}")
    }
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
    let period_label = state
        .period_range
        .borrow()
        .map(|(start, end)| {
            billing_period_label(
                start.with_timezone(&Local).date_naive(),
                end.with_timezone(&Local).date_naive(),
                &locale,
            )
        })
        .unwrap_or_default();
    let rate = parse_rate(&state.default_rate.text);
    let total_amount = total_amount(&rows, state, rate);
    let (export_start, export_end) = state
        .period_range
        .borrow()
        .unwrap_or_else(|| (Utc::now(), Utc::now()));
    let export_csv = billing_csv(
        &rows,
        total_duration,
        total_amount,
        |row| effective_rate(state, &row.key, rate),
        export_start,
        export_end,
        Local::now(),
    );
    let export_filename = billing_export_filename(export_start);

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
                                    number_input_fill(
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
                            &export_filename,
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
            billing_duration(&locale, total_duration)
        );
        if rate > 0.0 {
            summary.push_str(&format!(
                " · {}: {}",
                crate::i18n::tr(&locale, "ui.billing.estimatedTotal"),
                format_amount(total_amount)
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
            let label = row_data.label.clone();
            let hours = format!("{:.2}", row_data.duration / 3600.0);
            let row_rate = effective_rate(state, &row_data.key, rate);
            let rate_text = if row_rate > 0.0 {
                format!("{row_rate:.2}")
            } else {
                "0.00".into()
            };
            let amount = row_data.duration / 3600.0 * row_rate;
            let amount_text = format_amount(amount);
            let category_key = row_data.key.clone();
            let input_key = format!("billing-row-rate-{index}");
            let placeholder = if rate > 0.0 {
                rate.to_string()
            } else {
                "0.00".into()
            };
            let rate_cell: El = if let Some(edit) = state.rate_overrides.get(&row_data.key) {
                number_input(
                    input_key,
                    edit,
                    placeholder,
                    90.0,
                    t,
                    move |s: &mut AppState| {
                        s.pages
                            .billing
                            .rate_overrides
                            .entry(category_key.clone())
                            .or_insert_with(|| TextEdit::new(""))
                    },
                )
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
                    .child(
                        row()
                            .w(470.0)
                            .center_y()
                            .gap(4.0)
                            .child(
                                el().h(18.0)
                                    .px(5.0)
                                    .center()
                                    .radius(4.0)
                                    .fill(rgb(108, 117, 125))
                                    .child(
                                        text(if row_data.depth > 0 { "↳ " } else { "" })
                                            .font(type_::label())
                                            .color(Color::WHITE),
                                    ),
                            )
                            .child(text(label).font(type_::body()).color(t.text)),
                    )
                    .child(text(hours).font(type_::body()).color(t.text).w(120.0))
                    .child(el().w(120.0).center_y().child(rate_cell))
                    .child(text(amount_text).font(type_::body()).color(t.text).w(120.0)),
            );
        }
        let hours = format!("{:.2}", total_duration / 3600.0);
        let amount = format_amount(total_amount);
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
    use chrono::{TimeZone, Utc};
    use rune::TextEdit;

    #[test]
    fn number_text_shaping_keeps_numeric_partials_and_drops_invalid_characters() {
        use crate::number_input::shape_number_text;
        assert_eq!(shape_number_text("abc"), "");
        assert_eq!(shape_number_text("12x-"), "12");
        assert_eq!(shape_number_text("-.5"), "-.5");
        assert_eq!(shape_number_text("1e-"), "1e-");
        assert_eq!(shape_number_text("1e+2"), "1e+2");
        assert_eq!(shape_number_text("--1"), "-1");
        assert_eq!(shape_number_text("1.2.3"), "1.23");
        assert_eq!(shape_number_text("e12"), "12");
    }

    #[test]
    fn query_categories_use_active_sets_and_upstream_rule_cleanup() {
        let settings = serde_json::json!({
            "active_set_ids": ["primary"],
            "category_sets": [{"id":"primary","categories":[
                {"name":["Work"],"rule":{"type":"regex","regex":"Primary","select_keys":["app"]}},
                {"name":["Blank"],"rule":{"type":"regex","regex":""}},
                {"name":["Skip"],"rule":{"type":null}}
            ]}],
            "classes": []
        });
        assert_eq!(
            super::classes_for_query(&settings),
            serde_json::json!([
                [["Work"],{"type":"regex","regex":"Primary","select_keys":["app"]}],
                [["Blank"],{"type":"none"}]
            ])
        );
    }

    #[test]
    fn billing_period_uses_offset_today_and_configured_week_start() {
        use chrono::{NaiveDate, TimeZone};
        let settings = serde_json::json!({"startOfDay":"04:30","startOfWeek":"Sunday"});
        let start_of_day = super::productivity_ui::start_of_day_setting(&settings);
        let week_start = super::productivity_ui::start_of_week_setting(&settings);
        let today = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let (start, end) = super::period_for_today(2, today, &start_of_day, &week_start).unwrap();
        assert_eq!(
            start
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-12-06 04:30"
        );
        assert_eq!(
            end.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-12-10 04:30"
        );

        let before_boundary = chrono::Local
            .with_ymd_and_hms(2026, 12, 9, 4, 29, 0)
            .single()
            .unwrap();
        assert_eq!(
            super::productivity_ui::today_with_offset(before_boundary, &start_of_day),
            NaiveDate::from_ymd_opt(2026, 12, 8).unwrap()
        );
    }

    #[test]
    fn blank_default_rate_falls_back_to_zero_without_poisoning_explicit_rows() {
        let mut state = super::State::default();
        state
            .rate_overrides
            .insert("Work".into(), rune::TextEdit::new("5"));
        let rows = vec![
            super::BillingRow {
                key: "Work".into(),
                category: "Work".into(),
                label: "Work".into(),
                depth: 0,
                duration: 3600.0,
            },
            super::BillingRow {
                key: "Other".into(),
                category: "Other".into(),
                label: "Other".into(),
                depth: 0,
                duration: 3600.0,
            },
        ];
        assert_eq!(super::total_amount(&rows, &state, f64::NAN), 5.0);
    }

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
    fn billing_rows_use_json_keys_and_leaf_category_labels() {
        let events = serde_json::json!([
            {"timestamp":"2026-12-01T04:30:00Z","duration":60.0,"data":{"$category":["A > B"]}},
            {"timestamp":"2026-12-01T04:31:00Z","duration":30.0,"data":{"$category":["A","B"]}}
        ]);
        let events: Vec<aw_models::Event> = serde_json::from_value(events).unwrap();
        let rows = super::aggregate_billing_rows(&events);
        assert_eq!(
            rows.len(),
            2,
            "joined display labels must not collapse distinct paths"
        );
        let flat = rows
            .iter()
            .find(|row| row.key == serde_json::json!(["A > B"]).to_string())
            .unwrap();
        assert_eq!(flat.label, "A > B");
        assert_eq!(flat.depth, 0);
        let nested = rows
            .iter()
            .find(|row| row.key == serde_json::json!(["A", "B"]).to_string())
            .unwrap();
        assert_eq!(nested.label, "B");
        assert_eq!(nested.depth, 1);
        assert_eq!(nested.duration, 30.0);
    }

    #[test]
    fn billing_csv_matches_upstream_shape_and_formula_neutralization() {
        let rows = vec![
            BillingRow {
                key: serde_json::json!(["=evil"]).to_string(),
                category: "=evil".into(),
                label: "=evil".into(),
                depth: 0,
                duration: 3600.0,
            },
            BillingRow {
                key: serde_json::json!(["Work"]).to_string(),
                category: "Work".into(),
                label: "Work".into(),
                depth: 0,
                duration: 3600.0,
            },
        ];
        let start = chrono::Local
            .with_ymd_and_hms(2026, 12, 1, 4, 30, 0)
            .single()
            .unwrap()
            .with_timezone(&chrono::Utc);
        let end = chrono::Local
            .with_ymd_and_hms(2026, 12, 10, 4, 30, 0)
            .single()
            .unwrap()
            .with_timezone(&chrono::Utc);
        let generated = chrono::Local
            .with_ymd_and_hms(2026, 12, 9, 13, 45, 0)
            .single()
            .unwrap();
        let csv = super::billing_csv(
            &rows,
            7200.0,
            50.0,
            |row| if row.label == "Work" { 50.0 } else { 0.0 },
            start,
            end,
            generated,
        );
        assert_eq!(
            csv,
            concat!(
                "# Billable Hours Export\n",
                "# Period: 2026-12-01 to 2026-12-10\n",
                "# Generated: 2026-12-09 13:45\n",
                "Category,Hours,Rate ($/h),Amount ($)\n",
                "\"'=evil\",1.00,,\n",
                "\"Work\",1.00,50.00,50.00\n",
                "\n",
                "\"TOTAL\",2.00,,50.00"
            )
        );
        assert_eq!(
            super::billing_export_filename(start),
            "billable-hours-2026-12.csv"
        );
    }

    #[test]
    fn period_label_uses_localized_month_names_in_moment_token_order() {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let end = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        assert_eq!(
            super::billing_period_label(start, end, "en"),
            "Dec 1 – Dec 10, 2026"
        );
        assert_eq!(
            super::billing_period_label(start, end, "fr"),
            "déc. 1 – déc. 10, 2026"
        );
    }

    #[test]
    fn billing_duration_is_hours_and_minutes_even_when_zero() {
        assert_eq!(super::productivity_ui::billing_duration("en", 0.0), "0h 0m");
        assert_eq!(
            super::productivity_ui::billing_duration("en", 3661.0),
            "1h 1m"
        );
    }

    #[test]
    fn category_rows_render_leaf_label_with_upstream_badge() {
        let mut app = billing_app();
        app.pages.billing.rows.replace(vec![BillingRow {
            key: serde_json::json!(["A", "B"]).to_string(),
            category: "A > B".into(),
            label: "B".into(),
            depth: 1,
            duration: 3600.0,
        }]);
        app.pages.billing.default_rate = TextEdit::new("10");
        app.pages.billing.rate_overrides.insert(
            serde_json::json!(["A", "B"]).to_string(),
            TextEdit::new("20"),
        );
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
        let texts = elements
            .iter()
            .filter_map(|element| element.text.as_deref())
            .collect::<Vec<_>>();
        assert!(
            texts.contains(&"↳ "),
            "nested rows get upstream's badge arrow"
        );
        assert!(texts.contains(&"B"), "row label is the leaf category");
        assert!(
            !texts.contains(&"A > B"),
            "row label is not the joined category path: {texts:?}"
        );
        assert!(
            texts.contains(&"$20.00"),
            "the JSON category key rate override drives the row amount: {texts:?}"
        );
    }

    #[test]
    fn billing_rate_input_rejects_nonnumeric_characters_like_browser_number_input() {
        let mut app = billing_app();
        app.route = crate::Route::Billing;
        app.pages.billing.default_rate = TextEdit::new("12");
        app.pages.billing.default_rate.focused = true;
        app.pages.billing.default_rate.set_caret(2);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut rune::Cx<crate::AppState>| crate::view(s, cx),
            (1280.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        for ch in ["x", ".", "5", "e", "-", "2"] {
            rt.key(rune::KeyEvent {
                key: rune::Key::Text(ch.into()),
                mods: rune::Mods::default(),
            });
            rt.frame(0.0);
        }
        assert_eq!(rt.state.pages.billing.default_rate.text, "12.5e-2");
    }

    #[test]
    fn numeric_rates_preserve_sign_and_invalid_input_is_nan() {
        assert_eq!(parse_rate("12.5"), 12.5);
        assert!(parse_rate("bad").is_nan());
        assert_eq!(parse_rate("-5"), -5.0);
    }

    #[test]
    fn explicit_nonpositive_category_rate_wins_like_upstream() {
        let mut state = State::default();
        state.rate_overrides.insert("k".into(), TextEdit::new("0"));
        assert_eq!(effective_rate(&state, "k", 50.0), 0.0);
        state.rate_overrides.insert("k".into(), TextEdit::new("-2"));
        assert_eq!(effective_rate(&state, "k", 50.0), -2.0);
        state.rate_overrides.insert("k".into(), TextEdit::new(""));
        assert_eq!(effective_rate(&state, "k", 50.0), 50.0);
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
                key: serde_json::json!(["Work"]).to_string(),
                category: "Work".into(),
                label: "Work".into(),
                depth: 0,
                duration: 3600.0,
            }],
            total_duration: 3600.0,
            start: Utc::now(),
            end: Utc::now(),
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
        assert!(
            app.pages
                .billing
                .rate_overrides
                .contains_key(&serde_json::json!(["Work"]).to_string())
        );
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
