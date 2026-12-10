#![forbid(unsafe_code)]

use aw_core::{Bucket, Event, Info, QueryRequest};
use aw_store::{Store, StoreError};
use axum::extract::{Path, Query, State as AxumState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
pub struct ServerState {
    store: Arc<Store>,
    device_id: String,
    testing: bool,
}

impl ServerState {
    pub fn new(store: Arc<Store>, testing: bool) -> Self {
        Self {
            store,
            device_id: uuid::Uuid::new_v4().to_string(),
            testing,
        }
    }
}

pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": self.message}))).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(value: StoreError) -> Self {
        match value {
            StoreError::NoSuchBucket(message) => ApiError::new(StatusCode::NOT_FOUND, message),
            StoreError::BucketAlreadyExists(message) => {
                ApiError::new(StatusCode::NOT_MODIFIED, message)
            }
            StoreError::InvalidEvent(message) => ApiError::new(StatusCode::BAD_REQUEST, message),
            StoreError::Internal(message) => {
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, message)
            }
        }
    }
}

type ApiResult<T> = std::result::Result<T, ApiError>;

pub fn router(state: ServerState) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/api/0/info", get(info))
        .route("/api/0/buckets/", get(list_buckets))
        .route(
            "/api/0/buckets/{bucket_id}",
            get(get_bucket).post(create_bucket).delete(delete_bucket),
        )
        .route(
            "/api/0/buckets/{bucket_id}/events",
            get(get_events).post(insert_events),
        )
        .route("/api/0/buckets/{bucket_id}/events/count", get(event_count))
        .route("/api/0/buckets/{bucket_id}/heartbeat", post(heartbeat))
        .route("/api/0/query", post(query))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .with_state(state)
}

async fn root() -> &'static str {
    "ActivityWatch Rune API. The native UI is aw-app; endpoints live under /api/0/."
}

async fn info(AxumState(state): AxumState<ServerState>) -> Json<Info> {
    Json(Info {
        hostname: hostname::get()
            .ok()
            .and_then(|name| name.into_string().ok())
            .unwrap_or_else(|| "unknown".into()),
        version: concat!("v", env!("CARGO_PKG_VERSION"), "-rune").into(),
        testing: state.testing,
        profile: if state.testing { "testing" } else { "default" }.into(),
        device_id: state.device_id.clone(),
    })
}

async fn list_buckets(
    AxumState(state): AxumState<ServerState>,
) -> ApiResult<Json<HashMap<String, Bucket>>> {
    Ok(Json(state.store.buckets()?))
}

async fn get_bucket(
    Path(bucket_id): Path<String>,
    AxumState(state): AxumState<ServerState>,
) -> ApiResult<Json<Bucket>> {
    Ok(Json(state.store.bucket(&bucket_id)?))
}

async fn create_bucket(
    Path(bucket_id): Path<String>,
    AxumState(state): AxumState<ServerState>,
    Json(mut bucket): Json<Bucket>,
) -> ApiResult<StatusCode> {
    bucket.id = bucket_id;
    if bucket.hostname == "!local" {
        bucket.hostname = hostname::get()
            .ok()
            .and_then(|name| name.into_string().ok())
            .unwrap_or_else(|| "unknown".into());
        bucket
            .data
            .insert("device_id".into(), state.device_id.clone().into());
    }
    match state.store.create_bucket(&bucket) {
        Ok(()) => Ok(StatusCode::OK),
        Err(StoreError::BucketAlreadyExists(_)) => Ok(StatusCode::NOT_MODIFIED),
        Err(err) => Err(err.into()),
    }
}

async fn delete_bucket(
    Path(bucket_id): Path<String>,
    AxumState(state): AxumState<ServerState>,
) -> ApiResult<StatusCode> {
    state.store.delete_bucket(&bucket_id)?;
    Ok(StatusCode::OK)
}

#[derive(Debug, Deserialize)]
struct EventsQuery {
    start: Option<String>,
    end: Option<String>,
    limit: Option<u64>,
}

fn parse_time(name: &str, raw: Option<String>) -> ApiResult<Option<DateTime<Utc>>> {
    raw.map(|value| {
        DateTime::parse_from_rfc3339(&value)
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(|err| {
                ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("failed to parse {name} as RFC3339: {err}"),
                )
            })
    })
    .transpose()
}

async fn get_events(
    Path(bucket_id): Path<String>,
    Query(query): Query<EventsQuery>,
    AxumState(state): AxumState<ServerState>,
) -> ApiResult<Json<Vec<Event>>> {
    let start = parse_time("start", query.start)?;
    let end = parse_time("end", query.end)?;
    Ok(Json(state.store.events(
        &bucket_id,
        start,
        end,
        query.limit,
    )?))
}

async fn insert_events(
    Path(bucket_id): Path<String>,
    AxumState(state): AxumState<ServerState>,
    Json(events): Json<Vec<Event>>,
) -> ApiResult<Json<Vec<Event>>> {
    Ok(Json(state.store.insert_events(&bucket_id, &events)?))
}

async fn event_count(
    Path(bucket_id): Path<String>,
    Query(query): Query<EventsQuery>,
    AxumState(state): AxumState<ServerState>,
) -> ApiResult<Json<i64>> {
    let start = parse_time("start", query.start)?;
    let end = parse_time("end", query.end)?;
    Ok(Json(state.store.event_count(&bucket_id, start, end)?))
}

#[derive(Debug, Deserialize)]
struct HeartbeatQuery {
    pulsetime: f64,
}

async fn heartbeat(
    Path(bucket_id): Path<String>,
    Query(query): Query<HeartbeatQuery>,
    AxumState(state): AxumState<ServerState>,
    Json(event): Json<Event>,
) -> ApiResult<Json<Event>> {
    Ok(Json(state.store.heartbeat(
        &bucket_id,
        event,
        query.pulsetime,
    )?))
}

async fn query(Json(_request): Json<QueryRequest>) -> ApiError {
    ApiError::new(
        StatusCode::NOT_IMPLEMENTED,
        "the compatibility query language is not part of the first vertical slice; use bucket event APIs",
    )
}

/// Spawn the API on a background thread and return the bound local address.
/// The UI can therefore ship as one process while watchers still consume the
/// same REST surface as external ActivityWatch clients.
pub fn spawn_server(state: ServerState, listen: SocketAddr) -> io::Result<SocketAddr> {
    let listener = std::net::TcpListener::bind(listen)?;
    listener.set_nonblocking(true)?;
    let bound = listener.local_addr()?;
    std::thread::Builder::new()
        .name("aw-server".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("server runtime");
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).expect("tokio listener");
                axum::serve(listener, router(state))
                    .await
                    .expect("aw-server failed");
            });
        })?;
    Ok(bound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_core::event_json;
    use aw_store::Store;
    use chrono::Duration;

    #[test]
    fn rest_api_preserves_bucket_and_heartbeat_semantics() {
        let store = Arc::new(Store::in_memory().unwrap());
        let address = spawn_server(
            ServerState::new(store, true),
            "127.0.0.1:0".parse().unwrap(),
        )
        .unwrap();
        let client = aw_client::Client::new(format!("http://{address}"));

        let bucket = Bucket::new(
            "aw-watcher-window_test",
            "currentwindow",
            "aw-watcher-window",
            "!local",
        );
        client.create_bucket(&bucket).unwrap();
        let event = Event::new(
            Utc::now(),
            Duration::milliseconds(500),
            event_json("Code", "server-test"),
        );
        let first = client
            .heartbeat("aw-watcher-window_test", &event, 2.0)
            .unwrap();
        let second_event = Event::new(
            Utc::now() + Duration::seconds(1),
            Duration::zero(),
            event_json("Code", "server-test"),
        );
        let merged = client
            .heartbeat("aw-watcher-window_test", &second_event, 3.0)
            .unwrap();
        assert_eq!(first.id, merged.id);

        let events = client
            .events("aw-watcher-window_test", None, None, None)
            .unwrap();
        assert_eq!(events.len(), 1);
        assert!(client.info().unwrap().testing);
    }
}
