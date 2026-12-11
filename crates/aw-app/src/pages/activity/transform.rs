//! Event transforms ported from upstream aw-core canonical queries
//! (`aw_client_rust` canonical query behavior): AFK filtering by period
//! intersection and category annotation.

use aw_models::Event;
use chrono::{DateTime, Utc};

use crate::model::{data_string, event_seconds};

use super::categorize::{ClassRule, categorize};

/// Port of aw-core `filter_period_intersect` as used by the canonical
/// window query: window events are clipped against the union of not-afk
/// intervals, splitting events that span interval boundaries.
pub fn filter_window_by_afk(window: &[Event], afk: &[Event]) -> Vec<Event> {
    let mut intervals: Vec<(DateTime<Utc>, DateTime<Utc>)> = afk
        .iter()
        .filter(|event| data_string(event, "status") == Some("not-afk"))
        .map(|event| (event.timestamp, event.timestamp + event.duration))
        .collect();
    intervals.sort();
    let mut out = Vec::new();
    for event in window {
        let start = event.timestamp;
        let end = event.timestamp + event.duration;
        let mut clipped = false;
        for &(iv_start, iv_end) in &intervals {
            let is = start.max(iv_start);
            let ie = end.min(iv_end);
            if ie > is {
                let mut split = event.clone();
                split.timestamp = is;
                split.duration = ie - is;
                out.push(split);
                clipped = true;
            }
        }
        if !clipped && intervals.is_empty() {
            out.push(event.clone());
        }
    }
    out.sort_by_key(|event| event.timestamp);
    out
}

/// Events annotated with their category path, mirroring the `$category` key
/// the server-side canonical query adds.
pub struct Categorized<'a> {
    pub event: &'a Event,
    pub path: Vec<String>,
    pub seconds: f64,
}

pub fn categorize_events<'a>(events: &'a [Event], classes: &[ClassRule]) -> Vec<Categorized<'a>> {
    events
        .iter()
        .map(|event| {
            let server_path = event
                .data
                .get("$category")
                .and_then(|value| value.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|part| part.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .filter(|path| !path.is_empty());
            let path = server_path.unwrap_or_else(|| {
                let app = data_string(event, "app").unwrap_or("");
                let title = data_string(event, "title").unwrap_or("");
                categorize(classes, app, title)
            });
            Categorized {
                event,
                path,
                seconds: event_seconds(event),
            }
        })
        .collect()
}
