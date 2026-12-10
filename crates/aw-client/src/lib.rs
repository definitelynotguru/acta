#![forbid(unsafe_code)]

use aw_core::{Bucket, Event, Info};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("HTTP error: {0}")]
    Http(#[from] ureq::Error),
    #[error("server returned {status}: {body}")]
    Status { status: u16, body: String },
}

pub type Result<T> = std::result::Result<T, ClientError>;

/// Small blocking client for the ActivityWatch REST seam. Watchers and the UI
/// use the same interface external tools use, so the native shell does not
/// bypass compatibility guarantees.
#[derive(Clone)]
pub struct Client {
    base_url: String,
    agent: ureq::Agent,
}

impl Client {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            agent: ureq::Agent::new_with_defaults(),
        }
    }

    pub fn info(&self) -> Result<Info> {
        Ok(self
            .agent
            .get(&format!("{}/api/0/info", self.base_url))
            .call()?
            .body_mut()
            .read_json()?)
    }

    pub fn buckets(&self) -> Result<HashMap<String, Bucket>> {
        Ok(self
            .agent
            .get(&format!("{}/api/0/buckets/", self.base_url))
            .call()?
            .body_mut()
            .read_json()?)
    }

    pub fn create_bucket(&self, bucket: &Bucket) -> Result<()> {
        let url = format!(
            "{}/api/0/buckets/{}",
            self.base_url,
            urlencoding::encode(&bucket.id)
        );
        match self.agent.post(&url).send_json(bucket) {
            Ok(_) => Ok(()),
            Err(ureq::Error::StatusCode(304)) => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn insert_events(&self, bucket_id: &str, events: &[Event]) -> Result<Vec<Event>> {
        let url = format!(
            "{}/api/0/buckets/{}/events",
            self.base_url,
            urlencoding::encode(bucket_id)
        );
        Ok(self
            .agent
            .post(&url)
            .send_json(events)?
            .body_mut()
            .read_json()?)
    }

    pub fn heartbeat(&self, bucket_id: &str, event: &Event, pulsetime: f64) -> Result<Event> {
        let url = format!(
            "{}/api/0/buckets/{}/heartbeat?pulsetime={}",
            self.base_url,
            urlencoding::encode(bucket_id),
            pulsetime
        );
        Ok(self
            .agent
            .post(&url)
            .send_json(event)?
            .body_mut()
            .read_json()?)
    }

    pub fn events(
        &self,
        bucket_id: &str,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
        limit: Option<u64>,
    ) -> Result<Vec<Event>> {
        let mut url = format!(
            "{}/api/0/buckets/{}/events?",
            self.base_url,
            urlencoding::encode(bucket_id)
        );
        if let Some(start) = start {
            url.push_str(&format!(
                "start={}&",
                urlencoding::encode(&start.to_rfc3339())
            ));
        }
        if let Some(end) = end {
            url.push_str(&format!("end={}&", urlencoding::encode(&end.to_rfc3339())));
        }
        if let Some(limit) = limit {
            url.push_str(&format!("limit={limit}"));
        }
        Ok(self.agent.get(&url).call()?.body_mut().read_json()?)
    }
}
