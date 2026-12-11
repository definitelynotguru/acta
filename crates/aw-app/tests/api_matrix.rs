#![forbid(unsafe_code)]

//! Black-box parity matrix for the embedded ActivityWatch server.
//!
//! These tests intentionally exercise HTTP rather than aw-client conveniences.
//! The expected statuses, bodies and shapes mirror the vendored aw-server-rust
//! contract that Acta embeds.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;

use aw_app::server::{EmbeddedServer, EmbeddedServerOptions, spawn_embedded_controlled};
use reqwest::blocking::{Client, Response};
use reqwest::header::{
    ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD, HOST, ORIGIN,
};
use serde_json::{Value, json};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct MatrixServer {
    server: Option<EmbeddedServer>,
    base: String,
    port: u16,
    client: Client,
    _tempdir: tempfile::TempDir,
}

impl MatrixServer {
    fn spawn(name: &str) -> Self {
        let tempdir = tempfile::tempdir().expect("tempdir");
        let port = aw_app::free_port("127.0.0.1");
        let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
        options.database_path = Some(tempdir.path().join(format!("{name}.db")));
        let server = spawn_embedded_controlled(options).expect("spawn embedded server");
        let base = server.url.clone();
        let client = Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("reqwest client");
        Self {
            server: Some(server),
            base,
            port,
            client,
            _tempdir: tempdir,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn get(&self, path: &str) -> Response {
        self.client.get(self.url(path)).send().expect(path)
    }

    fn post_json(&self, path: &str, body: &Value) -> Response {
        self.client
            .post(self.url(path))
            .json(body)
            .send()
            .expect(path)
    }

    fn delete(&self, path: &str) -> Response {
        self.client.delete(self.url(path)).send().expect(path)
    }

    fn shutdown(mut self) {
        if let Some(server) = self.server.take() {
            server.shutdown().expect("embedded server shutdown");
        }
    }
}

fn body_text(response: Response) -> String {
    response.text().expect("response body")
}

fn body_json(response: Response) -> Value {
    response.json().expect("json response")
}

fn assert_status(response: &Response, status: u16) {
    assert_eq!(
        response.status().as_u16(),
        status,
        "unexpected status for {:?}: {:?}",
        response.url().path(),
        response.status()
    );
}

fn assert_error(response: Response, status: u16, expected_message: &str) {
    assert_status(&response, status);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .unwrap(),
        "application/json"
    );
    let body = body_json(response);
    assert_eq!(
        body,
        json!({"message": expected_message}),
        "error shape mismatch"
    );
}

fn assert_error_contains(response: Response, status: u16, expected_fragment: &str) {
    assert_status(&response, status);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .unwrap(),
        "application/json"
    );
    let body = body_json(response);
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message
            .to_ascii_lowercase()
            .contains(&expected_fragment.to_ascii_lowercase()),
        "message {message:?} did not contain {expected_fragment:?}; body {body}"
    );
}

fn create_bucket(server: &MatrixServer, id: &str) {
    let response = server.post_json(
        &format!("/api/0/buckets/{id}"),
        &json!({"client": "matrix", "type": "test", "hostname": "matrix-host"}),
    );
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
}

fn event(timestamp: &str, duration: f64, data: Value) -> Value {
    json!({"timestamp": timestamp, "duration": duration, "data": data})
}

fn insert_events(server: &MatrixServer, bucket: &str, events: Value) -> Vec<Value> {
    let response = server.post_json(&format!("/api/0/buckets/{bucket}/events"), &events);
    assert_status(&response, 200);
    body_json(response).as_array().expect("event array").clone()
}

fn get_events(server: &MatrixServer, bucket: &str, query: &str) -> Vec<Value> {
    let response = server.get(&format!("/api/0/buckets/{bucket}/events{query}"));
    assert_status(&response, 200);
    body_json(response).as_array().expect("event array").clone()
}

fn heartbeat(server: &MatrixServer, bucket: &str, pulsetime: &str, body: Value) -> Response {
    server.post_json(
        &format!("/api/0/buckets/{bucket}/heartbeat?pulsetime={pulsetime}"),
        &body,
    )
}

fn export_bucket_payload(id: &str, events: Vec<Value>) -> Value {
    json!({
        "buckets": {
            id: {
                "id": id,
                "type": "test",
                "client": "matrix",
                "hostname": "matrix-host",
                "created": "2024-01-01T00:00:00Z",
                "data": {},
                "metadata": {"start": null, "end": null},
                "events": events,
                "last_updated": null
            }
        }
    })
}

#[test]
fn matrix_bucket_crud_and_error_shapes() {
    let _guard = test_lock();
    let server = MatrixServer::spawn("matrix-buckets");

    let response = server.get("/api/0/info");
    assert_status(&response, 200);
    let info = body_json(response);
    assert_eq!(info["version"], "v0.14.0 (rust)");
    assert_eq!(info["testing"], true);
    assert_eq!(info["profile"], "testing");
    assert!(info["hostname"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(info["device_id"].as_str().is_some_and(|s| !s.is_empty()));

    let response = server.get("/api/0/buckets/");
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!({}));

    // The path segment is authoritative when it disagrees with the body's id.
    let response = server.post_json(
        "/api/0/buckets/matrix-crud",
        &json!({
            "id": "body-id-is-replaced",
            "type": "test",
            "client": "matrix",
            "hostname": "matrix-host",
            "data": {"origin": "matrix"}
        }),
    );
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");

    let response = server.get("/api/0/buckets/matrix-crud");
    assert_status(&response, 200);
    let bucket = body_json(response);
    assert_eq!(bucket["id"], "matrix-crud");
    assert_eq!(bucket["type"], "test");
    assert_eq!(bucket["client"], "matrix");
    assert_eq!(bucket["hostname"], "matrix-host");
    assert_eq!(bucket["data"], json!({"origin": "matrix"}));
    assert_eq!(bucket["metadata"], json!({"start": null, "end": null}));
    assert_eq!(bucket["events"], Value::Null);
    assert!(bucket["created"].as_str().is_some());

    let response = server.get("/api/0/buckets/");
    assert_status(&response, 200);
    let buckets = body_json(response);
    assert!(buckets.as_object().unwrap().contains_key("matrix-crud"));

    // Duplicate creation is upstream's unusual but deliberate 304. HTTP/1.1
    // responses with this status do not carry a body, so the status is the contract.
    let response = server.post_json(
        "/api/0/buckets/matrix-crud",
        &json!({"client": "matrix", "type": "test", "hostname": "matrix-host"}),
    );
    assert_status(&response, 304);
    assert_eq!(body_text(response), "");

    assert_error(
        server.get("/api/0/buckets/no-such-bucket"),
        404,
        "The requested bucket 'no-such-bucket' does not exist",
    );
    assert_error(
        server.delete("/api/0/buckets/no-such-bucket"),
        404,
        "The requested bucket 'no-such-bucket' does not exist",
    );

    // Whitespace in a client-supplied hostname is rejected for a new bucket.
    let response = server.post_json(
        "/api/0/buckets/matrix-space",
        &json!({"client": "matrix", "type": "test", "hostname": "bad host"}),
    );
    assert_error(
        response,
        400,
        "Invalid hostname \"bad host\": hostname may not contain whitespace",
    );

    // The !local sentinel resolves to the server host and adds device_id.
    let response = server.post_json(
        "/api/0/buckets/matrix-local",
        &json!({"client": "matrix", "type": "test", "hostname": "!local"}),
    );
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    let local = body_json(server.get("/api/0/buckets/matrix-local"));
    assert_eq!(local["hostname"], info["hostname"]);
    assert_eq!(local["data"]["device_id"], info["device_id"]);

    // Structurally malformed JSON and type mismatches are client errors with
    // the shared {"message": ...} shape; exact serde wording is not stable API.
    let response = server
        .client
        .post(server.url("/api/0/buckets/matrix-malformed"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("{not json")
        .send()
        .expect("malformed post");
    assert_error_contains(response, 400, "Bad Request");
    let response = server.post_json(
        "/api/0/buckets/matrix-bad-type",
        &json!({"client": "matrix", "type": "test", "hostname": "host", "data": "not-an-object"}),
    );
    assert_error_contains(response, 422, "Unprocessable Entity");

    let response = server.delete("/api/0/buckets/matrix-crud");
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    assert_error(
        server.get("/api/0/buckets/matrix-crud"),
        404,
        "The requested bucket 'matrix-crud' does not exist",
    );

    server.shutdown();
}

#[test]
fn matrix_event_crud_ranges_order_limits_and_single_event_operations() {
    let _guard = test_lock();
    let server = MatrixServer::spawn("matrix-events");
    create_bucket(&server, "matrix-events");

    // Newest start first; for equal starts, shorter end first and then id order.
    let inserted = insert_events(
        &server,
        "matrix-events",
        json!([
            event("2024-01-01T10:00:00Z", 600.0, json!({"label": "long", "n": 1})),
            event("2024-01-01T10:00:00Z", 300.0, json!({"label": "short", "n": 2})),
            event("2024-01-01T11:00:00Z", 60.0, json!({"label": "newest", "n": 3})),
            {"timestamp": "2024-01-01T12:00:00Z", "data": {"label": "default-duration", "n": 4}}
        ]),
    );
    assert_eq!(inserted.len(), 4);
    assert!(inserted.iter().all(|e| e["id"].is_i64()));
    assert_eq!(inserted[3]["duration"], 0.0);

    let events = get_events(&server, "matrix-events", "");
    let labels: Vec<&str> = events
        .iter()
        .map(|e| e["data"]["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["default-duration", "newest", "short", "long"]);

    // Limit applies after the ordering contract.
    let limited = get_events(&server, "matrix-events", "?limit=2");
    assert_eq!(limited.len(), 2);
    assert_eq!(limited[0]["data"]["label"], "default-duration");
    assert_eq!(limited[1]["data"]["label"], "newest");

    // Events overlapping the filter are clipped to the requested interval.
    let clipped = get_events(
        &server,
        "matrix-events",
        "?start=2024-01-01T10:05:00Z&end=2024-01-01T10:20:00Z",
    );
    assert_eq!(clipped.len(), 2);
    assert_eq!(clipped[0]["data"]["label"], "short");
    assert_eq!(clipped[0]["timestamp"], "2024-01-01T10:05:00Z");
    assert_eq!(clipped[0]["duration"], 0.0);
    assert_eq!(clipped[1]["data"]["label"], "long");
    assert_eq!(clipped[1]["timestamp"], "2024-01-01T10:05:00Z");
    assert_eq!(clipped[1]["duration"], 300.0);

    // Bounds are inclusive overlap filters; a reversed range is an empty result,
    // not an error.
    let boundary = get_events(
        &server,
        "matrix-events",
        "?start=2024-01-01T10:10:00Z&end=2024-01-01T10:10:00Z",
    );
    assert!(boundary.iter().any(|e| e["data"]["label"] == "long"));
    let reversed = get_events(
        &server,
        "matrix-events",
        "?start=2024-01-01T11:00:00Z&end=2024-01-01T10:00:00Z",
    );
    assert!(reversed.is_empty());

    let response = server.get("/api/0/buckets/matrix-events/events/count");
    assert_status(&response, 200);
    assert_eq!(body_json(response), 4);
    let response = server.get(
        "/api/0/buckets/matrix-events/events/count?start=2024-01-01T10:05:00Z&end=2024-01-01T10:20:00Z",
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response), 2);
    let response = server.get(
        "/api/0/buckets/matrix-events/events/count?start=2024-01-01T11:00:00Z&end=2024-01-01T10:00:00Z",
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response), 0);

    // Invalid date/time query parameters are rejected by name. Optional typed
    // limit parsing is handled separately below.
    for (path, fragment) in [
        (
            "/api/0/buckets/matrix-events/events?start=garbage",
            "Failed to parse starttime",
        ),
        (
            "/api/0/buckets/matrix-events/events?end=garbage",
            "Failed to parse endtime",
        ),
        (
            "/api/0/buckets/matrix-events/events/count?start=garbage",
            "Failed to parse starttime",
        ),
        (
            "/api/0/buckets/matrix-events/events/count?end=garbage",
            "Failed to parse endtime",
        ),
    ] {
        assert_error_contains(server.get(path), 400, fragment);
    }
    // Because limit is an optional typed query parameter in aw-server-rust,
    // unparseable values are ignored rather than rejected. In particular the
    // Python server's historical limit=-1 spelling therefore means "unlimited".
    for path in [
        "/api/0/buckets/matrix-events/events?limit=-1",
        "/api/0/buckets/matrix-events/events?limit=abc",
    ] {
        let response = server.get(path);
        assert_status(&response, 200);
        assert_eq!(body_json(response).as_array().unwrap().len(), 4);
    }

    // Out-of-range RFC3339 values which cannot be represented by the datastore
    // are rejected explicitly rather than wrapping.
    let response = server.get("/api/0/buckets/matrix-events/events?start=2300-01-01T00:00:00Z");
    assert_error_contains(response, 400, "outside the supported range (1677-2262)");

    // Single-event read and delete use the assigned integer id.
    let target = events[0].clone();
    let id = target["id"].as_i64().unwrap();
    let single = body_json(server.get(&format!("/api/0/buckets/matrix-events/events/{id}")));
    assert_eq!(single["id"], id);
    assert_eq!(single["timestamp"], target["timestamp"]);
    assert_eq!(single["duration"], target["duration"]);
    assert_eq!(single["data"], target["data"]);
    assert_error(
        server.get("/api/0/buckets/matrix-events/events/999999"),
        404,
        "The requested event '999999' does not exist in bucket 'matrix-events'",
    );
    assert_error_contains(
        server.get("/api/0/buckets/matrix-events/events/not-an-id"),
        422,
        "Unprocessable Entity",
    );

    let response = server.delete(&format!("/api/0/buckets/matrix-events/events/{id}"));
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    assert_error(
        server.get(&format!("/api/0/buckets/matrix-events/events/{id}")),
        404,
        &format!("The requested event '{id}' does not exist in bucket 'matrix-events'"),
    );
    // Deleting an absent id is idempotent upstream: delete_many reports count,
    // while the single-id endpoint returns success because the datastore delete is id-based.
    let response = server.delete("/api/0/buckets/matrix-events/events/999999");
    assert_status(&response, 200);

    // Bulk delete deduplicates input ids, ignores unknown ones, and reports the
    // number actually removed.
    let remaining = get_events(&server, "matrix-events", "");
    let a = remaining[0]["id"].as_i64().unwrap();
    let b = remaining[1]["id"].as_i64().unwrap();
    let response = server.post_json(
        "/api/0/buckets/matrix-events/events/delete",
        &json!({"ids": [a, a, b, 999999]}),
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response), 2);
    let response = server.post_json(
        "/api/0/buckets/matrix-events/events/delete",
        &json!({"ids": [999999]}),
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response), 0);

    // Negative durations are rejected before any row in the batch is written.
    let before = get_events(&server, "matrix-events", "").len();
    let response = server.post_json(
        "/api/0/buckets/matrix-events/events",
        &json!([
            event(
                "2024-01-01T13:00:00Z",
                1.0,
                json!({"label": "must-not-commit"})
            ),
            event("2024-01-01T13:01:00Z", -1.0, json!({}))
        ]),
    );
    assert_error(
        response,
        400,
        "Invalid event: duration must be non-negative, got -1s",
    );
    assert_eq!(get_events(&server, "matrix-events", "").len(), before);

    // POST /events is typed as an array in aw-server-rust. A single object is
    // not implicitly wrapped.
    let response = server.post_json(
        "/api/0/buckets/matrix-events/events",
        &event("2024-01-01T13:00:00Z", 1.0, json!({})),
    );
    assert_error_contains(response, 422, "Unprocessable Entity");

    assert_error(
        server.get("/api/0/buckets/missing/events"),
        404,
        "The requested bucket 'missing' does not exist",
    );

    // Bulk deletion has an upstream request-size cap independent of payload bytes.
    let too_many: Vec<i64> = (0..=10_000).collect();
    let response = server.post_json(
        "/api/0/buckets/matrix-events/events/delete",
        &json!({"ids": too_many}),
    );
    assert_error(
        response,
        413,
        "Too many ids in bulk delete request: 10001 (max 10000)",
    );

    server.shutdown();
}

#[test]
fn matrix_heartbeat_edge_cases() {
    let _guard = test_lock();
    let server = MatrixServer::spawn("matrix-heartbeat");
    create_bucket(&server, "matrix-heartbeat");

    let first_body = event("2024-01-01T10:00:00Z", 0.0, json!({"app": "Code"}));
    let response = heartbeat(&server, "matrix-heartbeat", "10", first_body.clone());
    assert_status(&response, 200);
    let first = body_json(response);
    assert!(first["id"].is_i64());
    assert_eq!(first["duration"], 0.0);

    // Equal data within pulsetime merges into the same row, preserving its id
    // and extending duration to the heartbeat endpoint.
    let response = heartbeat(
        &server,
        "matrix-heartbeat",
        "10",
        event("2024-01-01T10:00:05Z", 0.0, json!({"app": "Code"})),
    );
    assert_status(&response, 200);
    let merged = body_json(response);
    assert_eq!(merged["id"], first["id"]);
    assert_eq!(merged["timestamp"], "2024-01-01T10:00:00Z");
    assert_eq!(merged["duration"], 5.0);

    // The boundary is inclusive: exactly last_end + pulsetime still merges.
    let response = heartbeat(
        &server,
        "matrix-heartbeat",
        "5",
        event("2024-01-01T10:00:10Z", 2.0, json!({"app": "Code"})),
    );
    assert_status(&response, 200);
    let boundary = body_json(response);
    assert_eq!(boundary["id"], first["id"]);
    assert_eq!(boundary["duration"], 12.0);

    // Different data never merges even at the same timestamp.
    let response = heartbeat(
        &server,
        "matrix-heartbeat",
        "10",
        event("2024-01-01T10:00:10Z", 0.0, json!({"app": "Terminal"})),
    );
    assert_status(&response, 200);
    let different = body_json(response);
    assert_ne!(different["id"], first["id"]);
    assert_eq!(different["duration"], 0.0);

    // An out-of-order heartbeat does not merge backwards into the cached newest event.
    let response = heartbeat(
        &server,
        "matrix-heartbeat",
        "60",
        event("2024-01-01T09:59:50Z", 0.0, json!({"app": "Terminal"})),
    );
    assert_status(&response, 200);
    let older = body_json(response);
    assert_ne!(older["id"], different["id"]);
    assert_eq!(get_events(&server, "matrix-heartbeat", "").len(), 3);

    // pulsetime must be present, numeric and non-negative.
    let response = server.post_json("/api/0/buckets/matrix-heartbeat/heartbeat", &first_body);
    assert_error_contains(response, 422, "Unprocessable Entity");
    let response = heartbeat(&server, "matrix-heartbeat", "abc", first_body.clone());
    assert_error_contains(response, 422, "Unprocessable Entity");
    let response = heartbeat(&server, "matrix-heartbeat", "-1", first_body.clone());
    assert_error(
        response,
        400,
        "Invalid pulsetime: must be non-negative, got -1",
    );

    // A heartbeat to a missing bucket uses the same bucket error shape as reads.
    let response = heartbeat(
        &server,
        "missing-heartbeat-bucket",
        "10",
        first_body.clone(),
    );
    assert_error(
        response,
        404,
        "The requested bucket 'missing-heartbeat-bucket' does not exist",
    );

    // Missing duration defaults to zero; malformed timestamp/type are JSON client errors.
    let response = heartbeat(
        &server,
        "matrix-heartbeat",
        "1",
        json!({"timestamp": "2024-01-01T10:20:00Z", "data": {"app": "NoDuration"}}),
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response)["duration"], 0.0);
    let response = heartbeat(
        &server,
        "matrix-heartbeat",
        "1",
        json!({"timestamp": "not-a-date", "duration": 0, "data": {}}),
    );
    assert_error_contains(response, 422, "Unprocessable Entity");
    let response = heartbeat(
        &server,
        "matrix-heartbeat",
        "1",
        json!({"timestamp": "2024-01-01T10:20:00Z", "duration": "abc", "data": {}}),
    );
    assert_error_contains(response, 422, "Unprocessable Entity");

    server.shutdown();
}

fn query(server: &MatrixServer, lines: &[&str], periods: &[&str]) -> Response {
    server.post_json(
        "/api/0/query",
        &json!({"query": lines, "timeperiods": periods}),
    )
}

#[test]
fn matrix_query_success_errors_and_cache_invalidation() {
    let _guard = test_lock();
    let server = MatrixServer::spawn("matrix-query");
    create_bucket(&server, "matrix-query");
    insert_events(
        &server,
        "matrix-query",
        json!([event("2024-01-01T10:00:00Z", 60.0, json!({"app": "Code"}))]),
    );

    let period = "2024-01-01T00:00:00Z/2024-01-02T00:00:00Z";
    let lines = [
        "events = query_bucket(\"matrix-query\");",
        "RETURN = sum_durations(events);",
    ];
    let response = query(&server, &lines, &[period]);
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!([60.0]));

    // Multiple timeperiods return one result per requested period, in order.
    let response = query(
        &server,
        &["RETURN = 1;"],
        &[period, "2024-01-02T00:00:00Z/2024-01-03T00:00:00Z"],
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!([1.0, 1.0]));

    // Insert, replacement and delete invalidate overlapping cached past periods.
    insert_events(
        &server,
        "matrix-query",
        json!([event(
            "2024-01-01T11:00:00Z",
            30.0,
            json!({"app": "Terminal"})
        )]),
    );
    let response = query(&server, &lines, &[period]);
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!([90.0]));

    let current = get_events(
        &server,
        "matrix-query",
        "?start=2024-01-01T11:00:00Z&end=2024-01-01T11:01:00Z",
    )[0]
    .clone();
    let id = current["id"].as_i64().unwrap();
    insert_events(
        &server,
        "matrix-query",
        json!([{
            "id": id,
            "timestamp": "2024-01-01T11:00:00Z",
            "duration": 45.0,
            "data": {"app": "Terminal"}
        }]),
    );
    let response = query(&server, &lines, &[period]);
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!([105.0]));

    let response = server.delete(&format!("/api/0/buckets/matrix-query/events/{id}"));
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    let response = query(&server, &lines, &[period]);
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!([60.0]));

    // Heartbeats invalidating cached periods are covered by a merge into the past event.
    let response = heartbeat(
        &server,
        "matrix-query",
        "3600",
        event("2024-01-01T10:02:00Z", 0.0, json!({"app": "Code"})),
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response)["duration"], 120.0);
    let response = query(&server, &lines, &[period]);
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!([120.0]));

    // Query language/client failures share the 400 JSON error shape.
    for (lines, fragment) in [
        (vec!["this is not valid query syntax"], "ParsingError"),
        (vec!["RETURN = no_such_variable;"], "no_such_variable"),
        (
            vec!["RETURN = query_bucket(\"missing-query-bucket\");"],
            "missing-query-bucket",
        ),
        (vec!["RETURN = 1 + True;"], "type"),
        (vec![], "empty"),
    ] {
        let response = query(&server, &lines, &[period]);
        assert_error_contains(response, 400, fragment);
    }

    // Malformed request timeperiods and malformed JSON bodies are also client errors.
    let response = query(&server, &["RETURN = 1;"], &["not-a-valid-period"]);
    assert_error_contains(response, 422, "Unprocessable Entity");
    let response = query(&server, &["RETURN = 1;"], &["2024-01-01T00:00:00Z"]);
    assert_error_contains(response, 422, "Unprocessable Entity");
    let response = server
        .client
        .post(server.url("/api/0/query"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("{not json")
        .send()
        .expect("malformed query");
    assert_error_contains(response, 400, "Bad Request");

    // cache=false is part of the upstream API surface and remains a successful query.
    let response = server.post_json(
        "/api/0/query?cache=false",
        &json!({"query": ["RETURN = 1;"], "timeperiods": [period]}),
    );
    assert_status(&response, 200);
    assert_eq!(body_json(response), json!([1.0]));

    server.shutdown();
}

#[test]
fn matrix_settings_missing_delete_and_type_replacement() {
    let _guard = test_lock();
    let server = MatrixServer::spawn("matrix-settings");

    // Missing scalar keys are JSON null, not 404.
    let response = server.get("/api/0/settings/matrix.missing");
    assert_status(&response, 200);
    assert_eq!(body_json(response), Value::Null);

    // Create is 201 with an empty body; replacement accepts any JSON type wholesale.
    for value in [
        json!({"enabled": true, "nested": {"x": 1}}),
        json!("text"),
        json!(42),
        json!([1, true, null]),
        json!(null),
    ] {
        let response = server.post_json("/api/0/settings/matrix.setting", &value);
        assert_status(&response, 201);
        assert_eq!(body_text(response), "");
        let response = server.get("/api/0/settings/matrix.setting");
        assert_status(&response, 200);
        assert_eq!(body_json(response), value);
    }

    // Dotted keys are literal dotted settings keys, not a nested path.
    let response = server.post_json("/api/0/settings/matrix.dotted.key", &json!({"v": 2}));
    assert_status(&response, 201);
    assert_eq!(body_text(response), "");
    let all = body_json(server.get("/api/0/settings/"));
    assert_eq!(all["matrix.setting"], Value::Null);
    assert_eq!(all["matrix.dotted.key"], json!({"v": 2}));

    // Deleting an existing key succeeds even when its current value is null.
    // The vendored datastore's key deletion is idempotent, so a repeated delete
    // also succeeds rather than surfacing a missing-key error.
    let response = server.delete("/api/0/settings/matrix.setting");
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    let response = server.delete("/api/0/settings/matrix.setting");
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    let response = server.get("/api/0/settings/matrix.setting");
    assert_status(&response, 200);
    assert_eq!(body_json(response), Value::Null);

    let long_key = "a".repeat(128);
    let response = server.get(&format!("/api/0/settings/{long_key}"));
    assert_error(response, 400, "Too long key");
    let response = server.post_json(&format!("/api/0/settings/{long_key}"), &json!(1));
    assert_error(response, 400, "Too long key");
    let response = server.delete(&format!("/api/0/settings/{long_key}"));
    assert_error(response, 400, "Too long key");

    let response = server
        .client
        .post(server.url("/api/0/settings/matrix.bad"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("{not json")
        .send()
        .expect("malformed setting");
    assert_error_contains(response, 400, "Bad Request");

    server.shutdown();
}

#[test]
fn matrix_import_tolerance_duplicate_semantics_and_export_shape() {
    let _guard = test_lock();
    let server = MatrixServer::spawn("matrix-import");

    // TryVec import tolerance: malformed event entries are discarded while valid
    // entries in the same array are imported.
    let payload = export_bucket_payload(
        "matrix-import",
        vec![
            event("2024-01-01T10:00:00Z", 60.0, json!({"label": "valid"})),
            json!({"not": "an event"}),
            json!({"timestamp": "not-a-date", "duration": 0, "data": {}}),
            event("2024-01-01T11:00:00Z", 30.0, json!({"label": "also-valid"})),
        ],
    );
    let response = server.post_json("/api/0/import", &payload);
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    let events = get_events(&server, "matrix-import", "");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["data"]["label"], "also-valid");
    assert_eq!(events[1]["data"]["label"], "valid");

    // Re-importing the identical export is idempotent by event identity.
    let response = server.post_json("/api/0/import", &payload);
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    assert_eq!(get_events(&server, "matrix-import", "").len(), 2);

    // Export has the upstream envelope, complete bucket metadata and event ids.
    let response = server.get("/api/0/buckets/matrix-import/export");
    assert_status(&response, 200);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .unwrap(),
        "application/json"
    );
    assert_eq!(
        response.headers().get("content-disposition").unwrap(),
        "attachment; filename=\"aw-bucket-export_matrix-import.json\""
    );
    let export = body_json(response);
    assert!(export.as_object().unwrap().contains_key("buckets"));
    let exported_bucket = &export["buckets"]["matrix-import"];
    assert_eq!(exported_bucket["id"], "matrix-import");
    assert_eq!(exported_bucket["type"], "test");
    assert_eq!(exported_bucket["client"], "matrix");
    assert_eq!(exported_bucket["hostname"], "matrix-host");
    assert!(exported_bucket["created"].as_str().is_some());
    let exported_events = exported_bucket["events"].as_array().unwrap();
    assert_eq!(exported_events.len(), 2);
    assert!(exported_events.iter().all(|e| e["id"].is_i64()));

    // Global export uses the same envelope and a plural download name when more
    // than one bucket exists (or no unique name can be inferred).
    let response = server.get("/api/0/export");
    assert_status(&response, 200);
    assert_eq!(
        response.headers().get("content-disposition").unwrap(),
        "attachment; filename=\"aw-bucket-export_matrix-import.json\""
    );
    let all_export = body_json(response);
    assert!(
        all_export["buckets"]
            .as_object()
            .unwrap()
            .contains_key("matrix-import")
    );

    // Importing a newer version of an exported row with the same id and start
    // replaces it; importing a stale shorter version does not clobber the longer row.
    let mut updated_export = export.clone();
    let exported_id = exported_events[1]["id"].as_i64().unwrap();
    updated_export["buckets"]["matrix-import"]["events"] = json!([
        {
            "id": exported_id,
            "timestamp": "2024-01-01T10:00:00Z",
            "duration": 120.0,
            "data": {"label": "valid"}
        }
    ]);
    let response = server.post_json("/api/0/import", &updated_export);
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    let merged_events = get_events(&server, "matrix-import", "");
    assert_eq!(merged_events.len(), 2);
    let merged = merged_events
        .iter()
        .find(|e| e["timestamp"] == "2024-01-01T10:00:00Z")
        .unwrap();
    assert_eq!(merged["duration"], 120.0);

    updated_export["buckets"]["matrix-import"]["events"][0]["duration"] = json!(60.0);
    let response = server.post_json("/api/0/import", &updated_export);
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    let merged_events = get_events(&server, "matrix-import", "");
    let merged = merged_events
        .iter()
        .find(|e| e["timestamp"] == "2024-01-01T10:00:00Z")
        .unwrap();
    assert_eq!(merged_events.len(), 2);
    assert_eq!(merged["duration"], 120.0);

    // CSV export is a streaming text/csv attachment with a stable union-of-keys header.
    let response = server.get("/api/0/buckets/matrix-import/export/csv");
    assert_status(&response, 200);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .unwrap(),
        "text/csv"
    );
    assert_eq!(
        response.headers().get("content-disposition").unwrap(),
        "attachment; filename=\"aw-events-export-matrix-import.csv\""
    );
    let csv = body_text(response);
    let rows: Vec<&str> = csv.lines().collect();
    assert_eq!(rows[0], "id,timestamp,duration,label");
    assert_eq!(rows.len(), 3);
    assert!(rows[1].contains("2024-01-01T11:00:00+00:00"));
    assert!(rows[1].contains("30.000000000"));
    assert!(rows[2].contains("2024-01-01T10:00:00+00:00"));
    assert!(rows[2].contains("120.000000000"));

    // Missing buckets and malformed import envelopes use JSON client errors.
    assert_error(
        server.get("/api/0/buckets/no-such-export/export"),
        404,
        "The requested bucket 'no-such-export' does not exist",
    );
    assert_error(
        server.get("/api/0/buckets/no-such-export/export/csv"),
        404,
        "The requested bucket 'no-such-export' does not exist",
    );
    let response = server.post_json("/api/0/import", &json!({"nope": {}}));
    assert_error_contains(response, 422, "Unprocessable Entity");
    let response = server
        .client
        .post(server.url("/api/0/import"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("{not json")
        .send()
        .expect("malformed import");
    assert_error_contains(response, 400, "Bad Request");

    // Multipart form import accepts the `buckets` field used by the web UI.
    create_bucket(&server, "matrix-multipart-source");
    let source_export = body_json(server.get("/api/0/buckets/matrix-multipart-source/export"));
    let mut bucket = source_export["buckets"]["matrix-multipart-source"].clone();
    bucket["id"] = json!("matrix-multipart-import");
    let form_payload = json!({"buckets": {"matrix-multipart-import": bucket}});
    let boundary = "matrix-form-boundary";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"buckets\"\r\nContent-Type: application/json\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&form_payload).unwrap()
    );
    let response = server
        .client
        .post(server.url("/api/0/import"))
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .expect("multipart import");
    assert_status(&response, 200);
    assert_eq!(body_text(response), "");
    assert_status(&server.get("/api/0/buckets/matrix-multipart-import"), 200);

    server.shutdown();
}

fn raw_request(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect raw socket");
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .expect("read timeout");
    stream.write_all(request.as_bytes()).expect("write request");
    let mut response = Vec::new();
    stream.read_to_end(&mut response).expect("read response");
    String::from_utf8_lossy(&response).into_owned()
}

#[test]
fn matrix_cors_host_header_and_default_authentication_surface() {
    let _guard = test_lock();
    let server = MatrixServer::spawn("matrix-cors");

    // The loopback DNS-rebinding guard accepts only 127.0.0.1 and localhost,
    // with or without a port.
    for host in ["127.0.0.1", "localhost", "localhost:5600"] {
        let response = server
            .client
            .get(server.url("/api/0/info"))
            .header(HOST, host)
            .send()
            .expect("host check request");
        assert_status(&response, 200);
    }
    let response = server
        .client
        .get(server.url("/api/0/info"))
        .header(HOST, "evil.example")
        .send()
        .expect("evil host request");
    assert_error(response, 400, "Host header is invalid");

    // reqwest always supplies Host, so use a raw socket for the missing-header case.
    let raw = raw_request(
        server.port,
        "GET /api/0/info HTTP/1.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        raw.starts_with("HTTP/1.1 400 Bad Request"),
        "missing Host response was {raw:?}"
    );
    assert!(raw.contains("Host header is invalid"));

    // Testing mode allows the local webui origins and the explicit testing dev server.
    // The embedded server's own random port is part of the exact allowlist.
    let self_origin = format!("http://127.0.0.1:{}", server.port);
    for origin in [
        self_origin.as_str(),
        "http://localhost:27180",
        "http://127.0.0.1:27180",
    ] {
        let response = server
            .client
            .get(server.url("/api/0/info"))
            .header(ORIGIN, origin)
            .send()
            .expect("cors request");
        assert_status(&response, 200);
        assert_eq!(
            response
                .headers()
                .get("access-control-allow-origin")
                .unwrap(),
            origin
        );
    }

    // Other origins are rejected by the CORS fairing before the API handler.
    // This response is Rocket's HTML 403 rather than the API JSON error shape.
    let response = server
        .client
        .get(server.url("/api/0/info"))
        .header(ORIGIN, "https://evil.example")
        .send()
        .expect("disallowed origin");
    assert_status(&response, 403);
    assert!(
        response
            .headers()
            .get("access-control-allow-origin")
            .is_none()
    );

    // A normal preflight advertises GET/POST/DELETE and requested headers for allowed origins.
    let response = server
        .client
        .request(
            reqwest::Method::OPTIONS,
            server.url("/api/0/buckets/matrix-cors-preflight"),
        )
        .header(ORIGIN, self_origin.as_str())
        .header(ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header(ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
        .send()
        .expect("preflight");
    assert_status(&response, 200);
    assert_eq!(
        response
            .headers()
            .get("access-control-allow-origin")
            .unwrap(),
        self_origin.as_str()
    );
    let methods = response
        .headers()
        .get("access-control-allow-methods")
        .unwrap()
        .to_str()
        .unwrap()
        .to_ascii_uppercase();
    for method in ["GET", "POST", "DELETE"] {
        assert!(methods.contains(method), "missing {method} in {methods}");
    }

    // Firefox extension origins are wildcard-allowed only for the web watcher surface.
    let extension = "moz-extension://3f2b1c9d-dead-beef-cafe-000000000000";
    let response = server
        .client
        .get(server.url("/api/0/info"))
        .header(ORIGIN, extension)
        .send()
        .expect("extension info");
    assert_status(&response, 200);
    assert_eq!(
        response
            .headers()
            .get("access-control-allow-origin")
            .unwrap(),
        extension
    );
    let response = server
        .client
        .get(server.url("/api/0/export"))
        .header(ORIGIN, extension)
        .send()
        .expect("extension export");
    assert_error(
        response,
        403,
        "This endpoint is not available to browser extension origins. Add the origin to 'cors_regex' in config.toml to allow it.",
    );

    // With the default test configuration no API key is configured: loopback API
    // requests remain unauthenticated. Configured-key positive/negative behavior
    // requires a central EmbeddedServerOptions override seam and is outside this matrix.
    let response = server
        .client
        .get(server.url("/api/0/buckets/"))
        .header(reqwest::header::AUTHORIZATION, "Bearer definitely-wrong")
        .send()
        .expect("authorization probe");
    assert_status(&response, 200);

    server.shutdown();
}

#[test]
fn matrix_api_key_authentication_surface() {
    let _guard = test_lock();
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("matrix-auth.db"));
    options.api_key = Some("matrix-secret".to_string());
    let embedded = spawn_embedded_controlled(options).expect("spawn authenticated server");
    let server = MatrixServer {
        server: Some(embedded),
        base: format!("http://127.0.0.1:{port}"),
        port,
        client: Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("reqwest client"),
        _tempdir: tempdir,
    };

    // `/api/0/info` is intentionally public so clients can discover the server.
    assert_status(&server.get("/api/0/info"), 200);

    for request in [
        server.client.get(server.url("/api/0/buckets/")),
        server
            .client
            .get(server.url("/api/0/buckets/"))
            .header(reqwest::header::AUTHORIZATION, "Bearer definitely-wrong"),
        server
            .client
            .get(server.url("/api/0/buckets/"))
            .header(reqwest::header::AUTHORIZATION, "Basic matrix-secret"),
    ] {
        let response = request.send().expect("auth probe");
        assert_error(
            response,
            401,
            "Missing or invalid API key. Set 'Authorization: Bearer <key>' header.",
        );
    }

    let response = server
        .client
        .get(server.url("/api/0/buckets/"))
        .header(reqwest::header::AUTHORIZATION, "Bearer matrix-secret")
        .send()
        .expect("correct auth probe");
    assert_status(&response, 200);

    server.shutdown();
}
