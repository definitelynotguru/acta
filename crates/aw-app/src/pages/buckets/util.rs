//! Shared helpers for the Raw Data pages: time formatting matching the
//! upstream `util/time.ts` / `util/filters.ts` output, and blocking server
//! actions mirroring the upstream aw-client calls.

use aw_models::{Bucket, Event};
use chrono::{DateTime, Utc};

use crate::api::client_for;
use crate::model::event_seconds;

/// Port of upstream `compact_relative_time`: English uses the compact
/// hard-coded `in 4h` / `4h ago` form, other locales use narrow ICU relative
/// time, and narrow table cells use unit-only `+2d` / `4h` output.
pub fn compact_relative_time(ts: DateTime<Utc>, locale: &str, unit_only: bool) -> String {
    compact_relative_time_at(ts, crate::clock::now_utc(), locale, unit_only)
}

pub(crate) fn compact_relative_time_at(
    ts: DateTime<Utc>,
    now: DateTime<Utc>,
    locale: &str,
    unit_only: bool,
) -> String {
    let seconds = (ts - now).num_milliseconds() as f64 / 1000.0;
    let units: [(&str, &str, f64); 6] = [
        ("year", "y", 365.0 * 86400.0),
        ("month", "mo", 30.0 * 86400.0),
        ("day", "d", 86400.0),
        ("hour", "h", 3600.0),
        ("minute", "min", 60.0),
        ("second", "s", 1.0),
    ];
    let (unit, label, divisor) = units
        .iter()
        .copied()
        .find(|(_, _, size)| seconds.abs() >= *size)
        .unwrap_or(units[5]);
    let value = (seconds / divisor).trunc() as i64;
    if unit_only {
        let sign = if value > 0 { "+" } else { "" };
        return format!("{sign}{}{label}", value.abs());
    }
    if locale.split('-').next() == Some("en") {
        let age = format!("{}{}", value.abs(), label);
        return if value > 0 {
            format!("in {age}")
        } else {
            format!("{age} ago")
        };
    }

    let locale = locale
        .parse::<icu_locid::Locale>()
        .unwrap_or_else(|_| icu_locid::locale!("en"));
    let locale = (&locale).into();
    let options = icu_relativetime::RelativeTimeFormatterOptions::default();
    let formatter = match unit {
        "year" => icu_relativetime::RelativeTimeFormatter::try_new_narrow_year(&locale, options),
        "month" => icu_relativetime::RelativeTimeFormatter::try_new_narrow_month(&locale, options),
        "day" => icu_relativetime::RelativeTimeFormatter::try_new_narrow_day(&locale, options),
        "hour" => icu_relativetime::RelativeTimeFormatter::try_new_narrow_hour(&locale, options),
        "minute" => {
            icu_relativetime::RelativeTimeFormatter::try_new_narrow_minute(&locale, options)
        }
        _ => icu_relativetime::RelativeTimeFormatter::try_new_narrow_second(&locale, options),
    };
    formatter
        .map(|formatter| {
            formatter
                .format(fixed_decimal::FixedDecimal::from(value))
                .to_string()
        })
        .unwrap_or_else(|_| {
            let age = format!("{}{}", value.abs(), label);
            if value > 0 {
                format!("in {age}")
            } else {
                format!("{age} ago")
            }
        })
}

/// Approximation of upstream `friendlytime` (moment `humanize(true)`),
/// with the same `<= 60s` fast path as `friendlydate`.
pub fn friendly_time(ts: DateTime<Utc>) -> String {
    let secs = (crate::clock::now_utc() - ts).num_milliseconds() as f64 / 1000.0;
    if secs.abs() <= 60.0 && secs >= 0.0 {
        return format!("{}s ago", secs.round() as i64);
    }
    humanize(secs)
}

fn humanize(secs: f64) -> String {
    let past = secs >= 0.0;
    let s = secs.abs();
    let phrase = if s < 45.0 {
        "a few seconds".to_string()
    } else if s < 90.0 {
        "a minute".to_string()
    } else if s < 45.0 * 60.0 {
        format!("{} minutes", (s / 60.0).round() as i64)
    } else if s < 90.0 * 60.0 {
        "an hour".to_string()
    } else if s < 22.0 * 3600.0 {
        format!("{} hours", (s / 3600.0).round() as i64)
    } else if s < 36.0 * 3600.0 {
        "a day".to_string()
    } else if s < 26.0 * 86400.0 {
        format!("{} days", (s / 86400.0).round() as i64)
    } else if s < 45.0 * 86400.0 {
        "a month".to_string()
    } else if s < 320.0 * 86400.0 {
        format!("{} months", (s / (30.0 * 86400.0)).round() as i64)
    } else if s < 548.0 * 86400.0 {
        "a year".to_string()
    } else {
        format!("{} years", (s / (365.0 * 86400.0)).round() as i64)
    };
    if past {
        format!("{phrase} ago")
    } else {
        format!("in {phrase}")
    }
}

/// Upstream `isRecent`: less than 120 seconds old.
pub fn is_recent(ts: DateTime<Utc>) -> bool {
    (crate::clock::now_utc() - ts).num_seconds() < 120
}

/// Upstream `friendlyduration` / `seconds_to_duration`: `1h 2m 3s` style.
pub fn friendly_duration(seconds: f64, locale: &str) -> String {
    let hrs = (seconds / 3600.0).floor() as i64;
    let min = ((seconds / 60.0) % 60.0).floor() as i64;
    let sec = (seconds % 60.0).floor() as i64;
    let hour_unit = crate::i18n::tr(locale, "common.durationHours");
    let minute_unit = crate::i18n::tr(locale, "common.durationMinutes");
    let second_unit = crate::i18n::tr(locale, "common.durationSeconds");
    let mut parts = Vec::new();
    if hrs > 0 {
        parts.push(format!("{hrs}{hour_unit}"));
        parts.push(format!("{min}{minute_unit}"));
    } else if min > 0 {
        parts.push(format!("{min}{minute_unit}"));
    }
    parts.push(format!("{sec}{second_unit}"));
    parts.join(" ")
}

pub fn event_friendly_duration(event: &Event, locale: &str) -> String {
    friendly_duration(event_seconds(event), locale)
}

// ---------- Server actions (blocking, run inside Latest workers) ----------

pub fn delete_bucket(server_url: &str, bucket_id: &str) -> Result<(), String> {
    client_for(server_url)?
        .delete_bucket(bucket_id)
        .map_err(|err| err.to_string())
}

/// Delete every selected bucket, even after individual failures. The error is
/// the upstream host-deletion partial-failure message rather than the first
/// transport error, which is logged with the bucket it belonged to.
pub fn delete_buckets(server_url: &str, bucket_ids: &[String]) -> Result<(), String> {
    let mut failed = false;
    for id in bucket_ids {
        if let Err(err) = delete_bucket(server_url, id) {
            failed = true;
            log::warn!("delete bucket {id}: {err}");
        }
    }
    if failed {
        Err("Deletion failed. Some buckets may not have been deleted.".to_string())
    } else {
        Ok(())
    }
}

/// English fallback copy of upstream `buckets.importFailedGeneric`. Workers
/// cannot know the UI locale, so they emit this sentinel and the answer
/// applier swaps it for the catalog translation of the same upstream key.
pub(crate) const IMPORT_FAILED_GENERIC: &str = "Import failed, see aw-server logs for more info";
const EXPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);
const IMPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

fn api_url(baseurl: &reqwest::Url, segments: &[&str]) -> reqwest::Url {
    let mut url = baseurl.clone();
    // Match aw-client-rust: every segment is percent-encoded separately, so a
    // bucket id containing `/`, `?` or `#` cannot rewrite the endpoint path.
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(["api", "0"]).extend(segments);
    }
    url
}

fn direct_client(
    server_url: &str,
    timeout: std::time::Duration,
) -> Result<(reqwest::blocking::Client, reqwest::Url), String> {
    // `client_for` remains the single parser/normalizer for Acta's server URL
    // form. The raw download below needs only its normalized base URL; using
    // the endpoint bytes directly is what upstream's blob downloads do.
    let aw_client = client_for(server_url)?;
    let token = url::Url::parse(server_url)
        .ok()
        .and_then(|url| {
            url.query_pairs()
                .find(|(key, _)| key == "token")
                .map(|(_, value)| value.into_owned())
        })
        .filter(|value| !value.is_empty());
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(token) = token {
        let mut value = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|err| format!("invalid API token: {err}"))?;
        value.set_sensitive(true);
        headers.insert(reqwest::header::AUTHORIZATION, value);
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .default_headers(headers)
        .build()
        .map_err(|err| err.to_string())?;
    Ok((client, aw_client.baseurl))
}

fn export_transport_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "timeout of 300000ms exceeded".to_string()
    } else if err.is_connect() {
        // Axios' browser-facing copy for a connection failure. reqwest's error
        // is much more verbose and includes implementation details upstream
        // does not surface in the export alert.
        "Network Error".to_string()
    } else {
        err.to_string()
    }
}

fn download_export(server_url: &str, segments: &[&str]) -> Result<String, String> {
    let (client, baseurl) = direct_client(server_url, EXPORT_TIMEOUT)?;
    let response = client
        .get(api_url(&baseurl, segments))
        .send()
        .map_err(|err| export_transport_error(&err))?;
    let status = response.status();
    if !status.is_success() {
        // This is axios' `Error.message` for a non-2xx export response. The
        // response body is intentionally not folded into the upstream copy.
        return Err(format!(
            "Request failed with status code {}",
            status.as_u16()
        ));
    }
    response.text().map_err(|err| err.to_string())
}

/// Raw JSON export of every bucket. Upstream downloads the endpoint body as a
/// blob; it does not parse and pretty-print the JSON in the UI process.
pub fn export_all_json(server_url: &str) -> Result<String, String> {
    download_export(server_url, &["export"])
}

/// Raw JSON export of one bucket, byte-for-byte the server endpoint's body.
pub fn export_bucket_json(server_url: &str, bucket_id: &str) -> Result<String, String> {
    download_export(server_url, &["buckets", bucket_id, "export"])
}

/// CSV export of a bucket's events from the server's dedicated endpoint,
/// matching upstream `export_csv`. The server owns field ordering, quoting and
/// spreadsheet-formula neutralization.
pub fn export_bucket_csv(server_url: &str, bucket_id: &str) -> Result<String, String> {
    download_export(server_url, &["buckets", bucket_id, "export", "csv"])
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

fn multipart_boundary(contents: &[u8]) -> String {
    for index in 0..100 {
        let boundary = format!("----acta-import-boundary-{index}");
        if !contains_subslice(contents, boundary.as_bytes()) {
            return boundary;
        }
    }
    // A pathological file can contain every generated candidate. Keep the
    // request standards-compliant even then; the server validates JSON anyway.
    "----acta-import-boundary-final".to_string()
}

fn multipart_filename(filename: &str) -> String {
    filename.replace('\\', "\\\\").replace('"', "\\\"")
}

fn multipart_import_body(filename: &str, contents: &[u8], boundary: &str) -> Vec<u8> {
    // FormData.append('buckets.json', importFile) in upstream Buckets.vue.
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"buckets.json\"; filename=\"{}\"\r\nContent-Type: application/json\r\n\r\n",
        multipart_filename(filename)
    );
    let mut body = head.into_bytes();
    body.extend_from_slice(contents);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn import_server_message(body: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(|message| message.as_str())
                .map(str::to_string)
        })
        .filter(|message| !message.is_empty())
}

/// Import a buckets JSON export (single or multiple buckets) with the same
/// multipart POST to `/api/0/import` as upstream. In particular, the file is
/// not pre-validated in the UI: aw-server's response is the authority, and its
/// JSON `message` field is the exact alert copy when one is provided.
pub fn import_json(server_url: &str, filename: &str, contents: &[u8]) -> Result<(), String> {
    let (client, baseurl) = direct_client(server_url, IMPORT_TIMEOUT)?;
    let boundary = multipart_boundary(contents);
    let body = multipart_import_body(filename, contents, &boundary);
    let response = client
        .post(api_url(&baseurl, &["import"]))
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .map_err(|_| IMPORT_FAILED_GENERIC.to_string())?;
    if response.status().is_success() {
        return Ok(());
    }
    let body = response.text().unwrap_or_default();
    Err(import_server_message(&body).unwrap_or_else(|| IMPORT_FAILED_GENERIC.to_string()))
}

/// The bucket's most recent events, newest first (upstream recent-events fallback).
pub fn recent_events(server_url: &str, bucket_id: &str) -> Result<Vec<Event>, String> {
    client_for(server_url)?
        .get_events(bucket_id, None, None, Some(100))
        .map_err(|err| err.to_string())
}

/// Events intersecting an explicit bucket-detail range. Passing no limit is
/// the upstream store's `limit: -1` behavior.
pub fn events_in_range(
    server_url: &str,
    bucket_id: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Vec<Event>, String> {
    client_for(server_url)?
        .get_events(bucket_id, Some(start), Some(end), None)
        .map_err(|err| err.to_string())
}

pub fn fetch_bucket(server_url: &str, bucket_id: &str) -> Result<Bucket, String> {
    client_for(server_url)?
        .get_bucket(bucket_id)
        .map_err(|err| err.to_string())
}

#[derive(Clone, Debug)]
pub struct RangeEventsWithFallback {
    pub exact: Result<Vec<Event>, String>,
    pub fallback: Option<Result<Vec<Event>, String>>,
}

/// Fetch an exact range and, when it is empty, evaluate the upstream #136
/// recent-events fallback from server-side bucket metadata. The metadata read
/// deliberately happens inside this worker rather than when the request is
/// queued: deep-linked Bucket pages race the global bucket catalogue load, and
/// upstream evaluates `this.bucket.metadata` only after awaiting the events.
pub fn range_events_with_fallback(
    server_url: &str,
    bucket_id: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> RangeEventsWithFallback {
    let exact = events_in_range(server_url, bucket_id, start, end);
    let fallback = match &exact {
        Ok(events) if events.is_empty() => {
            let has_data = fetch_bucket(server_url, bucket_id)
                .ok()
                .is_some_and(|bucket| bucket.metadata.end.is_some());
            if has_data {
                Some(recent_events(server_url, bucket_id))
            } else {
                None
            }
        }
        _ => None,
    };
    RangeEventsWithFallback { exact, fallback }
}

pub fn count_events(server_url: &str, bucket_id: &str) -> Result<i64, String> {
    client_for(server_url)?
        .get_event_count(bucket_id, None, None)
        .map_err(|err| err.to_string())
}

/// Fetch the authoritative copy of one event, as upstream EventEditor does
/// before exposing a draft. `Ok(None)` is the server's 404.
pub fn get_event(
    server_url: &str,
    bucket_id: &str,
    event_id: i64,
) -> Result<Option<Event>, String> {
    client_for(server_url)?
        .get_event(bucket_id, event_id)
        .map_err(|err| err.to_string())
}

pub fn delete_event(server_url: &str, bucket_id: &str, event_id: i64) -> Result<(), String> {
    client_for(server_url)?
        .delete_event(bucket_id, event_id)
        .map_err(|err| err.to_string())
}

pub fn save_event(server_url: &str, bucket_id: &str, event: &Event) -> Result<(), String> {
    client_for(server_url)?
        .insert_event(bucket_id, event)
        .map_err(|err| err.to_string())
}

pub fn write_file(path: &std::path::Path, contents: &str) -> Result<(), String> {
    std::fs::write(path, contents).map_err(|err| err.to_string())
}

pub fn upstream_id_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    crate::collation::upstream_locale_compare(a, b)
}

/// Bucket rows are sorted by id with upstream `sortedBuckets`' `localeCompare`
/// ordering rather than Rust byte ordering.
pub fn sorted_buckets<'a>(buckets: impl Iterator<Item = &'a Bucket>) -> Vec<&'a Bucket> {
    let mut rows: Vec<&Bucket> = buckets.collect();
    rows.sort_by(|a, b| upstream_id_cmp(&a.id, &b.id));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn serve_once(
        status: &'static str,
        content_type: &'static str,
        response_body: &'static str,
    ) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            let mut chunk = [0_u8; 4096];
            let (header_len, content_length) = loop {
                let read = stream.read(&mut chunk).unwrap();
                assert!(read > 0, "client closed before finishing request");
                bytes.extend_from_slice(&chunk[..read]);
                if let Some(header_end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header_len = header_end + 4;
                    let headers = String::from_utf8_lossy(&bytes[..header_len]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            line.strip_prefix("content-length:")
                                .or_else(|| line.strip_prefix("Content-Length:"))
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if bytes.len() >= header_len + content_length {
                        break (header_len, content_length);
                    }
                }
            };
            bytes.truncate(header_len + content_length);
            tx.send(String::from_utf8_lossy(&bytes).into_owned())
                .unwrap();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            )
            .unwrap();
        });
        (format!("http://{addr}"), rx)
    }

    fn serve_three(
        first_body: &'static str,
        second_body: &'static str,
        third_body: &'static str,
    ) -> (String, std::sync::mpsc::Receiver<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut requests = Vec::new();
            for body in [first_body, second_body, third_body] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut bytes = [0_u8; 8192];
                let read = stream.read(&mut bytes).unwrap();
                let request = String::from_utf8_lossy(&bytes[..read]).into_owned();
                requests.push(
                    request
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .to_string(),
                );
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            tx.send(requests).unwrap();
        });
        (format!("http://{addr}"), rx)
    }

    #[test]
    fn empty_range_uses_server_metadata_to_request_recent_fallback() {
        let bucket = r#"{"id":"bucket","type":"currentwindow","client":"client","hostname":"host","created":"2026-12-10T00:00:00Z","data":{},"metadata":{"start":"2026-12-10T01:00:00Z","end":"2026-12-10T02:00:00Z"},"events":null,"last_updated":null}"#;
        let recent =
            r#"[{"id":4,"timestamp":"2026-12-10T01:00:00Z","duration":5.0,"data":{"app":"Code"}}]"#;
        let (server, requests) = serve_three("[]", bucket, recent);

        let answer = range_events_with_fallback(
            &server,
            "bucket",
            "2026-12-12T00:00:00Z".parse().unwrap(),
            "2026-12-12T01:00:00Z".parse().unwrap(),
        );

        assert_eq!(answer.exact.as_ref().map(Vec::len), Ok(0));
        assert_eq!(
            answer
                .fallback
                .as_ref()
                .map(|result| result.as_ref().map(Vec::len)),
            Some(Ok(1))
        );
        let requests = requests.recv().unwrap();
        assert_eq!(requests.len(), 3);
        assert!(requests[0].starts_with("/api/0/buckets/bucket/events?"));
        assert_eq!(requests[1], "/api/0/buckets/bucket");
        assert!(requests[2].starts_with("/api/0/buckets/bucket/events?"));
    }

    #[test]
    fn compact_relative_time_matches_localized_narrow_upstream_output() {
        let now = "2026-12-12T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let past_hours = "2026-12-12T08:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let future_days = "2026-12-14T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        assert_eq!(
            compact_relative_time_at(past_hours, now, "en", false),
            "4h ago"
        );
        assert_eq!(
            compact_relative_time_at(past_hours, now, "fr", false),
            "-4 h"
        );
        assert_eq!(
            compact_relative_time_at(future_days, now, "de", false),
            "in 2 Tagen"
        );
        assert_eq!(
            compact_relative_time_at(future_days, now, "fr", true),
            "+2d"
        );
    }

    #[test]
    fn multipart_import_uses_upstream_field_filename_and_content_type() {
        let boundary = "boundary";
        let body = multipart_import_body("my export.json", b"{\"buckets\":{}}", boundary);
        let body = String::from_utf8(body).unwrap();
        assert!(body.starts_with(
            "--boundary\r\nContent-Disposition: form-data; name=\"buckets.json\"; filename=\"my export.json\"\r\nContent-Type: application/json\r\n\r\n"
        ));
        assert!(body.ends_with("{\"buckets\":{}}\r\n--boundary--\r\n"));
    }

    #[test]
    fn multipart_filename_escapes_quoted_names() {
        assert_eq!(multipart_filename("a\"b\\c.json"), "a\\\"b\\\\c.json");
    }

    #[test]
    fn import_error_uses_only_nonempty_server_message() {
        assert_eq!(
            import_server_message("{\"message\":\"Failed to import bucket\"}").as_deref(),
            Some("Failed to import bucket")
        );
        assert_eq!(import_server_message("{\"message\":\"\"}"), None);
        assert_eq!(import_server_message("not json"), None);
    }

    #[test]
    fn api_url_keeps_bucket_id_one_encoded_segment() {
        let base = reqwest::Url::parse("http://127.0.0.1:5600").unwrap();
        let url = api_url(&base, &["buckets", "a/b?c#d", "export", "csv"]);
        assert_eq!(
            url.as_str(),
            "http://127.0.0.1:5600/api/0/buckets/a%2Fb%3Fc%23d/export/csv"
        );
    }

    #[test]
    fn bucket_id_sort_matches_upstream_locale_order_for_ascii_ids() {
        let mut ids = vec![
            "aw-watcher-window_b",
            "aw-watcher-afk_b",
            "aw-watcher-window-a",
            "aw-watcher-window_a",
            "a2",
            "a10",
            "a-",
            "a_",
            "A",
            "a",
        ];
        ids.sort_by(|a, b| upstream_id_cmp(a, b));
        assert_eq!(
            ids,
            vec![
                "a",
                "A",
                "a_",
                "a-",
                "a10",
                "a2",
                "aw-watcher-afk_b",
                "aw-watcher-window_a",
                "aw-watcher-window_b",
                "aw-watcher-window-a",
            ]
        );
    }

    #[test]
    fn csv_export_uses_server_endpoint_raw_body_and_bearer_token() {
        let (base, rx) = serve_once("200 OK", "text/csv", "timestamp,duration,data\nraw\n");
        let server_url = format!("{base}/?token=secret");

        let body = export_bucket_csv(&server_url, "a/b").unwrap();

        assert_eq!(body, "timestamp,duration,data\nraw\n");
        let request = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert!(request.starts_with("GET /api/0/buckets/a%2Fb/export/csv HTTP/1.1\r\n"));
        assert!(request.contains("authorization: Bearer secret\r\n"));
    }

    #[test]
    fn json_export_failure_uses_axios_status_copy() {
        let (base, _rx) = serve_once(
            "500 Internal Server Error",
            "application/json",
            "{\"message\":\"server detail\"}",
        );

        let err = export_all_json(&base).unwrap_err();

        assert_eq!(err, "Request failed with status code 500");
    }

    #[test]
    fn import_posts_one_multipart_request_and_surfaces_server_message() {
        let (base, rx) = serve_once(
            "422 Unprocessable Entity",
            "application/json",
            "{\"message\":\"Failed to import bucket: duplicate\"}",
        );
        let server_url = format!("{base}/?token=secret");

        let err = import_json(&server_url, "export.json", b"{\"buckets\":{}}").unwrap_err();

        assert_eq!(err, "Failed to import bucket: duplicate");
        let request = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert!(request.starts_with("POST /api/0/import HTTP/1.1\r\n"));
        assert!(request.contains("content-type: multipart/form-data; boundary="));
        assert!(request.contains("name=\"buckets.json\"; filename=\"export.json\""));
        assert!(request.contains("\r\n\r\n{\"buckets\":{}}\r\n"));
        assert_eq!(request.matches("name=\"buckets.json\"").count(), 1);
    }
}
