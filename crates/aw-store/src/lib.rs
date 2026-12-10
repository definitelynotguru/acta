#![forbid(unsafe_code)]

use aw_core::{Bucket, BucketMetadata, Event, merge_heartbeat};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum StoreError {
    #[error("no such bucket: {0}")]
    NoSuchBucket(String),
    #[error("bucket already exists: {0}")]
    BucketAlreadyExists(String),
    #[error("invalid event: {0}")]
    InvalidEvent(String),
    #[error("datastore error: {0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

fn internal(err: impl std::fmt::Display) -> StoreError {
    StoreError::Internal(err.to_string())
}

fn datetime_to_nanos(dt: DateTime<Utc>) -> Result<i64> {
    dt.timestamp_nanos_opt()
        .ok_or_else(|| StoreError::InvalidEvent(format!("timestamp {dt} is outside 1677-2262")))
}

fn nanos_to_datetime(ns: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(
        ns.div_euclid(1_000_000_000),
        ns.rem_euclid(1_000_000_000) as u32,
    )
    .expect("i64 nanoseconds is inside chrono's supported range")
}

fn event_nanos(event: &Event) -> Result<(i64, i64)> {
    if event.duration < Duration::zero() {
        return Err(StoreError::InvalidEvent(format!(
            "negative duration {}s",
            event.duration.num_milliseconds() as f64 / 1000.0
        )));
    }
    let start = datetime_to_nanos(event.timestamp)?;
    let duration_ns = event
        .duration
        .num_nanoseconds()
        .ok_or_else(|| StoreError::InvalidEvent("duration does not fit in nanoseconds".into()))?;
    let end = start
        .checked_add(duration_ns)
        .ok_or_else(|| StoreError::InvalidEvent("event end overflows the storable range".into()))?;
    Ok((start, end))
}

struct Inner {
    conn: Connection,
    buckets: HashMap<String, Bucket>,
    last_heartbeat: HashMap<String, Event>,
}

/// The storage seam. Callers speak in buckets and events; schema creation,
/// range clipping, heartbeat coalescing and SQLite indexing stay inside.
pub struct Store {
    inner: Mutex<Inner>,
}

impl Store {
    pub fn in_memory() -> Result<Self> {
        Self::new(Connection::open_in_memory().map_err(internal)?)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent).map_err(internal)?;
        }
        Self::new(Connection::open(path).map_err(internal)?)
    }

    fn new(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(internal)?;
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(internal)?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS buckets (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT UNIQUE NOT NULL,
                type TEXT NOT NULL,
                client TEXT NOT NULL,
                hostname TEXT NOT NULL,
                created TEXT NOT NULL,
                data TEXT NOT NULL DEFAULT '{}'
            );
            CREATE TABLE IF NOT EXISTS events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                bucketrow INTEGER NOT NULL,
                starttime INTEGER NOT NULL,
                endtime INTEGER NOT NULL,
                data TEXT NOT NULL,
                FOREIGN KEY (bucketrow) REFERENCES buckets(id)
            );
            CREATE INDEX IF NOT EXISTS events_bucketrow_starttime_endtime_index
                ON events(bucketrow, starttime, endtime);
            CREATE INDEX IF NOT EXISTS events_bucketrow_endtime_starttime_index
                ON events(bucketrow, endtime, starttime);
            CREATE TABLE IF NOT EXISTS key_value (
                key TEXT PRIMARY KEY,
                value TEXT,
                last_modified INTEGER NOT NULL
            );
            PRAGMA user_version = 6;
            ",
        )
        .map_err(internal)?;
        let buckets = load_buckets(&conn)?;
        Ok(Self {
            inner: Mutex::new(Inner {
                conn,
                buckets,
                last_heartbeat: HashMap::new(),
            }),
        })
    }

    pub fn create_bucket(&self, bucket: &Bucket) -> Result<()> {
        let mut inner = self.lock()?;
        if inner.buckets.contains_key(&bucket.id) {
            return Err(StoreError::BucketAlreadyExists(bucket.id.clone()));
        }
        let created = bucket.created.unwrap_or_else(Utc::now);
        let data = serde_json::to_string(&bucket.data).map_err(internal)?;
        inner
            .conn
            .execute(
                "INSERT INTO buckets(name, type, client, hostname, created, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![bucket.id, bucket.kind, bucket.client, bucket.hostname, created.to_rfc3339(), data],
            )
            .map_err(|err| {
                if matches!(err, rusqlite::Error::SqliteFailure(ref failure, _) if failure.code == rusqlite::ErrorCode::ConstraintViolation) {
                    StoreError::BucketAlreadyExists(bucket.id.clone())
                } else {
                    internal(err)
                }
            })?;
        let mut stored = bucket.clone();
        stored.bid = Some(inner.conn.last_insert_rowid());
        stored.created = Some(created);
        inner.buckets.insert(stored.id.clone(), stored);
        Ok(())
    }

    pub fn buckets(&self) -> Result<HashMap<String, Bucket>> {
        Ok(self.lock()?.buckets.clone())
    }

    pub fn bucket(&self, bucket_id: &str) -> Result<Bucket> {
        self.lock()?
            .buckets
            .get(bucket_id)
            .cloned()
            .ok_or_else(|| StoreError::NoSuchBucket(bucket_id.into()))
    }

    pub fn delete_bucket(&self, bucket_id: &str) -> Result<()> {
        let mut inner = self.lock()?;
        let bucket = inner
            .buckets
            .get(bucket_id)
            .cloned()
            .ok_or_else(|| StoreError::NoSuchBucket(bucket_id.into()))?;
        inner
            .conn
            .execute(
                "DELETE FROM events WHERE bucketrow = ?1",
                [bucket.bid.unwrap()],
            )
            .map_err(internal)?;
        inner
            .conn
            .execute("DELETE FROM buckets WHERE id = ?1", [bucket.bid.unwrap()])
            .map_err(internal)?;
        inner.buckets.remove(bucket_id);
        inner.last_heartbeat.remove(bucket_id);
        Ok(())
    }

    pub fn insert_events(&self, bucket_id: &str, events: &[Event]) -> Result<Vec<Event>> {
        let mut inner = self.lock()?;
        let bid = bucket_row(&inner, bucket_id)?;
        let nanos = events.iter().map(event_nanos).collect::<Result<Vec<_>>>()?;
        let tx = inner.conn.transaction().map_err(internal)?;
        let mut inserted = Vec::with_capacity(events.len());
        for (event, (start, end)) in events.iter().zip(nanos) {
            let data = serde_json::to_string(&event.data).map_err(internal)?;
            tx.execute(
                "INSERT OR REPLACE INTO events(bucketrow, id, starttime, endtime, data) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![bid, event.id, start, end, data],
            )
            .map_err(internal)?;
            let mut stored = event.clone();
            stored.id = Some(event.id.unwrap_or_else(|| tx.last_insert_rowid()));
            inserted.push(stored);
        }
        tx.commit().map_err(internal)?;
        for stored in &inserted {
            update_bucket_bounds(&mut inner.buckets, bucket_id, stored);
        }
        Ok(inserted)
    }

    pub fn events(
        &self,
        bucket_id: &str,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
        limit: Option<u64>,
    ) -> Result<Vec<Event>> {
        let inner = self.lock()?;
        let bid = bucket_row(&inner, bucket_id)?;
        let start_ns = start.map_or(Ok(i64::MIN), datetime_to_nanos)?;
        let end_ns = end.map_or(Ok(i64::MAX), datetime_to_nanos)?;
        if start_ns > end_ns {
            return Ok(Vec::new());
        }
        let limit = limit.map(|value| value as i64).unwrap_or(-1);
        let mut stmt = inner
            .conn
            .prepare_cached(
                "SELECT id, starttime, endtime, data FROM events
                 WHERE bucketrow = ?1 AND endtime >= ?2 AND starttime <= ?3
                 ORDER BY starttime DESC, endtime ASC, id ASC LIMIT ?4",
            )
            .map_err(internal)?;
        let rows = stmt
            .query_map(params![bid, start_ns, end_ns, limit], |row| {
                let event_id: i64 = row.get(0)?;
                let mut event_start: i64 = row.get(1)?;
                let mut event_end: i64 = row.get(2)?;
                let data: String = row.get(3)?;
                if event_start < start_ns {
                    event_start = start_ns;
                }
                if event_end > end_ns {
                    event_end = end_ns;
                }
                let data: Map<String, Value> = serde_json::from_str(&data).map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(err),
                    )
                })?;
                Ok(Event {
                    id: Some(event_id),
                    timestamp: nanos_to_datetime(event_start),
                    duration: Duration::nanoseconds(event_end - event_start),
                    data,
                })
            })
            .map_err(internal)?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row.map_err(internal)?);
        }
        Ok(events)
    }

    pub fn event_count(
        &self,
        bucket_id: &str,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
    ) -> Result<i64> {
        let inner = self.lock()?;
        let bid = bucket_row(&inner, bucket_id)?;
        let start_ns = start.map_or(Ok(i64::MIN), datetime_to_nanos)?;
        let end_ns = end.map_or(Ok(i64::MAX), datetime_to_nanos)?;
        if start_ns > end_ns {
            return Ok(0);
        }
        inner
            .conn
            .query_row(
                "SELECT count(*) FROM events WHERE bucketrow = ?1 AND endtime >= ?2 AND starttime <= ?3",
                params![bid, start_ns, end_ns],
                |row| row.get(0),
            )
            .map_err(internal)
    }

    pub fn heartbeat(&self, bucket_id: &str, heartbeat: Event, pulsetime: f64) -> Result<Event> {
        if pulsetime < 0.0 || !pulsetime.is_finite() {
            return Err(StoreError::InvalidEvent(format!(
                "invalid pulsetime {pulsetime}"
            )));
        }
        event_nanos(&heartbeat)?;
        let mut inner = self.lock()?;
        let bid = bucket_row(&inner, bucket_id)?;
        let last = match inner.last_heartbeat.get(bucket_id).cloned() {
            Some(event) => Some(event),
            None => {
                let mut stmt = inner
                    .conn
                    .prepare_cached(
                        "SELECT id, starttime, endtime, data FROM events
                         WHERE bucketrow = ?1 ORDER BY starttime DESC, endtime ASC, id ASC LIMIT 1",
                    )
                    .map_err(internal)?;
                stmt.query_row([bid], |row| {
                    let start: i64 = row.get(1)?;
                    let end: i64 = row.get(2)?;
                    let data: String = row.get(3)?;
                    let data: Map<String, Value> = serde_json::from_str(&data).map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            3,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?;
                    Ok(Event {
                        id: Some(row.get(0)?),
                        timestamp: nanos_to_datetime(start),
                        duration: Duration::nanoseconds(end - start),
                        data,
                    })
                })
                .optional()
                .map_err(internal)?
            }
        };

        let stored = match last.and_then(|last_event| {
            merge_heartbeat(&last_event, &heartbeat, pulsetime).map(|merged| (last_event, merged))
        }) {
            Some((last_event, mut merged)) => {
                let event_id = last_event
                    .id
                    .ok_or_else(|| StoreError::Internal("cached heartbeat has no id".into()))?;
                let (start, end) = event_nanos(&merged)?;
                let data = serde_json::to_string(&merged.data).map_err(internal)?;
                inner
                    .conn
                    .execute(
                        "UPDATE events SET starttime = ?1, endtime = ?2, data = ?3 WHERE bucketrow = ?4 AND id = ?5",
                        params![start, end, data, bid, event_id],
                    )
                    .map_err(internal)?;
                merged.id = Some(event_id);
                merged
            }
            None => {
                let (start, end) = event_nanos(&heartbeat)?;
                let data = serde_json::to_string(&heartbeat.data).map_err(internal)?;
                inner
                    .conn
                    .execute(
                        "INSERT INTO events(bucketrow, starttime, endtime, data) VALUES (?1, ?2, ?3, ?4)",
                        params![bid, start, end, data],
                    )
                    .map_err(internal)?;
                let mut inserted = heartbeat;
                inserted.id = Some(inner.conn.last_insert_rowid());
                inserted
            }
        };
        update_bucket_bounds(&mut inner.buckets, bucket_id, &stored);
        inner
            .last_heartbeat
            .insert(bucket_id.to_string(), stored.clone());
        Ok(stored)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Inner>> {
        self.inner
            .lock()
            .map_err(|_| StoreError::Internal("datastore mutex poisoned".into()))
    }
}

fn load_buckets(conn: &Connection) -> Result<HashMap<String, Bucket>> {
    let mut stmt = conn
        .prepare("SELECT id, name, type, client, hostname, created, data FROM buckets")
        .map_err(internal)?;
    let rows = stmt
        .query_map([], |row| {
            let created_raw: String = row.get(5)?;
            let data_raw: String = row.get(6)?;
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                created_raw,
                data_raw,
            ))
        })
        .map_err(internal)?;
    let mut buckets = HashMap::new();
    for row in rows {
        let (bid, id, kind, client, hostname, created_raw, data_raw) = row.map_err(internal)?;
        let created = DateTime::parse_from_rfc3339(&created_raw)
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(internal)?;
        let data: Map<String, Value> = serde_json::from_str(&data_raw).map_err(internal)?;
        let mut bucket = Bucket {
            bid: Some(bid),
            id: id.clone(),
            kind,
            client,
            hostname,
            created: Some(created),
            data,
            metadata: BucketMetadata::default(),
            events: None,
            last_updated: None,
        };
        let bounds: (Option<i64>, Option<i64>) = conn
            .query_row(
                "SELECT min(starttime), max(endtime) FROM events WHERE bucketrow = ?1",
                [bid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(internal)?;
        bucket.metadata.start = bounds.0.map(nanos_to_datetime);
        bucket.metadata.end = bounds.1.map(nanos_to_datetime);
        buckets.insert(id, bucket);
    }
    Ok(buckets)
}

fn bucket_row(inner: &Inner, bucket_id: &str) -> Result<i64> {
    inner
        .buckets
        .get(bucket_id)
        .and_then(|bucket| bucket.bid)
        .ok_or_else(|| StoreError::NoSuchBucket(bucket_id.into()))
}

fn update_bucket_bounds(buckets: &mut HashMap<String, Bucket>, bucket_id: &str, event: &Event) {
    if let Some(bucket) = buckets.get_mut(bucket_id) {
        if bucket
            .metadata
            .start
            .is_none_or(|start| event.timestamp < start)
        {
            bucket.metadata.start = Some(event.timestamp);
        }
        let end = event.endtime();
        if bucket.metadata.end.is_none_or(|current| end > current) {
            bucket.metadata.end = Some(end);
        }
        bucket.last_updated = Some(Utc::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_core::event_json;
    use chrono::Duration;

    fn test_bucket() -> Bucket {
        Bucket::new(
            "aw-watcher-window_test",
            "currentwindow",
            "aw-watcher-window",
            "test",
        )
    }

    fn event(second: i64, duration: i64) -> Event {
        Event::new(
            DateTime::from_timestamp(second, 0).unwrap(),
            Duration::seconds(duration),
            event_json("Code", "aw-core"),
        )
    }

    #[test]
    fn bucket_event_round_trip_clips_events_to_the_query_range() {
        let store = Store::in_memory().unwrap();
        store.create_bucket(&test_bucket()).unwrap();
        let inserted = store
            .insert_events("aw-watcher-window_test", &[event(10, 10)])
            .unwrap();
        assert!(inserted[0].id.is_some());

        let events = store
            .events(
                "aw-watcher-window_test",
                Some(DateTime::from_timestamp(12, 0).unwrap()),
                Some(DateTime::from_timestamp(15, 0).unwrap()),
                None,
            )
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].timestamp,
            DateTime::from_timestamp(12, 0).unwrap()
        );
        assert_eq!(events[0].duration, Duration::seconds(3));
    }

    #[test]
    fn heartbeat_coalesces_into_the_same_row_until_data_changes() {
        let store = Store::in_memory().unwrap();
        store.create_bucket(&test_bucket()).unwrap();
        let first = store
            .heartbeat("aw-watcher-window_test", event(0, 1), 2.0)
            .unwrap();
        let merged = store
            .heartbeat("aw-watcher-window_test", event(2, 0), 2.0)
            .unwrap();
        assert_eq!(merged.id, first.id);
        assert_eq!(merged.duration, Duration::seconds(2));
        assert_eq!(
            store
                .event_count("aw-watcher-window_test", None, None)
                .unwrap(),
            1
        );

        let mut changed = event(4, 0);
        changed.data.insert("title".into(), "other".into());
        let separate = store
            .heartbeat("aw-watcher-window_test", changed, 2.0)
            .unwrap();
        assert_ne!(separate.id, first.id);
        assert_eq!(
            store
                .event_count("aw-watcher-window_test", None, None)
                .unwrap(),
            2
        );
    }

    #[test]
    fn duplicate_bucket_is_id_conflict_not_data_loss() {
        let store = Store::in_memory().unwrap();
        store.create_bucket(&test_bucket()).unwrap();
        assert_eq!(
            store.create_bucket(&test_bucket()).unwrap_err(),
            StoreError::BucketAlreadyExists("aw-watcher-window_test".into())
        );
    }
}
