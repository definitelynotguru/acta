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

fn query_event(
    day_start: chrono::DateTime<Utc>,
    start_minutes: i64,
    duration_seconds: i64,
    category: &[&str],
    app: &str,
    title: &str,
) -> Event {
    let mut data = map(&[("app", app), ("title", title)]);
    data.insert(
        "$category".into(),
        Value::Array(
            category
                .iter()
                .map(|part| Value::String((*part).into()))
                .collect(),
        ),
    );
    Event::new(
        day_start + chrono::Duration::minutes(start_minutes),
        chrono::Duration::seconds(duration_seconds),
        data,
    )
}

pub fn core_fixture() -> CoreData {
    let fixture_now = chrono::NaiveDate::from_ymd_opt(2026, 12, 10)
        .and_then(|date| date.and_hms_opt(12, 0, 0))
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .unwrap_or_else(chrono::Local::now);
    let (day_start, day_end) = crate::api::local_day_range(fixture_now);
    let window_id = "aw-watcher-window_oracle-host";
    let afk_id = "aw-watcher-afk_oracle-host";
    let mut buckets = HashMap::new();
    buckets.insert(
        window_id.into(),
        bucket(window_id, "currentwindow", "aw-watcher-window"),
    );
    buckets.insert(afk_id.into(), bucket(afk_id, "afkstatus", "aw-watcher-afk"));
    let mut stopwatch_bucket = bucket("aw-stopwatch", "general.stopwatch", "aw-webui");
    stopwatch_bucket.hostname = "unknown".into();
    buckets.insert("aw-stopwatch".into(), stopwatch_bucket);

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

    let activitywatch = ["Work", "Programming", "ActivityWatch"];
    let uncategorized = ["Uncategorized"];
    let comms = ["Comms", "IM"];
    let media = ["Media", "Music"];
    let app_events = vec![
        query_event(
            day_start,
            7 * 60 + 30,
            3240,
            &activitywatch,
            "Code",
            "activitywatch-rune - main.rs",
        ),
        query_event(
            day_start,
            9 * 60 + 10,
            1920,
            &activitywatch,
            "Google Chrome",
            "ActivityWatch documentation",
        ),
        query_event(
            day_start,
            10 * 60 + 15,
            1500,
            &uncategorized,
            "Terminal",
            "cargo test --workspace",
        ),
        query_event(
            day_start,
            9 * 60 + 45,
            1140,
            &uncategorized,
            "Figma",
            "Design review",
        ),
        query_event(
            day_start,
            10 * 60 + 50,
            900,
            &comms,
            "Slack",
            "#engineering",
        ),
        query_event(
            day_start,
            11 * 60 + 8,
            720,
            &media,
            "Spotify",
            "Focus playlist",
        ),
    ];
    let title_events = app_events.clone();
    let cat_events = vec![
        query_event(
            day_start,
            7 * 60 + 30,
            5160,
            &activitywatch,
            "Code",
            "activitywatch-rune - main.rs",
        ),
        query_event(
            day_start,
            9 * 60 + 45,
            2640,
            &uncategorized,
            "Figma",
            "Design review",
        ),
        query_event(
            day_start,
            10 * 60 + 50,
            900,
            &comms,
            "Slack",
            "#engineering",
        ),
        query_event(
            day_start,
            11 * 60 + 8,
            720,
            &media,
            "Spotify",
            "Focus playlist",
        ),
    ];
    let mut active_events = Vec::new();
    for start_minutes in [420, 470, 520, 570, 620, 670, 720] {
        active_events.push(Event::new(
            day_start + chrono::Duration::minutes(start_minutes),
            chrono::Duration::minutes(42),
            Map::new(),
        ));
    }
    let app_events_json = serde_json::to_value(&app_events).expect("fixture events");
    let title_events_json = serde_json::to_value(&title_events).expect("fixture events");
    let cat_events_json = serde_json::to_value(&cat_events).expect("fixture events");
    let active_events_json = serde_json::to_value(&active_events).expect("fixture events");
    let classes_json = crate::pages::settings::categories::default_classes()
        .iter()
        .map(|class| class.to_json())
        .collect::<Vec<_>>();

    let mut category_by_period = Vec::new();
    let mut hour_cursor = day_start;
    while hour_cursor < day_end {
        let hour_end = (hour_cursor + chrono::Duration::hours(1)).min(day_end);
        let mut totals: HashMap<Vec<String>, i64> = HashMap::new();
        for event in &app_events {
            let event_end = event.timestamp + event.duration;
            let start = event.timestamp.max(hour_cursor);
            let end = event_end.min(hour_end);
            if end <= start {
                continue;
            }
            let category = event
                .data
                .get("$category")
                .and_then(|value| value.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|part| part.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_else(|| vec!["Uncategorized".into()]);
            *totals.entry(category).or_insert(0) += (end - start).num_seconds();
        }
        let events = totals
            .into_iter()
            .map(|(category, seconds)| {
                let mut data = Map::new();
                data.insert("$category".into(), serde_json::json!(category));
                Event::new(hour_cursor, chrono::Duration::seconds(seconds), data)
            })
            .collect();
        category_by_period.push(crate::model::ActiveHistoryPeriod {
            start: hour_cursor,
            end: hour_end,
            events,
        });
        hour_cursor = hour_end;
    }

    let active_history = (-15..=15)
        .map(|offset| {
            let start = day_start + chrono::Duration::days(offset);
            let end = day_end + chrono::Duration::days(offset);
            let events = if offset == 0 {
                vec![Event::new(
                    start + chrono::Duration::hours(7),
                    chrono::Duration::seconds(9420),
                    map(&[("status", "not-afk")]),
                )]
            } else {
                Vec::new()
            };
            crate::model::ActiveHistoryPeriod { start, end, events }
        })
        .collect::<Vec<_>>();

    CoreData {
        server_version: "v0.14.0 (rust)".into(),
        hostname: aw_server_upstream::hostname::hostname_string(),
        device_id: "oracle-device".into(),
        testing: true,
        profile: "testing".into(),
        buckets,
        events_by_bucket,
        event_errors: HashMap::new(),
        activity_query: json!({
            "browser": {"domains": [], "duration": 0.0, "titles": [], "urls": []},
            "stopwatch": {"stopwatch_events": []},
            "window": {
                "active_events": active_events_json,
                "app_cat_events": app_events_json,
                "app_events": app_events_json,
                "cat_events": cat_events_json,
                "duration": 9420.0,
                "raw_duration": 11100.0,
                "title_events": title_events_json,
            }
        }),
        editor_query: serde_json::Value::Null,
        active_history,
        active_history_error: None,
        active_history_loaded: true,
        category_by_period,
        category_by_period_error: None,
        period_length: "day".into(),
        settings: json!({
            "theme": "light",
            "startOfDay": "04:00",
            "classes": classes_json
        }),
        day_start,
        day_end,
        query_hosts: vec!["oracle-host".into()],
        availability: crate::model::HostAvailability {
            window: true,
            browser: false,
            editor: false,
            android: false,
            active: true,
            ios: false,
            category: true,
            stopwatch: true,
        },
    }
}
