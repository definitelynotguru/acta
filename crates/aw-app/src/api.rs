use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use aw_client_rust::blocking::AwClient;
use chrono::{DateTime, Duration, Local, TimeZone, Timelike, Utc};

use crate::canonical_queries::{BaseQueryParams, Categories, DesktopQueryParams};
use crate::model::{
    ActiveHistoryPeriod, CoreData, CoreRequest, HostAvailability, buckets_afk, buckets_android,
    buckets_browser, buckets_editor, buckets_stopwatch, buckets_window,
    build_multidevice_host_params, eligible_multidevice_hosts, host_availability, parse_host_param,
    resolve_host_selection, sorted_hosts,
};

static REQUEST_TIMEOUT: Mutex<Option<std::time::Duration>> =
    Mutex::new(Some(std::time::Duration::from_millis(30_000)));

fn js_radix_number(text: &str, prefix: &str, radix: u32) -> Option<f64> {
    let digits = text.strip_prefix(prefix)?;
    if digits.is_empty() || digits.starts_with(['+', '-']) {
        return None;
    }
    match u128::from_str_radix(digits, radix) {
        Ok(number) => Some(number as f64),
        Err(err) if err.kind() == &std::num::IntErrorKind::PosOverflow => Some(f64::INFINITY),
        Err(_) => None,
    }
}

fn js_array_string(values: &[serde_json::Value]) -> String {
    values
        .iter()
        .map(|value| match value {
            serde_json::Value::Null => String::new(),
            serde_json::Value::Bool(value) => value.to_string(),
            serde_json::Value::Number(number) => number.to_string(),
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Array(values) => js_array_string(values),
            serde_json::Value::Object(_) => "[object Object]".into(),
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn js_string_number(raw: &str) -> f64 {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if trimmed.starts_with(prefix) {
            return js_radix_number(trimmed, prefix, radix).unwrap_or(f64::NAN);
        }
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

/// JavaScript `ToNumber` for the JSON values ActivityWatch's settings API can
/// store. Ordinary objects have no numeric value; arrays first coerce through
/// their comma-joined string form.
fn js_to_number(value: &serde_json::Value) -> f64 {
    match value {
        serde_json::Value::Null => 0.0,
        serde_json::Value::Bool(value) => u8::from(*value) as f64,
        serde_json::Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        serde_json::Value::String(raw) => js_string_number(raw),
        serde_json::Value::Array(values) => js_string_number(&js_array_string(values)),
        serde_json::Value::Object(_) => f64::NAN,
    }
}

/// Upstream's `requestTimeout` setting is in seconds and defaults to 30 when
/// the key is absent. Axios multiplies the stored value by 1000 and assigns it
/// directly to `XMLHttpRequest.timeout`; WebIDL's unsigned-long conversion
/// truncates fractions, maps zero/NaN/infinities to zero (disabled), and wraps
/// finite values modulo 2^32 milliseconds. Numeric strings matter because
/// BootstrapVue's number input emits raw strings.
pub fn request_timeout_millis(value: &serde_json::Value) -> u64 {
    let millis = js_to_number(value) * 1000.0;
    if !millis.is_finite() || millis == 0.0 {
        0
    } else {
        millis.trunc().rem_euclid(4_294_967_296.0) as u64
    }
}

fn store_request_timeout(millis: u64) {
    let timeout = if millis == 0 {
        None
    } else {
        Some(std::time::Duration::from_millis(millis))
    };
    *REQUEST_TIMEOUT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = timeout;
}

pub fn update_request_timeout_from_settings(settings: &serde_json::Value) {
    let millis = settings
        .get("requestTimeout")
        .map_or(30_000, request_timeout_millis);
    store_request_timeout(millis);
}

pub fn update_request_timeout_value(value: &serde_json::Value) {
    store_request_timeout(request_timeout_millis(value));
}

fn configured_request_timeout() -> Option<std::time::Duration> {
    *REQUEST_TIMEOUT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn client_for(server_url: &str) -> Result<AwClient, String> {
    let url = url::Url::parse(server_url).map_err(|err| format!("invalid server URL: {err}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| "server URL has no host".to_string())?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "server URL has no port".to_string())?;
    let api_key = url
        .query_pairs()
        .find(|(key, _)| key == "token")
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty());
    AwClient::new_with_protocol_unlocked_optional_timeout(
        url.scheme(),
        host,
        port,
        "aw-app",
        api_key,
        configured_request_timeout(),
    )
    .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use chrono::Timelike;
    #[test]
    fn client_accepts_dashboard_token_query_without_treating_it_as_part_of_host() {
        let client = super::client_for("http://127.0.0.1:5600/?token=secret").unwrap();
        assert_eq!(
            client.baseurl.as_str().trim_end_matches('/'),
            "http://127.0.0.1:5600"
        );
    }

    #[test]
    fn request_timeout_uses_numeric_seconds() {
        assert_eq!(super::request_timeout_millis(&serde_json::json!(1.5)), 1500);
        assert_eq!(super::request_timeout_millis(&serde_json::json!("2")), 2000);
    }

    #[test]
    fn request_timeout_matches_javascript_and_xhr_unsigned_long_coercion() {
        // Axios assigns `seconds * 1000` directly to XMLHttpRequest.timeout.
        // WebIDL unsigned-long conversion truncates fractions, maps every
        // non-finite number (including NaN from corrupt strings) to zero, and
        // wraps finite values modulo 2^32 milliseconds.
        assert_eq!(super::request_timeout_millis(&serde_json::json!(0.0004)), 0);
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!(1.5009)),
            1500
        );
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!(-1)),
            4_294_966_296
        );
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!(4_294_968.296)),
            1000
        );
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!("not-a-number")),
            0
        );
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!("1e999")),
            0
        );
    }

    #[test]
    fn request_timeout_matches_javascript_value_coercion() {
        assert_eq!(super::request_timeout_millis(&serde_json::json!(null)), 0);
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!(true)),
            1000
        );
        assert_eq!(super::request_timeout_millis(&serde_json::json!(false)), 0);
        assert_eq!(super::request_timeout_millis(&serde_json::json!([])), 0);
        assert_eq!(super::request_timeout_millis(&serde_json::json!([5])), 5000);
        assert_eq!(super::request_timeout_millis(&serde_json::json!([1, 2])), 0);
        assert_eq!(super::request_timeout_millis(&serde_json::json!({})), 0);
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!("0x10")),
            16_000
        );
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!("0b10")),
            2_000
        );
        assert_eq!(
            super::request_timeout_millis(&serde_json::json!("0o10")),
            8_000
        );
    }

    #[test]
    fn zero_and_blank_request_timeout_disable_the_request_timeout() {
        assert_eq!(super::request_timeout_millis(&serde_json::json!(0)), 0);
        assert_eq!(super::request_timeout_millis(&serde_json::json!("0")), 0);
        // BootstrapVue emits an empty string for a blank number input, which
        // JavaScript numeric multiplication coerces to zero before axios sees it.
        assert_eq!(super::request_timeout_millis(&serde_json::json!("")), 0);
        assert_eq!(super::request_timeout_millis(&serde_json::json!("  ")), 0);
    }

    #[test]
    fn effective_period_range_waits_for_custom_start_settings() {
        let sentinel = chrono::DateTime::parse_from_rfc3339("2000-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let request = crate::model::CoreRequest {
            host: None,
            start: sentinel,
            end: sentinel,
            period_length: Some("week".into()),
            period_date: Some("2026-12-10".into()),
            filter_afk: true,
            include_audible: false,
            include_stopwatch: true,
            filter_category: None,
            filter_categories: Vec::new(),
        };
        let settings = serde_json::json!({"startOfDay": "04:30", "startOfWeek": "Sunday"});
        let (start, end) = super::effective_period_range(&request, &settings);
        let local_start = start.with_timezone(&chrono::Local);
        assert_eq!(local_start.date_naive().to_string(), "2026-12-06");
        assert_eq!(local_start.time().hour(), 4);
        assert_eq!(local_start.time().minute(), 30);
        let local_end = end.with_timezone(&chrono::Local);
        assert_eq!(local_end.date_naive().to_string(), "2026-12-13");
    }
}

/// Load the settings keys used by the web UI as untyped JSON. Do not use
/// `aw-client-rust::get_settings`: its typed `Settings` struct models an old
/// fixed snake_case schema, while the web UI stores camelCase keys and
/// forward-compatible arbitrary values. Missing keys return JSON null in
/// aw-server, exactly as an unset store entry, so nulls are omitted here.
pub fn get_settings_json(client: &AwClient) -> Result<serde_json::Value, String> {
    const KEYS: &[&str] = &[
        "initialTimestamp",
        "startOfDay",
        "startOfWeek",
        "durationDefault",
        "timelineGroupGranularity",
        "useColorFallback",
        "landingpage",
        "theme",
        "locale",
        "textSize",
        "contentWidth",
        "newReleaseCheckData",
        "userSatisfactionPollData",
        "uncategorizedNotificationData",
        "always_active_pattern",
        "privacy_filters",
        "classes",
        "category_sets",
        "active_set_ids",
        "views",
        "saved_queries",
        "category_builder_ignored_words",
        "alerts",
        "devmode",
        "requestTimeout",
        "hideUnsupportedVisualizations",
        "supporter",
    ];
    let mut settings = serde_json::Map::new();
    let mut errors = Vec::new();
    for key in KEYS {
        match client.get_setting(key) {
            Ok(value) if !value.is_null() => {
                settings.insert((*key).to_string(), value);
            }
            Ok(_) => {}
            Err(err) => errors.push(format!("{key}: {err}")),
        }
    }
    if errors.len() == KEYS.len() {
        return Err(format!("settings endpoint unavailable: {}", errors[0]));
    }
    Ok(serde_json::Value::Object(settings))
}

pub fn local_day_range(now: chrono::DateTime<chrono::Local>) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .map(|start| start.with_timezone(&Utc))
        .unwrap_or_else(|| now.with_timezone(&Utc));
    (start, start + chrono::Duration::days(1))
}

fn categories_from_value(value: &serde_json::Value) -> Categories {
    let decoded = match value {
        serde_json::Value::String(raw) => {
            serde_json::from_str::<serde_json::Value>(raw).unwrap_or_else(|_| value.clone())
        }
        _ => value.clone(),
    };
    let value = &decoded;
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|category| {
                    let name = category
                        .get("name")?
                        .as_array()?
                        .iter()
                        .filter_map(|part| part.as_str().map(str::to_string))
                        .collect::<Vec<_>>();
                    let rule = category.get("rule")?;
                    if name.is_empty() || !rule.is_object() {
                        return None;
                    }
                    Some((name, rule.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn default_categories() -> Categories {
    // Upstream `util/classes.ts` `defaultCategories` before query-only rule
    // cleanup: ruleless parents and Uncategorized remain visible to selectors.
    let spec: &[(&[&str], Option<&str>, bool)] = &[
        (
            &["Work"],
            Some("Google Docs|Google Sheets|libreoffice|ReText|TextEdit|^Pages$|Obsidian"),
            false,
        ),
        (
            &["Work", "Programming"],
            Some(
                "GitHub|Stack Overflow|BitBucket|Gitlab|vim|Spyder|^kate$|Ghidra|Scite|iTerm|Visual Studio Code",
            ),
            false,
        ),
        (
            &["Work", "Programming", "ActivityWatch"],
            Some("ActivityWatch|aw-"),
            true,
        ),
        (&["Work", "Image"], Some("GIMP|Inkscape"), false),
        (&["Work", "Video"], Some("Kdenlive"), false),
        (&["Work", "Audio"], Some("Audacity"), false),
        (&["Work", "3D"], Some("Blender"), false),
        (&["Media"], None, false),
        (&["Media", "Games"], Some("Minecraft|RimWorld"), false),
        (&["Media", "Video"], Some("YouTube|Plex|VLC"), false),
        (
            &["Media", "Social Media"],
            Some("reddit|Facebook|Twitter|Instagram|devRant|LinkedIn|Hacker News"),
            true,
        ),
        (
            &["Media", "Music"],
            Some("Spotify|Deezer|Amazon Music"),
            true,
        ),
        (&["Comms"], None, false),
        (
            &["Comms", "IM"],
            Some(
                "Messenger|Telegram|Signal|WhatsApp|Rambox|Slack|Riot|Element|Discord|Nheko|NeoChat|Mattermost|^Texts$",
            ),
            false,
        ),
        (
            &["Comms", "Email"],
            Some("Gmail|Thunderbird|mutt|alpine|Superhuman"),
            false,
        ),
        // Uncategorized is appended below with upstream's legacy null rule.
    ];
    let mut categories: Categories = spec
        .iter()
        .map(|(path, regex, ignore_case)| {
            let rule = if let Some(regex) = regex {
                let mut rule = serde_json::json!({"type":"regex","regex":regex});
                if *ignore_case {
                    rule["ignore_case"] = serde_json::json!(true);
                }
                rule
            } else {
                serde_json::json!({"type":"none"})
            };
            (path.iter().map(|part| part.to_string()).collect(), rule)
        })
        .collect();
    categories.push((
        vec!["Uncategorized".to_string()],
        serde_json::json!({"type": null}),
    ));
    categories
}

fn clean_rule_for_query(rule: &serde_json::Value) -> Option<serde_json::Value> {
    let rule_type = rule.get("type")?;
    if rule_type.is_null() {
        return None;
    }
    if rule_type.as_str() == Some("regex")
        && rule
            .get("regex")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .is_empty()
    {
        return Some(serde_json::json!({"type":"none"}));
    }
    Some(rule.clone())
}

fn merged_category_sets(settings: &serde_json::Value) -> Option<Categories> {
    let sets = settings.get("category_sets")?.as_array()?;
    let first_id = sets.first()?.get("id")?.as_str()?.to_string();
    let mut active_ids = settings
        .get("active_set_ids")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    active_ids.retain(|id| {
        sets.iter()
            .any(|set| set.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str()))
    });
    if active_ids.is_empty() {
        active_ids.push(first_id);
    }
    let mut ordered = Vec::new();
    for id in active_ids {
        if let Some(set) = sets
            .iter()
            .find(|set| set.get("id").and_then(serde_json::Value::as_str) == Some(&id))
        {
            ordered.push(set);
        }
    }
    let hidden = ordered[0]
        .get("tombstones")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|name| name.as_str().map(str::to_string))
                .collect::<std::collections::HashSet<_>>()
        })
        .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut merged = Vec::new();
    for (index, set) in ordered.iter().enumerate() {
        for category in
            categories_from_value(set.get("categories").unwrap_or(&serde_json::Value::Null))
        {
            let key = serde_json::to_string(&category.0).unwrap_or_default();
            if !seen.contains(&key) && (index == 0 || !hidden.contains(&key)) {
                seen.insert(key);
                merged.push(category);
            }
        }
    }
    Some(merged)
}

/// Effective upstream category classes before query-only rule cleanup. This
/// includes ruleless categories because upstream's category store still shows
/// them in hierarchies and selectors.
pub fn effective_categories_from_settings(settings: &serde_json::Value) -> Categories {
    merged_category_sets(settings).unwrap_or_else(|| {
        let stored = settings.get("classes").filter(|value| !value.is_null());
        stored
            .map(categories_from_value)
            .unwrap_or_else(default_categories)
    })
}

/// Port of upstream `classes_for_query`: use active category sets when they
/// exist, fall back to the legacy flat `classes` key and then the shipped
/// defaults, drop null rules, preserve `select_keys`, and normalize blank
/// regexes to `none` so both server implementations treat them identically.
pub fn classes_for_query_from_settings(settings: &serde_json::Value) -> Categories {
    effective_categories_from_settings(settings)
        .into_iter()
        .filter_map(|(name, rule)| clean_rule_for_query(&rule).map(|rule| (name, rule)))
        .collect()
}

fn local_wall_from_utc(dt: DateTime<Utc>, days: i64) -> DateTime<Utc> {
    let local = dt.with_timezone(&chrono::Local);
    let date = local.date_naive() + chrono::Duration::days(days);
    let naive = date.and_hms_nano_opt(
        local.time().hour(),
        local.time().minute(),
        local.time().second(),
        local.time().nanosecond(),
    );
    if let Some(naive) = naive {
        match naive.and_local_timezone(chrono::Local) {
            chrono::LocalResult::Single(next) => return next.with_timezone(&Utc),
            chrono::LocalResult::Ambiguous(next, _) => return next.with_timezone(&Utc),
            chrono::LocalResult::None => {}
        }
    }
    dt + chrono::Duration::days(days)
}

/// Split a UTC range into wall-clock day-aligned chunks in the local zone.
/// Calendar arithmetic is intentional: a 23/25-hour DST day stays one chunk.
pub fn split_calendar_periods(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    max_days: i64,
) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    if end <= start || max_days <= 0 {
        return Vec::new();
    }
    let max_span = chrono::Duration::days(max_days);
    if end - start <= max_span {
        return vec![(start, end)];
    }
    let mut periods = Vec::new();
    let mut current = start;
    while current < end {
        let mut next = local_wall_from_utc(current, max_days);
        if next <= current {
            next = current + max_span;
        }
        if next > end {
            next = end;
        }
        periods.push((current, next));
        current = next;
    }
    let now = crate::clock::now_utc();
    periods
        .into_iter()
        .filter(|(start, _)| *start < now)
        .collect()
}

fn array_fields(
    results: &[serde_json::Value],
    section: &str,
    field: &str,
) -> Vec<serde_json::Value> {
    results
        .iter()
        .filter_map(|result| result.get(section))
        .filter_map(|section| section.get(field))
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .cloned()
        .collect()
}

fn json_duration(event: &serde_json::Value) -> f64 {
    event
        .get("duration")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0)
}

pub fn merge_events_by_keys_json(
    events: Vec<serde_json::Value>,
    keys: &[&str],
    limit: Option<usize>,
) -> Vec<serde_json::Value> {
    let mut groups: HashMap<String, (usize, serde_json::Value)> = HashMap::new();
    let mut next_index = 0usize;
    for event in events {
        if !event.is_object() {
            continue;
        }
        let data = event
            .get("data")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let group_key = keys
            .iter()
            .map(|key| {
                serde_json::to_string(data.get(*key).unwrap_or(&serde_json::Value::Null))
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join("\0");
        let duration = json_duration(&event);
        match groups.get_mut(&group_key) {
            Some((_, existing)) => {
                existing["duration"] = serde_json::json!(json_duration(existing) + duration);
                let old_ts = existing
                    .get("timestamp")
                    .and_then(serde_json::Value::as_str);
                let new_ts = event.get("timestamp").and_then(serde_json::Value::as_str);
                if let (Some(old), Some(new)) = (old_ts, new_ts) {
                    if new < old {
                        existing["timestamp"] = serde_json::json!(new);
                    }
                }
            }
            None => {
                let mut merged = event.clone();
                merged["duration"] = serde_json::json!(duration);
                merged["data"] = data;
                groups.insert(group_key, (next_index, merged));
                next_index += 1;
            }
        }
    }
    let mut merged = groups.into_values().collect::<Vec<_>>();
    merged.sort_by(|(ai, a), (bi, b)| {
        json_duration(b)
            .total_cmp(&json_duration(a))
            .then_with(|| ai.cmp(bi))
    });
    let mut events = merged
        .into_iter()
        .map(|(_, event)| event)
        .collect::<Vec<_>>();
    if let Some(limit) = limit {
        events.truncate(limit);
    }
    events
}

fn sum_fields(results: &[serde_json::Value], section: &str, field: &str) -> f64 {
    results
        .iter()
        .filter_map(|result| result.get(section))
        .filter_map(|section| section.get(field))
        .filter_map(serde_json::Value::as_f64)
        .sum()
}

fn sum_duration_lists(results: &[serde_json::Value], field: &str) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for list in results
        .iter()
        .filter_map(|result| result.get("window"))
        .filter_map(|window| window.get(field))
        .filter_map(serde_json::Value::as_array)
    {
        for (i, value) in list.iter().enumerate() {
            if out.len() <= i {
                out.resize(i + 1, 0.0);
            }
            out[i] += value.as_f64().unwrap_or(0.0);
        }
    }
    out
}

/// Merge per-day `fullDesktopQuery`/`multideviceQuery` chunks exactly in the
/// shape upstream `mergeFullDesktopResults` produces.
pub fn merge_full_desktop_results(results: &[serde_json::Value]) -> serde_json::Value {
    use crate::canonical_queries::DEFAULT_LIMIT;
    let active_events = array_fields(results, "window", "active_events");
    let host_cumulative = sum_duration_lists(results, "host_cumulative_durations");
    let host_raw = sum_duration_lists(results, "host_raw_durations");
    serde_json::json!({
        "window": {
            "app_events": merge_events_by_keys_json(array_fields(results, "window", "app_events"), &["app"], Some(DEFAULT_LIMIT)),
            "app_cat_events": merge_events_by_keys_json(array_fields(results, "window", "app_cat_events"), &["app", "$category"], None),
            "title_events": merge_events_by_keys_json(array_fields(results, "window", "title_events"), &["app", "title"], Some(DEFAULT_LIMIT)),
            "cat_events": merge_events_by_keys_json(array_fields(results, "window", "cat_events"), &["$category"], None),
            "active_events": active_events,
            "duration": sum_fields(results, "window", "duration"),
            "raw_duration": sum_fields(results, "window", "raw_duration"),
            "host_cumulative_durations": host_cumulative,
            "host_raw_durations": host_raw,
        },
        "browser": {
            "domains": merge_events_by_keys_json(array_fields(results, "browser", "domains"), &["$domain"], Some(DEFAULT_LIMIT)),
            "urls": merge_events_by_keys_json(array_fields(results, "browser", "urls"), &["url"], Some(DEFAULT_LIMIT)),
            "titles": merge_events_by_keys_json(array_fields(results, "browser", "titles"), &["title"], Some(DEFAULT_LIMIT)),
            "duration": sum_fields(results, "browser", "duration"),
        },
        "stopwatch": {
            "stopwatch_events": merge_events_by_keys_json(array_fields(results, "stopwatch", "stopwatch_events"), &["label"], Some(DEFAULT_LIMIT)),
        }
    })
}

fn query_periods(
    client: &AwClient,
    query: &[String],
    periods: Vec<(DateTime<Utc>, DateTime<Utc>)>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut results = Vec::new();
    let query = query.join("\n");
    for (start, end) in periods {
        let mut chunk = client
            .query(&query, vec![(start, end)])
            .map_err(|err| err.to_string())?;
        results.push(chunk.pop().unwrap_or(serde_json::Value::Null));
    }
    Ok(results)
}

fn desktop_params(
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    host: &str,
    filter_afk: bool,
    include_audible: bool,
    include_stopwatch: bool,
    filter_categories: Vec<Vec<String>>,
) -> Option<DesktopQueryParams> {
    let bid_window = buckets_window(buckets, host).first()?.clone();
    let bid_afk = buckets_afk(buckets, host).first()?.clone();
    let always_active_pattern = settings
        .get("always_active_pattern")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    Some(DesktopQueryParams {
        bid_window,
        bid_afk,
        filter_afk,
        always_active_pattern,
        base: BaseQueryParams {
            include_audible,
            categories: Some(classes_for_query_from_settings(settings)),
            filter_categories,
            bid_browsers: buckets_browser(buckets, host),
            bid_stopwatch: if include_stopwatch {
                buckets_stopwatch(buckets, host).first().cloned()
            } else {
                None
            },
            ..Default::default()
        },
    })
}

pub fn desktop_activity_query_with_options(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    host: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    filter_afk: bool,
    include_audible: bool,
    include_stopwatch: bool,
    filter_categories: Vec<Vec<String>>,
) -> Result<serde_json::Value, String> {
    let Some(params) = desktop_params(
        buckets,
        settings,
        host,
        filter_afk,
        include_audible,
        include_stopwatch,
        filter_categories,
    ) else {
        return Ok(serde_json::Value::Null);
    };
    let query = crate::canonical_queries::full_desktop_query(&params);
    let periods = split_calendar_periods(start, end, 1);
    let chunks = query_periods(client, &query, periods)?;
    Ok(merge_full_desktop_results(&chunks))
}

/// Compatibility wrapper. Activity's upstream default is
/// `include_stopwatch: true`; callers that need the dev-mode toggle use the
/// `_with_options` form.
pub fn desktop_activity_query(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    host: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    filter_afk: bool,
    include_audible: bool,
    filter_categories: Vec<Vec<String>>,
) -> Result<serde_json::Value, String> {
    desktop_activity_query_with_options(
        client,
        buckets,
        settings,
        host,
        start,
        end,
        filter_afk,
        include_audible,
        true,
        filter_categories,
    )
}

fn merge_editor_results(results: &[serde_json::Value]) -> serde_json::Value {
    use crate::canonical_queries::DEFAULT_LIMIT;
    let all = |field: &str| {
        results
            .iter()
            .filter_map(|result| result.get(field))
            .filter_map(serde_json::Value::as_array)
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
    };
    serde_json::json!({
        "files": merge_events_by_keys_json(all("files"), &["file", "language"], Some(DEFAULT_LIMIT)),
        "languages": merge_events_by_keys_json(all("languages"), &["language"], Some(DEFAULT_LIMIT)),
        "projects": merge_events_by_keys_json(all("projects"), &["project"], Some(DEFAULT_LIMIT)),
        "duration": results.iter().filter_map(|r| r.get("duration")).filter_map(serde_json::Value::as_f64).sum::<f64>(),
    })
}

pub fn editor_activity_query_for_ids(
    client: &AwClient,
    editor_buckets: &[String],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<serde_json::Value, String> {
    if editor_buckets.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    let periods = split_calendar_periods(start, end, 366);
    let query = crate::canonical_queries::editor_activity_query(
        editor_buckets,
        if periods.len() > 1 {
            1000
        } else {
            crate::canonical_queries::DEFAULT_LIMIT
        },
    );
    let chunks = query_periods(client, &query, periods)?;
    Ok(if chunks.len() == 1 {
        chunks.into_iter().next().unwrap_or(serde_json::Value::Null)
    } else {
        merge_editor_results(&chunks)
    })
}

pub fn editor_activity_query(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    host: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<serde_json::Value, String> {
    editor_activity_query_for_ids(client, &buckets_editor(buckets, host), start, end)
}

fn merge_app_query_results(results: &[serde_json::Value], is_ios: bool) -> serde_json::Value {
    use crate::canonical_queries::DEFAULT_LIMIT;
    if results.len() == 1 {
        return results[0].clone();
    }
    let all = |field: &str| {
        results
            .iter()
            .filter_map(|result| result.get(field))
            .filter_map(serde_json::Value::as_array)
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
    };
    let title_keys: &[&str] = if is_ios {
        &["app", "classname", "title"]
    } else {
        &["app", "classname"]
    };
    let app_events = merge_events_by_keys_json(all("app_events"), &["app"], Some(DEFAULT_LIMIT));
    serde_json::json!({
        "app_events": app_events,
        "app_cat_events": merge_events_by_keys_json(all("app_cat_events"), &["app", "$category"], None),
        "title_events": merge_events_by_keys_json(all("title_events"), title_keys, Some(DEFAULT_LIMIT)),
        "cat_events": merge_events_by_keys_json(all("cat_events"), &["$category"], None),
        "duration": results.iter().filter_map(|r| r.get("duration")).filter_map(serde_json::Value::as_f64).sum::<f64>(),
        "active_events": app_events,
    })
}

fn browser_result_shape(browser: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "window": {
            "app_events": [], "app_cat_events": [], "title_events": [], "cat_events": [],
            "active_events": [], "duration": 0.0, "raw_duration": 0.0,
        },
        "browser": browser,
        "stopwatch": {"stopwatch_events": []},
    })
}

/// Android/ScreenTime single-device query, including the upstream browser
/// intersection fallback and wrapping the mobile aggregate in the same
/// `{window, browser, stopwatch}` envelope the desktop query returns.
pub fn android_activity_query(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    host: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    filter_categories: Vec<Vec<String>>,
) -> Result<serde_json::Value, String> {
    let ids = buckets_android(buckets, host);
    let ios_bucket = ids.iter().find(|id| id.starts_with("aw-import-screentime"));
    let Some(selected) = ios_bucket.or_else(|| ids.first()).cloned() else {
        return Ok(serde_json::Value::Null);
    };
    let is_ios = selected.starts_with("aw-import-screentime");
    let categories = classes_for_query_from_settings(settings);
    let periods = split_calendar_periods(start, end, 92);
    let query = crate::canonical_queries::app_query(
        &selected,
        categories.clone(),
        filter_categories.clone(),
        is_ios,
        if periods.len() > 1 {
            1000
        } else {
            crate::canonical_queries::DEFAULT_LIMIT
        },
    );
    let chunks = query_periods(client, &query, periods.clone())?;
    let app = merge_app_query_results(&chunks, is_ios);

    let browser_ids = buckets_browser(buckets, host);
    let browser = if browser_ids.is_empty() {
        serde_json::json!({"domains": [], "urls": [], "titles": [], "duration": 0.0})
    } else if is_ios {
        let q = crate::canonical_queries::browser_only_query(&browser_ids);
        let mut result = client
            .query(&q.join("\n"), vec![(start, end)])
            .map_err(|err| err.to_string())?;
        result
            .pop()
            .and_then(|v| v.get("browser").cloned())
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        let q = crate::canonical_queries::android_browser_query(
            &selected,
            &browser_ids,
            categories,
            filter_categories,
            is_ios,
        );
        let chunks = query_periods(client, &q, periods)?;
        merge_full_desktop_results(&chunks)
            .get("browser")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}))
    };

    Ok(serde_json::json!({
        "window": app,
        "browser": browser,
        "stopwatch": {"stopwatch_events": []},
    }))
}

pub fn browser_only_activity_query(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    host: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<serde_json::Value, String> {
    let ids = buckets_browser(buckets, host);
    if ids.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    let query = crate::canonical_queries::browser_only_query(&ids);
    let mut result = client
        .query(&query.join("\n"), vec![(start, end)])
        .map_err(|err| err.to_string())?;
    let browser = result
        .pop()
        .and_then(|value| value.get("browser").cloned())
        .unwrap_or_else(
            || serde_json::json!({"domains": [], "urls": [], "titles": [], "duration": 0.0}),
        );
    Ok(browser_result_shape(browser))
}

fn screentime_name_map(events: &[serde_json::Value]) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for event in events {
        let Some(data) = event.get("data").and_then(serde_json::Value::as_object) else {
            continue;
        };
        let Some(app) = data.get("app").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(title) = data.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        names
            .entry(app.to_string())
            .or_insert_with(|| title.to_string());
    }
    names
}

fn apply_screentime_names(events: &mut serde_json::Value, names: &HashMap<String, String>) {
    let Some(events) = events.as_array_mut() else {
        return;
    };
    for event in events {
        let Some(data) = event
            .get_mut("data")
            .and_then(serde_json::Value::as_object_mut)
        else {
            continue;
        };
        let Some(app) = data
            .get("app")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        if let Some(name) = names.get(&app) {
            data.insert("classname".into(), serde_json::Value::String(app));
            data.insert("app".into(), serde_json::Value::String(name.clone()));
        }
    }
}

/// Apply the upstream multidevice ScreenTime cosmetic remap. iOS events use
/// the bundle identifier as `app` and the human-readable title as `title`; the
/// lookup is deliberately best-effort because the activity result is already
/// valid without it.
fn apply_multidevice_screentime_names(
    client: &AwClient,
    screentime_buckets: &[String],
    periods: &[(DateTime<Utc>, DateTime<Utc>)],
    merged: &mut serde_json::Value,
) {
    if screentime_buckets.is_empty()
        || merged
            .pointer("/window/app_events")
            .and_then(serde_json::Value::as_array)
            .is_none()
    {
        return;
    }
    let query = crate::canonical_queries::screentime_names_query(screentime_buckets);
    let Ok(chunks) = query_periods(client, &query, periods.to_vec()) else {
        return;
    };
    let mut names = HashMap::new();
    for result in &chunks {
        if let Some(events) = result.as_array() {
            for (app, title) in screentime_name_map(events) {
                names.entry(app).or_insert(title);
            }
        }
    }
    if names.is_empty() {
        return;
    }
    for field in ["app_events", "app_cat_events", "title_events"] {
        if let Some(events) = merged
            .get_mut("window")
            .and_then(serde_json::Value::as_object_mut)
            .and_then(|window| window.get_mut(field))
        {
            apply_screentime_names(events, &names);
        }
    }
}

fn multidevice_activity_query(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    hosts: &[String],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    request: &CoreRequest,
) -> Result<serde_json::Value, String> {
    let (host_params, hosts_with_buckets) = build_multidevice_host_params(hosts, buckets);
    let screentime_buckets = host_params
        .values()
        .filter_map(|params| params.android.as_ref())
        .filter(|android| android.is_ios.unwrap_or(false))
        .filter_map(|android| android.bid_android.clone())
        .collect::<Vec<_>>();
    if hosts_with_buckets.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    let params = crate::canonical_queries::MultiQueryParams {
        hosts: hosts_with_buckets.clone(),
        filter_afk: request.filter_afk,
        always_active_pattern: settings
            .get("always_active_pattern")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string(),
        host_params,
        base: BaseQueryParams {
            categories: Some(classes_for_query_from_settings(settings)),
            filter_categories: request.filter_categories.clone(),
            ..Default::default()
        },
    };
    let query = crate::canonical_queries::multidevice_query(&params);
    let periods = split_calendar_periods(start, end, 1);
    let chunks = query_periods(client, &query, periods.clone())?;
    let mut merged = merge_full_desktop_results(&chunks);
    apply_multidevice_screentime_names(client, &screentime_buckets, &periods, &mut merged);
    let cumulative = merged
        .pointer("/window/host_cumulative_durations")
        .and_then(serde_json::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(serde_json::Value::as_f64)
                .collect::<Vec<_>>()
        });
    let raw = merged
        .pointer("/window/host_raw_durations")
        .and_then(serde_json::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(serde_json::Value::as_f64)
                .collect::<Vec<_>>()
        });
    let host_durations = crate::model::host_duration_breakdown(
        &hosts_with_buckets,
        cumulative.as_deref(),
        raw.as_deref(),
    );
    if let Some(window) = merged
        .get_mut("window")
        .and_then(serde_json::Value::as_object_mut)
    {
        window.insert(
            "host_durations".into(),
            serde_json::json!(host_durations
                .iter()
                .map(|hd| serde_json::json!({"host": hd.host, "duration": hd.duration, "overlap": hd.overlap}))
                .collect::<Vec<_>>()),
        );
    }
    Ok(merged)
}

fn shift_wallclock_units(start: DateTime<Utc>, units: i64, unit: &str) -> DateTime<Utc> {
    let local = start.with_timezone(&Local).naive_local();
    let shifted = match unit {
        "months" => {
            if units >= 0 {
                local.checked_add_months(chrono::Months::new(units as u32))
            } else {
                local.checked_sub_months(chrono::Months::new(units.unsigned_abs() as u32))
            }
        }
        _ => Some(local + Duration::days(units)),
    };
    shifted
        .and_then(|naive| Local.from_local_datetime(&naive).earliest())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(start)
}

/// Upstream `timeperiodsAroundTimeperiod`: 31 same-sized periods centered on
/// the selected period. Calendar units shift wall-clock time rather than a
/// fixed number of seconds so day-start settings survive DST transitions.
fn periods_around(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    period_length: &str,
) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let span = end - start;
    let (unit, multiplier) = match period_length {
        "week" => ("days", 7),
        "month" => ("months", 1),
        "year" => ("months", 12),
        "range" => ("days", span.num_days().max(1)),
        "interval" => ("exact", 1),
        _ => ("days", 1),
    };
    (-15..=15)
        .map(|index| {
            if unit == "exact" {
                (start + span * index as i32, end + span * index as i32)
            } else {
                let units = index * multiplier;
                (
                    shift_wallclock_units(start, units, unit),
                    shift_wallclock_units(end, units, unit),
                )
            }
        })
        .collect()
}

fn chunk_periods_by_span(
    periods: &[(DateTime<Utc>, DateTime<Utc>)],
    max_days: f64,
) -> Vec<Vec<(DateTime<Utc>, DateTime<Utc>)>> {
    let mut chunks: Vec<Vec<(DateTime<Utc>, DateTime<Utc>)>> = Vec::new();
    let mut current = Vec::new();
    let mut span = 0.0;
    for period in periods {
        let days = (period.1 - period.0).num_milliseconds() as f64 / 86_400_000.0;
        if !current.is_empty() && span + days > max_days {
            chunks.push(current);
            current = Vec::new();
            span = 0.0;
        }
        current.push(*period);
        span += days;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn active_history_sources(
    buckets: &HashMap<String, aw_models::Bucket>,
    hosts: &[String],
    single_host: &str,
    availability: &HostAvailability,
) -> (
    Vec<crate::canonical_queries::ActivityQuerySource>,
    Option<String>,
) {
    use crate::canonical_queries::ActivityQuerySource;
    if hosts.len() > 1 {
        let (host_params, resolved) = build_multidevice_host_params(hosts, buckets);
        let sources = resolved
            .iter()
            .filter_map(|host| host_params.get(host))
            .map(|params| {
                if let Some(android) = &params.android {
                    ActivityQuerySource {
                        bid_android: android.bid_android.clone(),
                        ..Default::default()
                    }
                } else if let Some(desktop) = &params.desktop {
                    ActivityQuerySource {
                        bid_afk: desktop.bid_afk.clone(),
                        bid_window: desktop.bid_window.clone(),
                        // Browser/audible evidence is unavailable in upstream's
                        // multidevice active-history query.
                        bid_browsers: Vec::new(),
                        ..Default::default()
                    }
                } else {
                    ActivityQuerySource::default()
                }
            })
            .collect::<Vec<_>>();
        return (sources, None);
    }
    if availability.android && !availability.window {
        let ids = buckets_android(buckets, single_host);
        let selected = ids
            .iter()
            .find(|id| id.starts_with("aw-import-screentime"))
            .or_else(|| ids.first())
            .cloned();
        return (Vec::new(), selected);
    }
    (
        vec![ActivityQuerySource {
            bid_afk: buckets_afk(buckets, single_host).first().cloned(),
            bid_window: buckets_window(buckets, single_host).first().cloned(),
            bid_browsers: buckets_browser(buckets, single_host),
            ..Default::default()
        }],
        None,
    )
}

fn deserialize_query_events(value: &serde_json::Value) -> Vec<aw_models::Event> {
    value
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| serde_json::from_value::<aw_models::Event>(event.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Upstream `timeperiodsForBarchart`: hourly buckets for day/exact short
/// intervals, day buckets up to 92 days, then calendar-month buckets clipped
/// to the selected bounds.
fn barchart_periods(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    period_length: &str,
) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let mut periods = Vec::new();
    let span_ms = (end - start).num_milliseconds();
    if span_ms <= 24 * 3600 * 1000
        && (period_length == "day" || period_length == "interval" || period_length == "range")
    {
        let mut cursor = start;
        while cursor < end {
            let next = (cursor + Duration::hours(1)).min(end);
            periods.push((cursor, next));
            cursor = next;
        }
        return periods;
    }
    if span_ms <= 92 * 24 * 3600 * 1000 && period_length != "year" {
        let mut cursor = start;
        while cursor < end {
            let next = shift_wallclock_units(cursor, 1, "days").min(end);
            if next <= cursor {
                break;
            }
            periods.push((cursor, next));
            cursor = next;
        }
        return periods;
    }
    let mut cursor = start;
    while cursor < end {
        let next = shift_wallclock_units(cursor, 1, "months").min(end);
        if next <= cursor {
            break;
        }
        periods.push((cursor, next));
        cursor = next;
    }
    periods
}

fn category_query_for_context(
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    hosts: &[String],
    availability: &HostAvailability,
    request: &CoreRequest,
) -> Option<Vec<String>> {
    let categories = Some(classes_for_query_from_settings(settings));
    if hosts.len() > 1 {
        let (host_params, hosts_with_buckets) = build_multidevice_host_params(hosts, buckets);
        if hosts_with_buckets.is_empty() {
            return None;
        }
        let params = crate::canonical_queries::MultiQueryParams {
            hosts: hosts_with_buckets,
            filter_afk: request.filter_afk,
            always_active_pattern: settings
                .get("always_active_pattern")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string(),
            host_params,
            base: BaseQueryParams {
                categories,
                filter_categories: request.filter_categories.clone(),
                ..Default::default()
            },
        };
        return Some(crate::canonical_queries::category_query(
            crate::canonical_queries::CategoryQueryParams::Multi(&params),
        ));
    }
    let host = hosts.first().map(String::as_str).unwrap_or("");
    if availability.android && !availability.window {
        let ids = buckets_android(buckets, host);
        let bid_android = ids
            .iter()
            .find(|id| id.starts_with("aw-import-screentime"))
            .or_else(|| ids.first())?
            .clone();
        let params = crate::canonical_queries::AndroidQueryParams {
            bid_android: bid_android.clone(),
            is_ios: bid_android.starts_with("aw-import-screentime"),
            keep_event_timestamps: false,
            base: BaseQueryParams {
                categories,
                filter_categories: request.filter_categories.clone(),
                bid_browsers: buckets_browser(buckets, host),
                bid_stopwatch: if request.include_stopwatch {
                    buckets_stopwatch(buckets, host).first().cloned()
                } else {
                    None
                },
                ..Default::default()
            },
        };
        return Some(crate::canonical_queries::category_query(
            crate::canonical_queries::CategoryQueryParams::Android(&params),
        ));
    }
    if !availability.window {
        return None;
    }
    let params = desktop_params(
        buckets,
        settings,
        host,
        request.filter_afk,
        request.include_audible,
        request.include_stopwatch,
        request.filter_categories.clone(),
    )?;
    Some(crate::canonical_queries::category_query(
        crate::canonical_queries::CategoryQueryParams::Desktop(&params),
    ))
}

fn query_category_by_period(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    hosts: &[String],
    availability: &HostAvailability,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    period_length: &str,
    request: &CoreRequest,
) -> Result<Vec<ActiveHistoryPeriod>, String> {
    let Some(query) = category_query_for_context(buckets, settings, hosts, availability, request)
    else {
        return Ok(Vec::new());
    };
    let query = query.join("\n");
    let now = crate::clock::now_utc();
    let mut out = Vec::new();
    for (period_start, period_end) in barchart_periods(start, end, period_length) {
        // Upstream drops buckets whose start is in the future.
        if period_start >= now {
            continue;
        }
        let mut result = client
            .query(&query, vec![(period_start, period_end)])
            .map_err(|err| err.to_string())?;
        let result = result.pop().unwrap_or(serde_json::Value::Null);
        let events = result
            .get("cat_events")
            .map(deserialize_query_events)
            .unwrap_or_default();
        out.push(ActiveHistoryPeriod {
            start: period_start,
            end: period_end,
            events,
        });
    }
    Ok(out)
}

fn query_active_history(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    hosts: &[String],
    availability: &HostAvailability,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    period_length: &str,
    request: &CoreRequest,
) -> Result<Vec<ActiveHistoryPeriod>, String> {
    if matches!(period_length, "range" | "interval" | "all") {
        return Ok(Vec::new());
    }
    let periods = periods_around(start, end, period_length);
    let host = hosts.first().map(String::as_str).unwrap_or("");
    let (sources, android_bucket) = active_history_sources(buckets, hosts, host, availability);
    let mut out = Vec::new();
    if let Some(bucket) = android_bucket.filter(|bucket| !bucket.is_empty()) {
        let query = crate::canonical_queries::activity_query_android(&bucket).join("\n");
        for chunk in chunk_periods_by_span(&periods, 366.0) {
            let results = client
                .query(&query, chunk.clone())
                .map_err(|err| err.to_string())?;
            for ((period_start, period_end), result) in chunk.iter().zip(results.iter()) {
                let duration = result.as_f64().unwrap_or(0.0);
                let mut data = serde_json::Map::new();
                data.insert("status".into(), "not-afk".into());
                out.push(ActiveHistoryPeriod {
                    start: *period_start,
                    end: *period_end,
                    events: vec![aw_models::Event::new(
                        *period_start,
                        Duration::milliseconds((duration * 1000.0) as i64),
                        data,
                    )],
                });
            }
        }
        return Ok(out);
    }
    if sources.is_empty() {
        return Ok(out);
    }
    let options = crate::canonical_queries::ActivityQueryOptions {
        filter_afk: Some(request.filter_afk),
        include_audible: request.include_audible && hosts.len() == 1,
        always_active_pattern: settings
            .get("always_active_pattern")
            .or_else(|| settings.get("alwaysActivePattern"))
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
    };
    let query = crate::canonical_queries::active_duration_query(&sources, &options).join("\n");
    for chunk in chunk_periods_by_span(&periods, 366.0) {
        let results = client
            .query(&query, chunk.clone())
            .map_err(|err| err.to_string())?;
        for ((period_start, period_end), result) in chunk.iter().zip(results.iter()) {
            let mut events = deserialize_query_events(result);
            // Upstream normalizes every active-evidence event, including window
            // and audible/browser fragments, to `status: "not-afk"` before the
            // period-usage visualization consumes it.
            for event in &mut events {
                event.data.insert("status".into(), "not-afk".into());
            }
            out.push(ActiveHistoryPeriod {
                start: *period_start,
                end: *period_end,
                events,
            });
        }
    }
    Ok(out)
}

fn unified_activity_query(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    settings: &serde_json::Value,
    hosts: &[String],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    request: &CoreRequest,
) -> Result<(serde_json::Value, HostAvailability), String> {
    if hosts.len() > 1 {
        let availability = HostAvailability {
            window: hosts
                .iter()
                .any(|host| host_availability(buckets, host).window),
            browser: false,
            editor: hosts
                .iter()
                .any(|host| host_availability(buckets, host).editor),
            // Upstream uses the mobile presentation only when no selected host
            // has a complete desktop window/AFK pair, even if mobile buckets
            // are also present in the merged query.
            android: !hosts
                .iter()
                .any(|host| host_availability(buckets, host).window),
            active: true,
            ios: false,
            category: true,
            stopwatch: false,
        };
        return multidevice_activity_query(client, buckets, settings, hosts, start, end, request)
            .map(|value| (value, availability));
    }
    let host = hosts.first().map(String::as_str).unwrap_or("");
    let availability = host_availability(buckets, host);
    let result = if availability.window {
        desktop_activity_query_with_options(
            client,
            buckets,
            settings,
            host,
            start,
            end,
            request.filter_afk,
            request.include_audible,
            request.include_stopwatch,
            request.filter_categories.clone(),
        )?
    } else if availability.android {
        android_activity_query(
            client,
            buckets,
            settings,
            host,
            start,
            end,
            request.filter_categories.clone(),
        )?
    } else if availability.browser {
        browser_only_activity_query(client, buckets, host, start, end)?
    } else {
        serde_json::Value::Null
    };
    Ok((result, availability))
}

fn all_category_paths(settings: &serde_json::Value) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for (name, _rule) in classes_for_query_from_settings(settings) {
        for end in 1..=name.len() {
            let prefix = name[..end].to_vec();
            if !out.iter().any(|existing| existing == &prefix) {
                out.push(prefix);
            }
        }
    }
    out
}

fn request_with_expanded_category_filter(
    request: &CoreRequest,
    settings: &serde_json::Value,
) -> CoreRequest {
    let mut effective = request.clone();
    if let Some(selection) = request
        .filter_category
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        // The Rune picker stores the human path with " > " separators. Splitting
        // on '>' and trimming is therefore equivalent to the array-valued
        // upstream selection; category names themselves are preserved.
        let selected = selection
            .split('>')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if !selected.is_empty() {
            effective.filter_categories =
                crate::model::expand_category_selection(&selected, &all_category_paths(settings));
        }
    }
    effective
}

fn settings_string<'a>(settings: &'a serde_json::Value, key: &str, default: &'a str) -> &'a str {
    settings
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or(default)
}

fn effective_period_range(
    request: &CoreRequest,
    settings: &serde_json::Value,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let Some(period) = request.period_length.as_deref() else {
        return (request.start, request.end);
    };
    crate::model::local_period_range_with_settings(
        request.period_date.as_deref(),
        period,
        settings_string(settings, "startOfDay", "04:00"),
        settings_string(settings, "startOfWeek", "Monday"),
    )
}

fn logical_date_with_day_offset(timestamp: DateTime<Utc>, start_of_day: &str) -> chrono::NaiveDate {
    let local = timestamp.with_timezone(&chrono::Local);
    let (hour, minute) = {
        let mut parts = start_of_day.split(':');
        let hour = parts.next().and_then(|v| v.parse().ok()).unwrap_or(4);
        let minute = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        (hour.min(23), minute.min(59))
    };
    let boundary = local
        .date_naive()
        .and_hms_opt(hour, minute, 0)
        .expect("valid startOfDay time");
    if local.naive_local() < boundary {
        local.date_naive() - Duration::days(1)
    } else {
        local.date_naive()
    }
}

/// Upstream `earliestEventInBucket`: use aw-server-rust metadata when present,
/// otherwise bisect the indexed newest-before-end query instead of reading the
/// whole bucket. The result is conservative by up to one day, matching the web
/// UI's lower-bound semantics for pre-epoch/imported data.
fn earliest_event_in_bucket(
    client: &AwClient,
    bucket: &aw_models::Bucket,
) -> Result<Option<DateTime<Utc>>, reqwest::Error> {
    if let Some(start) = bucket.metadata.start {
        return Ok(Some(start));
    }
    let latest = client.get_events(&bucket.id, None, None, Some(1))?;
    let Some(latest) = latest.first() else {
        return Ok(None);
    };
    let mut hi = latest.timestamp;
    let mut lo = DateTime::<Utc>::from_timestamp_millis(0).unwrap_or(latest.timestamp);
    for _ in 0..40 {
        if hi - lo <= Duration::days(1) {
            break;
        }
        let midpoint_ms = lo.timestamp_millis() + (hi - lo).num_milliseconds() / 2;
        let Some(midpoint) = DateTime::<Utc>::from_timestamp_millis(midpoint_ms) else {
            break;
        };
        let events = client.get_events(&bucket.id, None, Some(midpoint), Some(1))?;
        if let Some(event) = events.first() {
            hi = hi.min(midpoint).min(event.timestamp);
        } else {
            lo = midpoint;
        }
    }
    Ok(Some(lo))
}

fn relevant_activity_bucket_ids(
    buckets: &HashMap<String, aw_models::Bucket>,
    hosts: &[String],
) -> Vec<String> {
    let mut ids = Vec::new();
    for host in hosts {
        ids.extend(crate::model::buckets_window(buckets, host));
        ids.extend(crate::model::buckets_afk(buckets, host));
        ids.extend(crate::model::buckets_android(buckets, host));
        ids.extend(crate::model::buckets_editor(buckets, host));
        ids.extend(crate::model::buckets_browser(buckets, host));
        ids.extend(crate::model::buckets_stopwatch(buckets, host));
    }
    ids.sort();
    ids.dedup();
    ids
}

fn earliest_relevant_event(
    client: &AwClient,
    buckets: &HashMap<String, aw_models::Bucket>,
    ids: &[String],
) -> Result<Option<DateTime<Utc>>, reqwest::Error> {
    let mut earliest = None;
    for id in ids {
        let Some(bucket) = buckets.get(id) else {
            continue;
        };
        if let Some(start) = earliest_event_in_bucket(client, bucket)? {
            earliest = Some(earliest.map_or(start, |current: DateTime<Utc>| current.min(start)));
        }
    }
    Ok(earliest)
}

fn earliest_date_cache() -> &'static Mutex<HashMap<String, Option<chrono::NaiveDate>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<chrono::NaiveDate>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Upstream keys earliest-date lookup by the effective hosts, startOfDay and
/// sorted bucket IDs. Acta additionally keys the server URL because one native
/// process can technically be pointed at a different server while the worker
/// cache lives in static memory.
fn earliest_date_cache_key(
    server_url: &str,
    hosts: &[String],
    start_of_day: &str,
    ids: &[String],
) -> String {
    let mut sorted_ids = ids.to_vec();
    sorted_ids.sort();
    serde_json::to_string(&(server_url, hosts, start_of_day, &sorted_ids))
        .unwrap_or_else(|_| format!("{server_url}:{hosts:?}:{start_of_day}:{sorted_ids:?}"))
}

fn creation_date_fallback(
    buckets: &HashMap<String, aw_models::Bucket>,
    ids: &[String],
    start_of_day: &str,
) -> Option<chrono::NaiveDate> {
    ids.iter()
        .filter_map(|id| {
            buckets
                .get(id)
                .and_then(|bucket| bucket.metadata.start.or(bucket.created))
        })
        .min()
        .map(|timestamp| logical_date_with_day_offset(timestamp, start_of_day))
}

fn earliest_date_for_activity(
    client: &AwClient,
    server_url: &str,
    buckets: &HashMap<String, aw_models::Bucket>,
    hosts: &[String],
    start_of_day: &str,
    force: bool,
) -> Option<chrono::NaiveDate> {
    let ids = relevant_activity_bucket_ids(buckets, hosts);
    let key = earliest_date_cache_key(server_url, hosts, start_of_day, &ids);
    let cached = earliest_date_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .get(&key)
        .cloned();
    if !force {
        if let Some(cached) = cached {
            return cached;
        }
    }

    match earliest_relevant_event(client, buckets, &ids) {
        Ok(earliest) => {
            let date =
                earliest.map(|timestamp| logical_date_with_day_offset(timestamp, start_of_day));
            earliest_date_cache()
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .insert(key, date);
            date
        }
        Err(_) => {
            // Upstream falls back to bucket creation dates only when the event
            // lookup itself fails. An exact empty result is not replaced by
            // creation metadata. Approximate results are not cached, and an
            // approximate fallback never moves a previously known exact start
            // later (`nextEarliestDate`).
            let approximate = creation_date_fallback(buckets, &ids, start_of_day);
            match (cached.flatten(), approximate) {
                (Some(previous), Some(found)) if previous < found => Some(previous),
                (_, found) => found,
            }
        }
    }
}

fn effective_period_range_with_data(
    client: &AwClient,
    server_url: &str,
    buckets: &HashMap<String, aw_models::Bucket>,
    hosts: &[String],
    request: &CoreRequest,
    settings: &serde_json::Value,
    force: bool,
) -> (DateTime<Utc>, DateTime<Utc>) {
    if request.period_length.as_deref() != Some("all") {
        return effective_period_range(request, settings);
    }
    let start_of_day = settings_string(settings, "startOfDay", "04:00");
    let start_of_week = settings_string(settings, "startOfWeek", "Monday");
    let today = crate::model::today_with_offset(start_of_day);
    let earliest =
        earliest_date_for_activity(client, server_url, buckets, hosts, start_of_day, force)
            .unwrap_or(today);
    let start_date = earliest.min(today);
    let start_text = start_date.to_string();
    let today_text = today.to_string();
    let (start, _) = crate::model::local_period_range_with_settings(
        Some(&start_text),
        "day",
        start_of_day,
        start_of_week,
    );
    let (_, end) = crate::model::local_period_range_with_settings(
        Some(&today_text),
        "day",
        start_of_day,
        start_of_week,
    );
    (start, end)
}

fn earliest_bucket_event_cache() -> &'static Mutex<HashMap<String, Option<DateTime<Utc>>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<DateTime<Utc>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Per-bucket exact earliest-event cache used for All-time custom-bucket
/// widening, mirroring TopBucketData's `earliestByBucket` client-side cache.
fn earliest_bucket_event_cached(
    client: &AwClient,
    server_url: &str,
    bucket: &aw_models::Bucket,
    force: bool,
) -> Result<Option<DateTime<Utc>>, reqwest::Error> {
    if let Some(start) = bucket.metadata.start {
        return Ok(Some(start));
    }
    let key = serde_json::to_string(&(server_url, &bucket.id))
        .unwrap_or_else(|_| format!("{server_url}:{}", bucket.id));
    let cached = earliest_bucket_event_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .get(&key)
        .cloned();
    if !force {
        if let Some(cached) = cached {
            return Ok(cached);
        }
    }
    let found = earliest_event_in_bucket(client, bucket)?;
    earliest_bucket_event_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .insert(key, found.clone());
    Ok(found)
}

/// Raw visualization events are fetched per bucket. Upstream's All-time
/// shared range is based on the host's standard activity buckets, then
/// TopBucketData widens only the selected custom bucket's own query with
/// `rangeCoveringEarliest`; never shorten the shared range here because the
/// canonical Activity query still uses it.
fn widened_event_start(day_start: DateTime<Utc>, earliest: Option<DateTime<Utc>>) -> DateTime<Utc> {
    earliest
        .filter(|start| *start < day_start)
        .unwrap_or(day_start)
}

pub fn fetch_core(server_url: &str, request: &CoreRequest) -> Result<CoreData, String> {
    fetch_core_with_force(server_url, request, false, true)
}

pub(crate) fn fetch_core_with_force(
    server_url: &str,
    request: &CoreRequest,
    force: bool,
    include_active_history: bool,
) -> Result<CoreData, String> {
    let client = client_for(server_url)?;
    let info = client.get_info().map_err(|err| err.to_string())?;
    let buckets = client.get_buckets().map_err(|err| err.to_string())?;
    // Settings are part of the upstream load contract. Propagating failures is
    // essential: the core loader must enter Error and retry instead of silently
    // categorizing a successful-looking load with defaults.
    let settings = get_settings_json(&client)?;
    update_request_timeout_from_settings(&settings);
    // Like upstream resetting its HTTP client timeout after settings load,
    // subsequent core queries use the newly loaded value even on the first
    // refresh that discovered it.
    let client = client_for(server_url)?;

    let all_hosts = sorted_hosts(&buckets, &info.hostname);
    let requested_host = request.host.as_deref().unwrap_or(&info.hostname);
    let selection = parse_host_param(requested_host, &all_hosts);
    let include_fakedata = selection
        .hosts
        .iter()
        .any(|host| host.starts_with("fakedata"));
    let eligible = eligible_multidevice_hosts(&all_hosts, &buckets, include_fakedata);
    let resolved = if crate::model::is_multi_host_selection(&selection) {
        resolve_host_selection(&selection, &eligible)
    } else {
        selection.hosts.clone()
    };
    let query_hosts = if resolved.is_empty() {
        vec![requested_host.to_string()]
    } else {
        resolved
    };

    let (day_start, day_end) = effective_period_range_with_data(
        &client,
        server_url,
        &buckets,
        &query_hosts,
        request,
        &settings,
        force,
    );
    let mut events_by_bucket = HashMap::new();
    let mut event_errors = HashMap::new();
    let all_time = request.period_length.as_deref() == Some("all");
    let standard_bucket_ids = if all_time {
        relevant_activity_bucket_ids(&buckets, &query_hosts)
    } else {
        Vec::new()
    };
    for bucket in buckets.values() {
        // TopBucketData widens out-of-standard buckets individually. Do the
        // same for the native core's raw-event cache without changing the
        // canonical query's shared All-time start. A lookup failure only means
        // no widening here; the bucket's own event fetch error is still
        // reported through `event_errors` below.
        let earliest = if all_time && !standard_bucket_ids.iter().any(|id| id == &bucket.id) {
            earliest_bucket_event_cached(&client, server_url, bucket, force)
                .ok()
                .flatten()
        } else {
            None
        };
        let event_start = widened_event_start(day_start, earliest);
        match client.get_events(&bucket.id, Some(event_start), Some(day_end), None) {
            Ok(events) => {
                events_by_bucket.insert(bucket.id.clone(), events);
            }
            Err(err) => {
                event_errors.insert(bucket.id.clone(), err.to_string());
            }
        }
    }

    let effective_request = request_with_expanded_category_filter(request, &settings);
    let (activity_query, availability) = unified_activity_query(
        &client,
        &buckets,
        &settings,
        &query_hosts,
        day_start,
        day_end,
        &effective_request,
    )?;

    let editor_ids = if query_hosts.len() > 1 {
        let mut ids = query_hosts
            .iter()
            .flat_map(|host| buckets_editor(&buckets, host))
            .collect::<Vec<_>>();
        ids.sort();
        ids.dedup();
        ids
    } else {
        query_hosts
            .first()
            .map(|host| buckets_editor(&buckets, host))
            .unwrap_or_default()
    };
    let editor_query = editor_activity_query_for_ids(&client, &editor_ids, day_start, day_end)?;
    let period_length = request
        .period_length
        .clone()
        .unwrap_or_else(|| "interval".into());
    let (active_history, active_history_error) = if include_active_history {
        match query_active_history(
            &client,
            &buckets,
            &settings,
            &query_hosts,
            &availability,
            day_start,
            day_end,
            &period_length,
            &effective_request,
        ) {
            Ok(history) => (history, None),
            Err(err) => (Vec::new(), Some(err)),
        }
    } else {
        (Vec::new(), None)
    };
    let (category_by_period, category_by_period_error) = match query_category_by_period(
        &client,
        &buckets,
        &settings,
        &query_hosts,
        &availability,
        day_start,
        day_end,
        &period_length,
        &effective_request,
    ) {
        Ok(history) => (history, None),
        Err(err) => (Vec::new(), Some(err)),
    };

    Ok(CoreData {
        server_version: info.version,
        hostname: info.hostname,
        device_id: info.device_id,
        testing: info.testing,
        profile: info.profile,
        buckets,
        events_by_bucket,
        event_errors,
        settings,
        activity_query,
        editor_query,
        active_history,
        active_history_error,
        active_history_loaded: include_active_history,
        category_by_period,
        category_by_period_error,
        period_length,
        day_start,
        day_end,
        query_hosts,
        availability,
    })
}

/// Fetch one bucket's events for an arbitrary page-owned range. Activity's
/// shared core cache intentionally covers only its selected period; pages such
/// as Timeline have independent upstream range controls and use this narrower
/// seam instead of forcing every route through that cache.
pub fn fetch_events_for_range(
    server_url: &str,
    bucket_id: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    limit: Option<u64>,
) -> Result<Vec<aw_models::Event>, String> {
    client_for(server_url)?
        .get_events(bucket_id, Some(start), Some(end), limit)
        .map_err(|err| err.to_string())
}

pub fn query(
    server_url: &str,
    query: &str,
    periods: Vec<(DateTime<Utc>, DateTime<Utc>)>,
) -> Result<Vec<serde_json::Value>, String> {
    client_for(server_url)?
        .query(query, periods)
        .map_err(|err| err.to_string())
}

/// Query using an already split statement array, preserving newlines inside
/// statements exactly as aw-webui posts them.
pub fn query_statements(
    server_url: &str,
    statements: Vec<String>,
    periods: Vec<(DateTime<Utc>, DateTime<Utc>)>,
) -> Result<Vec<serde_json::Value>, String> {
    client_for(server_url)?
        .query_statements(statements, periods)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod query_data_tests {
    use chrono::DateTime;
    use serde_json::json;

    #[test]
    fn classes_for_query_honors_active_set_priority_tombstones_and_select_keys() {
        let settings = json!({
            "active_set_ids": ["primary", "secondary"],
            "category_sets": [
                {"id": "primary", "tombstones": ["[\"Hidden\"]"], "categories": [
                    {"name": ["Work"], "rule": {"type": "regex", "regex": "Primary", "select_keys": ["app"]}}
                ]},
                {"id": "secondary", "categories": [
                    {"name": ["Work"], "rule": {"type": "regex", "regex": "Secondary"}},
                    {"name": ["Hidden"], "rule": {"type": "regex", "regex": "Hidden"}},
                    {"name": ["Media"], "rule": {"type": "regex", "regex": "Media"}}
                ]}
            ],
            "classes": []
        });
        let classes = super::classes_for_query_from_settings(&settings);
        assert_eq!(classes.len(), 2);
        assert_eq!(classes[0].0, vec!["Work"]);
        assert_eq!(classes[0].1["regex"], json!("Primary"));
        assert_eq!(classes[0].1["select_keys"], json!(["app"]));
        assert_eq!(classes[1].0, vec!["Media"]);
    }

    #[test]
    fn effective_default_categories_include_uncategorized_but_query_categories_drop_it() {
        let effective = super::effective_categories_from_settings(&json!({}));
        assert!(effective.iter().any(|(name, rule)| {
            name == &vec!["Uncategorized".to_string()] && rule["type"].is_null()
        }));
        let query = super::classes_for_query_from_settings(&json!({}));
        assert!(
            !query
                .iter()
                .any(|(name, _)| name == &vec!["Uncategorized".to_string()])
        );
    }

    #[test]
    fn stored_category_sets_default_missing_or_dangling_selection_to_first_set() {
        let settings = json!({
            "category_sets": [
                {"id":"first","categories":[{"name":["First"],"rule":{"type":"regex","regex":"first"}}]},
                {"id":"second","categories":[{"name":["Second"],"rule":{"type":"regex","regex":"second"}}]}
            ],
            "classes": [{"name":["Legacy"],"rule":{"type":"regex","regex":"legacy"}}]
        });
        for active in [json!(null), json!([]), json!(["missing"])] {
            let mut settings = settings.clone();
            settings["active_set_ids"] = active;
            let classes = super::classes_for_query_from_settings(&settings);
            assert_eq!(classes.len(), 1);
            assert_eq!(classes[0].0, vec!["First"]);
        }
    }

    #[test]
    fn explicit_empty_legacy_classes_stay_empty_for_query_categories() {
        assert!(super::classes_for_query_from_settings(&json!({"classes": []})).is_empty());
        assert!(super::effective_categories_from_settings(&json!({"classes": []})).is_empty());
    }

    #[test]
    fn classes_for_query_decodes_legacy_strings_and_blank_regexes() {
        let stored = serde_json::to_string(&json!([
            {"name": ["Blank"], "rule": {"type": "regex", "regex": ""}},
            {"name": ["None"], "rule": {"type": null}}
        ]))
        .unwrap();
        let classes = super::classes_for_query_from_settings(&json!({"classes": stored}));
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].0, vec!["Blank"]);
        assert_eq!(classes[0].1, json!({"type": "none"}));
    }

    #[test]
    fn merged_events_sum_durations_keep_earliest_timestamp_and_limit() {
        let events = vec![
            json!({"timestamp":"2026-01-01T10:00:00Z","duration":2.0,"data":{"app":"B","title":"two"}}),
            json!({"timestamp":"2026-01-01T09:00:00Z","duration":3.0,"data":{"app":"B","title":"two"}}),
            json!({"timestamp":"2026-01-01T11:00:00Z","duration":4.0,"data":{"app":"A","title":"one"}}),
        ];
        let merged = super::merge_events_by_keys_json(events, &["app", "title"], Some(1));
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0]["duration"], json!(5.0));
        assert_eq!(merged[0]["timestamp"], json!("2026-01-01T09:00:00Z"));
    }

    #[test]
    fn earliest_cache_key_uses_sorted_ids_hosts_day_and_server() {
        let ids = vec!["b".to_string(), "a".to_string()];
        let hosts = vec!["host".to_string()];
        let key = super::earliest_date_cache_key("http://one", &hosts, "04:00", &ids);
        assert!(key.contains("http://one"));
        assert!(key.contains("04:00"));
        assert!(key.find("\"a\"").unwrap() < key.find("\"b\"").unwrap());
        assert_ne!(
            key,
            super::earliest_date_cache_key("http://two", &hosts, "04:00", &ids)
        );
    }

    #[test]
    fn creation_date_fallback_is_only_an_approximate_error_fallback() {
        // The helper itself has no lookup-error input; `earliest_date_for_activity`
        // calls it only in the `Err` branch. This pins the date conversion it
        // performs when that fallback is legitimately used.
        let mut buckets = std::collections::HashMap::new();
        buckets.insert(
            "a".into(),
            aw_models::Bucket {
                bid: None,
                id: "a".into(),
                created: Some(
                    DateTime::parse_from_rfc3339("2026-01-02T03:30:00Z")
                        .unwrap()
                        .with_timezone(&chrono::Utc),
                ),
                _type: "currentwindow".into(),
                client: "test".into(),
                hostname: "host".into(),
                data: Default::default(),
                metadata: Default::default(),
                events: None,
                last_updated: None,
            },
        );
        let date = super::creation_date_fallback(&buckets, &["a".into()], "04:00").unwrap();
        assert_eq!(date.to_string(), "2026-01-01");
    }

    #[test]
    fn calendar_period_split_clips_final_chunk() {
        let start = DateTime::parse_from_rfc3339("2026-01-01T04:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let end = DateTime::parse_from_rfc3339("2026-01-03T06:30:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let periods = super::split_calendar_periods(start, end, 1);
        assert!(periods.len() >= 2);
        assert_eq!(periods.last().unwrap().1, end);
    }
}
