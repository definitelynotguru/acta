use std::collections::HashMap;

use aw_client_rust::blocking::AwClient;
use chrono::{DateTime, Utc};

use crate::model::CoreData;

pub fn client_for(server_url: &str) -> Result<AwClient, String> {
    let url = url::Url::parse(server_url).map_err(|err| format!("invalid server URL: {err}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| "server URL has no host".to_string())?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "server URL has no port".to_string())?;
    AwClient::new_with_protocol(url.scheme(), host, port, "aw-app", None)
        .map_err(|err| err.to_string())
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

pub fn fetch_core(server_url: &str) -> Result<CoreData, String> {
    let client = client_for(server_url)?;
    let info = client.get_info().map_err(|err| err.to_string())?;
    let buckets = client.get_buckets().map_err(|err| err.to_string())?;
    let (day_start, day_end) = local_day_range(chrono::Local::now());
    let mut events_by_bucket = HashMap::new();
    for bucket in buckets.values() {
        let events = client
            .get_events(&bucket.id, Some(day_start), Some(day_end), Some(5000))
            .map_err(|err| format!("{}: {err}", bucket.id))?;
        events_by_bucket.insert(bucket.id.clone(), events);
    }
    let settings = client
        .get_settings()
        .ok()
        .and_then(|settings| serde_json::to_value(settings).ok())
        .unwrap_or(serde_json::Value::Null);

    Ok(CoreData {
        server_version: info.version,
        hostname: info.hostname,
        device_id: info.device_id,
        testing: info.testing,
        profile: info.profile,
        buckets,
        events_by_bucket,
        settings,
        day_start,
        day_end,
    })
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
