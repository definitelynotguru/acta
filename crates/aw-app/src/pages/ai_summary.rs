use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::hash::{Hash, Hasher};
use std::time::Instant;

use crate::theme::awtype as type_;
use chrono::{Local, TimeZone, Utc};
use regex::Regex;
use rune::prefs::Prefs;
use rune::{Cx, El, Latest, TextEdit, col, el, row, spacer, text};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::model::{data_string, event_seconds, format_duration};
use crate::shell::{page_card, page_title, section_title};
use crate::theme::AwTheme;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{alert, button, input, outline_button, select_menu};

const DEFAULT_PROMPT: &str = "Based on the following activity data, provide a concise summary of how I spent my time. Highlight the main activities, identify focus areas, and suggest any observations about productivity patterns.";

pub struct State {
    pub host_index: usize,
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
    pub loader: Latest<(u64, Result<(String, String), String>)>,
    invocation_version: u64,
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
            host_index: 0,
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
            invocation_fingerprint: None,
        }
    }
}

fn form_legend(label: &'static str, t: AwTheme) -> El {
    text(label)
        .font(rune::tok::TextStyle {
            weight: 700.0,
            ..type_::BODY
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
    direct.extend(unknown);
    (direct, fallback)
}

fn url_domain(url: &str) -> Option<String> {
    let without_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let host = without_scheme
        .split(['/', '?', '#'])
        .next()?
        .split('@')
        .last()?
        .split(':')
        .next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn private_categories(settings: &serde_json::Value) -> Vec<Vec<String>> {
    settings
        .get("classes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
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

fn category_for(settings: &serde_json::Value, app: &str, title: &str) -> Vec<String> {
    for class in settings
        .get("classes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        let pattern = class
            .get("rule")
            .and_then(|r| r.get("regex"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if let Ok(regex) = Regex::new(pattern) {
            if regex.is_match(app) || regex.is_match(title) {
                return class
                    .get("name")
                    .and_then(|v| v.as_array())
                    .map(|parts| {
                        parts
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_else(|| vec!["Uncategorized".into()]);
            }
        }
    }
    vec!["Uncategorized".into()]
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

fn build_context(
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
    let client = client_for(server_url)?;
    let mut events = client
        .get_events(&bucket, Some(start), Some(end), Some(50_000))
        .map_err(|err| err.to_string())?;
    // Upstream reports tracked time before AFK filtering, then active time
    // after it. Keep the pre-filter total before rewriting event durations.
    let tracked_before_afk = events.iter().map(event_seconds).sum::<f64>();
    if let Some(afk_bucket) = afk_bucket(core, host) {
        let afk_events = client
            .get_events(&afk_bucket, Some(start), Some(end), Some(50_000))
            .map_err(|err| err.to_string())?
            .into_iter()
            .filter(|event| event.data.get("status").and_then(|v| v.as_str()) == Some("not-afk"))
            .collect::<Vec<_>>();
        if !afk_events.is_empty() {
            events = events
                .into_iter()
                .filter_map(|mut event| {
                    let event_end = event.timestamp + event.duration;
                    let overlap_seconds = afk_events
                        .iter()
                        .map(|afk| {
                            let afk_end = afk.timestamp + afk.duration;
                            let overlap_start = event.timestamp.max(afk.timestamp);
                            let overlap_end = event_end.min(afk_end);
                            ((overlap_end - overlap_start).num_milliseconds().max(0)) as f64
                                / 1000.0
                        })
                        .sum::<f64>();
                    if overlap_seconds > 0.0 {
                        event.duration =
                            chrono::Duration::milliseconds((overlap_seconds * 1000.0) as i64);
                        Some(event)
                    } else {
                        None
                    }
                })
                .collect();
        }
    }
    let privacy_filter_active = exclude_uncategorized || exclude_private;
    let (browser_bucket_ids, browser_fallback_used) = browser_buckets(core, host);
    let mut domain_totals: BTreeMap<String, f64> = BTreeMap::new();
    if !privacy_filter_active {
        for bucket in browser_bucket_ids {
            let browser_events = client
                .get_events(&bucket, Some(start), Some(end), Some(50_000))
                .map_err(|err| err.to_string())?;
            for event in &browser_events {
                if let Some(domain) = data_string(event, "url").and_then(url_domain) {
                    *domain_totals.entry(domain).or_default() += event_seconds(event);
                }
            }
        }
    }
    let private = if exclude_private {
        private_categories(&core.settings)
    } else {
        Vec::new()
    };
    let mut app_totals: BTreeMap<String, (f64, HashSet<String>)> = BTreeMap::new();
    let mut cat_totals: BTreeMap<String, f64> = BTreeMap::new();
    let mut daily: BTreeMap<String, f64> = BTreeMap::new();
    let tracked = tracked_before_afk;
    let mut active = 0.0;
    let mut exported = 0.0;
    let mut excluded = 0.0;
    let mut switches = 0usize;
    let mut blocks = 0usize;
    let mut longest: f64 = 0.0;
    let mut previous_app = String::new();
    let mut previous_end: Option<f64> = None;
    let mut current_block = 0.0;
    let mut block_lengths = Vec::new();
    let mut sorted = events;
    sorted.sort_by_key(|event| event.timestamp);
    for event in &sorted {
        let app = data_string(event, "app").unwrap_or("unknown").to_string();
        let title = data_string(event, "title").unwrap_or("").to_string();
        let seconds = event_seconds(event);
        active += seconds;
        let category = category_for(&core.settings, &app, &title);
        let uncategorized = category == ["Uncategorized"];
        let private_hit = private.iter().any(|p| under(&category, p));
        if (exclude_uncategorized && uncategorized) || private_hit {
            excluded += seconds;
        } else {
            exported += seconds;
            app_totals.entry(app.clone()).or_default().0 += seconds;
            app_totals.entry(app.clone()).or_default().1.insert(title);
            *cat_totals.entry(category.join(" > ")).or_default() += seconds;
            add_daily_seconds(&mut daily, event.timestamp, event.duration);
        }
        let event_start = event.timestamp.timestamp_millis() as f64 / 1000.0;
        let contiguous =
            app == previous_app && previous_end.is_some_and(|end| event_start - end <= 1.0);
        if app != previous_app && !previous_app.is_empty() {
            switches += 1;
        }
        if contiguous {
            current_block += seconds;
        } else {
            if !previous_app.is_empty() {
                block_lengths.push(current_block);
                longest = longest.max(current_block);
            }
            blocks += 1;
            current_block = seconds;
            previous_app = app;
        }
        previous_end = Some(event_start + seconds);
    }
    if blocks > 0 {
        block_lengths.push(current_block);
        longest = longest.max(current_block);
    }
    block_lengths.sort_by(|a, b| a.total_cmp(b));
    let median = if block_lengths.is_empty() {
        0.0
    } else if block_lengths.len() % 2 == 1 {
        block_lengths[block_lengths.len() / 2]
    } else {
        (block_lengths[block_lengths.len() / 2 - 1] + block_lengths[block_lengths.len() / 2]) / 2.0
    };
    let active_share = if tracked > 0.0 { active / tracked } else { 0.0 };
    let mut lines = vec![
        format!(
            "Activity context — {} to {} ({days} day(s), local)",
            start.with_timezone(&Local).format("%Y-%m-%d"),
            end.with_timezone(&Local).format("%Y-%m-%d")
        ),
        format!("Host(s): {host}"),
        format!(
            "Tracked: {} — active after AFK filtering: {} ({:.0}%)",
            format_duration(tracked),
            format_duration(active),
            active_share * 100.0
        ),
        format!("Summarized below: {}", format_duration(exported)),
    ];
    if excluded > 0.0 {
        lines.push(String::new());
        lines.push(format!(
            "Privacy filter: withheld {} of active time",
            format_duration(excluded)
        ));
    }
    if !cat_totals.is_empty() {
        lines.push(String::new());
        lines.push("Categories:".into());
        for (category, seconds) in cat_totals.iter().take(15) {
            lines.push(format!(
                "  {category}: {} ({:.0}%)",
                format_duration(*seconds),
                if exported > 0.0 {
                    seconds / exported * 100.0
                } else {
                    0.0
                }
            ));
        }
    }
    if !app_totals.is_empty() {
        lines.push(String::new());
        lines.push(
            "Applications (distinct-title count in parentheses; titles not included):".into(),
        );
        let mut apps = app_totals.into_iter().collect::<Vec<_>>();
        apps.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        for (app, (seconds, titles)) in apps.into_iter().take(15) {
            lines.push(format!(
                "  {app}: {} ({:.0}%, {} titles)",
                format_duration(seconds),
                if exported > 0.0 {
                    seconds / exported * 100.0
                } else {
                    0.0
                },
                titles.len()
            ));
        }
    }
    if !domain_totals.is_empty() {
        lines.push(String::new());
        lines.push("Browser domains (host only, no paths or query strings):".into());
        let domain_total = domain_totals.values().sum::<f64>();
        let mut domains = domain_totals.into_iter().collect::<Vec<_>>();
        domains.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (domain, seconds) in domains.into_iter().take(20) {
            lines.push(format!(
                "  {domain}: {} ({:.0}%)",
                format_duration(seconds),
                if domain_total > 0.0 {
                    seconds / domain_total * 100.0
                } else {
                    0.0
                }
            ));
        }
    }
    if !daily.is_empty() {
        lines.push(String::new());
        lines.push("Active time per day:".into());
        for (date, seconds) in daily {
            lines.push(format!("  {date}: {}", format_duration(seconds)));
        }
    }
    lines.push(String::new());
    lines.push("Focus:".into());
    lines.push(format!(
        "  App switches: {switches} across {blocks} block(s)"
    ));
    lines.push(format!(
        "  Longest uninterrupted block: {}",
        format_duration(longest)
    ));
    lines.push(format!("  Median block: {}", format_duration(median)));
    let mut output = lines.join("\n");
    if browser_fallback_used {
        output = format!(
            "NOTE: browser data comes from bucket(s) whose hostname could not be resolved (\"unknown\"), so those domains may belong to a different device.\n{output}"
        );
    }
    Ok(output)
}

fn call_llm(provider: usize, api_key: &str, model: &str, prompt: &str) -> Result<String, String> {
    let (url, body, auth_headers) = if provider == 1 {
        (
            "https://api.anthropic.com/v1/messages",
            json!({"model": if model.trim().is_empty() { "claude-haiku-4-5-20251001" } else { model.trim() }, "max_tokens": 1024, "messages": [{"role":"user","content":prompt}]}).to_string(),
            vec!["-H".into(), format!("x-api-key: {api_key}"), "-H".into(), "anthropic-version: 2023-06-01".into()],
        )
    } else {
        (
            "https://api.openai.com/v1/chat/completions",
            json!({"model": if model.trim().is_empty() { "gpt-4o-mini" } else { model.trim() }, "messages": [{"role":"user","content":prompt}], "max_tokens": 1024}).to_string(),
            vec!["-H".into(), format!("Authorization: Bearer {api_key}")],
        )
    };
    let mut args = vec![
        "-sS".into(),
        "-X".into(),
        "POST".into(),
        "-H".into(),
        "Content-Type: application/json".into(),
    ];
    args.extend(auth_headers);
    args.extend(["-d".into(), body, url.into()]);
    let output = std::process::Command::new("curl")
        .args(args)
        .output()
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    if !output.status.success() {
        return Err(format!(
            "LLM request failed: {}",
            text.chars().take(200).collect::<String>()
        ));
    }
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|err| err.to_string())?;
    if let Some(error) = value.get("error") {
        return Err(format!("LLM request failed: {error}"));
    }
    if provider == 1 {
        value
            .pointer("/content/0/text")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .ok_or_else(|| "LLM response had no text".into())
    } else {
        value
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .ok_or_else(|| "LLM response had no text".into())
    }
}

pub(crate) fn invocation_fingerprint(state: &State, core: &crate::model::CoreData) -> u64 {
    let hosts = core.hostnames();
    let host = hosts
        .get(state.host_index)
        .or_else(|| hosts.first())
        .cloned()
        .unwrap_or_default();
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
        "categories": core.settings.get("classes").cloned().unwrap_or_else(|| json!([])),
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

pub(crate) fn apply_result(
    state: &mut State,
    version: u64,
    result: Result<(String, String), String>,
) {
    if version == state.invocation_version {
        match result {
            Ok((context, response)) => {
                *state.aggregated.borrow_mut() = context;
                *state.response.borrow_mut() = response;
            }
            Err(error) => *state.error.borrow_mut() = error,
        }
    }
    state.loading.replace(false);
}

fn invalidate(state: &mut State) {
    state.invocation_version = state.invocation_version.wrapping_add(1);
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
    let hosts = s
        .core_ready()
        .map(|core| core.hostnames())
        .unwrap_or_default();
    let host = hosts
        .get(s.pages.ai_summary.host_index)
        .or_else(|| hosts.first())
        .cloned()
        .unwrap_or_default();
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
        )| {
            let result = build_context(
                &core,
                &server_url,
                &host,
                days,
                exclude_uncategorized,
                exclude_private,
            )
            .and_then(|context| {
                let prompt = format!("{}\n\n{}", prompt_text, context);
                let response = call_llm(provider, &api_key, &model, &prompt)?;
                Ok((context, response))
            });
            (version, result)
        },
    );
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.ai_summary;
    let hosts = s
        .core_ready()
        .map(|core| core.hostnames())
        .unwrap_or_default();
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
        .enumerate()
        .map(|(index, host)| (index.to_string(), host.clone()))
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
                                hosts
                                    .get(state.host_index)
                                    .or_else(|| hosts.first())
                                    .cloned()
                                    .unwrap_or_else(|| "none".into()),
                                343.33334,
                                host_options,
                                state.host_index.to_string(),
                                t,
                                |s: &mut AppState, picked, _tx| {
                                    if let Some(index) =
                                        picked.and_then(|id| id.parse::<usize>().ok())
                                    {
                                        let state = &mut s.pages.ai_summary;
                                        state.host_index = index;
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
                                    .font(type_::BODY)
                                    .color(t.text),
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
                                        .font(type_::BODY)
                                        .color(t.text),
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
                                    .font(type_::BODY)
                                    .color(t.text_muted),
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
                    rune::text_input(&state.prompt, type_::BODY)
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
        page = page.child(alert("danger", error, t));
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
                        .font(type_::LABEL)
                        .color(t.text)
                        .mb(6.0),
                )
                .child(text(aggregated).font(type_::MONO_CAPTION).color(t.text)),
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
                .child(text(response).font(type_::BODY).color(t.text).mt(8.0)),
        );
    }
    page
}

#[cfg(test)]
mod tests {
    use super::{State, add_daily_seconds, apply_result, url_domain};
    use chrono::{Local, TimeZone, Utc};
    use std::collections::BTreeMap;

    #[test]
    fn browser_domains_strip_scheme_path_port_and_credentials() {
        assert_eq!(
            url_domain("https://user@Example.COM:8443/path?q=1#fragment"),
            Some("example.com".into())
        );
        assert_eq!(url_domain("notaurl"), Some("notaurl".into()));
    }

    #[test]
    fn stale_invocation_result_is_discarded() {
        let mut state = State::default();
        state.invocation_version = 2;
        apply_result(
            &mut state,
            1,
            Ok(("old context".into(), "old response".into())),
        );
        assert!(state.aggregated.borrow().is_empty());
        assert!(state.response.borrow().is_empty());

        apply_result(&mut state, 2, Ok(("context".into(), "response".into())));
        assert_eq!(*state.aggregated.borrow(), "context");
        assert_eq!(*state.response.borrow(), "response");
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
