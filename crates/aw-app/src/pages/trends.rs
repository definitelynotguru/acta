use std::collections::HashMap;

use crate::theme::awtype as type_;
use chrono::{Datelike, Duration, Local, NaiveDate, Timelike, Utc};
use rune::{
    Align, Color, Cursor, Cx, El, Icon, Latest, LineCap, Shape, Tx, canvas, col, el, icon, row,
    spacer, text,
};

use crate::AppState;
use crate::model::{CoreData, Load};
use crate::pages::timeline::viz::{
    button_dark_px3, categories, category_color, clickable_chip, info_alert,
};
use crate::shell::page_card;
use crate::theme::AwTheme;
#[cfg(test)]
use crate::theme::rgb;
use crate::ui;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TrendGroupBy {
    #[default]
    Day,
    Week,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrendSortKey {
    Category,
    Current,
    Previous,
    Delta,
    #[default]
    AbsDelta,
}

static SORT_NONE: Icon = Icon::svg(
    "sort-none",
    r#"<svg viewBox="0 0 101 101"><path fill="currentColor" opacity=".3" d="M51 1l25 23 24 22H1l25-22zM51 101l25-23 24-22H1l25 22z"/></svg>"#,
);
static SORT_ASC: Icon = Icon::svg(
    "sort-asc",
    r#"<svg viewBox="0 0 101 101"><path fill="currentColor" d="M51 1l25 23 24 22H1l25-22z"/><path fill="currentColor" opacity=".3" d="M51 101l25-23 24-22H1l25 22z"/></svg>"#,
);
static SORT_DESC: Icon = Icon::svg(
    "sort-desc",
    r#"<svg viewBox="0 0 101 101"><path fill="currentColor" opacity=".3" d="M51 1l25 23 24 22H1l25-22z"/><path fill="currentColor" d="M51 101l25-23 24-22H1l25 22z"/></svg>"#,
);

#[derive(Clone)]
pub struct TrendsData {
    pub key: String,
    pub days: Vec<(NaiveDate, PeriodBucket)>,
    pub current: PeriodBucket,
    pub previous: PeriodBucket,
}

pub struct State {
    pub period_days: usize,
    pub group_by: TrendGroupBy,
    pub host_index: usize,
    pub category_index: usize,
    pub host_menu_open: bool,
    pub category_menu_open: bool,
    pub chart_width: f32,
    pub sort_key: TrendSortKey,
    pub sort_desc: bool,
    /// Server-query snapshot keyed by host/period/category/date. Unlike the day-scoped
    /// CoreData cache this spans both the current and previous comparison windows.
    pub data: Option<TrendsData>,
    pub error: Option<String>,
    pub loader: Latest<(String, Option<TrendsData>, Option<String>)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            period_days: 7,
            group_by: TrendGroupBy::Day,
            host_index: 0,
            category_index: 0,
            host_menu_open: false,
            category_menu_open: false,
            chart_width: 0.0,
            sort_key: TrendSortKey::AbsDelta,
            sort_desc: true,
            data: None,
            error: None,
            loader: Latest::default(),
        }
    }
}

#[derive(Clone, Default)]
pub struct PeriodBucket {
    total: f64,
    by_category: HashMap<String, (Vec<String>, Color, f64)>,
}

fn configured_start_of_day(core: &CoreData) -> (u32, u32) {
    let value = core
        .settings
        .get("startOfDay")
        .or_else(|| core.settings.get("start_of_day"))
        .and_then(|value| value.as_str())
        .unwrap_or("04:00");
    let mut parts = value.split(':');
    let hour = parts.next().and_then(|part| part.parse().ok()).unwrap_or(4);
    let minute = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    (hour.min(23), minute.min(59))
}

fn date_key(ts: chrono::DateTime<Utc>, start_of_day: (u32, u32)) -> NaiveDate {
    let local = ts.with_timezone(&Local);
    let date = local.date_naive();
    let boundary_minutes = start_of_day.0 * 60 + start_of_day.1;
    let event_minutes = local.hour() * 60 + local.minute();
    if event_minutes < boundary_minutes {
        date - Duration::days(1)
    } else {
        date
    }
}

fn format_short_date(date: NaiveDate, locale: &str) -> String {
    crate::pages::event_editor_datetime::localized_short_date(date, locale)
}

fn format_weekday_date(date: NaiveDate, locale: &str) -> String {
    let weekdays = crate::pages::event_editor_datetime::localized_weekday_names(locale);
    let weekday = weekdays
        .get(date.weekday().num_days_from_monday() as usize)
        .cloned()
        .unwrap_or_else(|| date.format("%a").to_string());
    format!("{weekday}, {}", format_short_date(date, locale))
}

fn day_boundary(date: NaiveDate, start_of_day: (u32, u32)) -> chrono::DateTime<Utc> {
    date.and_hms_opt(start_of_day.0, start_of_day.1, 0)
        .and_then(|naive| naive.and_local_timezone(Local).single())
        .map(|local| local.with_timezone(&Utc))
        .unwrap_or_else(|| {
            date.and_hms_opt(0, 0, 0)
                .unwrap()
                .and_local_timezone(Local)
                .single()
                .unwrap()
                .with_timezone(&Utc)
        })
}

fn selected_filter_paths(
    cats: &[crate::pages::timeline::viz::CategoryDef],
    selected: Option<&[String]>,
) -> Vec<Vec<String>> {
    let Some(selected) = selected else {
        return Vec::new();
    };
    let mut filters = vec![selected.to_vec()];
    for cat in cats {
        if cat.path.len() > selected.len()
            && cat.path[..selected.len()] == selected[..]
            && !filters.contains(&cat.path)
        {
            filters.push(cat.path.clone());
        }
    }
    filters
}

fn absorb_query_events(
    target: &mut PeriodBucket,
    result: &serde_json::Value,
    cats: &[crate::pages::timeline::viz::CategoryDef],
) {
    let Some(events) = result
        .get("cat_events")
        .and_then(serde_json::Value::as_array)
    else {
        return;
    };
    for event in events {
        let seconds = event
            .get("duration")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0);
        let path = event
            .get("data")
            .and_then(|data| data.get("$category"))
            .and_then(serde_json::Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|part| part.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .filter(|parts| !parts.is_empty())
            .unwrap_or_else(|| vec!["Uncategorized".into()]);
        let key = serde_json::to_string(&path).unwrap_or_else(|_| path.join(" > "));
        let entry = target
            .by_category
            .entry(key)
            .or_insert_with(|| (path.clone(), category_color(&path, cats), 0.0));
        entry.2 += seconds;
        target.total += seconds;
    }
}

/// Run the same canonical category query as upstream Trends.vue. This deliberately bypasses
/// CoreData's day-scoped event cache: Trends needs `2 * periodDays` adjacent windows and the
/// upstream view queries each day plus the contiguous previous comparison period server-side.
pub fn refresh_trends(s: &mut AppState) {
    let prepared = {
        let core = match &s.core {
            Load::Ready(core) => core,
            _ => {
                s.pages.trends.error = Some("Activity data is still loading.".into());
                return;
            }
        };
        let mut hosts = core.hostnames();
        // bucketsStore.knownHosts uses deviceHostnames over the ranked hosts getter,
        // so unknown disappears whenever any real host exists.
        if hosts.iter().any(|host| host != "unknown") {
            hosts.retain(|host| host != "unknown");
        }
        let route_host = match &s.route {
            crate::routes::Route::Trends { host } => host.as_ref(),
            _ => None,
        };
        let Some(host) = route_host
            .filter(|host| hosts.iter().any(|known| known == *host))
            .cloned()
            .or_else(|| hosts.first().cloned())
        else {
            s.pages.trends.data = None;
            s.pages.trends.error = None;
            return;
        };
        let cats = categories(&core.settings);
        let selected = if s.pages.trends.category_index == 0 {
            None
        } else {
            cats.get(s.pages.trends.category_index - 1)
                .map(|cat| cat.path.clone())
        };
        let filter_categories = selected_filter_paths(&cats, selected.as_deref());
        let start_of_day = configured_start_of_day(core);
        let today = date_key(crate::clock::now_utc(), start_of_day);
        let period_days = s.pages.trends.period_days.max(1);
        let current_start = today - Duration::days(period_days.saturating_sub(1) as i64);
        let mut dates = Vec::new();
        let mut current_periods = Vec::new();
        for offset in 0..period_days {
            let date = current_start + Duration::days(offset as i64);
            dates.push(date);
            current_periods.push((
                day_boundary(date, start_of_day),
                day_boundary(date + Duration::days(1), start_of_day),
            ));
        }
        let previous_start = current_start - Duration::days(period_days as i64);
        let previous_period = vec![(
            day_boundary(previous_start, start_of_day),
            day_boundary(current_start, start_of_day),
        )];
        let bid_window = crate::model::buckets_window(&core.buckets, &host)
            .first()
            .cloned()
            .unwrap_or_else(|| format!("aw-watcher-window_{host}"));
        let bid_afk = crate::model::buckets_afk(&core.buckets, &host)
            .first()
            .cloned()
            .unwrap_or_else(|| format!("aw-watcher-afk_{host}"));
        let always_active_pattern = core
            .settings
            .get("always_active_pattern")
            .or_else(|| core.settings.get("alwaysActivePattern"))
            .and_then(serde_json::Value::as_str)
            .filter(|pattern| !pattern.is_empty())
            .map(str::to_string);
        let params = crate::canonical_queries::DesktopQueryParams {
            bid_window,
            bid_afk,
            filter_afk: true,
            always_active_pattern,
            base: crate::canonical_queries::BaseQueryParams {
                categories: Some(crate::api::classes_for_query_from_settings(&core.settings)),
                filter_categories,
                bid_browsers_omitted: true,
                ..Default::default()
            },
        };
        let code = format!(
            "{}\ncat_events = sort_by_duration(merge_events_by_keys(events, [\"$category\"]));\nRETURN = {{\"cat_events\": cat_events}};",
            crate::canonical_queries::canonical_events(
                crate::canonical_queries::CanonicalQueryParams::Desktop(&params)
            )
        );
        let query = crate::canonical_queries::querystr_to_array(&code)
            .iter()
            .map(|statement| statement.replace('\n', " "))
            .collect::<Vec<_>>()
            .join("\n");
        let key = format!(
            "{}|{}|{}|{}",
            host,
            period_days,
            serde_json::to_string(&selected).unwrap_or_default(),
            today
        );
        (key, query, current_periods, previous_period, dates, cats)
    };
    let (key, query, current_periods, previous_period, dates, cats) = prepared;
    s.pages.trends.data = None;
    s.pages.trends.error = None;
    s.pages.trends.loader.request(
        (
            s.server_url.clone(),
            key,
            query,
            current_periods,
            previous_period,
            dates,
            cats,
        ),
        |(server_url, key, query, current_periods, previous_period, dates, cats)| {
            let current_results = crate::api::query(&server_url, &query, current_periods);
            let previous_results = crate::api::query(&server_url, &query, previous_period);
            match (current_results, previous_results) {
                (Ok(current_results), Ok(previous_results)) => {
                    let mut days = Vec::new();
                    let mut current = PeriodBucket::default();
                    for (index, date) in dates.into_iter().enumerate() {
                        let mut bucket = PeriodBucket::default();
                        if let Some(result) = current_results.get(index) {
                            absorb_query_events(&mut bucket, result, &cats);
                        }
                        for (_, (path, color, seconds)) in &bucket.by_category {
                            let key =
                                serde_json::to_string(path).unwrap_or_else(|_| path.join(" > "));
                            let entry = current
                                .by_category
                                .entry(key)
                                .or_insert_with(|| (path.clone(), *color, 0.0));
                            entry.2 += seconds;
                        }
                        current.total += bucket.total;
                        days.push((date, bucket));
                    }
                    let mut previous = PeriodBucket::default();
                    if let Some(result) = previous_results.first() {
                        absorb_query_events(&mut previous, result, &cats);
                    }
                    (
                        key.clone(),
                        Some(TrendsData {
                            key: key.clone(),
                            days,
                            current,
                            previous,
                        }),
                        None,
                    )
                }
                (Err(err), _) | (_, Err(err)) => {
                    // Trends.vue logs query failures but renders the zero/empty state rather
                    // than an error alert: byPeriod becomes empty and both totals objects
                    // are cleared.
                    (
                        key.clone(),
                        Some(TrendsData {
                            key,
                            days: Vec::new(),
                            current: PeriodBucket::default(),
                            previous: PeriodBucket::default(),
                        }),
                        Some(if err.is_empty() {
                            "Trends refresh failed.".into()
                        } else {
                            err
                        }),
                    )
                }
            }
        },
    );
}

fn busiest_day(days: &[(NaiveDate, PeriodBucket)]) -> Option<(NaiveDate, f64)> {
    // Upstream's JavaScript loop keeps the first day when later days tie: it
    // replaces the best entry only for a strictly larger duration.
    let mut best: Option<(NaiveDate, f64)> = None;
    for (date, bucket) in days {
        if bucket.total <= 0.0 {
            continue;
        }
        if best.is_none_or(|(_, seconds)| bucket.total > seconds) {
            best = Some((*date, bucket.total));
        }
    }
    best
}

fn delta_class_color(delta: f64, t: AwTheme) -> Color {
    if delta > 0.0 {
        t.success
    } else if delta < 0.0 {
        t.danger
    } else {
        t.text_muted
    }
}

/// Upstream `seconds_to_duration`: hour/minute/second suffixes come from the
/// active Vue i18n catalog while the numeric layout remains fixed.
fn localized_duration(locale: &str, seconds: f64) -> String {
    crate::model::format_duration_compact(seconds, locale)
}

fn format_delta(locale: &str, current: f64, previous: f64) -> String {
    let delta = current - previous;
    if previous == 0.0 {
        return if delta > 0.0 {
            crate::i18n::tr(locale, "ui.trends.new").into()
        } else {
            "0".into()
        };
    }
    let pct = delta / previous * 100.0;
    format!("{}{:.0}%", if delta >= 0.0 { "+" } else { "" }, pct)
}

fn active_time_comparison(locale: &str, vs_previous: &str, current: f64, previous: f64) -> String {
    if previous <= 0.0 && current > 0.0 {
        return crate::i18n::tr(locale, "ui.trends.noPriorActivity").to_string();
    }
    format!("{vs_previous}: {}", format_delta(locale, current, previous))
}

fn daily_average_comparison(locale: &str, current: f64, previous: f64) -> String {
    if previous <= 0.0 && current > 0.0 {
        return crate::i18n::tr(locale, "ui.trends.noPriorActivity").to_string();
    }
    if previous <= 0.0 {
        return format!("0 {}", crate::i18n::tr(locale, "ui.trends.perDay"));
    }
    format!(
        "{} {}",
        format_delta(locale, current, previous),
        crate::i18n::tr(locale, "ui.trends.perDay")
    )
}

/// Display-only translation of upstream's install-default category path
/// segments, matching `categoryPathLabel`. Stored paths stay English because
/// they are query and settings identities.
fn category_segment_label(locale: &str, segment: &str) -> String {
    let key = match segment {
        "Audio" => Some("categoryNames.audio"),
        "Comms" => Some("categoryNames.comms"),
        "Email" => Some("categoryNames.email"),
        "Games" => Some("categoryNames.games"),
        "IM" => Some("categoryNames.im"),
        "Image" => Some("categoryNames.image"),
        "Media" => Some("categoryNames.media"),
        "Music" => Some("categoryNames.music"),
        "Programming" => Some("categoryNames.programming"),
        "Social Media" => Some("categoryNames.socialMedia"),
        "Uncategorized" => Some("common.uncategorized"),
        "Video" => Some("categoryNames.video"),
        "Work" => Some("categoryNames.work"),
        _ => None,
    };
    key.map(|key| crate::i18n::tr(locale, key).to_string())
        .unwrap_or_else(|| segment.to_string())
}

fn category_path_label(locale: &str, path: &[String]) -> String {
    path.iter()
        .map(|segment| category_segment_label(locale, segment))
        .collect::<Vec<_>>()
        .join(" > ")
}

fn select_like(
    key: &'static str,
    label: String,
    width: f32,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut rune::Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .w(width)
        .h(32.0)
        .px(9.0)
        .center_y()
        .gap(6.0)
        .radius(crate::ui::RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, t.border)
        .hover_fill(t.surface_muted)
        .focus_ring(2.0, 2.0, t.primary)
        .child(
            text(label)
                .font(type_::control())
                .color(t.text_muted)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(icon(&crate::ui::icons::CHEVRON_DOWN, 12.0).color(t.quiet))
        .on_press(on_press)
}

fn configured_start_of_week(core: &CoreData) -> u32 {
    match core
        .settings
        .get("startOfWeek")
        .or_else(|| core.settings.get("start_of_week"))
        .and_then(|value| value.as_str())
        .unwrap_or("Monday")
    {
        "Saturday" => 6,
        "Sunday" => 7,
        _ => 1,
    }
}

fn week_start(date: NaiveDate, start_of_week_iso: u32) -> NaiveDate {
    let iso = date.weekday().number_from_monday();
    let back = (iso + 7 - start_of_week_iso) % 7;
    date - Duration::days(back as i64)
}

fn grouped_buckets(
    days: &[(NaiveDate, PeriodBucket)],
    group_by: TrendGroupBy,
    start_of_week_iso: u32,
    locale: &str,
) -> Vec<(String, PeriodBucket)> {
    if group_by == TrendGroupBy::Day {
        return days
            .iter()
            .map(|(date, bucket)| (format_short_date(*date, locale), bucket.clone()))
            .collect();
    }
    let mut order = Vec::new();
    let mut weeks = HashMap::<NaiveDate, PeriodBucket>::new();
    for (date, bucket) in days {
        let start = week_start(*date, start_of_week_iso);
        if !weeks.contains_key(&start) {
            order.push(start);
        }
        let target = weeks.entry(start).or_default();
        target.total += bucket.total;
        for (key, (path, color, seconds)) in &bucket.by_category {
            let entry = target
                .by_category
                .entry(key.clone())
                .or_insert_with(|| (path.clone(), *color, 0.0));
            entry.2 += seconds;
        }
    }
    order.sort();
    order
        .into_iter()
        .map(|start| {
            let bucket = weeks.remove(&start).unwrap_or_default();
            (format_short_date(start, locale), bucket)
        })
        .collect()
}

fn nice_time_axis(max_value_hours: f64) -> (f64, f64) {
    // Chart.js chooses a rounded axis maximum and an integer/minute-based step,
    // rather than scaling directly to the exact largest stacked bar.
    if max_value_hours <= 1.0 {
        let step = 0.25;
        ((max_value_hours / step).ceil().max(1.0) * step, step)
    } else {
        let step = (max_value_hours / 4.0).ceil().max(1.0);
        ((max_value_hours / step).ceil() * step, step)
    }
}

fn trends_empty_chart(width: f32, locale: &str, t: AwTheme) -> El {
    const H: f32 = 238.0;
    const TOP: f32 = 24.0;
    const PLOT_H: f32 = 162.0;
    const LEFT: f32 = 46.0;
    const RIGHT: f32 = 8.0;
    let width = width.max(320.0);
    let plot_w = (width - LEFT - RIGHT).max(80.0);
    let mut shape = Shape::new();
    for i in 0..=3 {
        let y = (TOP + PLOT_H - PLOT_H * i as f32 / 3.0).round();
        shape = shape.line(
            [LEFT, y],
            [LEFT + plot_w, y],
            1.0,
            LineCap::Butt,
            if i == 0 { t.border } else { t.border_light },
        );
    }
    el().key("trends-barchart")
        .w(width)
        .h(H)
        .child(
            canvas(shape.view_box(width, H))
                .size(width, H)
                .absolute(0.0, 0.0),
        )
        .child(
            text(crate::i18n::tr(locale, "ui.trends.noData"))
                .font(type_::subtitle())
                .color(t.text_muted)
                .w(width)
                .align(Align::Center)
                .absolute(0.0, TOP + PLOT_H / 2.0 - 12.0),
        )
}

fn stacked_barchart(
    buckets: &[(String, PeriodBucket)],
    width: f32,
    locale: &str,
    t: AwTheme,
) -> El {
    const H: f32 = 238.0;
    const TOP: f32 = 24.0;
    const PLOT_H: f32 = 162.0;
    const LEFT: f32 = 46.0;
    const RIGHT: f32 = 8.0;
    let width = width.max(320.0);
    let plot_w = (width - LEFT - RIGHT).max(80.0);
    if buckets.is_empty() || buckets.iter().all(|(_, bucket)| bucket.total <= 0.0) {
        return trends_empty_chart(width, locale, t);
    }
    let max_hours = buckets
        .iter()
        .map(|(_, bucket)| bucket.total / 3600.0)
        .fold(0.0, f64::max)
        .max(0.25);
    let (axis_max, axis_step) = nice_time_axis(max_hours);
    let horizontal_lines = (axis_max / axis_step).round().max(1.0) as usize;
    let nonzero = buckets.iter().filter(|(_, b)| b.total > 0.0).count();
    let sparse = nonzero <= 5;
    let grid = t.border_light;
    let axis = t.border;
    let mut shape = Shape::new();

    let slot = plot_w / buckets.len().max(1) as f32;
    let label_style = type_::small();
    let max_label_w = buckets
        .iter()
        .map(|(label, _)| rune::text::measure(label, &[], label_style, None).0)
        .fold(0.0f32, f32::max);
    let label_spacing = (max_label_w + 14.0).max(24.0);
    let label_step = ((label_spacing / slot.max(1.0)).ceil() as usize).max(1);
    let mut labeled_indices: Vec<usize> = (0..buckets.len()).rev().step_by(label_step).collect();
    labeled_indices.reverse();
    for i in 0..=horizontal_lines {
        let y = (TOP + PLOT_H - PLOT_H * i as f32 / horizontal_lines as f32).round();
        shape = shape.line(
            [LEFT, y],
            [LEFT + plot_w, y],
            1.0,
            LineCap::Butt,
            if i == 0 { axis } else { grid },
        );
    }
    for &index in &labeled_indices {
        let x = (LEFT + (index as f32 + 0.5) * slot).round();
        shape = shape.line([x, TOP], [x, TOP + PLOT_H], 1.0, LineCap::Butt, grid);
    }

    let bar_width = (slot * 0.58).clamp(3.0, 38.0);
    let mut bar_tops: Vec<(usize, f32, f64)> = Vec::new();
    for (index, (_label, bucket)) in buckets.iter().enumerate() {
        let x = LEFT + index as f32 * slot + (slot - bar_width) / 2.0;
        if bucket.total <= 0.0 {
            shape = shape.rect([x, TOP + PLOT_H - 2.0, bar_width, 2.0], t.quiet.alpha(0.42));
            continue;
        }
        let mut y = TOP + PLOT_H;
        let mut parts = bucket.by_category.values().collect::<Vec<_>>();
        parts.sort_by_key(|(path, _, _)| path.join(" > "));
        for (_path, color, seconds) in parts {
            if *seconds <= 0.0 {
                continue;
            }
            let h = ((*seconds / 3600.0) / axis_max * PLOT_H as f64) as f32;
            y -= h;
            shape = shape.rect(
                [x, y, bar_width, h.max(1.0)],
                crate::theme::ledger_category_fill(*color, &t),
            );
        }
        bar_tops.push((index, y.max(TOP), bucket.total));
    }

    let mut root = el().key("trends-barchart").w(width).h(H);
    root = root.child(
        canvas(shape.view_box(width, H))
            .size(width, H)
            .absolute(0.0, 0.0),
    );
    for i in 0..=horizontal_lines {
        let hours = axis_step * i as f64;
        let label = if hours == 0.0 {
            "0".into()
        } else if hours >= 1.0 {
            format!("{}h", hours.round() as i64)
        } else {
            format!("{}m", (hours * 60.0).round() as i64)
        };
        let y = (TOP + PLOT_H - PLOT_H * i as f32 / horizontal_lines as f32).round();
        root = root.child(
            text(label)
                .font(type_::small())
                .color(t.quiet)
                .absolute(0.0, y - 8.0)
                .w(LEFT - 10.0)
                .align(Align::End),
        );
    }
    let label_w = (max_label_w + 4.0).max(24.0).min(plot_w);
    for &index in &labeled_indices {
        let (label, _) = &buckets[index];
        let center = LEFT + (index as f32 + 0.5) * slot;
        root = root.child(
            text(label.clone())
                .font(label_style)
                .color(t.quiet)
                .absolute(center - label_w / 2.0, TOP + PLOT_H + 10.0)
                .w(label_w)
                .truncate()
                .align(Align::Center),
        );
    }
    if sparse {
        for (index, bar_top, total) in bar_tops {
            let center = LEFT + (index as f32 + 0.5) * slot;
            let label_w = 92.0f32.min(plot_w);
            root = root.child(
                text(crate::model::format_duration_compact(total, locale))
                    .font(type_::label())
                    .color(t.text)
                    .absolute(
                        (center - label_w / 2.0).max(LEFT - 20.0),
                        (bar_top - 20.0).max(0.0),
                    )
                    .w(label_w)
                    .align(Align::Center),
            );
        }
    }
    root
}

fn sort_header(
    sort: TrendSortKey,
    key: &'static str,
    label: String,
    width: Option<f32>,
    align_end: bool,
    state: &State,
    t: AwTheme,
) -> El {
    let glyph = if state.sort_key != sort {
        &SORT_NONE
    } else if state.sort_desc {
        &SORT_DESC
    } else {
        &SORT_ASC
    };
    let mut content = row().w_full().center_y().gap(4.0);
    if align_end {
        content = content.justify_end();
    }
    content = content.child(
        text(label.clone())
            .font(rune::tok::TextStyle::new(11.5, 500.0).lh(16.0))
            .color(t.quiet),
    );
    if !align_end {
        content = content.child(spacer());
    }
    content = content.child(icon(glyph, 10.0).color(if state.sort_key == sort {
        t.primary
    } else {
        t.quiet.alpha(0.55)
    }));

    let mut cell = el()
        .key(format!("trends-sort-{key}"))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .radius(crate::ui::RADIUS_CONTROL)
        .focus_ring(2.0, 2.0, t.primary);
    if let Some(width) = width {
        cell = cell.w(width);
    } else {
        cell = cell.grow(1.0);
    }
    cell.child(content)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            let state = &mut s.pages.trends;
            if state.sort_key == sort {
                state.sort_desc = !state.sort_desc;
            } else {
                state.sort_key = sort;
                // BootstrapVue starts a newly selected sortable column ascending.
                state.sort_desc = false;
            }
        })
}

fn trends_table(
    state: &State,
    current: &PeriodBucket,
    previous: &PeriodBucket,
    locale: &str,
    t: AwTheme,
) -> El {
    let mut keys = current
        .by_category
        .keys()
        .chain(previous.by_category.keys())
        .cloned()
        .collect::<Vec<_>>();
    keys.sort();
    keys.dedup();
    let mut rows = Vec::new();
    for key in keys {
        let cur = current.by_category.get(&key);
        let prev = previous.by_category.get(&key);
        let current_seconds = cur.map(|v| v.2).unwrap_or(0.0);
        let previous_seconds = prev.map(|v| v.2).unwrap_or(0.0);
        if current_seconds < 300.0 && previous_seconds < 300.0 {
            continue;
        }
        let (path, color) = cur
            .or(prev)
            .map(|v| (v.0.clone(), v.1))
            .unwrap_or((vec!["Uncategorized".into()], t.uncategorized));
        rows.push((
            path,
            color,
            current_seconds,
            previous_seconds,
            current_seconds - previous_seconds,
        ));
    }
    rows.sort_by(|a, b| {
        let order = match state.sort_key {
            TrendSortKey::Category => a.0.join(" ").cmp(&b.0.join(" ")),
            TrendSortKey::Current => a.2.total_cmp(&b.2),
            TrendSortKey::Previous => a.3.total_cmp(&b.3),
            TrendSortKey::Delta => a.4.total_cmp(&b.4),
            TrendSortKey::AbsDelta => a.4.abs().total_cmp(&b.4.abs()),
        };
        if state.sort_desc {
            order.reverse()
        } else {
            order
        }
    });
    if rows.is_empty() {
        return text(crate::i18n::tr(locale, "ui.trends.noData"))
            .font(type_::subtitle())
            .color(t.text_muted)
            .py(12.0);
    }
    let mut table = col().key("trends-category-table").w_full().mt(4.0);
    table = table.child(
        row()
            .w_full()
            .py(7.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .border_layout()
            .child(sort_header(
                TrendSortKey::Category,
                "category",
                crate::i18n::tr(locale, "ui.trends.tableCategory").into(),
                None,
                false,
                state,
                t,
            ))
            .child(sort_header(
                TrendSortKey::Current,
                "current",
                crate::i18n::tr(locale, "ui.trends.tableCurrent").into(),
                Some(128.0),
                true,
                state,
                t,
            ))
            .child(sort_header(
                TrendSortKey::Previous,
                "previous",
                crate::i18n::tr(locale, "ui.trends.tablePrevious").into(),
                Some(128.0),
                true,
                state,
                t,
            ))
            .child(sort_header(
                TrendSortKey::Delta,
                "delta",
                crate::i18n::tr(locale, "ui.trends.tableChange").into(),
                Some(112.0),
                true,
                state,
                t,
            )),
    );
    for (path, color, cur, prev, delta) in rows {
        table = table.child(
            row()
                .w_full()
                .min_h(32.0)
                .py(4.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .border_layout()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .center_y()
                        .gap(7.0)
                        .child(crate::ui::category_swatch(
                            crate::theme::ledger_category_fill(color, &t),
                        ))
                        .child(
                            text(category_path_label(locale, &path))
                                .font(type_::body())
                                .color(t.text)
                                .grow(1.0)
                                .truncate(),
                        ),
                )
                .child(
                    text(localized_duration(locale, cur))
                        .font(type_::figure_small())
                        .color(t.text)
                        .w(128.0)
                        .align(Align::End),
                )
                .child(
                    text(localized_duration(locale, prev))
                        .font(type_::figure_small())
                        .color(t.text_muted)
                        .w(128.0)
                        .align(Align::End),
                )
                .child(
                    text(if prev == 0.0 && cur > 0.0 {
                        crate::i18n::tr(locale, "ui.trends.new").into()
                    } else {
                        format_delta(locale, cur, prev)
                    })
                    .font(type_::figure_small())
                    .color(delta_class_color(delta, t))
                    .w(112.0)
                    .align(Align::End),
                ),
        );
    }
    table
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.trends;
    let Some(core) = (match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }) else {
        return page_card("page-trends", t)
            .child(ui::page_header(
                crate::i18n::tr(&locale, "nav.trends"),
                None,
                el(),
                t,
            ))
            .child(
                text(crate::i18n::tr(&locale, "common.loading"))
                    .font(type_::subtitle())
                    .color(t.text_muted)
                    .mt(18.0),
            );
    };

    // Trends uses bucketsStore.knownHosts: the ranked hosts getter with the
    // synthetic `unknown` pseudo-host omitted whenever a real host exists.
    let mut hosts = core.hostnames();
    if hosts.iter().any(|host| host != "unknown") {
        hosts.retain(|host| host != "unknown");
    }
    let route_host = match &s.route {
        crate::routes::Route::Trends { host } => host.as_ref(),
        _ => None,
    };
    // A stale /trends/:host parameter is ignored when that device is no longer offered.
    let host = route_host
        .filter(|host| hosts.iter().any(|known| known == *host))
        .cloned()
        .or_else(|| hosts.first().cloned());
    let has_required = host.as_ref().is_some_and(|host| {
        core.buckets
            .values()
            .any(|bucket| bucket.hostname == *host && bucket._type == "currentwindow")
            && core
                .buckets
                .values()
                .any(|bucket| bucket.hostname == *host && bucket._type == "afkstatus")
    });
    let cats = categories(&core.settings);
    let selected_category = if state.category_index == 0 {
        None
    } else {
        cats.get(state.category_index - 1)
            .map(|cat| cat.path.clone())
    };
    let period_days = state.period_days.max(1);
    let start_of_day = configured_start_of_day(core);
    let today = date_key(crate::clock::now_utc(), start_of_day);
    let expected_key = format!(
        "{}|{}|{}|{}",
        host.clone().unwrap_or_default(),
        period_days,
        serde_json::to_string(&selected_category).unwrap_or_default(),
        today
    );
    let data = state
        .data
        .as_ref()
        .filter(|data| data.key == expected_key)
        .cloned();
    let (days, current, previous) = if let Some(data) = data.clone() {
        (data.days, data.current, data.previous)
    } else {
        let current_start = today - Duration::days(period_days.saturating_sub(1) as i64);
        (
            (0..period_days)
                .map(|offset| {
                    (
                        current_start + Duration::days(offset as i64),
                        PeriodBucket::default(),
                    )
                })
                .collect::<Vec<_>>(),
            PeriodBucket::default(),
            PeriodBucket::default(),
        )
    };
    let grouped = grouped_buckets(
        &days,
        state.group_by,
        configured_start_of_week(core),
        &locale,
    );
    let current_start = today - Duration::days(period_days.saturating_sub(1) as i64);
    let previous_start = current_start - Duration::days(period_days as i64);
    let previous_end = current_start - Duration::days(1);
    let current_label = format!(
        "{} – {}",
        format_short_date(current_start, &locale),
        format_short_date(today, &locale)
    );
    let previous_label = format!(
        "{} – {}",
        format_short_date(previous_start, &locale),
        format_short_date(previous_end, &locale)
    );
    let avg = current.total / period_days as f64;
    let avg_prev = previous.total / period_days as f64;
    let busiest = busiest_day(&days);

    let mut period_buttons = row().center_y().gap(4.0);
    for (days_value, label) in [
        (7, crate::i18n::tr(&locale, "ui.trends.period7d")),
        (30, crate::i18n::tr(&locale, "ui.trends.period30d")),
        (90, crate::i18n::tr(&locale, "ui.trends.period90d")),
    ] {
        period_buttons = period_buttons.child(button_dark_px3(
            format!("trends-period-{days_value}"),
            label,
            state.period_days == days_value,
            t,
            move |s, _| {
                s.pages.trends.period_days = days_value;
                refresh_trends(s);
            },
        ));
    }
    let category_label = if state.category_index == 0 {
        crate::i18n::tr(&locale, "common.all").into()
    } else {
        cats.get(state.category_index - 1)
            .map(|cat| cat.path.join(" > "))
            .unwrap_or_else(|| crate::i18n::tr(&locale, "common.all").into())
    };
    let category_control = row()
        .center_y()
        .gap(6.0)
        .child(
            text(crate::i18n::tr(&locale, "activity.showCategory"))
                .font(type_::label())
                .color(t.quiet),
        )
        .child(select_like(
            "trends-category",
            category_label,
            200.0,
            t,
            move |s, _| {
                s.pages.trends.category_menu_open = !s.pages.trends.category_menu_open;
                s.pages.trends.host_menu_open = false;
            },
        ));
    let mut controls = row().center_y().gap(10.0).flex_wrap().child(period_buttons);
    if hosts.len() > 1 {
        controls = controls.child(clickable_chip(
            "trends-host",
            host.clone()
                .unwrap_or_else(|| crate::i18n::tr(&locale, "common.all").into()),
            t,
            move |s, _| {
                s.pages.trends.host_menu_open = !s.pages.trends.host_menu_open;
                s.pages.trends.category_menu_open = false;
            },
        ));
    }
    controls = controls.child(category_control);
    let subtitle = format!(
        "{} {} {} {}",
        crate::i18n::tr(&locale, "ui.trends.comparing"),
        current_label,
        crate::i18n::tr(&locale, "ui.trends.vs"),
        previous_label
    );
    let mut root = page_card("page-trends", t).child(ui::page_header(
        crate::i18n::tr(&locale, "nav.trends"),
        Some(subtitle),
        controls,
        t,
    ));
    if state.host_menu_open && hosts.len() > 1 {
        let mut menu = col()
            .key("trends-host-menu")
            .w(220.0)
            .mt(6.0)
            .padding(4.0)
            .radius(crate::ui::RADIUS_OVERLAY)
            .fill(t.surface)
            .border(1.0, t.rule_strong)
            .gap(2.0);
        for option in &hosts {
            let selected_host = option.clone();
            let active = host.as_ref() == Some(option);
            menu = menu.child(button_dark_px3(
                format!("trends-host-option-{option}"),
                option.clone(),
                active,
                t,
                move |s, _| {
                    s.set_route(crate::routes::Route::Trends {
                        host: Some(selected_host.clone()),
                    });
                    s.pages.trends.host_menu_open = false;
                    refresh_trends(s);
                },
            ));
        }
        root = root.child(menu);
    }
    if state.category_menu_open {
        let mut options = cats
            .iter()
            .enumerate()
            .map(|(index, cat)| (index + 1, cat.path.join(" > ")))
            .collect::<Vec<_>>();
        options.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        let mut menu = col()
            .key("trends-category-menu")
            .w(280.0)
            .mt(6.0)
            .padding(4.0)
            .radius(crate::ui::RADIUS_OVERLAY)
            .fill(t.surface)
            .border(1.0, t.rule_strong)
            .gap(2.0)
            .child(button_dark_px3(
                "trends-category-option-all",
                crate::i18n::tr(&locale, "common.all"),
                state.category_index == 0,
                t,
                |s, _| {
                    s.pages.trends.category_index = 0;
                    s.pages.trends.category_menu_open = false;
                    refresh_trends(s);
                },
            ));
        for (index, label) in options {
            menu = menu.child(button_dark_px3(
                format!("trends-category-option-{index}"),
                label,
                state.category_index == index,
                t,
                move |s, _| {
                    s.pages.trends.category_index = index;
                    s.pages.trends.category_menu_open = false;
                    refresh_trends(s);
                },
            ));
        }
        root = root.child(menu);
    }
    if !has_required {
        return root.child(
            info_alert(
                format!(
                    "{} aw-watcher-window and aw-watcher-afk {}",
                    crate::i18n::tr(&locale, "ui.trends.noHost"),
                    crate::i18n::tr(&locale, "extraViews.trends.toUse")
                ),
                t,
            )
            .mt(16.0),
        );
    }
    if data.is_none() {
        root = root.child(
            row()
                .center_y()
                .gap(8.0)
                .mt(18.0)
                .child(text("◌").font(type_::body()).color(t.text_muted))
                .child(
                    text({
                        let days = period_days.to_string();
                        crate::i18n::interpolate(
                            crate::i18n::tr(&locale, "ui.trends.computing"),
                            &[("days", &days)],
                        )
                    })
                    .font(type_::label())
                    .color(t.text_muted),
                ),
        );
        return root.on_mount(|s: &mut AppState, _tx: &mut rune::Tx| {
            refresh_trends(s);
        });
    }

    let vs_previous = crate::i18n::interpolate(
        crate::i18n::tr(&locale, "ui.trends.vsPrevious"),
        &[("days", &period_days.to_string())],
    );
    root = root.child(
        ui::stat_strip(
            "trends-stats",
            t,
            vec![
                ui::stat(
                    crate::i18n::tr(&locale, "ui.trends.activeTime"),
                    localized_duration(&locale, current.total),
                    Some(active_time_comparison(
                        &locale,
                        &vs_previous,
                        current.total,
                        previous.total,
                    )),
                    t,
                ),
                ui::stat(
                    crate::i18n::tr(&locale, "ui.trends.dailyAverage"),
                    localized_duration(&locale, avg),
                    Some(daily_average_comparison(&locale, avg, avg_prev)),
                    t,
                ),
                ui::stat(
                    crate::i18n::tr(&locale, "ui.trends.mostActiveDay"),
                    busiest
                        .map(|(date, _)| format_weekday_date(date, &locale))
                        .unwrap_or_else(|| "—".into()),
                    Some(
                        busiest
                            .map(|(_, seconds)| {
                                format!(
                                    "{} {}",
                                    localized_duration(&locale, seconds),
                                    crate::i18n::tr(&locale, "ui.trends.onThisDay")
                                )
                            })
                            .unwrap_or_default(),
                    ),
                    t,
                ),
            ],
        )
        .mt(6.0),
    );

    let chart_title = if state.group_by == TrendGroupBy::Week {
        crate::i18n::tr(&locale, "ui.trends.timePerWeek")
    } else {
        crate::i18n::tr(&locale, "ui.trends.timePerDay")
    };
    let group_buttons = row()
        .center_y()
        .gap(4.0)
        .child(button_dark_px3(
            "trends-group-day",
            crate::i18n::tr(&locale, "ui.trends.groupByDay"),
            state.group_by == TrendGroupBy::Day,
            t,
            |s, _| {
                s.pages.trends.group_by = TrendGroupBy::Day;
            },
        ))
        .child(button_dark_px3(
            "trends-group-week",
            crate::i18n::tr(&locale, "ui.trends.groupByWeek"),
            state.group_by == TrendGroupBy::Week,
            t,
            |s, _| {
                s.pages.trends.group_by = TrendGroupBy::Week;
            },
        ));
    let chart_caption = if state.group_by == TrendGroupBy::Week {
        crate::i18n::tr(&locale, "ui.trends.chartCaptionWeek")
    } else {
        crate::i18n::tr(&locale, "ui.trends.chartCaptionDay")
    };
    let mut chart_section = ui::sheet_section("trends-chart-section", t)
        .mt(4.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(12.0)
                .flex_wrap()
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(text(chart_title).font(type_::h4()).color(t.text))
                        .child(
                            text(chart_caption)
                                .font(type_::label())
                                .color(t.quiet)
                                .wrap(),
                        ),
                )
                .child(group_buttons),
        );
    let fallback_width = 900.0;
    let chart_width = if state.chart_width > 10.0 {
        state.chart_width
    } else {
        fallback_width
    };
    let mut legend_cats = current.by_category.values().collect::<Vec<_>>();
    legend_cats.sort_by(|a, b| b.2.total_cmp(&a.2));
    if !legend_cats.is_empty() {
        let mut legend = row()
            .w_full()
            .flex_wrap()
            .center_y()
            .gap(16.0)
            .pt(2.0)
            .pb(2.0);
        let total_cats = legend_cats.len();
        for (path, color, seconds) in legend_cats.into_iter().take(6) {
            legend = legend.child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(crate::ui::category_swatch(
                        crate::theme::ledger_category_fill(*color, &t),
                    ))
                    .child(
                        text(category_path_label(&locale, path))
                            .font(type_::label())
                            .color(t.text_muted),
                    )
                    .child(
                        text(crate::model::format_duration_compact(*seconds, &locale))
                            .font(type_::label())
                            .color(t.quiet),
                    ),
            );
        }
        if total_cats > 6 {
            let count = (total_cats - 6).to_string();
            legend = legend.child(
                text(crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "ui.trends.moreCategories"),
                    &[("count", &count)],
                ))
                .font(type_::label())
                .color(t.quiet),
            );
        }
        chart_section = chart_section.child(legend);
    }
    let chart_frame = el()
        .key("trends-chart-frame")
        .w_full()
        .child(stacked_barchart(&grouped, chart_width, &locale, t))
        .on_layout(|s: &mut AppState, [_x, _y, w, _h]| {
            if (s.pages.trends.chart_width - w).abs() > 0.5 {
                s.pages.trends.chart_width = w;
            }
        });
    chart_section = chart_section.child(chart_frame);
    root = root.child(chart_section);
    root = root.child(
        ui::sheet_section("trends-changes-section", t)
            .gap(4.0)
            .child(
                row().w_full().items_baseline().gap(10.0).flex_wrap().child(
                    text(crate::i18n::tr(&locale, "ui.trends.topChanges"))
                        .font(type_::h4())
                        .color(t.text),
                ),
            )
            .child(trends_table(state, &current, &previous, &locale, t)),
    );
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busiest_day_keeps_first_tie_like_upstream() {
        let first = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let second = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let mut tied = PeriodBucket::default();
        tied.total = 120.0;
        assert_eq!(
            busiest_day(&[(first, tied.clone()), (second, tied)]),
            Some((first, 120.0))
        );
    }

    #[test]
    fn busiest_day_uses_strictly_later_maximum() {
        let first = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let second = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let mut low = PeriodBucket::default();
        low.total = 120.0;
        let mut high = PeriodBucket::default();
        high.total = 121.0;
        assert_eq!(
            busiest_day(&[(first, low), (second, high)]),
            Some((second, 121.0))
        );
    }
    fn category_row_order(rt: &rune::Runtime<AppState>) -> Vec<String> {
        let mut rows = rt
            .elements()
            .into_iter()
            .filter_map(|element| {
                let text = element.text?;
                ["Alpha", "Beta", "Zed"]
                    .contains(&text.as_str())
                    .then_some((element.rect[1], text))
            })
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, text)| text).collect()
    }

    fn sorting_fixture() -> (PeriodBucket, PeriodBucket) {
        let mut current = PeriodBucket::default();
        for (name, seconds) in [("Zed", 1000.0), ("Alpha", 500.0)] {
            current
                .by_category
                .insert(name.into(), (vec![name.into()], rgb(0, 0, 0), seconds));
        }
        let mut previous = PeriodBucket::default();
        previous
            .by_category
            .insert("Beta".into(), (vec!["Beta".into()], rgb(0, 0, 0), 400.0));
        (current, previous)
    }

    fn sorting_view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
        let (current, previous) = sorting_fixture();
        trends_table(
            &s.pages.trends,
            &current,
            &previous,
            "en",
            crate::theme::theme(false),
        )
    }

    #[test]
    fn trends_table_headers_sort_like_bootstrapvue() {
        let app = AppState::new("http://server".into());
        let mut rt =
            rune::Runtime::new(app, sorting_view, (900.0, 500.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert_eq!(category_row_order(&rt), vec!["Zed", "Alpha", "Beta"]);

        rt.click("trends-sort-category");
        rt.frame(0.016);
        assert_eq!(category_row_order(&rt), vec!["Alpha", "Beta", "Zed"]);
        assert_eq!(rt.state.pages.trends.sort_key, TrendSortKey::Category);
        assert!(!rt.state.pages.trends.sort_desc);

        rt.click("trends-sort-category");
        rt.frame(0.016);
        assert_eq!(category_row_order(&rt), vec!["Zed", "Beta", "Alpha"]);
        assert!(rt.state.pages.trends.sort_desc);

        rt.click("trends-sort-current");
        rt.frame(0.016);
        assert_eq!(category_row_order(&rt), vec!["Beta", "Alpha", "Zed"]);
        assert_eq!(rt.state.pages.trends.sort_key, TrendSortKey::Current);
        assert!(!rt.state.pages.trends.sort_desc);
    }

    #[test]
    fn zero_previous_period_uses_clear_stats_copy() {
        assert_eq!(
            active_time_comparison("en", "vs previous 7 days", 3600.0, 0.0),
            "No prior activity"
        );
        assert_eq!(
            daily_average_comparison("en", 600.0, 0.0),
            "No prior activity"
        );
        assert_eq!(daily_average_comparison("en", 0.0, 0.0), "0 per day");
        assert_eq!(
            daily_average_comparison("en", 1200.0, 600.0),
            "+100% per day"
        );
    }
}
