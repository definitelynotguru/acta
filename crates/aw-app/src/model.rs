use std::collections::HashMap;

use aw_models::{Bucket, Event};
use chrono::{DateTime, Utc};

pub enum Load<T> {
    Loading,
    Ready(T),
    Error(String),
}

pub struct CoreData {
    pub server_version: String,
    pub hostname: String,
    pub device_id: String,
    pub testing: bool,
    pub profile: String,
    pub buckets: HashMap<String, Bucket>,
    pub events_by_bucket: HashMap<String, Vec<Event>>,
    pub settings: serde_json::Value,
    pub day_start: DateTime<Utc>,
    pub day_end: DateTime<Utc>,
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
        let mut hosts = self
            .buckets
            .values()
            .map(|bucket| bucket.hostname.clone())
            .collect::<Vec<_>>();
        hosts.sort();
        hosts.dedup();
        hosts
    }

    pub fn window_events(&self) -> Vec<Event> {
        self.events_of_type("currentwindow")
    }

    pub fn afk_events(&self) -> Vec<Event> {
        self.events_of_type("afkstatus")
    }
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
    let seconds = seconds.round() as i64;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours}h {minutes}m {secs}s")
    } else if minutes > 0 {
        format!("{minutes}m {secs}s")
    } else {
        format!("{secs}s")
    }
}
