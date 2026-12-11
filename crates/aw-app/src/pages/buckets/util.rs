//! Shared helpers for the Raw Data pages: time formatting matching the
//! upstream `util/time.ts` / `util/filters.ts` output, and blocking server
//! actions mirroring the upstream aw-client calls.

use aw_models::{Bucket, BucketsExport, Event};
use chrono::{DateTime, Utc};

use crate::api::client_for;
use crate::model::event_seconds;

/// Port of upstream `compact_relative_time` for the `en` locale:
/// `in 4h` / `4h ago`, truncating towards zero per unit.
pub fn compact_relative_time(ts: DateTime<Utc>) -> String {
    let seconds = (ts - Utc::now()).num_milliseconds() as f64 / 1000.0;
    let units: [(&str, f64); 6] = [
        ("y", 365.0 * 86400.0),
        ("mo", 30.0 * 86400.0),
        ("d", 86400.0),
        ("h", 3600.0),
        ("min", 60.0),
        ("s", 1.0),
    ];
    let (label, divisor) = units
        .iter()
        .copied()
        .find(|(_, size)| seconds.abs() >= *size)
        .unwrap_or(("s", 1.0));
    let value = (seconds / divisor).trunc() as i64;
    let age = format!("{}{}", value.abs(), label);
    if value > 0 {
        format!("in {age}")
    } else {
        format!("{age} ago")
    }
}

/// Approximation of upstream `friendlytime` (moment `humanize(true)`),
/// with the same `<= 60s` fast path as `friendlydate`.
pub fn friendly_time(ts: DateTime<Utc>) -> String {
    let secs = (Utc::now() - ts).num_milliseconds() as f64 / 1000.0;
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
    (Utc::now() - ts).num_seconds() < 120
}

/// Upstream `friendlyduration` / `seconds_to_duration`: `1h 2m 3s` style.
pub fn friendly_duration(seconds: f64) -> String {
    let hrs = (seconds / 3600.0).floor() as i64;
    let min = ((seconds / 60.0) % 60.0).floor() as i64;
    let sec = (seconds % 60.0).floor() as i64;
    let mut parts = Vec::new();
    if hrs > 0 {
        parts.push(format!("{hrs}h"));
        parts.push(format!("{min}m"));
    } else if min > 0 {
        parts.push(format!("{min}m"));
    }
    parts.push(format!("{sec}s"));
    parts.join(" ")
}

pub fn event_friendly_duration(event: &Event) -> String {
    friendly_duration(event_seconds(event))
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

pub fn export_all_json(server_url: &str) -> Result<String, String> {
    let export = client_for(server_url)?
        .export_all()
        .map_err(|err| err.to_string())?;
    serde_json::to_string_pretty(&export).map_err(|err| err.to_string())
}

pub fn export_bucket_json(server_url: &str, bucket_id: &str) -> Result<String, String> {
    let export = client_for(server_url)?
        .export_bucket(bucket_id)
        .map_err(|err| err.to_string())?;
    serde_json::to_string_pretty(&export).map_err(|err| err.to_string())
}

/// CSV export of a bucket's events, mirroring the upstream `export_csv`
/// (papaparse output: header row, one row per event, formula neutralization).
pub fn export_bucket_csv(server_url: &str, bucket_id: &str) -> Result<String, String> {
    let client = client_for(server_url)?;
    let events = client
        .get_events(bucket_id, None, None, None)
        .map_err(|err| err.to_string())?;
    let mut out = String::from("timestamp,duration,data\n");
    for event in events {
        let data = serde_json::to_string(&event.data).unwrap_or_default();
        out.push_str(&format!(
            "{},{},{}\n",
            csv_cell(&event.timestamp.to_rfc3339()),
            event_seconds(&event),
            csv_cell(&data),
        ));
    }
    Ok(out)
}

fn csv_cell(value: &str) -> String {
    // Neutralize spreadsheet formulas, matching upstream neutralizeCsvFormula.
    let value = if value.trim_start().starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if value.contains([',', '"', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// Import a buckets JSON export (single or multiple buckets), mirroring the
/// upstream multipart POST to `/0/import` through `import_bucket` per bucket.
pub fn import_json(server_url: &str, text: &str) -> Result<(), String> {
    let export: BucketsExport =
        serde_json::from_str(text).map_err(|err| format!("Invalid import file: {err}"))?;
    if export.buckets.is_empty() {
        return Err("Invalid import file: no buckets found".to_string());
    }
    let client = client_for(server_url)?;
    for bucket in export.buckets.values() {
        client
            .import_bucket(bucket)
            .map_err(|err| format!("Import failed, see aw-server logs for more info ({err})"))?;
    }
    Ok(())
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

/// Bucket rows are sorted by id, upstream `sortedBuckets`.
pub fn sorted_buckets<'a>(buckets: impl Iterator<Item = &'a Bucket>) -> Vec<&'a Bucket> {
    let mut rows: Vec<&Bucket> = buckets.collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_cells_quote_and_neutralize_like_upstream() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn import_validation_rejects_empty_bucket_exports_before_network() {
        let err = import_json("not a server", "{\"buckets\":{}}").unwrap_err();
        assert_eq!(err, "Invalid import file: no buckets found");
    }
}
