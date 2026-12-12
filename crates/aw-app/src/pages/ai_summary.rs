use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::theme::awtype as type_;
use chrono::{Local, TimeZone, Utc};
use rune::prefs::Prefs;
use rune::{Cx, El, Latest, TextEdit, col, el, row, spacer, text};
use serde_json::json;

use crate::AppState;
use crate::shell::{page_card, page_title, section_title};
use crate::theme::AwTheme;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{alert, button, input, outline_button, select_menu};

const DEFAULT_PROMPT: &str = "Based on the following activity data, provide a concise summary of how I spent my time. Highlight the main activities, identify focus areas, and suggest any observations about productivity patterns.";

pub(crate) enum SummaryGeneration {
    Success { context: String, response: String },
    ProviderError { context: String, error: String },
    Error(String),
}

pub struct State {
    /// Upstream `selectedHost`: a hostname identity, not a dropdown position.
    /// Empty means the first desktop host once buckets have loaded.
    pub hostname: String,
    pub date_range: usize,
    pub provider: usize,
    pub api_key: TextEdit,
    pub model: TextEdit,
    pub prompt: TextEdit,
    pub exclude_uncategorized: bool,
    pub exclude_private: bool,
    pub(crate) loading: RefCell<bool>,
    pub(crate) error: RefCell<String>,
    pub(crate) aggregated: RefCell<String>,
    pub(crate) response: RefCell<String>,
    pub data_visible: bool,
    pub copied: bool,
    pub(crate) copied_at: Option<Instant>,
    pub loader: Latest<(u64, SummaryGeneration)>,
    invocation_version: u64,
    /// Live cancellation token read by the worker after aggregation but before
    /// any provider request, matching upstream's post-aggregation currency check.
    invocation_token: Arc<AtomicU64>,
    invocation_fingerprint: Option<u64>,
}

fn prefs() -> Prefs {
    Prefs::open("net.activitywatch.rune")
}

fn persist_ai_config(provider: usize, model: &str) {
    // Deliberately mirrors upstream: provider and model persist, the API key
    // never does.
    let _ = prefs().set("aw-ai-provider", &provider.to_string());
    let _ = prefs().set("aw-ai-model", &model.to_string());
}

impl Default for State {
    fn default() -> Self {
        let provider = prefs()
            .get::<String>("aw-ai-provider")
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|provider| *provider <= 1)
            .unwrap_or(0);
        let default_model = if provider == 1 {
            "claude-haiku-4-5-20251001"
        } else {
            "gpt-4o-mini"
        };
        let model = TextEdit::new(
            &prefs()
                .get::<String>("aw-ai-model")
                .filter(|model| !model.trim().is_empty())
                .unwrap_or_else(|| default_model.into()),
        );
        let prompt = TextEdit::new(DEFAULT_PROMPT);
        Self {
            hostname: String::new(),
            date_range: 0,
            provider,
            api_key: TextEdit::default(),
            model,
            prompt,
            exclude_uncategorized: false,
            exclude_private: true,
            loading: RefCell::new(false),
            error: RefCell::new(String::new()),
            aggregated: RefCell::new(String::new()),
            response: RefCell::new(String::new()),
            data_visible: false,
            copied: false,
            copied_at: None,
            loader: Latest::default(),
            invocation_version: 0,
            invocation_token: Arc::new(AtomicU64::new(0)),
            invocation_fingerprint: None,
        }
    }
}

fn form_legend(label: &'static str, t: AwTheme) -> El {
    text(label)
        .font(rune::tok::TextStyle {
            weight: 700.0,
            ..type_::body()
        })
        .color(t.text)
        .w_full()
        .pb(7.0)
}

fn checkbox_line(
    key: &'static str,
    label: &'static str,
    checked: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut rune::Tx) + 'static,
) -> El {
    let fallback_label;
    let accessible_label = if label.is_empty() {
        fallback_label = key.replace('-', " ");
        fallback_label.as_str()
    } else {
        label
    };
    el().key(key)
        .role("checkbox")
        .label(accessible_label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .size(16.0, 16.0)
        .radius(2.0)
        .border(1.0, if checked { t.primary } else { t.border })
        .fill(if checked { t.primary } else { t.surface })
        .center()
        .child(if checked {
            text("✓")
                .font(rune::tok::TextStyle::new(10.0, 700.0))
                .color(rune::Color::WHITE)
        } else {
            text("").font(rune::tok::TextStyle::new(10.0, 700.0))
        })
        .on_press(on_press)
}

fn dismissible_error_alert(message: String, t: AwTheme) -> El {
    let bg = crate::theme::rgb(248, 215, 218);
    let border = crate::theme::rgb(245, 198, 203);
    let fg = crate::theme::rgb(114, 28, 36);
    el().key(format!("ai-error-{message}"))
        .w_full()
        .px(20.0)
        .py(12.0)
        .radius(4.0)
        .fill(bg)
        .border(1.0, border)
        .border_layout()
        .child(
            row()
                .w_full()
                .items_start()
                .child(text(message).font(type_::body()).color(fg).w(900.0).wrap())
                .child(crate::pages::event_editor_datetime::modal_close_button(
                    "ai-error-close",
                    t,
                    |s: &mut AppState, _tx: &mut rune::Tx| {
                        s.pages.ai_summary.error.borrow_mut().clear();
                    },
                )),
        )
        .mb(16.0)
}

fn desktop_hostnames(core: &crate::model::CoreData) -> Vec<String> {
    let mut hosts = core
        .buckets
        .values()
        .filter(|bucket| {
            bucket._type == "currentwindow" && !bucket.id.starts_with("aw-watcher-android")
        })
        .map(|bucket| bucket.hostname.clone())
        .collect::<Vec<_>>();
    hosts.sort();
    hosts.dedup();
    hosts
}

fn window_bucket(core: &crate::model::CoreData, host: &str) -> Option<String> {
    let mut buckets = core
        .buckets
        .values()
        .filter(|bucket| {
            bucket.hostname == host
                && bucket._type == "currentwindow"
                && !bucket.id.starts_with("aw-watcher-android")
        })
        .collect::<Vec<_>>();
    buckets.sort_by(|left, right| left.id.cmp(&right.id));
    buckets.first().map(|bucket| bucket.id.clone())
}

fn afk_bucket(core: &crate::model::CoreData, host: &str) -> Option<String> {
    let mut buckets = core
        .buckets
        .values()
        .filter(|bucket| bucket.hostname == host && bucket._type == "afkstatus")
        .collect::<Vec<_>>();
    buckets.sort_by(|left, right| left.id.cmp(&right.id));
    buckets.first().map(|bucket| bucket.id.clone())
}

fn browser_buckets(core: &crate::model::CoreData, host: &str) -> (Vec<String>, bool) {
    let mut direct = Vec::new();
    let mut unknown = Vec::new();
    for bucket in core.buckets.values() {
        if bucket._type == "web.tab.current" {
            if bucket.hostname == host {
                direct.push(bucket.id.clone());
            } else if bucket.hostname == "unknown" {
                unknown.push(bucket.id.clone());
            }
        }
    }
    let fallback = direct.is_empty() && !unknown.is_empty();
    if fallback {
        direct.extend(unknown);
    }
    (direct, fallback)
}

fn decoded_array(value: Option<&serde_json::Value>) -> Vec<serde_json::Value> {
    match value {
        Some(serde_json::Value::String(raw)) => serde_json::from_str::<serde_json::Value>(raw)
            .ok()
            .and_then(|decoded| decoded.as_array().cloned())
            .unwrap_or_default(),
        Some(value) => value.as_array().cloned().unwrap_or_default(),
        None => Vec::new(),
    }
}

fn category_entry_name(entry: &serde_json::Value) -> Option<Vec<String>> {
    Some(
        entry
            .get("name")?
            .as_array()?
            .iter()
            .filter_map(|part| part.as_str().map(str::to_string))
            .collect(),
    )
}

/// Metadata-preserving equivalent of upstream `mergeCategorySets` over active
/// sets in priority order. The query helpers consume only rules, but AI
/// Summary's privacy filter needs each effective category's `data.private`.
fn effective_category_entries(settings: &serde_json::Value) -> Vec<serde_json::Value> {
    let sets = decoded_array(settings.get("category_sets"));
    let active_ids = decoded_array(settings.get("active_set_ids"))
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect::<Vec<_>>();
    if !sets.is_empty() && !active_ids.is_empty() {
        let ordered = active_ids
            .iter()
            .filter_map(|id| {
                sets.iter().find(|set| {
                    set.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str())
                })
            })
            .collect::<Vec<_>>();
        if !ordered.is_empty() {
            let hidden = ordered[0]
                .get("tombstones")
                .and_then(serde_json::Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|name| name.as_str().map(str::to_string))
                        .collect::<HashSet<_>>()
                })
                .unwrap_or_default();
            let mut seen = HashSet::new();
            let mut merged = Vec::new();
            for (index, set) in ordered.iter().enumerate() {
                for category in decoded_array(set.get("categories")) {
                    let Some(name) = category_entry_name(&category) else {
                        continue;
                    };
                    let key = serde_json::to_string(&name).unwrap_or_default();
                    if !seen.contains(&key) && (index == 0 || !hidden.contains(&key)) {
                        seen.insert(key);
                        merged.push(category);
                    }
                }
            }
            return merged;
        }
    }
    decoded_array(settings.get("classes"))
}

fn private_categories(settings: &serde_json::Value) -> Vec<Vec<String>> {
    effective_category_entries(settings)
        .iter()
        .filter(|class| {
            class
                .get("data")
                .and_then(|d| d.get("private"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .filter_map(|class| {
            class.get("name")?.as_array().map(|parts| {
                parts
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

fn under(category: &[String], parent: &[String]) -> bool {
    parent.len() <= category.len()
        && parent
            .iter()
            .enumerate()
            .all(|(i, p)| category.get(i) == Some(p))
}

fn add_daily_seconds(
    daily: &mut BTreeMap<String, f64>,
    start: chrono::DateTime<Utc>,
    duration: chrono::Duration,
) {
    let mut cursor = start;
    let mut remaining_ms = duration.num_milliseconds().max(0);
    while remaining_ms > 0 {
        let local = cursor.with_timezone(&Local);
        let next_date = local.date_naive() + chrono::Duration::days(1);
        let next_midnight = next_date
            .and_hms_opt(0, 0, 0)
            .and_then(|naive| Local.from_local_datetime(&naive).single())
            .map(|midnight| midnight.with_timezone(&Utc));
        let until_midnight = next_midnight
            .map(|midnight| (midnight - cursor).num_milliseconds())
            .filter(|milliseconds| *milliseconds > 0)
            .unwrap_or(remaining_ms);
        let segment_ms = remaining_ms.min(until_midnight).max(1);
        *daily
            .entry(local.format("%Y-%m-%d").to_string())
            .or_default() += segment_ms as f64 / 1000.0;
        cursor += chrono::Duration::milliseconds(segment_ms);
        remaining_ms -= segment_ms;
    }
}

fn json_duration(event: &serde_json::Value) -> f64 {
    event
        .get("duration")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

fn json_data_string<'a>(event: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    event.get("data")?.get(key)?.as_str()
}

fn json_nonempty_data_string<'a>(event: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    json_data_string(event, key).filter(|value| !value.is_empty())
}

fn json_category(event: &serde_json::Value) -> Option<Vec<String>> {
    event
        .get("data")?
        .get("$category")?
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.as_str().map(str::to_string))
                .collect()
        })
}

fn category_or_uncategorized(category: Option<Vec<String>>) -> Vec<String> {
    category.unwrap_or_else(|| vec!["Uncategorized".into()])
}

fn is_uncategorized(category: Option<&[String]>) -> bool {
    match category {
        None => true,
        Some(category) => category.is_empty() || category == ["Uncategorized"],
    }
}

fn upstream_under_category(category: &[String], parent: &[String]) -> bool {
    !parent.is_empty() && under(category, parent)
}

fn context_duration(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{}s", seconds.round() as i64)
    } else if seconds < 3600.0 {
        format!("{}m", (seconds / 60.0).round() as i64)
    } else {
        let hours = (seconds / 3600.0).floor() as i64;
        let minutes = (((seconds % 3600.0) / 60.0).round()) as i64;
        if minutes > 0 {
            format!("{hours}h {minutes}m")
        } else {
            format!("{hours}h")
        }
    }
}

fn context_share(value: f64) -> String {
    format!("{}%", (value * 100.0).round() as i64)
}

fn bump_duration(entries: &mut Vec<(String, f64)>, key: String, seconds: f64) {
    if let Some((_, duration)) = entries.iter_mut().find(|(existing, _)| *existing == key) {
        *duration += seconds;
    } else {
        entries.push((key, seconds));
    }
}

fn bump_category_duration(entries: &mut Vec<(Vec<String>, f64)>, key: Vec<String>, seconds: f64) {
    if let Some((_, duration)) = entries.iter_mut().find(|(existing, _)| *existing == key) {
        *duration += seconds;
    } else {
        entries.push((key, seconds));
    }
}

fn json_event_time(event: &serde_json::Value) -> Option<(chrono::DateTime<Utc>, f64)> {
    let timestamp = event.get("timestamp")?.as_str()?;
    let start = chrono::DateTime::parse_from_rfc3339(timestamp)
        .ok()?
        .with_timezone(&Utc);
    Some((start, json_duration(event)))
}

fn add_daily_json_seconds(daily: &mut BTreeMap<String, f64>, event: &serde_json::Value) {
    let seconds = json_duration(event);
    if seconds <= 0.0 {
        return;
    }
    let Some((start, _)) = json_event_time(event) else {
        *daily.entry("unknown".into()).or_default() += seconds;
        return;
    };
    add_daily_seconds(
        daily,
        start,
        chrono::Duration::milliseconds((seconds * 1000.0) as i64),
    );
}

fn focus_stats_json(events: &[serde_json::Value]) -> (usize, usize, f64, f64) {
    let mut blocks = Vec::new();
    let mut app_switches = 0usize;
    let mut current_app: Option<String> = None;
    let mut current_duration = 0.0;
    let mut previous_end: Option<f64> = None;

    for event in events {
        let app = json_nonempty_data_string(event, "app")
            .unwrap_or("unknown")
            .to_string();
        if current_app.as_deref().is_some_and(|current| current != app) {
            app_switches += 1;
        }
        let (start_seconds, duration) = json_event_time(event)
            .map(|(start, duration)| (start.timestamp_millis() as f64 / 1000.0, duration))
            .unwrap_or((0.0, json_duration(event)));
        let contiguous = current_app.as_deref() == Some(app.as_str())
            && previous_end.is_some_and(|end| start_seconds - end <= 1.0);
        if contiguous {
            current_duration += duration;
        } else {
            if current_app.is_some() {
                blocks.push(current_duration);
            }
            current_app = Some(app);
            current_duration = duration;
        }
        previous_end = Some(start_seconds + duration);
    }
    if current_app.is_some() {
        blocks.push(current_duration);
    }
    blocks.sort_by(|a, b| a.total_cmp(b));
    let median = if blocks.is_empty() {
        0.0
    } else if blocks.len() % 2 == 1 {
        blocks[(blocks.len() - 1) / 2]
    } else {
        (blocks[blocks.len() / 2 - 1] + blocks[blocks.len() / 2]) / 2.0
    };
    (
        app_switches,
        blocks.len(),
        blocks.iter().copied().fold(0.0, f64::max),
        median,
    )
}

fn truncation_note(
    total: usize,
    shown: usize,
    entries_seconds: impl Iterator<Item = f64>,
) -> String {
    format!(
        "(+{} more, {})",
        total.saturating_sub(shown),
        context_duration(entries_seconds.sum())
    )
}

/// Port of upstream `buildActivityContext` + `formatActivityContext`: the
/// exported context contains only derived statistics, uses server-computed
/// `$category`/`$domain` fields, truncates each section at upstream limits,
/// and formats durations in upstream's coarse minute/hour form.
fn format_activity_context(
    events: &[serde_json::Value],
    domain_events: &[serde_json::Value],
    tracked_seconds: f64,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
    host: &str,
    timezone: &str,
    exclude_uncategorized: bool,
    private_categories: &[Vec<String>],
) -> String {
    let active_seconds = events.iter().map(json_duration).sum::<f64>();
    let mut kept = Vec::new();
    let mut excluded_keys = HashSet::new();
    let mut excluded_seconds = 0.0;
    for event in events {
        let category = json_category(event);
        let exclude_uncategorized_hit =
            exclude_uncategorized && is_uncategorized(category.as_deref());
        let private_hit = category.as_deref().is_some_and(|category| {
            private_categories
                .iter()
                .any(|parent| upstream_under_category(category, parent))
        });
        if exclude_uncategorized_hit || private_hit {
            excluded_seconds += json_duration(event);
            excluded_keys.insert(
                serde_json::to_string(&category_or_uncategorized(category)).unwrap_or_default(),
            );
        } else {
            kept.push(event.clone());
        }
    }
    let exported_seconds = kept.iter().map(json_duration).sum::<f64>();

    let mut apps: Vec<(String, f64, HashSet<String>)> = Vec::new();
    for event in &kept {
        let app = json_nonempty_data_string(event, "app")
            .unwrap_or("unknown")
            .to_string();
        let seconds = json_duration(event);
        if let Some((_, duration, titles)) =
            apps.iter_mut().find(|(existing, _, _)| *existing == app)
        {
            *duration += seconds;
            if let Some(title) = json_data_string(event, "title").filter(|title| !title.is_empty())
            {
                titles.insert(title.to_string());
            }
        } else {
            let mut titles = HashSet::new();
            if let Some(title) = json_data_string(event, "title").filter(|title| !title.is_empty())
            {
                titles.insert(title.to_string());
            }
            apps.push((app, seconds, titles));
        }
    }
    apps.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut categories: Vec<(Vec<String>, f64)> = Vec::new();
    for event in &kept {
        bump_category_duration(
            &mut categories,
            category_or_uncategorized(json_category(event)),
            json_duration(event),
        );
    }
    categories.sort_by(|a, b| b.1.total_cmp(&a.1));

    let privacy_filter_active = exclude_uncategorized || !private_categories.is_empty();
    let mut domains: Vec<(String, f64)> = Vec::new();
    if !privacy_filter_active {
        for event in domain_events {
            if let Some(domain) = json_nonempty_data_string(event, "$domain") {
                bump_duration(&mut domains, domain.to_string(), json_duration(event));
            }
        }
    }
    let domain_total = domains.iter().map(|(_, seconds)| *seconds).sum::<f64>();
    domains.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut daily = BTreeMap::new();
    for event in &kept {
        add_daily_json_seconds(&mut daily, event);
    }

    let days = ((end - start).num_milliseconds() as f64 / 86_400_000.0)
        .round()
        .max(1.0) as i64;
    let active_share = if tracked_seconds > 0.0 {
        Some(active_seconds / tracked_seconds)
    } else {
        None
    };
    let privacy_coverage = if active_seconds > 0.0 {
        exported_seconds / active_seconds
    } else {
        1.0
    };

    let mut lines = vec![
        format!(
            "Activity context — {} to {} ({days} day(s), {timezone})",
            start.format("%Y-%m-%d"),
            end.format("%Y-%m-%d")
        ),
        format!("Host(s): {host}"),
        format!(
            "Tracked: {} — active after AFK filtering: {} ({})",
            context_duration(tracked_seconds),
            context_duration(active_seconds),
            active_share
                .map(context_share)
                .unwrap_or_else(|| "n/a".into())
        ),
        format!("Summarized below: {}", context_duration(exported_seconds)),
    ];

    if excluded_seconds > 0.0 || !excluded_keys.is_empty() {
        let count = excluded_keys.len();
        lines.push(String::new());
        lines.push(format!(
            "Privacy filter: withheld {} ({} of active time) from {count} excluded {}",
            context_duration(excluded_seconds),
            context_share(1.0 - privacy_coverage),
            if count == 1 { "category" } else { "categories" }
        ));
    }

    if !categories.is_empty() {
        lines.push(String::new());
        lines.push("Categories:".into());
        for (category, seconds) in categories.iter().take(15) {
            lines.push(format!(
                "  {}: {} ({})",
                category.join(" > "),
                context_duration(*seconds),
                context_share(if exported_seconds > 0.0 {
                    seconds / exported_seconds
                } else {
                    0.0
                })
            ));
        }
        if categories.len() > 15 {
            lines.push(format!(
                "  {}",
                truncation_note(
                    categories.len(),
                    15,
                    categories.iter().skip(15).map(|(_, seconds)| *seconds)
                )
            ));
        }
    }

    if !apps.is_empty() {
        lines.push(String::new());
        lines.push(
            "Applications (distinct-title count in parentheses; titles not included):".into(),
        );
        for (app, seconds, titles) in apps.iter().take(15) {
            lines.push(format!(
                "  {app}: {} ({}, {} titles)",
                context_duration(*seconds),
                context_share(if exported_seconds > 0.0 {
                    seconds / exported_seconds
                } else {
                    0.0
                }),
                titles.len()
            ));
        }
        if apps.len() > 15 {
            lines.push(format!(
                "  {}",
                truncation_note(
                    apps.len(),
                    15,
                    apps.iter().skip(15).map(|(_, seconds, _)| *seconds)
                )
            ));
        }
    }

    if !domains.is_empty() {
        lines.push(String::new());
        lines.push("Browser domains (host only, no paths or query strings):".into());
        for (domain, seconds) in domains.iter().take(10) {
            lines.push(format!(
                "  {domain}: {} ({})",
                context_duration(*seconds),
                context_share(if domain_total > 0.0 {
                    seconds / domain_total
                } else {
                    0.0
                })
            ));
        }
        if domains.len() > 10 {
            lines.push(format!(
                "  {}",
                truncation_note(
                    domains.len(),
                    10,
                    domains.iter().skip(10).map(|(_, seconds)| *seconds)
                )
            ));
        }
    }

    if !daily.is_empty() {
        lines.push(String::new());
        lines.push("Active time per day:".into());
        for (date, seconds) in daily {
            lines.push(format!("  {date}: {}", context_duration(seconds)));
        }
    }

    let (app_switches, block_count, longest, median) = focus_stats_json(&kept);
    lines.push(String::new());
    lines.push("Focus:".into());
    lines.push(format!(
        "  App switches: {app_switches} across {block_count} block(s)"
    ));
    lines.push(format!(
        "  Longest uninterrupted block: {}",
        context_duration(longest)
    ));
    lines.push(format!("  Median block: {}", context_duration(median)));
    lines.join("\n")
}

pub fn build_context(
    core: &crate::model::CoreData,
    server_url: &str,
    host: &str,
    days: i64,
    exclude_uncategorized: bool,
    exclude_private: bool,
) -> Result<String, String> {
    let bucket = window_bucket(core, host)
        .ok_or_else(|| format!("No window-watcher bucket found for host: {host}"))?;
    let end = Utc::now();
    let start = end - chrono::Duration::days(days);
    let afk_bucket = afk_bucket(core, host).unwrap_or_default();
    let (browser_bucket_ids, browser_fallback_used) = browser_buckets(core, host);
    let params = crate::canonical_queries::DesktopQueryParams {
        bid_window: bucket,
        bid_afk: afk_bucket.clone(),
        // Upstream passes `Boolean(afkBucketId)`: with no AFK bucket the
        // canonical window events remain unfiltered rather than disappearing.
        filter_afk: !afk_bucket.is_empty(),
        always_active_pattern: None,
        base: crate::canonical_queries::BaseQueryParams {
            categories: Some(crate::api::classes_for_query_from_settings(&core.settings)),
            bid_browsers: browser_bucket_ids,
            bid_browsers_omitted: false,
            ..Default::default()
        },
    };
    let query = crate::canonical_queries::analysis_context_query(&params).join("\n");
    let mut results = crate::api::query(server_url, &query, vec![(start, end)])?;
    let result = results
        .drain(..)
        .next()
        .ok_or_else(|| "analysis context query returned no period result".to_string())?;
    let events = result
        .get("events")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let domain_events = result
        .get("browser_domains")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let tracked_seconds = result
        .get("tracked_duration")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let private = if exclude_private {
        private_categories(&core.settings)
    } else {
        Vec::new()
    };
    let timezone = iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into());
    let output = format_activity_context(
        &events,
        &domain_events,
        tracked_seconds,
        start,
        end,
        host,
        &timezone,
        exclude_uncategorized,
        &private,
    );
    if browser_fallback_used {
        Ok(format!(
            "NOTE: browser data comes from bucket(s) whose hostname could not be resolved (\"unknown\"), so those domains may belong to a different device.\n{output}"
        ))
    } else {
        Ok(output)
    }
}

fn parse_llm_response(provider: usize, text: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let content = if provider == 1 {
        value.pointer("/content/0/text").and_then(|v| v.as_str())
    } else {
        value
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
    };
    // Upstream uses `?? ''` for both provider response shapes: malformed but
    // successful JSON is an empty completion, not a local synthetic error.
    Ok(content.unwrap_or_default().to_string())
}

fn call_llm(provider: usize, api_key: &str, model: &str, prompt: &str) -> Result<String, String> {
    let body = if provider == 1 {
        json!({"model": if model.trim().is_empty() { "claude-haiku-4-5-20251001" } else { model.trim() }, "max_tokens": 1024, "messages": [{"role":"user","content":prompt}]})
    } else {
        json!({"model": if model.trim().is_empty() { "gpt-4o-mini" } else { model.trim() }, "messages": [{"role":"user","content":prompt}], "max_tokens": 1024})
    };
    let client = reqwest::blocking::Client::new();
    let request = if provider == 1 {
        client
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
    } else {
        client
            .post("https://api.openai.com/v1/chat/completions")
            .header("Authorization", format!("Bearer {api_key}"))
    };
    let response = request
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .map_err(|err| err.to_string())?;
    let status = response.status();
    let text = response.text().map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!(
            "LLM request failed ({}): {}",
            status.as_u16(),
            text.chars().take(200).collect::<String>()
        ));
    }
    parse_llm_response(provider, &text)
}

fn invocation_categories(settings: &serde_json::Value) -> serde_json::Value {
    json!(crate::api::classes_for_query_from_settings(settings))
}

fn effective_host(hosts: &[String], state: &State) -> String {
    if !state.hostname.is_empty() && hosts.iter().any(|host| host == &state.hostname) {
        state.hostname.clone()
    } else {
        hosts.first().cloned().unwrap_or_default()
    }
}

pub(crate) fn invocation_fingerprint(state: &State, core: &crate::model::CoreData) -> u64 {
    let hosts = desktop_hostnames(core);
    let host = effective_host(&hosts, state);
    let (browser_bucket_ids, browser_fallback_used) = browser_buckets(core, &host);
    let days = [7, 30, 90][state.date_range.min(2)];
    let invocation = json!({
        "host": host,
        "days": days,
        "provider": state.provider,
        "apiKey": state.api_key.text,
        "model": state.model.text,
        "prompt": state.prompt.text,
        "excludeUncategorized": state.exclude_uncategorized,
        "privateCategories": private_categories(&core.settings),
        "excludePrivateCategories": state.exclude_private,
        "categories": invocation_categories(&core.settings),
        "windowBucketId": window_bucket(core, &host).unwrap_or_default(),
        "afkBucketId": afk_bucket(core, &host).unwrap_or_default(),
        "browserBuckets": browser_bucket_ids,
        "browserFallbackUsed": browser_fallback_used,
    });
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    invocation.to_string().hash(&mut hasher);
    let fingerprint = hasher.finish();
    fingerprint
}

pub(crate) fn observe_invocation_inputs(state: &mut State, fingerprint: u64) -> bool {
    let changed = state
        .invocation_fingerprint
        .is_some_and(|previous| previous != fingerprint);
    if changed {
        invalidate(state);
    }
    state.invocation_fingerprint = Some(fingerprint);
    changed
}

pub(crate) fn apply_result(state: &mut State, version: u64, result: SummaryGeneration) {
    if version == state.invocation_version {
        match result {
            SummaryGeneration::Success { context, response } => {
                *state.aggregated.borrow_mut() = context;
                *state.response.borrow_mut() = response;
            }
            SummaryGeneration::ProviderError { context, error } => {
                // Upstream assigns aggregatedText immediately after aggregation,
                // before awaiting the provider. A provider failure therefore
                // still leaves the exact sent data available for inspection.
                *state.aggregated.borrow_mut() = context;
                *state.error.borrow_mut() = error;
            }
            SummaryGeneration::Error(error) => *state.error.borrow_mut() = error,
        }
    }
    state.loading.replace(false);
}

fn invocation_is_current(token: &AtomicU64, version: u64) -> bool {
    token.load(Ordering::SeqCst) == version
}

fn invalidate(state: &mut State) {
    state.invocation_version = state.invocation_version.wrapping_add(1);
    state
        .invocation_token
        .store(state.invocation_version, Ordering::SeqCst);
    state.error.borrow_mut().clear();
    state.response.borrow_mut().clear();
    state.aggregated.borrow_mut().clear();
    state.data_visible = false;
    state.copied = false;
    state.copied_at = None;
}

fn generate(s: &mut AppState) {
    let locale = crate::effective_locale(s);
    if *s.pages.ai_summary.loading.borrow() {
        return;
    }
    invalidate(&mut s.pages.ai_summary);
    let hosts = s.core_ready().map(desktop_hostnames).unwrap_or_default();
    let host = effective_host(&hosts, &s.pages.ai_summary);
    if host.is_empty() {
        s.pages.ai_summary.loader.cancel();
        s.pages.ai_summary.loading.replace(false);
        *s.pages.ai_summary.error.borrow_mut() =
            crate::i18n::tr(&locale, "ui.aiSummary.noHost").into();
        return;
    }
    if s.pages.ai_summary.api_key.text.trim().is_empty() {
        s.pages.ai_summary.loader.cancel();
        s.pages.ai_summary.loading.replace(false);
        *s.pages.ai_summary.error.borrow_mut() =
            crate::i18n::tr(&locale, "ui.aiSummary.apiKeyRequired").into();
        return;
    }
    let Some(core) = s.core_ready().cloned() else {
        s.pages.ai_summary.loader.cancel();
        s.pages.ai_summary.loading.replace(false);
        *s.pages.ai_summary.error.borrow_mut() =
            crate::i18n::tr(&locale, "common.requestFailed").into();
        return;
    };
    let days = [7, 30, 90][s.pages.ai_summary.date_range.min(2)];
    let input = {
        let state = &s.pages.ai_summary;
        (
            state.invocation_version,
            s.server_url.clone(),
            core,
            host,
            days,
            state.exclude_uncategorized,
            state.exclude_private,
            state.provider,
            state.api_key.text.trim().to_string(),
            state.model.text.clone(),
            state.prompt.text.clone(),
            Arc::clone(&state.invocation_token),
        )
    };
    s.pages.ai_summary.loading.replace(true);
    s.pages.ai_summary.loader.request(
        input,
        |(
            version,
            server_url,
            core,
            host,
            days,
            exclude_uncategorized,
            exclude_private,
            provider,
            api_key,
            model,
            prompt_text,
            invocation_token,
        )| {
            let result = match build_context(
                &core,
                &server_url,
                &host,
                days,
                exclude_uncategorized,
                exclude_private,
            ) {
                Err(error) => SummaryGeneration::Error(error),
                Ok(context) => {
                    // Latest cannot interrupt a worker already aggregating. Before
                    // the privacy-sensitive provider dispatch, re-read the live
                    // invocation token just as upstream compares the serialized
                    // invocation after `buildContextText` resolves.
                    if !invocation_is_current(&invocation_token, version) {
                        SummaryGeneration::Error("cancelled".into())
                    } else {
                        let prompt = format!("{}\n\n{}", prompt_text, context);
                        match call_llm(provider, &api_key, &model, &prompt) {
                            Ok(response) => SummaryGeneration::Success { context, response },
                            Err(error) => SummaryGeneration::ProviderError { context, error },
                        }
                    }
                }
            };
            (version, result)
        },
    );
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.ai_summary;
    let hosts = s.core_ready().map(desktop_hostnames).unwrap_or_default();
    let private = s
        .core_ready()
        .map(|core| private_categories(&core.settings))
        .unwrap_or_default();
    let error = state.error.borrow().clone();
    let aggregated = state.aggregated.borrow().clone();
    let response = state.response.borrow().clone();
    let loading = *state.loading.borrow();
    let has_key = !state.api_key.text.trim().is_empty() && !hosts.is_empty();
    let host_options: Vec<(String, String)> = hosts
        .iter()
        .map(|host| (host.clone(), host.clone()))
        .collect();

    let mut page = page_card("page-ai_summary", t)
        .child(page_title(crate::i18n::tr(&locale, "ui.aiSummary.title"), t).mb(16.0))
        .child(alert(
            "info",
            crate::i18n::tr(&locale, "ui.aiSummary.privacy"),
            t,
        ))
        .child(
            row()
                .w_full()
                .items_start()
                .mb(16.0)
                .gap(30.0)
                .child(
                    col()
                        .w(343.33334)
                        .pb(16.0)
                        .gap(0.0)
                        .child(form_legend(
                            crate::i18n::tr(&locale, "ui.aiSummary.host"),
                            t,
                        ))
                        .child(
                            select_menu(
                                "ai-host-select",
                                if hosts.is_empty() {
                                    "none".to_string()
                                } else {
                                    effective_host(&hosts, state)
                                },
                                343.33334,
                                host_options,
                                effective_host(&hosts, state),
                                t,
                                |s: &mut AppState, picked, _tx| {
                                    if let Some(host) = picked {
                                        let state = &mut s.pages.ai_summary;
                                        state.hostname = host.to_string();
                                        invalidate(state);
                                        state.data_visible = false;
                                        state.copied = false;
                                    }
                                },
                            )
                            .h(38.0)
                            .px(12.0),
                        ),
                )
                .child(
                    col()
                        .w(343.33334)
                        .pb(16.0)
                        .gap(0.0)
                        .child(form_legend(
                            crate::i18n::tr(&locale, "ui.aiSummary.dateRange"),
                            t,
                        ))
                        .child(
                            select_menu(
                                "ai-range-select",
                                [
                                    crate::i18n::tr(&locale, "common.last7d"),
                                    crate::i18n::tr(&locale, "common.last30d"),
                                    crate::i18n::tr(&locale, "common.last90d"),
                                ][state.date_range.min(2)],
                                343.33334,
                                vec![
                                    ("0".into(), crate::i18n::tr(&locale, "common.last7d").into()),
                                    (
                                        "1".into(),
                                        crate::i18n::tr(&locale, "common.last30d").into(),
                                    ),
                                    (
                                        "2".into(),
                                        crate::i18n::tr(&locale, "common.last90d").into(),
                                    ),
                                ],
                                state.date_range.min(2).to_string(),
                                t,
                                |s: &mut AppState, picked, _tx| {
                                    if let Some(index) =
                                        picked.and_then(|id| id.parse::<usize>().ok())
                                    {
                                        let state = &mut s.pages.ai_summary;
                                        state.date_range = index;
                                        invalidate(state);
                                        state.data_visible = false;
                                        state.copied = false;
                                    }
                                },
                            )
                            .h(38.0)
                            .px(12.0),
                        ),
                )
                .child(
                    col()
                        .w(343.33334)
                        .pb(16.0)
                        .gap(0.0)
                        .child(form_legend(
                            crate::i18n::tr(&locale, "ui.aiSummary.provider"),
                            t,
                        ))
                        .child(
                            select_menu(
                                "ai-provider-select",
                                if state.provider == 1 {
                                    "Anthropic"
                                } else {
                                    "OpenAI"
                                },
                                343.33334,
                                vec![
                                    ("0".into(), "OpenAI".into()),
                                    ("1".into(), "Anthropic".into()),
                                ],
                                state.provider.min(1).to_string(),
                                t,
                                |s: &mut AppState, picked, _tx| {
                                    if let Some(index) =
                                        picked.and_then(|id| id.parse::<usize>().ok())
                                    {
                                        let state = &mut s.pages.ai_summary;
                                        state.provider = index;
                                        // Match upstream: switching provider replaces only
                                        // empty or known-default model names, never a custom one.
                                        let current = state.model.text.trim();
                                        if current.is_empty()
                                            || current == "gpt-4o-mini"
                                            || current == "claude-haiku-4-5-20251001"
                                        {
                                            state.model.replace_text(if index == 1 {
                                                "claude-haiku-4-5-20251001"
                                            } else {
                                                "gpt-4o-mini"
                                            });
                                        }
                                        persist_ai_config(index, &state.model.text);
                                        invalidate(state);
                                        state.data_visible = false;
                                        state.copied = false;
                                    }
                                },
                            )
                            .h(38.0)
                            .px(12.0),
                        ),
                ),
        )
        .child(
            row()
                .w_full()
                .items_start()
                .gap(30.0)
                .mb(16.0)
                .child(
                    col()
                        .w(530.0)
                        .pb(16.0)
                        .gap(0.0)
                        .child(form_legend(
                            crate::i18n::tr(&locale, "ui.aiSummary.apiKey"),
                            t,
                        ))
                        .child(
                            input(
                                "ai-api-key",
                                &state.api_key,
                                "sk-...",
                                530.0,
                                t,
                                |s: &mut AppState| {
                                    invalidate(&mut s.pages.ai_summary);
                                    s.pages.ai_summary.data_visible = false;
                                    s.pages.ai_summary.copied = false;
                                    &mut s.pages.ai_summary.api_key
                                },
                            )
                            .secure(),
                        ),
                )
                .child(
                    col()
                        .w(530.0)
                        .pb(16.0)
                        .gap(0.0)
                        .child(form_legend(
                            crate::i18n::tr(&locale, "ui.aiSummary.model"),
                            t,
                        ))
                        .child(input(
                            "ai-model",
                            &state.model,
                            "e.g. gpt-4o-mini",
                            530.0,
                            t,
                            |s: &mut AppState| {
                                invalidate(&mut s.pages.ai_summary);
                                s.pages.ai_summary.data_visible = false;
                                s.pages.ai_summary.copied = false;
                                persist_ai_config(
                                    s.pages.ai_summary.provider,
                                    &s.pages.ai_summary.model.text,
                                );
                                &mut s.pages.ai_summary.model
                            },
                        )),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(0.0)
                .mb(16.0)
                .child(form_legend(
                    crate::i18n::tr(&locale, "ui.aiSummary.privacyTitle"),
                    t,
                ))
                .child(
                    col()
                        .gap(0.0)
                        .child(
                            row()
                                .center_y()
                                .gap(8.0)
                                .child(checkbox_line(
                                    "ai-exclude-uncat-box",
                                    crate::i18n::tr(&locale, "ui.aiSummary.excludeUncategorized"),
                                    state.exclude_uncategorized,
                                    t,
                                    |s: &mut AppState, _tx: &mut rune::Tx| {
                                        let state = &mut s.pages.ai_summary;
                                        state.exclude_uncategorized = !state.exclude_uncategorized;
                                        invalidate(state);
                                        state.data_visible = false;
                                        state.copied = false;
                                    },
                                ))
                                .child(
                                    text(crate::i18n::tr(
                                        &locale,
                                        "ui.aiSummary.excludeUncategorized",
                                    ))
                                    .font(type_::body())
                                    .color(t.text)
                                    .cursor(rune::Cursor::Pointer)
                                    .on_press(
                                        |s: &mut AppState, _tx: &mut rune::Tx| {
                                            let state = &mut s.pages.ai_summary;
                                            state.exclude_uncategorized =
                                                !state.exclude_uncategorized;
                                            invalidate(state);
                                            state.data_visible = false;
                                            state.copied = false;
                                        },
                                    ),
                                ),
                        )
                        .child(
                            row()
                                .center_y()
                                .gap(8.0)
                                .child(checkbox_line(
                                    "ai-exclude-private-box",
                                    crate::i18n::tr(&locale, "ui.aiSummary.excludePrivate"),
                                    state.exclude_private,
                                    t,
                                    |s: &mut AppState, _tx: &mut rune::Tx| {
                                        let state = &mut s.pages.ai_summary;
                                        state.exclude_private = !state.exclude_private;
                                        invalidate(state);
                                        state.data_visible = false;
                                        state.copied = false;
                                    },
                                ))
                                .child(
                                    text(crate::i18n::tr(&locale, "ui.aiSummary.excludePrivate"))
                                        .font(type_::body())
                                        .color(t.text)
                                        .cursor(rune::Cursor::Pointer)
                                        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
                                            let state = &mut s.pages.ai_summary;
                                            state.exclude_private = !state.exclude_private;
                                            invalidate(state);
                                            state.data_visible = false;
                                            state.copied = false;
                                        }),
                                )
                                .child(
                                    text(if private.is_empty() {
                                        format!(
                                            "({})",
                                            crate::i18n::tr(
                                                &locale,
                                                "ui.aiSummary.noPrivateCategories"
                                            )
                                        )
                                    } else {
                                        format!(
                                            "({})",
                                            private
                                                .iter()
                                                .map(|p| p.join(" > "))
                                                .collect::<Vec<_>>()
                                                .join(", ")
                                        )
                                    })
                                    .font(type_::body())
                                    .color(t.text_muted)
                                    .cursor(rune::Cursor::Pointer)
                                    .on_press(
                                        |s: &mut AppState, _tx: &mut rune::Tx| {
                                            let state = &mut s.pages.ai_summary;
                                            state.exclude_private = !state.exclude_private;
                                            invalidate(state);
                                            state.data_visible = false;
                                            state.copied = false;
                                        },
                                    ),
                                ),
                        ),
                )
                .child(
                    text(crate::i18n::tr(&locale, "ui.aiSummary.browserPrivacyHelp"))
                        .font(rune::tok::TextStyle::new(14.0, 400.0).lh(21.0))
                        .pt(4.0)
                        .color(t.text_muted)
                        .w_full()
                        .wrap(),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(0.0)
                .mb(16.0)
                .child(form_legend(
                    crate::i18n::tr(&locale, "ui.aiSummary.prompt"),
                    t,
                ))
                .child(
                    rune::text_input(&state.prompt, type_::body())
                        .color(t.text)
                        .key("ai-prompt")
                        .role("textbox")
                        .label(crate::i18n::tr(&locale, "ui.aiSummary.prompt"))
                        .w(1090.0)
                        .h(86.0)
                        .px(12.0)
                        .py(6.0)
                        .fill(t.surface)
                        .border(1.0, t.border)
                        .radius(4.0)
                        .on_edit(rune::edit_access(|s: &mut AppState| {
                            invalidate(&mut s.pages.ai_summary);
                            s.pages.ai_summary.data_visible = false;
                            s.pages.ai_summary.copied = false;
                            &mut s.pages.ai_summary.prompt
                        })),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    button(
                        "ai-generate",
                        if loading {
                            crate::i18n::tr(&locale, "ui.aiSummary.generating")
                        } else {
                            crate::i18n::tr(&locale, "ui.aiSummary.generate")
                        },
                        t.primary,
                        has_key && !loading,
                        t,
                        |s: &mut AppState, _tx| generate(s),
                    )
                    .h(38.0)
                    .px(12.0),
                )
                .child(if aggregated.is_empty() {
                    spacer().w(0.0).h(0.0)
                } else {
                    outline_button(
                        "ai-toggle-raw",
                        if state.data_visible {
                            crate::i18n::tr(&locale, "ui.aiSummary.hideRaw")
                        } else {
                            crate::i18n::tr(&locale, "ui.aiSummary.showRaw")
                        },
                        true,
                        t,
                        |s: &mut AppState, _tx| {
                            s.pages.ai_summary.data_visible = !s.pages.ai_summary.data_visible
                        },
                    )
                }),
        );

    if !error.is_empty() {
        page = page.child(dismissible_error_alert(error, t));
    }
    if state.data_visible && !aggregated.is_empty() {
        page = page.child(
            col()
                .w_full()
                .mt(12.0)
                .padding(12.0)
                .fill(t.surface_muted)
                .border(1.0, t.border_light)
                .radius(4.0)
                .child(
                    text(crate::i18n::tr(&locale, "ui.aiSummary.rawData"))
                        .font(type_::label())
                        .color(t.text)
                        .mb(6.0),
                )
                .child(text(aggregated).font(type_::mono_caption()).color(t.text)),
        );
    }
    if !response.is_empty() {
        page = page.child(
            col()
                .w_full()
                .mt(12.0)
                .padding(12.0)
                .fill(t.surface_muted)
                .border(1.0, t.border_light)
                .radius(4.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(section_title(
                            crate::i18n::tr(&locale, "ui.aiSummary.title"),
                            t,
                        ))
                        .child(spacer())
                        .child(outline_button(
                            "ai-copy",
                            if state.copied {
                                crate::i18n::tr(&locale, "ui.aiSummary.copied").to_string()
                            } else {
                                format!("⧉ {}", crate::i18n::tr(&locale, "ui.aiSummary.copy"))
                            },
                            true,
                            t,
                            |s: &mut AppState, tx| {
                                tx.copy(s.pages.ai_summary.response.borrow().clone());
                                s.pages.ai_summary.copied = true;
                                s.pages.ai_summary.copied_at = Some(Instant::now());
                            },
                        )),
                )
                .child(text(response).font(type_::body()).color(t.text).mt(8.0)),
        );
    }
    page
}

#[cfg(test)]
mod tests {
    use super::{State, add_daily_seconds, apply_result, format_activity_context};
    use chrono::{Local, TimeZone, Utc};
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn activity_context_matches_upstream_truncation_duration_and_share_format() {
        let events = (0..16)
            .map(|index| {
                json!({
                    "timestamp": "2026-01-05T12:00:00Z",
                    "duration": 160.0 - index as f64 * 10.0,
                    "data": {
                        "app": format!("App{index}"),
                        "title": format!("Title{index}"),
                        "$category": [format!("Cat{index}")]
                    }
                })
            })
            .collect::<Vec<_>>();
        let domains = (0..11)
            .map(|index| {
                json!({
                    "duration": 110.0 - index as f64 * 10.0,
                    "data": {"$domain": format!("site{index}.com")}
                })
            })
            .collect::<Vec<_>>();
        let output = format_activity_context(
            &events,
            &domains,
            2_000.0,
            "2026-01-01T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "2026-01-08T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "testhost",
            "UTC",
            false,
            &[],
        );
        assert!(output.contains("Activity context — 2026-01-01 to 2026-01-08 (7 day(s), UTC)"));
        assert!(output.contains("Tracked: 33m — active after AFK filtering: 23m (68%)"));
        assert!(output.contains("  App0: 3m (12%, 1 titles)"));
        assert!(output.contains("  (+1 more, 10s)"));
        assert_eq!(output.matches("(+1 more, 10s)").count(), 3);
        assert!(output.contains("  site0.com: 2m (17%)"));
    }

    #[test]
    fn activity_context_privacy_filters_before_stats_and_suppresses_domains() {
        let events = vec![
            json!({"timestamp":"2026-01-05T12:00:00Z","duration":60.0,"data":{"app":"WorkApp","title":"secret title","$category":["Work","Programming"]}}),
            json!({"timestamp":"2026-01-05T12:01:00Z","duration":30.0,"data":{"app":"PrivateApp","title":"secret title","$category":["Private","Banking"]}}),
            json!({"timestamp":"2026-01-05T12:02:00Z","duration":30.0,"data":{"app":"LooseApp","title":"secret title"}}),
        ];
        let domains = vec![json!({"duration":60.0,"data":{"$domain":"example.com"}})];
        let output = format_activity_context(
            &events,
            &domains,
            120.0,
            "2026-01-01T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "2026-01-02T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "testhost",
            "UTC",
            true,
            &[vec!["Private".into()]],
        );
        assert!(output.contains(
            "Privacy filter: withheld 1m (50% of active time) from 2 excluded categories"
        ));
        assert!(output.contains("  Work > Programming: 1m (100%)"));
        assert!(!output.contains("PrivateApp"));
        assert!(!output.contains("LooseApp"));
        assert!(!output.contains("example.com"));
        assert!(output.contains("App switches: 0 across 1 block(s)"));
    }

    #[test]
    fn activity_context_treats_empty_app_and_domain_strings_as_javascript_falsy() {
        let events = vec![
            json!({"timestamp":"2026-01-05T12:00:00Z","duration":60.0,"data":{"app":"","title":"title","$category":["Work"]}}),
        ];
        let domains = vec![
            json!({"duration":30.0,"data":{"$domain":""}}),
            json!({"duration":30.0,"data":{"$domain":"example.com"}}),
        ];
        let output = format_activity_context(
            &events,
            &domains,
            60.0,
            "2026-01-01T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "2026-01-02T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "testhost",
            "UTC",
            false,
            &[],
        );
        assert!(
            output.contains("  unknown: 1m (100%, 1 titles)"),
            "{output}"
        );
        assert!(!output.contains("  : 30s"), "{output}");
        assert!(output.contains("  example.com: 30s (100%)"), "{output}");
    }

    #[test]
    fn activity_context_reports_na_active_share_when_nothing_was_tracked() {
        let output = format_activity_context(
            &[],
            &[],
            0.0,
            "2026-01-01T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "2026-01-02T00:00:00Z"
                .parse::<chrono::DateTime<Utc>>()
                .unwrap(),
            "testhost",
            "UTC",
            false,
            &[],
        );
        assert!(output.contains("Tracked: 0s — active after AFK filtering: 0s (n/a)"));
    }

    #[test]
    fn private_categories_decode_legacy_string_encoded_classes() {
        let stored = serde_json::to_string(&json!([
            {"name":["Private","Health"],"rule":{"type":"regex","regex":"health"},"data":{"private":true}},
            {"name":["Work"],"rule":{"type":"regex","regex":"work"},"data":{"private":false}}
        ]))
        .unwrap();
        assert_eq!(
            super::private_categories(&json!({"classes": stored})),
            vec![vec!["Private".to_string(), "Health".to_string()]]
        );
    }

    #[test]
    fn private_categories_use_active_category_sets_when_legacy_classes_are_absent() {
        let settings = json!({
            "active_set_ids": ["primary", "secondary"],
            "category_sets": [
                {"id":"primary","categories":[
                    {"name":["Work"],"rule":{"type":"regex","regex":"work"},"data":{"private":true}}
                ]},
                {"id":"secondary","categories":[
                    {"name":["Media"],"rule":{"type":"regex","regex":"media"},"data":{"private":true}},
                    {"name":["Public"],"rule":{"type":"regex","regex":"public"}}
                ]}
            ]
        });
        assert_eq!(
            super::private_categories(&settings),
            vec![vec!["Work".to_string()], vec!["Media".to_string()]]
        );
    }

    #[test]
    fn invocation_categories_come_from_active_category_sets_when_legacy_classes_are_absent() {
        let settings = json!({
            "active_set_ids": ["primary"],
            "category_sets": [
                {"id":"primary","categories":[
                    {"name":["Work"],"rule":{"type":"regex","regex":"work","select_keys":["app"]}}
                ]}
            ]
        });
        assert_eq!(
            super::invocation_categories(&settings),
            json!([[["Work"], {"type":"regex","regex":"work","select_keys":["app"]}]])
        );
    }

    #[test]
    fn llm_success_json_without_text_uses_upstream_empty_fallback() {
        assert_eq!(
            super::parse_llm_response(0, r#"{"choices":[{"message":{}}]}"#).unwrap(),
            ""
        );
        assert_eq!(
            super::parse_llm_response(1, r#"{"content":[{}]}"#).unwrap(),
            ""
        );
    }

    #[test]
    fn error_alert_is_dismissible_like_upstream() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::AISummary;
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut rune::Cx<crate::AppState>| {
                super::view(s, cx, crate::theme::theme(false))
            },
            (1000.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        *rt.state.pages.ai_summary.error.borrow_mut() = "provider failed".into();
        rt.invalidate();
        rt.frame(0.032);
        assert!(rt.find("ai-generate").is_some(), "page did not render");
        assert!(rt.find("ai-error-close").is_some());
        rt.click("ai-error-close");
        assert!(rt.state.pages.ai_summary.error.borrow().is_empty());
    }

    #[test]
    fn selected_host_is_a_desktop_hostname_not_a_dropdown_position() {
        let mut state = super::State::default();
        state.hostname = "host-c".into();
        assert_eq!(
            super::effective_host(&["host-b".into(), "host-c".into()], &state),
            "host-c"
        );
        assert_eq!(
            super::effective_host(&["host-a".into(), "host-b".into(), "host-c".into()], &state),
            "host-c"
        );
        state.hostname.clear();
        assert_eq!(
            super::effective_host(&["host-b".into(), "host-c".into()], &state),
            "host-b"
        );
    }

    #[test]
    fn stale_invocation_result_is_discarded() {
        let mut state = State::default();
        state.invocation_version = 2;
        apply_result(
            &mut state,
            1,
            super::SummaryGeneration::Success {
                context: "old context".into(),
                response: "old response".into(),
            },
        );
        assert!(state.aggregated.borrow().is_empty());
        assert!(state.response.borrow().is_empty());

        apply_result(
            &mut state,
            2,
            super::SummaryGeneration::Success {
                context: "context".into(),
                response: "response".into(),
            },
        );
        assert_eq!(*state.aggregated.borrow(), "context");
        assert_eq!(*state.response.borrow(), "response");
    }

    #[test]
    fn provider_failure_preserves_the_exact_context_sent_to_the_llm() {
        let mut state = State::default();
        apply_result(
            &mut state,
            0,
            super::SummaryGeneration::ProviderError {
                context: "context already sent".into(),
                error: "provider offline".into(),
            },
        );
        assert_eq!(*state.aggregated.borrow(), "context already sent");
        assert!(state.response.borrow().is_empty());
        assert_eq!(*state.error.borrow(), "provider offline");
    }

    #[test]
    fn unknown_browser_buckets_are_only_a_fallback_for_the_selected_host() {
        let mut core = crate::fixtures::core_fixture();
        let template = core.buckets.values().next().expect("bucket").clone();
        let mut direct = template.clone();
        direct.id = "aw-watcher-web_oracle-host".into();
        direct._type = "web.tab.current".into();
        direct.hostname = "oracle-host".into();
        let mut unknown = template;
        unknown.id = "aw-watcher-web_unknown".into();
        unknown._type = "web.tab.current".into();
        unknown.hostname = "unknown".into();
        core.buckets.insert(direct.id.clone(), direct);
        core.buckets.insert(unknown.id.clone(), unknown);

        let (buckets, fallback) = super::browser_buckets(&core, "oracle-host");
        assert_eq!(buckets, vec!["aw-watcher-web_oracle-host"]);
        assert!(!fallback);

        let (buckets, fallback) = super::browser_buckets(&core, "other-host");
        assert_eq!(buckets, vec!["aw-watcher-web_unknown"]);
        assert!(fallback);
    }

    #[test]
    fn host_options_include_only_non_android_window_hosts() {
        let mut core = crate::fixtures::core_fixture();
        let template = core.buckets.values().next().expect("bucket").clone();
        let mut android = template;
        android.id = "aw-watcher-android_phone".into();
        android._type = "currentwindow".into();
        android.hostname = "phone".into();
        core.buckets.insert(android.id.clone(), android);

        assert_eq!(super::desktop_hostnames(&core), vec!["oracle-host"]);
    }

    #[test]
    fn privacy_invalidation_revokes_provider_dispatch_token() {
        let mut state = State::default();
        let version = state.invocation_version;
        assert!(super::invocation_is_current(
            &state.invocation_token,
            version
        ));
        super::invalidate(&mut state);
        assert!(!super::invocation_is_current(
            &state.invocation_token,
            version
        ));
    }

    #[test]
    fn daily_time_splits_events_at_local_midnight() {
        let mut daily = BTreeMap::new();
        let start = Local
            .with_ymd_and_hms(2026, 12, 10, 23, 59, 30)
            .single()
            .unwrap()
            .with_timezone(&Utc);
        add_daily_seconds(&mut daily, start, chrono::Duration::seconds(120));
        let total: f64 = daily.values().sum();
        assert!((total - 120.0).abs() < 0.001);
        assert_eq!(daily.len(), 2);
    }
}
