use std::collections::HashMap;

use aw_models::{Bucket, BucketMetadata, Event};
use chrono::Utc;
use serde_json::{Map, Value, json};

use crate::model::CoreData;

fn map(entries: &[(&str, &str)]) -> Map<String, Value> {
    entries
        .iter()
        .map(|(key, value)| ((*key).into(), Value::String((*value).into())))
        .collect()
}

fn bucket(id: &str, kind: &str, client: &str) -> Bucket {
    Bucket {
        bid: None,
        id: id.into(),
        _type: kind.into(),
        client: client.into(),
        hostname: "oracle-host".into(),
        created: Some(Utc::now()),
        data: Map::new(),
        metadata: BucketMetadata::default(),
        events: None,
        last_updated: Some(Utc::now()),
    }
}

pub fn core_fixture() -> CoreData {
    let (day_start, day_end) = crate::api::local_day_range(chrono::Local::now());
    let window_id = "aw-watcher-window_oracle-host";
    let afk_id = "aw-watcher-afk_oracle-host";
    let mut buckets = HashMap::new();
    buckets.insert(
        window_id.into(),
        bucket(window_id, "currentwindow", "aw-watcher-window"),
    );
    buckets.insert(afk_id.into(), bucket(afk_id, "afkstatus", "aw-watcher-afk"));

    let mut cursor = day_start + chrono::Duration::minutes(7 * 60 + 30);
    let specs = [
        ("Code", "activitywatch-rune - main.rs", 62),
        ("Google Chrome", "ActivityWatch documentation", 37),
        ("Figma", "Design review", 27),
        ("Terminal", "cargo test --workspace", 25),
        ("Slack", "#engineering", 22),
        ("Spotify", "Focus playlist", 12),
    ];
    let mut window_events = Vec::new();
    for (app, title, minutes) in specs {
        window_events.push(Event::new(
            cursor,
            chrono::Duration::minutes(minutes),
            map(&[("app", app), ("title", title)]),
        ));
        cursor += chrono::Duration::minutes(minutes + 3);
    }

    let mut afk_events = Vec::new();
    let mut afk_cursor = day_start + chrono::Duration::hours(7);
    for index in 0..7 {
        afk_events.push(Event::new(
            afk_cursor,
            chrono::Duration::minutes(42),
            map(&[("status", "not-afk")]),
        ));
        afk_cursor += chrono::Duration::minutes(42);
        afk_events.push(Event::new(
            afk_cursor,
            chrono::Duration::minutes(if index % 2 == 0 { 4 } else { 8 }),
            map(&[("status", "afk")]),
        ));
        afk_cursor += chrono::Duration::minutes(8);
    }

    let mut events_by_bucket = HashMap::new();
    events_by_bucket.insert(window_id.into(), window_events);
    events_by_bucket.insert(afk_id.into(), afk_events);

    CoreData {
        server_version: "v0.14.0 (rust)".into(),
        hostname: "oracle-host".into(),
        device_id: "oracle-device".into(),
        testing: true,
        profile: "testing".into(),
        buckets,
        events_by_bucket,
        settings: json!({
            "theme": "light",
            "startOfDay": "04:00",
            "classes": [
                {"id": 1, "name": ["Work"], "rule": {"type": "regex", "regex": "Code|Terminal"}, "data": {"color": "#2dd36f"}},
                {"id": 2, "name": ["Comms"], "rule": {"type": "regex", "regex": "Slack"}, "data": {"color": "#54d1ea"}},
                {"id": 3, "name": ["Media"], "rule": {"type": "regex", "regex": "Spotify"}, "data": {"color": "#ffd166"}}
            ]
        }),
        day_start,
        day_end,
    }
}
