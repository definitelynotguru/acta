use crate::theme::awtype as type_;
use chrono::Local;
use rune::tok::TextStyle;
use rune::{Cx, El, Latest, ScrollSpec, TextEdit, Tx, col, el, hairline, row, text, text_input};
use rune_kit::{
    ControlSize, DateField, DateFieldState, Kit, Select, SelectAppearance, SelectOption,
    SelectState, Spinner,
};
use serde_json::{Value, json};

use crate::AppState;
use crate::canonical_queries::{
    BaseQueryParams, CanonicalQueryParams, DesktopQueryParams, browser_search_query,
    canonical_events,
};
use crate::pages::query::controls::{
    AW_ANGLE_DOUBLE_DOWN, AW_ANGLE_DOUBLE_UP, AW_CALENDAR, AW_CLOCK, AW_SEARCH, AW_TAGS,
    ButtonKind, SelectableTimelineTarget, SelectableTimelineViewport, alert, checkbox,
    field_box_fill, form_label, icon_chip, interactive_selectable_timeline_chart,
    large_icon_button, localized_summary_chart, small_button, small_secondary_button,
};
use crate::pages::query::{
    date_value, event_friendly_duration, friendly_event_time, naive_date, parse_date_field,
    query_color_from_string, querystr_to_array, render_event_data_value, search_timeline_title,
    search_timeline_tooltip, selectable_timeline_events, summary_event_color,
    summary_event_data_text,
};
use crate::shell::{page_card, page_title, section_title};
use crate::ui;
use crate::theme::AwTheme;

pub struct State {
    pub pattern: TextEdit,
    pub events: Option<Vec<Value>>,
    pub browser_events: Option<Vec<Value>>,
    pub searching: bool,
    pub error: String,
    pub show_options: bool,
    pub hostname: String,
    pub host_select_state: SelectState,
    pub startdate: DateFieldState,
    pub enddate: DateFieldState,
    pub filter_afk: bool,
    pub vis_method: String,
    pub vis_select_state: SelectState,
    pub selectable_timeline: SelectableTimelineViewport,
    pub summary_key: TextEdit,
    pub event_list_expanded: bool,
    pub event_list_limit: usize,
    pub search_loader: Latest<(Vec<Value>, Vec<Value>, String)>,
}

impl Default for State {
    fn default() -> Self {
        let today = Local::now().date_naive();
        Self {
            pattern: TextEdit::new(""),
            events: None,
            browser_events: None,
            searching: false,
            error: String::new(),
            show_options: false,
            hostname: String::new(),
            host_select_state: SelectState::default(),
            startdate: DateFieldState::new(date_value(today - chrono::Duration::days(1))),
            enddate: DateFieldState::new(date_value(today + chrono::Duration::days(1))),
            filter_afk: true,
            vis_method: "eventlist".into(),
            vis_select_state: SelectState::default(),
            selectable_timeline: SelectableTimelineViewport::default(),
            summary_key: TextEdit::new("title"),
            event_list_expanded: false,
            event_list_limit: 100,
            search_loader: Latest::default(),
        }
    }
}

fn canonical_window_search_query(
    bid_window: &str,
    bid_afk: &str,
    filter_afk: bool,
    pattern: &str,
) -> String {
    let params = DesktopQueryParams {
        bid_window: bid_window.into(),
        bid_afk: bid_afk.into(),
        filter_afk,
        always_active_pattern: None,
        base: BaseQueryParams {
            categories: Some(vec![(
                vec!["searched".into()],
                json!({"type": "regex", "regex": pattern, "ignore_case": true}),
            )]),
            filter_categories: vec![vec!["searched".into()]],
            bid_browsers_omitted: true,
            ..BaseQueryParams::default()
        },
    };
    format!(
        "{}; RETURN = events;",
        canonical_events(CanonicalQueryParams::Desktop(&params))
    )
}

fn sort_desc_timestamp(events: &mut [Value]) {
    events.sort_by(|a, b| {
        let at = a.get("timestamp").and_then(Value::as_str).unwrap_or("");
        let bt = b.get("timestamp").and_then(Value::as_str).unwrap_or("");
        bt.cmp(at)
    });
}

fn strip_search_category(mut events: Vec<Value>) -> Vec<Value> {
    for event in &mut events {
        if let Some(data) = event.get_mut("data").and_then(Value::as_object_mut) {
            data.remove("$category");
        }
    }
    events
}

fn dedup_browser_events(events: Vec<Value>) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    events
        .into_iter()
        .filter(|event| {
            // lodash `uniqBy(e => e.id)` deliberately collapses all events whose
            // id is missing into one entry; there is no timestamp fallback.
            // Serialize rather than `to_string` so JavaScript-distinct values
            // such as numeric 1 and string "1" remain distinct.
            let key = event
                .get("id")
                .and_then(|id| serde_json::to_string(id).ok())
                .unwrap_or_default();
            seen.insert(key)
        })
        .collect()
}

pub fn execute_search(s: &mut AppState) {
    s.pages.search.searching = true;
    s.pages.search.error.clear();
    let pattern = s.pages.search.pattern.text.clone();
    let default_host = s
        .core_ready()
        .and_then(|core| {
            ordered_hostnames(core)
                .into_iter()
                .next()
                .or_else(|| Some(core.hostname.clone()))
        })
        .unwrap_or_default();
    if s.pages.search.hostname.is_empty() {
        s.pages.search.hostname = default_host.clone();
    }
    let hostname = if s.pages.search.hostname.is_empty() {
        default_host
    } else {
        s.pages.search.hostname.clone()
    };
    let locale = crate::effective_locale(s);
    let start = parse_date_field(s.pages.search.startdate.value(), &locale);
    let stop = parse_date_field(s.pages.search.enddate.value(), &locale);
    let (start, stop) = match (start, stop) {
        (Ok(start), Ok(stop)) => (start, stop),
        (Err(err), _) | (_, Err(err)) => {
            s.pages.search.search_loader.cancel();
            s.pages.search.error = err;
            s.pages.search.searching = false;
            return;
        }
    };
    let fallback_buckets = s
        .core_ready()
        .map(|core| core.buckets.clone())
        .unwrap_or_default();
    let filter_afk = s.pages.search.filter_afk;
    let window_error = crate::i18n::tr(&locale, "extraViews.search.windowError");
    let browser_error = crate::i18n::tr(&locale, "extraViews.search.browserError");
    // Upstream leaves the previous result set visible while a replacement
    // search is in flight; a completed search then replaces both families,
    // even when one side partially failed.
    s.pages.search.search_loader.request(
        (
            s.server_url.clone(),
            hostname,
            pattern,
            filter_afk,
            start,
            stop,
            fallback_buckets,
            window_error,
            browser_error,
        ),
        |(
            server_url,
            hostname,
            pattern,
            filter_afk,
            start,
            stop,
            fallback_buckets,
            window_error,
            browser_error,
        )| {
            let periods = vec![(start, stop)];
            let buckets = crate::api::client_for(&server_url)
                .and_then(|client| client.get_buckets().map_err(|err| err.to_string()))
                .unwrap_or(fallback_buckets);
            let bid_window = crate::model::buckets_window(&buckets, &hostname)
                .into_iter()
                .next()
                .unwrap_or_else(|| format!("aw-watcher-window_{hostname}"));
            let bid_afk = crate::model::buckets_afk(&buckets, &hostname)
                .into_iter()
                .next()
                .unwrap_or_else(|| format!("aw-watcher-afk_{hostname}"));
            let browser_buckets = crate::model::buckets_browser(&buckets, &hostname);

            let window_query =
                canonical_window_search_query(&bid_window, &bid_afk, filter_afk, &pattern);
            let window_query = querystr_to_array(&window_query).join("\n");
            // Search.vue starts the window and browser canonical requests with
            // Promise.all. Run them concurrently instead of making browser
            // results wait for a slow window query.
            let window_worker = {
                let server_url = server_url.clone();
                let window_query = window_query.clone();
                let periods = periods.clone();
                let window_error = window_error.clone();
                std::thread::spawn(move || {
                    let mut errors = Vec::new();
                    let result = match crate::api::query(&server_url, &window_query, periods) {
                        Ok(mut result) => result
                            .first_mut()
                            .and_then(Value::as_array_mut)
                            .map(|events| strip_search_category(std::mem::take(events)))
                            .unwrap_or_default(),
                        Err(err) => {
                            errors.push(crate::i18n::interpolate(
                                window_error,
                                &[("error", err.as_str())],
                            ));
                            Vec::new()
                        }
                    };
                    (result, errors)
                })
            };
            let browser_query = browser_search_query(&browser_buckets, &pattern).join("\n");
            let browser_result = if browser_query.is_empty() {
                (Vec::new(), Vec::new())
            } else {
                match crate::api::query(&server_url, &browser_query, periods) {
                    Ok(mut result) => (
                        result
                            .first_mut()
                            .and_then(Value::as_array_mut)
                            .map(|events| dedup_browser_events(std::mem::take(events)))
                            .unwrap_or_default(),
                        Vec::new(),
                    ),
                    Err(err) => (
                        Vec::new(),
                        vec![crate::i18n::interpolate(
                            browser_error,
                            &[("error", err.as_str())],
                        )],
                    ),
                }
            };
            let (window_result, window_errors) = window_worker
                .join()
                .unwrap_or_else(|_| (Vec::new(), Vec::new()));
            let mut errors = window_errors;
            let (mut browser_result, browser_errors) = browser_result;
            errors.extend(browser_errors);
            let mut window_result = window_result;
            sort_desc_timestamp(&mut window_result);
            sort_desc_timestamp(&mut browser_result);
            (window_result, browser_result, errors.join("; "))
        },
    );
}

fn event_timestamp(value: &Value) -> &str {
    value.get("timestamp").and_then(Value::as_str).unwrap_or("")
}

/// Browser rows use upstream `shortdate` + `shorttime` (`YYYY-MM-DD HH:mm`).
fn event_short_datetime(value: &Value, locale: &str) -> String {
    let timestamp = event_timestamp(value);
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| {
            let invalid = crate::i18n::tr(locale, "extraViews.search.invalidDate");
            format!("{invalid} {invalid}")
        })
}

fn event_duration(value: &Value, locale: &str) -> String {
    crate::pages::buckets::util::friendly_duration(
        value.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
        locale,
    )
}

fn timeline_events_view(events: &[Value], state: &State, locale: &str, t: AwTheme) -> El {
    let mut parsed = selectable_timeline_events(events)
        .into_iter()
        .filter_map(|event| {
            let timestamp = event.get("timestamp").and_then(Value::as_str)?;
            let start = chrono::DateTime::parse_from_rfc3339(timestamp)
                .ok()?
                .timestamp_millis() as f64
                / 1000.0;
            let duration = event.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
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
    let start_label = chrono::DateTime::<chrono::Utc>::from_timestamp(view_start as i64, 0)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_default();
    let end_label = chrono::DateTime::<chrono::Utc>::from_timestamp(view_end as i64, 0)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_default();
    col().w_full().h(300.0).scroll(ScrollSpec::default()).child(
        interactive_selectable_timeline_chart(
            "search-timeline-chart",
            start_label,
            end_label,
            entries,
            fit_start,
            fit_end,
            state.selectable_timeline,
            crate::i18n::tr(locale, "visualizations.noData"),
            SelectableTimelineTarget::Search,
            t,
        ),
    )
}

fn summary_events_view(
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
                .and_then(|d| d.get(&key))
                .map(summary_event_data_text)
                .unwrap_or_default();
            let color = summary_event_color(event, &key, settings);
            (
                label,
                event.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
                color,
            )
        })
        .collect::<Vec<_>>();
    let input = field_box_fill(
        "search-summary-key-box",
        38.0,
        t,
        text_input(&state.summary_key, type_::body())
            .key("search-summary-key")
            .label(crate::i18n::tr(locale, "ui.eventView.dataKey"))
            .placeholder(
                crate::i18n::tr(locale, "ui.eventView.dataKey"),
                t.text_muted,
            )
            .single_line()
            .color(t.text)
            .on_edit(|s: &mut AppState| &mut s.pages.search.summary_key),
    );
    col()
        .w_full()
        .gap(8.0)
        .child(input)
        .child(localized_summary_chart(
            "search-summary-chart",
            entries,
            crate::i18n::tr(locale, "visualizations.noData"),
            locale,
            t,
        ))
}

fn raw_events_view(events: &[Value], t: AwTheme) -> El {
    // Bootstrap's plain `<pre>`: monospace, vertically expanding, no bordered
    // scroll pane. Long lines overflow just as they do upstream.
    col().w_full().pb(16.0).child(
        text(serde_json::to_string_pretty(events).unwrap_or_else(|_| "[]".into()))
            .font(type_::mono_caption())
            .color(t.text),
    )
}

fn selectable_window_events(
    events: &[Value],
    state: &State,
    settings: Option<&Value>,
    locale: &str,
    t: AwTheme,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let options = vec![
        SelectOption::new(
            "eventlist",
            crate::i18n::tr(locale, "ui.eventView.eventList"),
        ),
        SelectOption::new("timeline", crate::i18n::tr(locale, "ui.eventView.timeline")),
        SelectOption::new("summary", crate::i18n::tr(locale, "ui.eventView.summary")),
        SelectOption::new("raw", crate::i18n::tr(locale, "ui.eventView.rawJson")),
    ];
    let select = Select::options("search-vis-select", options)
        .current(Some(state.vis_method.as_str()))
        .label("Visualization")
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::ExtraLarge)
        .fill()
        .open_state(&state.vis_select_state, |s: &mut AppState| {
            &mut s.pages.search.vis_select_state
        })
        .on_choose(|s: &mut AppState, id, _tx| s.pages.search.vis_method = id.to_string())
        .build(kit, overlays);
    let body = match state.vis_method.as_str() {
        "timeline" => timeline_events_view(events, state, locale, t),
        "summary" => summary_events_view(events, state, settings, locale, t),
        "raw" => raw_events_view(events, t),
        _ => window_events_view(events, state, locale, t),
    };
    col().w_full().gap(10.0).child(select).child(body)
}

fn window_events_view(events: &[Value], state: &State, locale: &str, t: AwTheme) -> El {
    let total = events.len();
    let shown = total.min(state.event_list_limit);
    let mut rows = col().role("list").w_full();
    for (index, event) in events.iter().take(shown).enumerate() {
        let mut row_el = row()
            .key(format!("search-window-event-{index}"))
            .role("listitem")
            .w_full()
            .flex_wrap()
            .gap(14.0)
            .px(4.0)
            .py(7.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
            .child(
                icon_chip(&AW_CALENDAR, friendly_event_time(event_timestamp(event)), t)
                    .help(event_timestamp(event)),
            )
            .child(icon_chip(
                &AW_CLOCK,
                event_friendly_duration(event, locale),
                t,
            ));
        if let Some(data) = event.get("data").and_then(Value::as_object) {
            for (key, value) in crate::json_order::upstream_json_entries(data) {
                let rendered = render_event_data_value(value);
                row_el = row_el.child(icon_chip(&AW_TAGS, format!("{key}: {rendered}"), t));
            }
        }
        rows = rows.child(row_el);
    }
    // Upstream's collapsed list is 25em high; expanding it removes the fixed
    // height and lets the page, not the list viewport, scroll.
    let mut body = col().w_full();
    if state.event_list_expanded {
        body = body.child(col().w_full().scroll_x().child(rows));
    } else {
        body = body.child(col().w_full().h(400.0).scroll_xy().child(rows));
    }
    if total > shown {
        let count = (total - shown).min(100).to_string();
        let show_more = crate::i18n::interpolate(
            crate::i18n::tr(locale, "ui.eventList.showMore"),
            &[("count", &count)],
        );
        body = body.child(row().center().child(small_button(
            "search-show-more",
            show_more,
            t,
            |s, _| s.pages.search.event_list_limit += 100,
        )));
    }
    col()
        .w_full()
        .mt(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(
            row()
                .w_full()
                .py(10.0)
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
                    .color(t.quiet),
                )
                .child(rune::spacer())
                .child(small_secondary_button(
                    "search-expand-events",
                    crate::i18n::tr(
                        locale,
                        if state.event_list_expanded {
                            "ui.eventList.condense"
                        } else {
                            "ui.eventList.expand"
                        },
                    ),
                    t,
                    |s, _| s.pages.search.event_list_expanded = !s.pages.search.event_list_expanded,
                )),
        )
        .child(body)
}

fn browser_events_view(events: &[Value], locale: &str, t: AwTheme) -> El {
    let mut table = col()
        .role("table")
        .label(crate::i18n::tr(locale, "extraViews.search.browserEvents"))
        .w_full();
    table = table.child(
        row()
            .role("row")
            .w_full()
            .py(6.0)
            .px(4.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .child(
                text(crate::i18n::tr(locale, "extraViews.search.timestamp"))
                    .font(type_::label())
                    .color(t.quiet)
                    .role("columnheader")
                    .w(150.0),
            )
            .child(
                text(crate::i18n::tr(locale, "extraViews.search.duration"))
                    .font(type_::label())
                    .color(t.quiet)
                    .role("columnheader")
                    .w(72.0),
            )
            .child(
                text("URL")
                    .font(type_::label())
                    .color(t.quiet)
                    .role("columnheader")
                    .w(430.0),
            )
            .child(
                text(crate::i18n::tr(locale, "extraViews.search.title"))
                    .font(type_::label())
                    .color(t.quiet)
                    .role("columnheader"),
            ),
    );
    for (index, event) in events.iter().enumerate() {
        let url = event
            .get("data")
            .and_then(|d| d.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title = event
            .get("data")
            .and_then(|d| d.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        table = table.child(
            row()
                .key(format!("search-browser-{index}"))
                .role("row")
                .w_full()
                .py(5.0)
                .px(4.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .hover_fill(t.surface_muted)
                .child(
                    text(event_short_datetime(event, locale))
                        .font(type_::label())
                        .color(t.text_muted)
                        .role("cell")
                        .w(150.0),
                )
                .child(
                    text(event_duration(event, locale))
                        .font(type_::figure_small())
                        .color(t.text)
                        .role("cell")
                        .w(72.0),
                )
                .child(
                    text(url.clone())
                        .font(type_::body())
                        .color(t.primary)
                        .w(430.0)
                        .cursor(rune::Cursor::Pointer)
                        .role("link")
                        .label(url.clone())
                        .focusable(true)
                        .press_on_return()
                        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                            let _ = tx.open_url(&url);
                        }),
                )
                .child(text(title).font(type_::body()).color(t.text).role("cell")),
        );
    }
    table
}

/// Host ordering used by upstream `QueryOptions`: the server's own host first,
/// then hosts with usable window/AFK buckets, then most-recently-updated hosts.
/// `unknown` is kept only as a fallback pseudo-host and moved behind real hosts.
pub fn ordered_hostnames(core: &crate::model::CoreData) -> Vec<String> {
    // Use the shared upstream host ordering seam, then apply
    // `preferKnownHostnames`: known hosts first, with `unknown` retained only
    // behind them (or alone when no known host exists).
    let ordered = crate::model::sorted_hosts(&core.buckets, &core.hostname);
    let known = ordered
        .iter()
        .filter(|host| host.as_str() != "unknown")
        .cloned()
        .collect::<Vec<_>>();
    if known.is_empty() {
        ordered
    } else {
        known
            .into_iter()
            .chain(
                ordered
                    .into_iter()
                    .filter(|host| host.as_str() == "unknown"),
            )
            .collect()
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    // Browser date inputs follow the host browser/system locale rather than the
    // user-selected ActivityWatch interface language.
    let browser_locale = cx.locale().unwrap_or("").to_string();
    let locale = crate::effective_locale(s);
    let state = &s.pages.search;
    let mut hosts = s.core_ready().map(ordered_hostnames).unwrap_or_default();
    if hosts.is_empty() {
        if let Some(core) = s.core_ready() {
            hosts.push(core.hostname.clone());
        }
    }
    let hostname = if state.hostname.is_empty() {
        hosts.first().cloned().unwrap_or_else(|| "unknown".into())
    } else {
        state.hostname.clone()
    };
    if hosts.is_empty() {
        hosts.push(hostname.clone());
    }
    let host_options = hosts
        .iter()
        .map(|host| SelectOption::new(host.clone(), host.clone()))
        .collect::<Vec<_>>();
    let kit = crate::theme::control_kit();
    let mut overlays = Vec::new();
    let host_select = Select::options("search-host-select", host_options)
        .current(Some(hostname.as_str()))
        .label(crate::i18n::tr(&locale, "ui.queryOptions.hostname"))
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::ExtraLarge)
        .width(330.0)
        .open_state(&state.host_select_state, |s: &mut AppState| {
            &mut s.pages.search.host_select_state
        })
        .on_choose(|s: &mut AppState, id, _tx| {
            s.pages.search.hostname = id.to_string();
        })
        .build(&kit, &mut overlays);

    let mut root = page_card("page-search", t)
        .gap(0.0)
        .child(ui::page_header(
            crate::i18n::tr(&locale, "search.title"),
            Some(format!(
                "{}: {hostname}",
                crate::i18n::tr(&locale, "ui.search.hostname")
            )),
            el(),
            t,
        ));
    if !state.error.is_empty() {
        root = root.child(alert(state.error.clone(), t).mt(12.0));
    }
    root = root.child(
        row()
            .w_full()
            .center_y()
            .mt(14.0)
            .gap(8.0)
            .child(
                text_input(&state.pattern, TextStyle::new(16.0, 400.0).lh(24.0))
                    .key("search-pattern")
                    .label(crate::i18n::tr(&locale, "ui.search.regexPlaceholder"))
                    .placeholder(
                        crate::i18n::tr(&locale, "ui.search.regexPlaceholder"),
                        t.text_muted,
                    )
                    .single_line()
                    .color(t.text)
                    .grow(1.0)
                    .shrink()
                    .h(40.0)
                    .px(12.0)
                    .radius(ui::RADIUS_CONTROL)
                    .fill(t.surface)
                    .border(1.0, t.border)
                    .focus_ring(2.0, 2.0, t.primary)
                    .on_edit(|s: &mut AppState| &mut s.pages.search.pattern)
                    .on_submit(|s: &mut AppState, _tx: &mut Tx| execute_search(s)),
            )
            .child(large_icon_button(
                "search-run",
                crate::i18n::tr(&locale, "search.searchBtn"),
                &AW_SEARCH,
                ButtonKind::Primary,
                false,
                t,
                |s, _| execute_search(s),
            )),
    );
    root = root.child(
        row()
            .w_full()
            .mt(6.0)
            .center_y()
            .justify_end()
            .child(
                row()
                    .key("search-toggle-options")
                    .role("button")
                    .label(crate::i18n::tr(
                        &locale,
                        if state.show_options {
                            "ui.search.hideOptions"
                        } else {
                            "ui.search.showOptions"
                        },
                    ))
                    .focusable(true)
                    .press_on_return()
                    .cursor(rune::Cursor::Pointer)
                    .center_y()
                    .gap(5.0)
                    .px(8.0)
                    .py(5.0)
                    .radius(ui::RADIUS_CONTROL)
                    .hover_fill(t.surface_muted)
                    .focus_ring(2.0, 2.0, t.primary)
                    .child(
                        rune::icon(
                            if state.show_options {
                                &AW_ANGLE_DOUBLE_UP
                            } else {
                                &AW_ANGLE_DOUBLE_DOWN
                            },
                            12.0,
                        )
                        .color(t.quiet),
                    )
                    .child(
                        text(crate::i18n::tr(
                            &locale,
                            if state.show_options {
                                "ui.search.hideOptions"
                            } else {
                                "ui.search.showOptions"
                            },
                        ))
                        .font(type_::label())
                        .color(t.text_muted),
                    )
                    .on_press(|s: &mut AppState, _tx: &mut Tx| {
                        s.pages.search.show_options = !s.pages.search.show_options
                    }),
            ),
    );

    if state.show_options {
        root = root.child(
            col()
                .w_full()
                .gap(10.0)
                .mt(8.0)
                .pt(10.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.border_light)
                .child(ui::section_head(
                    crate::i18n::tr(&locale, "search.options"),
                    None,
                    t,
                ))
                .child(
                    row()
                        .center_y()
                        .gap(10.0)
                        .child(
                            form_label(crate::i18n::tr(&locale, "ui.queryOptions.hostname"), t)
                                .w(90.0),
                        )
                        .child(host_select),
                )
                .child(
                    row()
                        .center_y()
                        .gap(10.0)
                        .child(form_label(crate::i18n::tr(&locale, "query.start"), t).w(90.0))
                        .child(
                            DateField::new(&state.startdate)
                                .key("search-start-date")
                                .label(crate::i18n::tr(&locale, "query.start"))
                                .locale(&browser_locale)
                                .width(Some(330.0))
                                .height(34.0)
                                .on_edit(|s: &mut AppState| &mut s.pages.search.startdate)
                                .build(&kit, &mut overlays),
                        ),
                )
                .child(
                    row()
                        .center_y()
                        .gap(10.0)
                        .child(form_label(crate::i18n::tr(&locale, "query.end"), t).w(90.0))
                        .child(
                            DateField::new(&state.enddate)
                                .key("search-end-date")
                                .label(crate::i18n::tr(&locale, "query.end"))
                                .locale(&browser_locale)
                                .width(Some(330.0))
                                .height(34.0)
                                .on_edit(|s: &mut AppState| &mut s.pages.search.enddate)
                                .build(&kit, &mut overlays),
                        ),
                )
                .child(
                    row()
                        .center_y()
                        .gap(10.0)
                        .child(
                            form_label(crate::i18n::tr(&locale, "ui.queryOptions.toggles"), t)
                                .w(90.0),
                        )
                        .child(checkbox(
                            "search-filter-afk",
                            crate::i18n::tr(&locale, "ui.queryOptions.excludeAfkHelp"),
                            state.filter_afk,
                            t,
                            |s, _| s.pages.search.filter_afk = !s.pages.search.filter_afk,
                        )),
                ),
        );
    }

    if state.searching {
        root = root.child(
            row()
                .center_y()
                .gap(6.0)
                .child(Spinner::new().size(16.0).color(t.text).build(&kit))
                .child(
                    text(crate::i18n::tr(&locale, "ui.search.searching"))
                        .font(type_::body())
                        .color(t.text),
                ),
        );
    }
    if state.events.is_some() || state.browser_events.is_some() {
        root = root.child(hairline(t.border_light).w_full().my(6.0));
        if let Some(events) = &state.events {
            if !events.is_empty() {
                root = root.child(
                    text(format!(
                        "{} ({})",
                        crate::i18n::tr(&locale, "extraViews.search.windowEvents"),
                        events.len()
                    ))
                    .font(type_::section())
                    .color(t.text)
                    .mt(8.0),
                );
                root = root.child(selectable_window_events(
                    events,
                    state,
                    s.core_ready().map(|core| &core.settings),
                    &locale,
                    t,
                    &kit,
                    &mut overlays,
                ));
            }
        }
        if let Some(events) = &state.browser_events {
            if !events.is_empty() {
                root = root.child(
                    text(format!(
                        "{} ({})",
                        crate::i18n::tr(&locale, "extraViews.search.browserEvents"),
                        events.len()
                    ))
                    .font(type_::section())
                    .color(t.text)
                    .mt(12.0)
                    .mb(4.0),
                );
                root = root.child(browser_events_view(events, &locale, t));
            }
        }
        let no_window = state.events.as_ref().is_some_and(Vec::is_empty);
        let no_browser = state.browser_events.as_ref().is_none_or(Vec::is_empty);
        if !state.searching && no_window && no_browser {
            root = root.child(ui::empty_state(
                "search-empty",
                crate::i18n::tr(&locale, "extraViews.search.noResults"),
                None,
                t,
            ));
        }
        root = root.child(
            col()
                .gap(3.0)
                .pt(8.0)
                .child(
                    text(crate::i18n::tr(&locale, "search.notFound"))
                        .font(type_::body())
                        .color(t.text),
                )
                .child(
                    row()
                        .center_y()
                        .gap(7.0)
                        .child(
                            text(crate::i18n::tr(&locale, "search.addWeek"))
                                .font(type_::body())
                                .color(t.text_muted),
                        )
                        .child(small_button(
                            "search-add-week",
                            crate::i18n::tr(&locale, "search.addWeekBtn"),
                            t,
                            |s, _| {
                                if let Some(date) =
                                    s.pages.search.startdate.value().and_then(naive_date)
                                {
                                    s.pages
                                        .search
                                        .startdate
                                        .set_value(date_value(date - chrono::Duration::days(7)));
                                }
                                execute_search(s);
                            },
                        )),
                ),
        );
    }
    for overlay in overlays {
        root = root.child(overlay);
    }
    root
}

fn controls_border() -> rune::Color {
    crate::theme::rgb(206, 212, 218)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn window_search_query_matches_canonical_structure() {
        let query = canonical_window_search_query(
            "aw-watcher-window_host",
            "aw-watcher-afk_host",
            true,
            "code;editor",
        );
        assert!(query.contains("events = flood(query_bucket(\"aw-watcher-window_host\"));"));
        assert!(query.contains("raw_window_events = events;"));
        assert!(query.contains("not_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);"));
        assert!(query.contains("events = filter_period_intersect(events, not_afk);"));
        assert!(query.contains("stopwatch_events = [];"));
        assert!(query.contains("\"regex\":\"code;editor\""));
        assert!(query.contains("\"ignore_case\":true"));
        assert!(query.contains("[[\"searched\"]"));
        assert!(query.ends_with("RETURN = events;"));
    }

    #[test]
    fn window_search_query_omits_afk_intersection_when_disabled() {
        let query = canonical_window_search_query("window", "afk", false, "x");
        assert!(!query.contains("filter_period_intersect(events, not_afk)"));
    }

    #[test]
    fn browser_search_query_is_empty_without_browser_buckets() {
        assert!(browser_search_query(&[], "anything").is_empty());
    }

    #[test]
    fn browser_search_query_matches_url_and_title_case_insensitively() {
        let statements = browser_search_query(&["aw-watcher-web-chrome_host".into()], r"foo\d");
        let joined = statements.join("\n");
        assert!(joined.contains("split_url_events(events_b0);"));
        assert!(joined.contains("filter_keyvals_regex(events_b0, \"url\", \"(?i)foo\\d\")"));
        assert!(joined.contains("filter_keyvals_regex(events_b0, \"title\", \"(?i)foo\\d\")"));
        assert!(
            statements
                .last()
                .is_some_and(|last| last == "RETURN = browser_results;")
        );
    }

    #[test]
    fn starting_a_search_keeps_prior_results_visible_until_success() {
        let mut app = AppState::new("http://server".into());
        app.pages.search.events = Some(vec![json!({"old": true})]);
        app.pages.search.browser_events = Some(vec![json!({"oldBrowser": true})]);
        execute_search(&mut app);
        assert_eq!(app.pages.search.events, Some(vec![json!({"old": true})]));
        assert_eq!(
            app.pages.search.browser_events,
            Some(vec![json!({"oldBrowser": true})])
        );
        app.pages.search.search_loader.cancel();
    }

    #[test]
    fn strip_search_category_removes_only_the_synthetic_category() {
        let events = strip_search_category(vec![
            json!({"data": {"$category": ["searched"], "title": "x"}}),
        ]);
        assert_eq!(events[0]["data"], json!({"title": "x"}));
    }

    #[test]
    fn browser_events_dedup_by_event_id() {
        let events = dedup_browser_events(vec![
            json!({"id": 1, "timestamp": "2026-01-01T00:00:00Z"}),
            json!({"id": 1, "timestamp": "2026-01-01T00:00:00Z"}),
            json!({"id": 2, "timestamp": "2026-01-01T00:00:01Z"}),
        ]);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn browser_events_without_ids_collapse_like_lodash_uniqby() {
        let events = dedup_browser_events(vec![
            json!({"timestamp": "2026-01-01T00:00:00Z"}),
            json!({"timestamp": "2026-01-01T00:00:01Z"}),
            json!({"id": 2, "timestamp": "2026-01-01T00:00:02Z"}),
        ]);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn browser_dedup_preserves_javascript_type_distinctions() {
        let events = dedup_browser_events(vec![
            json!({"id": 1, "timestamp": "a"}),
            json!({"id": "1", "timestamp": "b"}),
            json!({"id": null, "timestamp": "c"}),
            json!({"timestamp": "d"}),
        ]);
        assert_eq!(events.len(), 4);
    }

    #[test]
    fn ordered_hostnames_prioritizes_self_capability_recency_and_known_hosts() {
        let mut core = crate::fixtures::core_fixture();
        let template = core
            .buckets
            .values()
            .next()
            .cloned()
            .expect("fixture bucket");
        let mut insert = |id: &str, kind: &str, host: &str, days_ago: i64| {
            let mut bucket = template.clone();
            bucket.id = id.into();
            bucket._type = kind.into();
            bucket.hostname = host.into();
            bucket.last_updated = Some(chrono::Utc::now() - chrono::Duration::days(days_ago));
            core.buckets.insert(id.into(), bucket);
        };
        insert("aw-watcher-window_zeta", "currentwindow", "zeta", 1);
        insert("aw-watcher-afk_zeta", "afkstatus", "zeta", 1);
        insert("aw-watcher-window_alpha", "currentwindow", "alpha", 0);
        insert("aw-watcher-web_unknown", "web.tab.current", "unknown", 0);

        let hosts = ordered_hostnames(&core);
        assert_eq!(hosts.first().map(String::as_str), Some("oracle-host"));
        let zeta = hosts.iter().position(|host| host == "zeta").unwrap();
        let alpha = hosts.iter().position(|host| host == "alpha").unwrap();
        let unknown = hosts.iter().position(|host| host == "unknown").unwrap();
        assert!(
            zeta < alpha,
            "window+AFK hosts outrank window-only hosts: {hosts:?}"
        );
        assert!(
            unknown == hosts.len() - 1,
            "unknown is a fallback pseudo-host: {hosts:?}"
        );
    }

    #[test]
    fn invalid_browser_timestamp_uses_moment_invalid_date_text() {
        let event = json!({"timestamp": "not a timestamp"});
        assert_eq!(
            event_short_datetime(&event, "en"),
            "Invalid date Invalid date"
        );
    }

    #[test]
    fn browser_short_datetime_uses_minutes_not_seconds() {
        let event = json!({"timestamp": "2026-01-02T03:04:05Z"});
        let rendered = event_short_datetime(&event, "en");
        assert_eq!(rendered.len(), "YYYY-MM-DD HH:mm".len());
        assert!(!rendered.ends_with(":05"));
    }
}
