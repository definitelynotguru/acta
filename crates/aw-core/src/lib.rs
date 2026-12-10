#![forbid(unsafe_code)]

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;

pub mod duration_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    const NANOS_PER_SECOND: f64 = 1_000_000_000.0;

    pub fn serialize<S: Serializer>(
        duration: &chrono::Duration,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let nanos = duration.num_nanoseconds().unwrap_or_else(|| {
            if duration.num_milliseconds() >= 0 {
                i64::MAX
            } else {
                i64::MIN
            }
        });
        (nanos as f64 / NANOS_PER_SECOND).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<chrono::Duration, D::Error> {
        let seconds = f64::deserialize(deserializer)?;
        let nanos = (seconds * NANOS_PER_SECOND).round();
        if !nanos.is_finite() || nanos < i64::MIN as f64 || nanos > i64::MAX as f64 {
            return Err(D::Error::custom(format!(
                "duration {seconds}s is not finite or does not fit in nanoseconds"
            )));
        }
        Ok(chrono::Duration::nanoseconds(nanos as i64))
    }
}

fn zero_duration() -> Duration {
    Duration::zero()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Event {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub timestamp: DateTime<Utc>,
    #[serde(with = "duration_serde", default = "zero_duration")]
    pub duration: Duration,
    #[serde(default)]
    pub data: Map<String, Value>,
}

impl Event {
    pub fn new(timestamp: DateTime<Utc>, duration: Duration, data: Map<String, Value>) -> Self {
        Self {
            id: None,
            timestamp,
            duration,
            data,
        }
    }

    pub fn endtime(&self) -> DateTime<Utc> {
        self.timestamp + self.duration
    }

    pub fn data_string(&self, key: &str) -> Option<&str> {
        self.data.get(key).and_then(Value::as_str)
    }
}

impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        self.timestamp == other.timestamp
            && self.duration == other.duration
            && self.data == other.data
    }
}

impl Eq for Event {}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct BucketMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<DateTime<Utc>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Bucket {
    #[serde(skip)]
    pub bid: Option<i64>,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub client: String,
    pub hostname: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<DateTime<Utc>>,
    #[serde(default)]
    pub data: Map<String, Value>,
    #[serde(default, skip_deserializing)]
    pub metadata: BucketMetadata,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<Event>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<DateTime<Utc>>,
}

impl Bucket {
    pub fn new(
        id: impl Into<String>,
        kind: impl Into<String>,
        client: impl Into<String>,
        hostname: impl Into<String>,
    ) -> Self {
        Self {
            bid: None,
            id: id.into(),
            kind: kind.into(),
            client: client.into(),
            hostname: hostname.into(),
            created: Some(Utc::now()),
            data: Map::new(),
            metadata: BucketMetadata::default(),
            events: None,
            last_updated: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Info {
    pub hostname: String,
    pub version: String,
    pub testing: bool,
    pub profile: String,
    pub device_id: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct QueryRequest {
    pub query: Vec<String>,
    pub timeperiods: Vec<String>,
}

/// Merge a heartbeat into the previous event when both describe identical data
/// and the heartbeat starts within `pulsetime` seconds of the previous end.
/// This is ActivityWatch's central write-path semantic: watchers emit small
/// heartbeats, while the store exposes continuous activity intervals.
pub fn merge_heartbeat(last_event: &Event, heartbeat: &Event, pulsetime: f64) -> Option<Event> {
    if heartbeat.data != last_event.data || pulsetime < 0.0 {
        return None;
    }
    let pulse_ns = (pulsetime * 1_000_000_000.0).round();
    if !pulse_ns.is_finite() || pulse_ns > i64::MAX as f64 {
        return None;
    }
    let last_end = last_event.endtime();
    let pulse = Duration::nanoseconds(pulse_ns as i64);
    if last_event.timestamp > heartbeat.timestamp || heartbeat.timestamp > last_end + pulse {
        return None;
    }

    let start = last_event.timestamp.min(heartbeat.timestamp);
    let end = last_end.max(heartbeat.endtime());
    let duration = end.signed_duration_since(start);
    duration.num_nanoseconds()?;

    Some(Event {
        id: None,
        timestamp: start,
        duration,
        data: last_event.data.clone(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    pub key: String,
    pub seconds: f64,
    pub events: usize,
}

/// Sum event durations by a string-valued data key. Input order does not matter;
/// output is descending duration then ascending key for stable presentation.
pub fn sum_durations_by_key(events: &[Event], key: &str) -> Vec<Usage> {
    let mut totals: HashMap<String, (i64, usize)> = HashMap::new();
    for event in events {
        if let Some(value) = event.data_string(key) {
            let entry = totals.entry(value.to_string()).or_default();
            entry.0 += event.duration.num_nanoseconds().unwrap_or(0);
            entry.1 += 1;
        }
    }
    let mut usages = totals
        .into_iter()
        .map(|(key, (nanos, events))| Usage {
            key,
            seconds: nanos as f64 / 1_000_000_000.0,
            events,
        })
        .collect::<Vec<_>>();
    usages.sort_by(|a, b| {
        b.seconds
            .total_cmp(&a.seconds)
            .then_with(|| a.key.cmp(&b.key))
    });
    usages
}

pub fn event_json(app: &str, title: &str) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert("app".into(), Value::String(app.into()));
    data.insert("title".into(), Value::String(title.into()));
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event_at(second: i64, duration: i64, data: Map<String, Value>) -> Event {
        Event::new(
            DateTime::from_timestamp(second, 0).unwrap(),
            Duration::seconds(duration),
            data,
        )
    }

    #[test]
    fn heartbeat_merges_identical_events_inside_the_pulse() {
        let data = event_json("Code", "activitywatch-rune");
        let first = event_at(0, 1, data.clone());
        let next = event_at(2, 0, data);
        let merged = merge_heartbeat(&first, &next, 2.0).unwrap();
        assert_eq!(merged.timestamp, first.timestamp);
        assert_eq!(merged.duration, Duration::seconds(2));
    }

    #[test]
    fn heartbeat_rejects_changed_data_or_an_expired_pulse() {
        let first = event_at(0, 1, event_json("Code", "one"));
        let changed = event_at(1, 0, event_json("Code", "two"));
        assert_eq!(merge_heartbeat(&first, &changed, 10.0), None);
        let late = event_at(4, 0, event_json("Code", "one"));
        assert_eq!(merge_heartbeat(&first, &late, 2.0), None);
    }

    #[test]
    fn durations_are_wire_compatible_fractional_seconds() {
        let event: Event = serde_json::from_str(
            r#"{"timestamp":"2026-01-01T10:00:00Z","duration":515.968,"data":{}}"#,
        )
        .unwrap();
        assert_eq!(event.duration.num_nanoseconds(), Some(515_968_000_000));
        assert_eq!(
            serde_json::to_value(&event).unwrap()["duration"],
            json!(515.968)
        );
    }

    #[test]
    fn usage_totals_are_stable() {
        let events = vec![
            event_at(0, 3, event_json("Code", "a")),
            event_at(4, 2, event_json("Browser", "b")),
            event_at(7, 5, event_json("Code", "c")),
        ];
        let usage = sum_durations_by_key(&events, "app");
        assert_eq!(usage[0].key, "Code");
        assert_eq!(usage[0].seconds, 8.0);
        assert_eq!(usage[0].events, 2);
    }
}
