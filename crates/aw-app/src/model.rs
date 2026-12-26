use std::collections::HashMap;

use aw_models::{Bucket, Event};
use chrono::{DateTime, Datelike, Utc};

#[derive(Clone, Debug)]
pub struct CoreRequest {
    pub host: Option<String>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Optional route period/date. When present, the loader computes the final
    /// range only after server settings are available so custom startOfDay and
    /// startOfWeek affect the canonical query exactly as upstream.
    pub period_length: Option<String>,
    pub period_date: Option<String>,
    pub filter_afk: bool,
    pub include_audible: bool,
    pub include_stopwatch: bool,
    /// Raw UI category selection. The backend expands it to descendants after
    /// loading category settings, as upstream does in Activity.vue.
    pub filter_category: Option<String>,
    pub filter_categories: Vec<Vec<String>>,
}

impl CoreRequest {
    pub fn local_day() -> Self {
        let (start, end) = crate::api::local_day_range(crate::clock::now_local());
        Self {
            host: None,
            start,
            end,
            period_length: Some("day".into()),
            period_date: None,
            filter_afk: true,
            include_audible: false,
            include_stopwatch: true,
            filter_category: None,
            filter_categories: Vec::new(),
        }
    }
}

pub fn local_period_range(date: Option<&str>, period: &str) -> (DateTime<Utc>, DateTime<Utc>) {
    // Upstream defaults (`stores/settings.ts`): days start at 04:00 and weeks
    // start on Monday unless the server settings say otherwise.
    local_period_range_with_settings(date, period, "04:00", "Monday")
}

pub enum Load<T> {
    Loading,
    Ready(T),
    Error(String),
}

#[derive(Clone, Debug)]
pub struct ActiveHistoryPeriod {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub events: Vec<Event>,
}

#[derive(Clone)]
pub struct CoreData {
    pub server_version: String,
    pub hostname: String,
    pub device_id: String,
    pub testing: bool,
    pub profile: String,
    pub buckets: HashMap<String, Bucket>,
    pub events_by_bucket: HashMap<String, Vec<Event>>,
    /// Per-bucket event fetch failures. Upstream loads bucket metadata and
    /// events independently, so one unreadable/oversized bucket must not make
    /// every unrelated page look like the server is down.
    pub event_errors: HashMap<String, String>,
    pub settings: serde_json::Value,
    pub activity_query: serde_json::Value,
    pub editor_query: serde_json::Value,
    /// Upstream `active.history`: 31 same-sized periods around the selected
    /// period, used by the period-usage strip.
    pub active_history: Vec<ActiveHistoryPeriod>,
    pub active_history_error: Option<String>,
    /// Whether this snapshot requested the Activity-only active history.
    /// Non-Activity snapshots leave this false so Activity can refresh on
    /// entry and show loading until real history arrives.
    pub active_history_loaded: bool,
    /// Per-barchart-bucket category aggregates from upstream `categoryQuery`.
    /// Hours for a single day, days for week/month-length views, and calendar
    /// months for year/long ranges.
    pub category_by_period: Vec<ActiveHistoryPeriod>,
    pub category_by_period_error: Option<String>,
    pub period_length: String,
    pub day_start: DateTime<Utc>,
    pub day_end: DateTime<Utc>,
    /// Concrete hosts used by the activity query after `@all`/comma-selection
    /// resolution. A single unresolved or unknown host is preserved verbatim.
    pub query_hosts: Vec<String>,
    pub availability: HostAvailability,
}

impl CoreData {
    pub fn bucket_events(&self, bucket_id: &str) -> &[Event] {
        self.events_by_bucket
            .get(bucket_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn events_of_type(&self, bucket_type: &str) -> Vec<Event> {
        let mut events = Vec::new();
        for bucket in self.buckets.values() {
            if bucket._type == bucket_type {
                events.extend(self.bucket_events(&bucket.id).iter().cloned());
            }
        }
        events.sort_by_key(|event| event.timestamp);
        events
    }

    pub fn hostnames(&self) -> Vec<String> {
        sorted_hosts(&self.buckets, &self.hostname)
    }

    pub fn events_of_type_for_host(&self, bucket_type: &str, host: &str) -> Vec<Event> {
        let mut events = Vec::new();
        for bucket in self.buckets.values() {
            if bucket._type == bucket_type && bucket.hostname == host {
                events.extend(self.bucket_events(&bucket.id).iter().cloned());
            }
        }
        events.sort_by_key(|event| event.timestamp);
        events
    }

    pub fn window_events(&self) -> Vec<Event> {
        self.events_of_type("currentwindow")
    }

    pub fn window_events_for(&self, host: &str) -> Vec<Event> {
        self.events_of_type_for_host("currentwindow", host)
    }

    pub fn afk_events(&self) -> Vec<Event> {
        self.events_of_type("afkstatus")
    }

    pub fn afk_events_for(&self, host: &str) -> Vec<Event> {
        self.events_of_type_for_host("afkstatus", host)
    }
}

/// Hostname harmonization from upstream `stores/buckets.ts`: some server
/// variants put the real hostname in bucket data rather than the top-level
/// hostname field.
pub fn bucket_hostname(bucket: &Bucket) -> &str {
    if !bucket.hostname.is_empty() {
        &bucket.hostname
    } else {
        bucket
            .data
            .get("hostname")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
    }
}

pub fn bucket_device_id(bucket: &Bucket) -> &str {
    bucket
        .data
        .get("device_id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| bucket_hostname(bucket))
}

fn sorted_bucket_ids(
    buckets: &HashMap<String, Bucket>,
    mut predicate: impl FnMut(&Bucket) -> bool,
) -> Vec<String> {
    let mut ids = buckets
        .values()
        .filter(|bucket| predicate(bucket))
        .map(|bucket| bucket.id.clone())
        .collect::<Vec<_>>();
    // The upstream bucket store sorts by ascending id once when loading, so
    // `[0]` in every selector is deterministic and follows that order.
    ids.sort();
    ids
}

/// Exact upstream `bucketsByType` selector, including the opt-in `unknown`
/// pseudo-host fallback used by browser, editor and stopwatch buckets.
pub fn buckets_by_type(
    buckets: &HashMap<String, Bucket>,
    host: &str,
    bucket_type: &str,
    fallback_unknown_host: bool,
) -> Vec<String> {
    let mut ids = sorted_bucket_ids(buckets, |bucket| {
        bucket._type == bucket_type && bucket.hostname == host
    });
    if ids.is_empty() && fallback_unknown_host {
        ids = sorted_bucket_ids(buckets, |bucket| {
            bucket._type == bucket_type && bucket.hostname == "unknown"
        });
    }
    ids
}

pub fn buckets_afk(buckets: &HashMap<String, Bucket>, host: &str) -> Vec<String> {
    buckets_by_type(buckets, host, "afkstatus", false)
}

pub fn buckets_window(buckets: &HashMap<String, Bucket>, host: &str) -> Vec<String> {
    sorted_bucket_ids(buckets, |bucket| {
        bucket._type == "currentwindow"
            && bucket.hostname == host
            && !bucket.id.starts_with("aw-watcher-android")
    })
}

pub fn buckets_android(buckets: &HashMap<String, Bucket>, host: &str) -> Vec<String> {
    let mut ids = sorted_bucket_ids(buckets, |bucket| {
        bucket.hostname == host
            && ((bucket._type == "currentwindow" && bucket.id.starts_with("aw-watcher-android"))
                || (bucket._type == "app" && bucket.id.starts_with("aw-import-screentime")))
    });
    // Keep Android watcher and ScreenTime ids each in id order while grouping
    // them exactly like upstream's `[...android, ...ios]` concatenation.
    ids.sort_by_key(|id| id.starts_with("aw-import-screentime"));
    ids
}

pub fn buckets_editor(buckets: &HashMap<String, Bucket>, host: &str) -> Vec<String> {
    buckets_by_type(buckets, host, "app.editor.activity", true)
}

pub fn buckets_browser(buckets: &HashMap<String, Bucket>, host: &str) -> Vec<String> {
    buckets_by_type(buckets, host, "web.tab.current", true)
}

pub fn buckets_stopwatch(buckets: &HashMap<String, Bucket>, host: &str) -> Vec<String> {
    buckets_by_type(buckets, host, "general.stopwatch", true)
}

/// Actual bucket IDs for a desktop host, falling back to the conventional
/// names only when no matching bucket is loaded. This is upstream
/// `desktopBucketIds`; availability checks still require real buckets.
pub fn desktop_bucket_ids(buckets: &HashMap<String, Bucket>, host: &str) -> (String, String) {
    (
        buckets_window(buckets, host)
            .first()
            .cloned()
            .unwrap_or_else(|| format!("aw-watcher-window_{host}")),
        buckets_afk(buckets, host)
            .first()
            .cloned()
            .unwrap_or_else(|| format!("aw-watcher-afk_{host}")),
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostAvailability {
    pub window: bool,
    pub browser: bool,
    pub editor: bool,
    pub android: bool,
    /// AFK-based active-time history availability in single-device mode.
    pub active: bool,
    /// ScreenTime/iOS presentation in single-device mode.
    pub ios: bool,
    pub category: bool,
    pub stopwatch: bool,
}

pub fn host_availability(buckets: &HashMap<String, Bucket>, host: &str) -> HostAvailability {
    let window =
        !buckets_window(buckets, host).is_empty() && !buckets_afk(buckets, host).is_empty();
    let android = !buckets_android(buckets, host).is_empty();
    let android_ids = buckets_android(buckets, host);
    HostAvailability {
        window,
        browser: !buckets_browser(buckets, host).is_empty(),
        editor: !buckets_editor(buckets, host).is_empty(),
        android,
        active: !buckets_afk(buckets, host).is_empty(),
        ios: android_ids
            .iter()
            .any(|id| id.starts_with("aw-import-screentime")),
        category: window || android,
        stopwatch: !buckets_stopwatch(buckets, host).is_empty(),
    }
}

/// Upstream host ordering: the server's own host first, then hosts with a
/// usable window/AFK pair (or one half of it), then most recently updated.
pub fn sorted_hosts(buckets: &HashMap<String, Bucket>, self_host: &str) -> Vec<String> {
    // Upstream materializes buckets in lexicographically sorted bucket-ID
    // order before deriving unique hostnames. Preserve that insertion order for
    // exact ordering ties: selector index zero depends on it.
    let mut sorted_ids = buckets.keys().cloned().collect::<Vec<_>>();
    sorted_ids.sort();
    let mut hosts = Vec::new();
    for id in sorted_ids {
        let host = bucket_hostname(&buckets[&id]).to_string();
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    hosts.sort_by(|a, b| {
        let rank = |host: &str| {
            let self_rank = usize::from(host == self_host) * 4;
            let has_window = !buckets_window(buckets, host).is_empty();
            let has_afk = !buckets_afk(buckets, host).is_empty();
            self_rank
                + match (has_window, has_afk) {
                    (true, true) => 2,
                    (true, false) | (false, true) => 1,
                    _ => 0,
                }
        };
        let latest = |host: &str| {
            buckets
                .values()
                .filter(|bucket| bucket.hostname == host)
                .filter_map(|bucket| bucket.last_updated)
                .max()
        };
        rank(b)
            .cmp(&rank(a))
            .then_with(|| latest(b).cmp(&latest(a)))
            .then_with(|| a.cmp(b))
    });
    hosts
}

/// Hosts offered in device pickers: all real hosts, or `unknown` only when it
/// is the sole pseudo-host present (`deviceHostnames` upstream).
pub fn device_hostnames(hosts: &[String]) -> Vec<String> {
    let known = hosts
        .iter()
        .filter(|host| !host.is_empty() && host.as_str() != "unknown")
        .cloned()
        .collect::<Vec<_>>();
    if known.is_empty() {
        hosts.to_vec()
    } else {
        known
    }
}

#[derive(Clone, Debug)]
pub struct DeviceGroup {
    pub buckets: Vec<String>,
    pub device_id: String,
    pub device_ids: Vec<String>,
    pub hostname: String,
    pub hostnames: Vec<String>,
    pub first_seen: Option<DateTime<Utc>>,
    pub last_updated: Option<DateTime<Utc>>,
}

/// Group buckets by device with upstream's hostname/device_id harmonization.
/// The key is the top-level hostname when present and the device id otherwise.
pub fn buckets_by_device(
    buckets: &HashMap<String, Bucket>,
    self_host: &str,
) -> Vec<(String, DeviceGroup)> {
    let mut groups: HashMap<String, Vec<&Bucket>> = HashMap::new();
    for bucket in buckets.values() {
        let key = if !bucket.hostname.is_empty() {
            bucket.hostname.clone()
        } else {
            bucket_device_id(bucket).to_string()
        };
        groups.entry(key).or_default().push(bucket);
    }
    let uuid =
        regex::Regex::new(r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
            .expect("uuid regex");
    let mut out = Vec::new();
    for (key, group) in groups {
        let mut hostnames = group
            .iter()
            .map(|bucket| bucket_hostname(bucket).to_string())
            .collect::<Vec<_>>();
        hostnames.sort();
        hostnames.dedup();
        let mut device_ids = group
            .iter()
            .map(|bucket| bucket_device_id(bucket).to_string())
            .collect::<Vec<_>>();
        device_ids.sort();
        device_ids.dedup();
        let hostname_set = hostnames
            .iter()
            .map(|host| host.to_lowercase())
            .collect::<std::collections::HashSet<_>>();
        let device_id = device_ids
            .iter()
            .find(|id| uuid.is_match(id))
            .or_else(|| {
                device_ids
                    .iter()
                    .find(|id| !hostname_set.contains(&id.to_lowercase()))
            })
            .or_else(|| device_ids.first())
            .cloned()
            .unwrap_or_default();
        let first_seen = group
            .iter()
            .filter_map(|bucket| bucket.created.or(bucket.metadata.start))
            .min();
        let last_updated = group
            .iter()
            .filter_map(|bucket| bucket.last_updated.or(bucket.metadata.end))
            .max();
        let mut ids = group
            .iter()
            .map(|bucket| bucket.id.clone())
            .collect::<Vec<_>>();
        ids.sort();
        out.push((
            key,
            DeviceGroup {
                buckets: ids,
                device_id,
                device_ids,
                hostname: hostnames.first().cloned().unwrap_or_default(),
                hostnames,
                first_seen,
                last_updated,
            },
        ));
    }
    out.sort_by(|(key_a, a), (key_b, b)| {
        let self_a = usize::from(key_a == self_host);
        let self_b = usize::from(key_b == self_host);
        self_b
            .cmp(&self_a)
            .then_with(|| b.last_updated.cmp(&a.last_updated))
            .then_with(|| key_a.cmp(key_b))
    });
    out
}

pub const ALL_DEVICES: &str = "@all";
pub const HOST_SEPARATOR: char = ',';

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostSelection {
    pub all: bool,
    pub hosts: Vec<String>,
}

pub(crate) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let hex = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            // decodeURIComponent is all-or-nothing: one malformed percent
            // escape throws and upstream keeps the complete input literally.
            if i + 2 >= bytes.len() {
                return input.to_string();
            }
            let Some(hi) = hex(bytes[i + 1]) else {
                return input.to_string();
            };
            let Some(lo) = hex(bytes[i + 2]) else {
                return input.to_string();
            };
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

pub(crate) fn encode_uri_component(input: &str) -> String {
    let mut out = String::new();
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Parse the Activity route `:host` segment exactly as upstream
/// `parseHostParam`: exact known-host matches win over list syntax, `@all`
/// means every device, and list entries are percent-decoded once more.
pub fn parse_host_param(param: &str, known_hosts: &[String]) -> HostSelection {
    if param == ALL_DEVICES {
        return HostSelection {
            all: true,
            hosts: Vec::new(),
        };
    }
    if param.is_empty() {
        return HostSelection::default();
    }
    let mut items = if param.contains(HOST_SEPARATOR) {
        param
            .split(HOST_SEPARATOR)
            .map(|part| percent_decode(part.trim()))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let mut unique = Vec::new();
    for item in items {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    items = unique;
    if items.len() > 1
        && items
            .iter()
            .all(|host| known_hosts.iter().any(|k| k == host))
    {
        return HostSelection {
            all: false,
            hosts: items,
        };
    }
    if known_hosts.iter().any(|host| host == param) {
        return HostSelection {
            all: false,
            hosts: vec![param.to_string()],
        };
    }
    let decoded = percent_decode(param);
    if known_hosts.iter().any(|host| host == &decoded) {
        return HostSelection {
            all: false,
            hosts: vec![decoded],
        };
    }
    HostSelection {
        all: false,
        hosts: if items.is_empty() {
            vec![param.to_string()]
        } else {
            items
        },
    }
}

pub fn format_host_param(selection: &HostSelection) -> String {
    if selection.all {
        return ALL_DEVICES.to_string();
    }
    if selection.hosts.len() == 1 {
        let host = &selection.hosts[0];
        if host == ALL_DEVICES || host.contains(HOST_SEPARATOR) {
            return encode_uri_component(&encode_uri_component(host));
        }
        return encode_uri_component(host);
    }
    selection
        .hosts
        .iter()
        .map(|host| encode_uri_component(&encode_uri_component(host)))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn is_multi_host_selection(selection: &HostSelection) -> bool {
    selection.all || selection.hosts.len() > 1
}

pub fn resolve_host_selection(selection: &HostSelection, eligible_hosts: &[String]) -> Vec<String> {
    if selection.all {
        return eligible_hosts.to_vec();
    }
    if selection.hosts.len() <= 1 {
        return selection.hosts.clone();
    }
    eligible_hosts
        .iter()
        .filter(|host| selection.hosts.contains(host))
        .cloned()
        .collect()
}

pub fn toggle_host_in_selection(
    selection: &HostSelection,
    host: &str,
    eligible_hosts: &[String],
) -> HostSelection {
    let current = resolve_host_selection(selection, eligible_hosts);
    let mut next = if current.iter().any(|h| h == host) {
        current
            .into_iter()
            .filter(|h| h != host)
            .collect::<Vec<_>>()
    } else {
        let mut next = current;
        next.push(host.to_string());
        next
    };
    if next.is_empty() {
        return selection.clone();
    }
    let mut ordered = eligible_hosts
        .iter()
        .filter(|h| next.contains(h))
        .cloned()
        .collect::<Vec<_>>();
    for host in next.drain(..) {
        if !ordered.contains(&host) {
            ordered.push(host);
        }
    }
    if ordered.len() > 1 && ordered.len() == eligible_hosts.len() {
        return HostSelection {
            all: true,
            hosts: Vec::new(),
        };
    }
    HostSelection {
        all: false,
        hosts: ordered,
    }
}

pub fn eligible_multidevice_hosts(
    hosts: &[String],
    buckets: &HashMap<String, Bucket>,
    include_fakedata: bool,
) -> Vec<String> {
    hosts
        .iter()
        .filter(|host| {
            !host.is_empty()
                && host.as_str() != "unknown"
                && ((!buckets_window(buckets, host).is_empty()
                    && !buckets_afk(buckets, host).is_empty())
                    || !buckets_android(buckets, host).is_empty())
                && (include_fakedata || !host.starts_with("fakedata"))
        })
        .cloned()
        .collect()
}

/// Build the per-host overrides used by upstream `multideviceQuery`, using the
/// real synced bucket IDs and the Android path for mobile-only devices.
pub fn build_multidevice_host_params(
    hosts: &[String],
    buckets: &HashMap<String, Bucket>,
) -> (
    std::collections::HashMap<String, crate::canonical_queries::HostParamsOverride>,
    Vec<String>,
) {
    use crate::canonical_queries::{AndroidOverride, DesktopOverride, HostParamsOverride};
    let mut params = HashMap::new();
    let mut hosts_with_buckets = Vec::new();
    for host in hosts {
        let window = buckets_window(buckets, host).first().cloned();
        let afk = buckets_afk(buckets, host).first().cloned();
        if let (Some(bid_window), Some(bid_afk)) = (window, afk) {
            params.insert(
                host.clone(),
                HostParamsOverride {
                    desktop: Some(DesktopOverride {
                        bid_window: Some(bid_window),
                        bid_afk: Some(bid_afk),
                        ..Default::default()
                    }),
                    android: None,
                },
            );
            hosts_with_buckets.push(host.clone());
            continue;
        }
        let android_ids = buckets_android(buckets, host);
        let bid_android = android_ids
            .iter()
            .find(|id| id.starts_with("aw-import-screentime"))
            .or_else(|| android_ids.first())
            .cloned();
        if let Some(bid_android) = bid_android {
            params.insert(
                host.clone(),
                HostParamsOverride {
                    desktop: None,
                    android: Some(AndroidOverride {
                        is_ios: Some(bid_android.starts_with("aw-import-screentime")),
                        bid_android: Some(bid_android),
                    }),
                },
            );
            hosts_with_buckets.push(host.clone());
        }
    }
    (params, hosts_with_buckets)
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostDuration {
    pub host: String,
    pub duration: f64,
    pub overlap: f64,
}

pub fn host_duration_breakdown(
    hosts: &[String],
    cumulative: Option<&[f64]>,
    raw: Option<&[f64]>,
) -> Vec<HostDuration> {
    let Some(cumulative) = cumulative else {
        return Vec::new();
    };
    if cumulative.len() != hosts.len() {
        return Vec::new();
    }
    hosts
        .iter()
        .enumerate()
        .map(|(i, host)| {
            let previous = if i > 0 {
                cumulative.get(i - 1).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            let duration = (cumulative.get(i).copied().unwrap_or(0.0) - previous).max(0.0);
            let own = raw.and_then(|raw| raw.get(i)).copied().unwrap_or(duration);
            HostDuration {
                host: host.clone(),
                duration,
                overlap: (own - duration).max(0.0),
            }
        })
        .collect()
}

pub(crate) fn parse_start_of_day(value: &str) -> (u32, u32) {
    let mut parts = value.split(':');
    let hour = parts.next().and_then(|v| v.parse().ok()).unwrap_or(4);
    let minute = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    (hour.min(23), minute.min(59))
}

pub(crate) fn local_wall_datetime(
    date: chrono::NaiveDate,
    hour: u32,
    minute: u32,
) -> Option<DateTime<Utc>> {
    let naive = date.and_hms_opt(hour, minute, 0)?;
    match naive.and_local_timezone(chrono::Local) {
        chrono::LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
        chrono::LocalResult::Ambiguous(a, _) => Some(a.with_timezone(&Utc)),
        chrono::LocalResult::None => {
            // Moment moves an impossible spring-forward wall time forward.
            // Stepping an hour is sufficient for real-zone transitions and is
            // deterministic in tests.
            (naive + chrono::Duration::hours(1))
                .and_local_timezone(chrono::Local)
                .single()
                .map(|dt| dt.with_timezone(&Utc))
        }
    }
}

fn add_calendar_months(date: chrono::NaiveDate, months: i32) -> chrono::NaiveDate {
    let total = date.year() * 12 + (date.month() as i32 - 1) + months;
    let year = total.div_euclid(12);
    let month = (total.rem_euclid(12) + 1) as u32;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 30,
    };
    chrono::NaiveDate::from_ymd_opt(year, month, date.day().min(max_day)).unwrap_or(date)
}

/// Today's logical date under the upstream start-of-day offset.
pub fn today_with_offset(start_of_day: &str) -> chrono::NaiveDate {
    let now = crate::clock::now_local();
    let (hour, minute) = parse_start_of_day(start_of_day);
    let boundary = now
        .date_naive()
        .and_hms_opt(hour, minute, 0)
        .expect("valid startOfDay time");
    if now.naive_local() < boundary {
        now.date_naive() - chrono::Duration::days(1)
    } else {
        now.date_naive()
    }
}

/// Snap a date to the first day of its day/week/month/year period, with the
/// upstream configurable week start (`Sunday`, `Monday` or `Saturday`).
pub fn period_start_date(
    date: chrono::NaiveDate,
    period: &str,
    start_of_week: &str,
) -> chrono::NaiveDate {
    match period {
        "week" => {
            let week_start = match start_of_week {
                "Sunday" => 0,
                "Saturday" => 6,
                _ => 1,
            };
            let weekday = date.weekday().num_days_from_sunday() as i64;
            date - chrono::Duration::days((weekday - week_start + 7) % 7)
        }
        "month" => date.with_day(1).unwrap_or(date),
        "year" => chrono::NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap_or(date),
        _ => date,
    }
}

/// Calendar-accurate Activity period range. Unlike adding elapsed-day
/// durations, day/week/month/year ends preserve wall-clock time across DST,
/// matching moment's calendar arithmetic in the upstream web UI.
pub fn local_period_range_with_settings(
    date: Option<&str>,
    period: &str,
    start_of_day: &str,
    start_of_week: &str,
) -> (DateTime<Utc>, DateTime<Utc>) {
    if period == "interval" {
        if let Some((raw_start, raw_end)) = date.and_then(|value| value.split_once("..")) {
            let instant_re = regex::Regex::new(
                r"^\d{4}-\d{2}-\d{2}T([01]\d|2[0-3]):[0-5]\d:[0-5]\d(Z|[+-]([01]\d|2[0-3]):[0-5]\d)$",
            )
            .expect("instant regex");
            if instant_re.is_match(raw_start) && instant_re.is_match(raw_end) {
                if let (Ok(start), Ok(end)) = (
                    DateTime::parse_from_rfc3339(raw_start),
                    DateTime::parse_from_rfc3339(raw_end),
                ) {
                    let span = end.with_timezone(&Utc) - start.with_timezone(&Utc);
                    if span > chrono::Duration::zero() && span <= chrono::Duration::days(92) {
                        return (start.with_timezone(&Utc), end.with_timezone(&Utc));
                    }
                }
            }
        }
    }
    if period == "range" {
        if let Some((raw_start, raw_end)) = date.and_then(|value| value.split_once("..")) {
            let date_re = regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$").expect("date regex");
            if date_re.is_match(raw_start) && date_re.is_match(raw_end) {
                if let (Ok(first), Ok(last)) = (
                    chrono::NaiveDate::parse_from_str(raw_start, "%Y-%m-%d"),
                    chrono::NaiveDate::parse_from_str(raw_end, "%Y-%m-%d"),
                ) {
                    if last >= first {
                        let (hour, minute) = parse_start_of_day(start_of_day);
                        let start = local_wall_datetime(first, hour, minute)
                            .unwrap_or_else(|| crate::clock::now_local().with_timezone(&Utc));
                        let end =
                            local_wall_datetime(last + chrono::Duration::days(1), hour, minute)
                                .unwrap_or(start + chrono::Duration::days(1));
                        return (start, end);
                    }
                }
            }
        }
    }
    // Valid range/interval inputs returned above. When either one is invalid,
    // upstream shows a warning and falls back to today rather than interpreting
    // the first ten bytes of the malformed range as a day date.
    let parsed = if matches!(period, "range" | "interval") {
        None
    } else {
        date.and_then(|date| {
            chrono::NaiveDate::parse_from_str(date.get(..10).unwrap_or(date), "%Y-%m-%d").ok()
        })
    };
    let base = parsed.unwrap_or_else(|| today_with_offset(start_of_day));
    let base = period_start_date(base, period, start_of_week);
    let (start_date, end_date) = match period {
        "week" => (base, base + chrono::Duration::days(7)),
        "month" => (base, add_calendar_months(base, 1)),
        "year" => (base, add_calendar_months(base, 12)),
        // Rolling periods end at the logical today boundary and therefore
        // start len-1 calendar days earlier (upstream Activity.vue).
        "last7d" => (
            base - chrono::Duration::days(6),
            base + chrono::Duration::days(1),
        ),
        "last30d" => (
            base - chrono::Duration::days(29),
            base + chrono::Duration::days(1),
        ),
        _ => (base, base + chrono::Duration::days(1)),
    };
    let (hour, minute) = parse_start_of_day(start_of_day);
    let start = local_wall_datetime(start_date, hour, minute)
        .unwrap_or_else(|| crate::clock::now_local().with_timezone(&Utc));
    let end =
        local_wall_datetime(end_date, hour, minute).unwrap_or(start + chrono::Duration::days(1));
    (start, end)
}

/// Split a route category (`A>B`) exactly as upstream, then include every
/// descendant category. Uncategorized remains an ordinary selectable path.
pub fn filter_categories_for_selection(
    route_category: Option<&str>,
    all_categories: &[Vec<String>],
) -> Vec<Vec<String>> {
    let Some(route_category) = route_category.filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    let selected = route_category
        .split('>')
        .map(percent_decode)
        .collect::<Vec<_>>();
    expand_category_selection(&selected, all_categories)
}

/// Include the selected category and every strict descendant, matching
/// Activity.vue's `filter_categories` computed value.
pub fn expand_category_selection(
    selected: &[String],
    all_categories: &[Vec<String>],
) -> Vec<Vec<String>> {
    let mut out = vec![selected.to_vec()];
    out.extend(
        all_categories
            .iter()
            .filter(|candidate| candidate.len() > selected.len() && candidate.starts_with(selected))
            .cloned(),
    );
    out
}

pub fn data_string<'a>(event: &'a Event, key: &str) -> Option<&'a str> {
    event.data.get(key)?.as_str()
}

pub fn event_seconds(event: &Event) -> f64 {
    event.duration.num_nanoseconds().unwrap_or(0) as f64 / 1_000_000_000.0
}

#[derive(Clone, Debug)]
pub struct Usage {
    pub key: String,
    pub seconds: f64,
    pub events: usize,
}

pub fn sum_durations_by_key(events: &[Event], key: &str) -> Vec<Usage> {
    let mut totals: HashMap<String, (i64, usize)> = HashMap::new();
    for event in events {
        if let Some(value) = data_string(event, key) {
            let entry = totals.entry(value.to_string()).or_default();
            entry.0 += event.duration.num_nanoseconds().unwrap_or(0);
            entry.1 += 1;
        }
    }
    let mut usage = totals
        .into_iter()
        .map(|(key, (nanos, events))| Usage {
            key,
            seconds: nanos as f64 / 1_000_000_000.0,
            events,
        })
        .collect::<Vec<_>>();
    usage.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    usage
}

pub fn format_duration(seconds: f64) -> String {
    format_duration_locale(seconds, "en")
}

/// Upstream `seconds_to_duration`: every component is floored before display
/// and unit abbreviations come from the active locale.
pub fn format_duration_locale(seconds: f64, locale: &str) -> String {
    let hours = (seconds / 3600.0).floor() as i64;
    let minutes = ((seconds / 60.0) % 60.0).floor() as i64;
    let secs = (seconds % 60.0).floor() as i64;
    let hour_unit = crate::i18n::tr(locale, "common.durationHours");
    let minute_unit = crate::i18n::tr(locale, "common.durationMinutes");
    let second_unit = crate::i18n::tr(locale, "common.durationSeconds");
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}{hour_unit}"));
        parts.push(format!("{minutes}{minute_unit}"));
    } else if minutes > 0 {
        parts.push(format!("{minutes}{minute_unit}"));
    }
    parts.push(format!("{secs}{second_unit}"));
    parts.join(" ")
}

/// Display duration that keeps every nonzero unit (including exact seconds)
/// while dropping zero tails, so "54m 0s" reads as "54m" and "1h 30m" stays
/// intact. Localized unit suffixes match the upstream duration catalog.
pub fn format_duration_compact(seconds: f64, locale: &str) -> String {
    let total = if seconds.is_finite() {
        seconds.max(0.0).floor() as i64
    } else {
        0
    };
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    let hour_unit = crate::i18n::tr(locale, "common.durationHours");
    let minute_unit = crate::i18n::tr(locale, "common.durationMinutes");
    let second_unit = crate::i18n::tr(locale, "common.durationSeconds");
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}{hour_unit}"));
    }
    if minutes > 0 || (hours > 0 && secs > 0) {
        parts.push(format!("{minutes}{minute_unit}"));
    }
    if secs > 0 || parts.is_empty() {
        parts.push(format!("{secs}{second_unit}"));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_models::BucketMetadata;
    use chrono::Timelike;

    fn bucket(id: &str, kind: &str, host: &str) -> Bucket {
        Bucket {
            bid: None,
            id: id.into(),
            _type: kind.into(),
            client: "test".into(),
            hostname: host.into(),
            created: None,
            data: serde_json::Map::new(),
            metadata: BucketMetadata::default(),
            events: None,
            last_updated: None,
        }
    }

    fn bucket_map(entries: Vec<Bucket>) -> HashMap<String, Bucket> {
        entries
            .into_iter()
            .map(|bucket| (bucket.id.clone(), bucket))
            .collect()
    }

    #[test]
    fn compact_duration_keeps_nonzero_units_and_drops_zero_tails() {
        assert_eq!(format_duration_compact(0.0, "en"), "0s");
        assert_eq!(format_duration_compact(59.9, "fr"), "59s");
        assert_eq!(format_duration_compact(3240.0, "en"), "54m");
        assert_eq!(format_duration_compact(3723.0, "fr"), "1h 2min 3s");
        assert_eq!(format_duration_compact(3600.0, "en"), "1h");
        assert_eq!(format_duration_compact(3660.0, "en"), "1h 1m");
    }

    #[test]
    fn duration_format_uses_floored_localized_upstream_units() {
        assert_eq!(format_duration_locale(59.9, "fr"), "59s");
        assert_eq!(format_duration_locale(119.9, "fr"), "1min 59s");
        assert_eq!(format_duration_locale(3600.9, "fr"), "1h 0min 0s");
    }

    #[test]
    fn bucket_selectors_match_upstream_type_and_unknown_fallback_rules() {
        let buckets = bucket_map(vec![
            bucket("aw-watcher-window_host", "currentwindow", "host"),
            bucket("aw-watcher-afk_host", "afkstatus", "host"),
            bucket("aw-watcher-android_host", "currentwindow", "host"),
            bucket("aw-import-screentime_host", "app", "host"),
            bucket("aw-watcher-web-chrome_host", "web.tab.current", "host"),
            bucket("aw-watcher-web-legacy_host", "web.tab", "host"),
            bucket("aw-watcher-web-firefox", "web.tab.current", "unknown"),
            bucket("aw-watcher-vim", "app.editor.activity", "unknown"),
            bucket("aw-stopwatch", "general.stopwatch", "unknown"),
        ]);
        assert_eq!(
            buckets_window(&buckets, "host"),
            vec!["aw-watcher-window_host"]
        );
        assert_eq!(
            buckets_android(&buckets, "host"),
            vec!["aw-watcher-android_host", "aw-import-screentime_host"]
        );
        // web.tab.current is exact upstream; legacy web.tab does not count.
        assert_eq!(
            buckets_browser(&buckets, "host"),
            vec!["aw-watcher-web-chrome_host"]
        );
        // Browser/editor/stopwatch use the unknown pseudo-host only when the
        // real host has no bucket of that type.
        assert_eq!(
            buckets_browser(&buckets, "other"),
            vec!["aw-watcher-web-firefox"]
        );
        assert_eq!(buckets_editor(&buckets, "host"), vec!["aw-watcher-vim"]);
        assert_eq!(buckets_stopwatch(&buckets, "host"), vec!["aw-stopwatch"]);
    }

    #[test]
    fn multidevice_params_use_synced_ids_and_prefer_screentime() {
        let buckets = bucket_map(vec![
            bucket(
                "aw-watcher-window_laptop-synced-from-laptop",
                "currentwindow",
                "laptop",
            ),
            bucket(
                "aw-watcher-afk_laptop-synced-from-laptop",
                "afkstatus",
                "laptop",
            ),
            bucket("aw-watcher-android_phone", "currentwindow", "phone"),
            bucket("aw-import-screentime_phone", "app", "phone"),
        ]);
        let (params, hosts) =
            build_multidevice_host_params(&["laptop".to_string(), "phone".to_string()], &buckets);
        assert_eq!(hosts, vec!["laptop", "phone"]);
        let laptop = params["laptop"].desktop.as_ref().unwrap();
        assert_eq!(
            laptop.bid_window.as_deref(),
            Some("aw-watcher-window_laptop-synced-from-laptop")
        );
        let phone = params["phone"].android.as_ref().unwrap();
        assert_eq!(
            phone.bid_android.as_deref(),
            Some("aw-import-screentime_phone")
        );
        assert_eq!(phone.is_ios, Some(true));
    }

    #[test]
    fn host_selection_roundtrip_matches_upstream_encoding_rules() {
        let known = vec!["a".to_string(), "b".to_string(), "a,b".to_string()];
        let selection = parse_host_param("a,b", &known);
        assert_eq!(selection.hosts, vec!["a", "b"]);
        assert!(!selection.all);

        // formatHostParam is inverse to the router's one decode pass plus
        // parseHostParam. The backend parser receives the router-decoded value.
        let literal_encoded = format_host_param(&HostSelection {
            all: false,
            hosts: vec!["a,b".into()],
        });
        let literal = parse_host_param(&literal_encoded.replace("%25", "%"), &known);
        assert_eq!(literal.hosts, vec!["a,b"]);

        let encoded_list = format_host_param(&HostSelection {
            all: false,
            hosts: vec!["host one".into(), "host/two".into()],
        });
        let parsed = parse_host_param(
            &encoded_list.replace("%25", "%"),
            &["host one".into(), "host/two".into()],
        );
        assert_eq!(parsed.hosts, vec!["host one", "host/two"]);
    }

    #[test]
    fn period_ranges_snap_calendar_periods_and_start_of_day() {
        let (start, end) =
            local_period_range_with_settings(Some("2026-12-10"), "week", "04:30", "Monday");
        let local_start = start.with_timezone(&chrono::Local);
        let local_end = end.with_timezone(&chrono::Local);
        assert_eq!(local_start.date_naive().to_string(), "2026-12-07");
        assert_eq!(local_start.time().hour(), 4);
        assert_eq!(local_start.time().minute(), 30);
        assert_eq!(local_end.date_naive().to_string(), "2026-12-14");
        assert_eq!(local_end.time().hour(), 4);

        let (start, end) =
            local_period_range_with_settings(Some("2026-12-10"), "last7d", "04:00", "Monday");
        assert_eq!(
            start.with_timezone(&chrono::Local).date_naive().to_string(),
            "2026-12-04"
        );
        assert_eq!(
            end.with_timezone(&chrono::Local).date_naive().to_string(),
            "2026-12-11"
        );

        let (start, end) =
            local_period_range_with_settings(Some("2026-02-15"), "month", "04:00", "Monday");
        assert_eq!(start.with_timezone(&chrono::Local).date_naive().day(), 1);
        assert_eq!(
            end.with_timezone(&chrono::Local).date_naive().to_string(),
            "2026-03-01"
        );
    }

    #[test]
    fn exact_intervals_and_inclusive_date_ranges_are_not_offset_twice() {
        let (start, end) = local_period_range_with_settings(
            Some("2026-10-20T13:00:00Z..2026-10-20T14:00:00Z"),
            "interval",
            "04:00",
            "Monday",
        );
        assert_eq!(start.to_rfc3339(), "2026-10-20T13:00:00+00:00");
        assert_eq!(end.to_rfc3339(), "2026-10-20T14:00:00+00:00");

        let (start, end) = local_period_range_with_settings(
            Some("2026-01-01..2026-01-03"),
            "range",
            "04:00",
            "Monday",
        );
        assert_eq!(
            start.with_timezone(&chrono::Local).date_naive().to_string(),
            "2026-01-01"
        );
        assert_eq!(
            end.with_timezone(&chrono::Local).date_naive().to_string(),
            "2026-01-04"
        );
    }

    #[test]
    fn category_filter_includes_selected_path_and_descendants() {
        let all = vec![
            vec!["Work".to_string()],
            vec!["Work".to_string(), "Programming".to_string()],
            vec![
                "Work".to_string(),
                "Programming".to_string(),
                "ActivityWatch".to_string(),
            ],
            vec!["Media".to_string()],
        ];
        assert_eq!(
            filter_categories_for_selection(Some("Work"), &all),
            vec![
                vec!["Work".to_string()],
                vec!["Work".to_string(), "Programming".to_string()],
                vec![
                    "Work".to_string(),
                    "Programming".to_string(),
                    "ActivityWatch".to_string()
                ],
            ]
        );
        assert_eq!(
            filter_categories_for_selection(Some("Uncategorized"), &all),
            vec![vec!["Uncategorized".to_string()]]
        );
    }
}
