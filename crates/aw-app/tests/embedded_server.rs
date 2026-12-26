#![forbid(unsafe_code)]

use aw_app::api::client_for;
use aw_app::server::{EmbeddedServerOptions, spawn_embedded_with_options};
use aw_models::{Bucket, BucketMetadata, Event};
use chrono::{Duration, Utc};

#[test]
fn query_statements_preserve_newlines_inside_statements() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-newline-query.db"));
    let base_url = spawn_embedded_with_options(options).expect("spawn embedded server");

    let start = Utc::now() - Duration::minutes(1);
    let end = Utc::now() + Duration::minutes(1);
    let result = aw_app::api::query_statements(
        &base_url,
        vec!["# leading comment\nRETURN = 1;".to_string()],
        vec![(start, end)],
    )
    .expect("newline-preserving query");
    assert_eq!(result, vec![serde_json::json!(1.0)]);
}

#[test]
fn daemon_shutdown_trigger_stops_embedded_server() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-trigger.db"));
    let server =
        aw_app::server::spawn_embedded_controlled(options).expect("spawn controlled server");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    server.shutdown_trigger().notify_one();
    server.wait().expect("server thread joins after trigger");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[test]
fn embedded_server_serves_full_activitywatch_api() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-test.db"));
    let base_url = spawn_embedded_with_options(options).expect("spawn embedded server");
    let client = client_for(&base_url).expect("client");

    let info = client.get_info().expect("info");
    assert_eq!(info.version, "v0.14.0 (rust)");

    client
        .create_bucket_simple("embedded-test", "test")
        .expect("create bucket");
    let event = Event::new(
        Utc::now(),
        chrono::Duration::seconds(5),
        serde_json::Map::new(),
    );
    client
        .heartbeat("embedded-test", &event, 10.0)
        .expect("heartbeat");
    let events = client
        .get_events("embedded-test", None, None, None)
        .expect("events");
    assert_eq!(events.len(), 1);

    let start = Utc::now() - chrono::Duration::minutes(1);
    let end = Utc::now() + chrono::Duration::minutes(1);
    let result = client
        .query(
            "events = query_bucket(find_bucket(\"embedded-test\"));\nRETURN = events;",
            vec![(start, end)],
        )
        .expect("query");
    assert_eq!(result.len(), 1);

    let window_bucket = format!("aw-watcher-window_{}", info.hostname);
    let afk_bucket = format!("aw-watcher-afk_{}", info.hostname);
    client
        .create_bucket_simple(&window_bucket, "currentwindow")
        .expect("create window bucket");
    client
        .create_bucket_simple(&afk_bucket, "afkstatus")
        .expect("create afk bucket");
    let mut window_data = serde_json::Map::new();
    window_data.insert("app".into(), "Code".into());
    window_data.insert("title".into(), "activitywatch".into());
    client
        .heartbeat(
            &window_bucket,
            &Event::new(Utc::now(), chrono::Duration::zero(), window_data),
            10.0,
        )
        .expect("window heartbeat");
    let mut afk_data = serde_json::Map::new();
    afk_data.insert("status".into(), "not-afk".into());
    client
        .heartbeat(
            &afk_bucket,
            &Event::new(Utc::now(), chrono::Duration::zero(), afk_data),
            10.0,
        )
        .expect("afk heartbeat");
    let activity = aw_app::api::desktop_activity_query(
        &client,
        &client.get_buckets().expect("buckets"),
        &serde_json::Value::Null,
        &info.hostname,
        start,
        end,
        true,
        false,
        vec![],
    )
    .expect("desktop activity query");
    assert!(
        activity.get("window").is_some(),
        "activity query returned {activity}"
    );

    let editor_bucket = format!("aw-watcher-editor_{}", info.hostname);
    client
        .create_bucket_simple(&editor_bucket, "app.editor.activity")
        .expect("create editor bucket");
    let mut editor_data = serde_json::Map::new();
    editor_data.insert("file".into(), "/repo/src/main.rs".into());
    editor_data.insert("project".into(), "/repo".into());
    editor_data.insert("language".into(), "rust".into());
    client
        .insert_events(
            &editor_bucket,
            vec![Event::new(
                Utc::now(),
                chrono::Duration::seconds(30),
                editor_data,
            )],
        )
        .expect("insert editor event");
    let editor = aw_app::api::editor_activity_query(
        &client,
        &client.get_buckets().expect("buckets"),
        &info.hostname,
        start,
        end,
    )
    .expect("editor query");
    assert_eq!(editor["duration"].as_f64(), Some(30.0));
    assert_eq!(editor["languages"].as_array().map(Vec::len), Some(1));
}

#[test]
fn embedded_server_lists_registered_custom_static_pages() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-custom-pages.db"));
    let base_url = spawn_embedded_with_options(options).expect("spawn embedded server");

    let response = reqwest::blocking::get(format!("{base_url}/pages/")).expect("pages response");
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        response.json::<Vec<String>>().expect("pages json"),
        Vec::<String>::new()
    );
}

#[test]
fn controlled_embedded_server_shutdown_stops_listening() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-controlled.db"));
    let server =
        aw_app::server::spawn_embedded_controlled(options).expect("spawn controlled server");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    server.shutdown().expect("shutdown controlled server");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[test]
fn embedded_server_preserves_core_activitywatch_contracts() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-contract.db"));
    let base_url = spawn_embedded_with_options(options).expect("spawn embedded server");
    let client = client_for(&base_url).expect("client");

    client
        .create_bucket_simple("contract", "test")
        .expect("create bucket");
    assert!(client.get_bucket("contract").is_ok());
    assert!(
        client
            .get_buckets()
            .expect("buckets")
            .contains_key("contract")
    );

    let start = Utc::now() - chrono::Duration::minutes(10);
    let mut data = serde_json::Map::new();
    data.insert("app".into(), "Code".into());
    let first = Event::new(start, chrono::Duration::zero(), data.clone());
    let second = Event::new(
        start + chrono::Duration::seconds(5),
        chrono::Duration::zero(),
        data,
    );
    client
        .heartbeat("contract", &first, 10.0)
        .expect("first heartbeat");
    client
        .heartbeat("contract", &second, 10.0)
        .expect("second heartbeat");
    let merged = client
        .get_events("contract", None, None, None)
        .expect("merged events");
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].duration.num_seconds(), 5);

    let mut other_data = serde_json::Map::new();
    other_data.insert("app".into(), "Terminal".into());
    client
        .insert_event(
            "contract",
            &Event::new(
                start + chrono::Duration::minutes(1),
                chrono::Duration::seconds(30),
                other_data,
            ),
        )
        .expect("insert event");
    assert_eq!(
        client
            .get_event_count("contract", None, None)
            .expect("count"),
        2
    );
    assert_eq!(
        client
            .get_events("contract", None, None, Some(1))
            .expect("limited events")
            .len(),
        1
    );
    let export = client.export_bucket("contract").expect("bucket export");
    assert!(export.buckets.contains_key("contract"));
    assert_eq!(
        export.buckets["contract"]
            .events
            .clone()
            .expect("exported events")
            .take_inner()
            .len(),
        2
    );
    let export_all = client.export_all().expect("global export");
    assert!(export_all.buckets.contains_key("contract"));

    let mut import_bucket = export.buckets["contract"].clone();
    import_bucket.id = "contract-import".to_string();
    client.import_bucket(&import_bucket).expect("import bucket");
    assert_eq!(
        client
            .get_event_count("contract-import", None, None)
            .expect("imported count"),
        2
    );
    // Re-importing the same export recognizes the same raw event identity instead
    // of appending duplicates.
    client
        .import_bucket(&import_bucket)
        .expect("idempotent reimport");
    assert_eq!(
        client
            .get_event_count("contract-import", None, None)
            .expect("reimported count"),
        2
    );

    client
        .set_setting("contract-test", &serde_json::json!({"enabled": true}))
        .expect("set setting");
    assert_eq!(
        client.get_setting("contract-test").expect("get setting"),
        serde_json::json!({"enabled": true})
    );

    let event_id = merged[0].id.expect("event id");
    assert!(
        client
            .get_event("contract", event_id)
            .expect("get event")
            .is_some()
    );
    client
        .delete_event("contract", event_id)
        .expect("delete event");
    assert!(
        client
            .get_event("contract", event_id)
            .expect("deleted event")
            .is_none()
    );
    client.delete_bucket("contract").expect("delete bucket");
    assert!(client.get_bucket("contract").is_err());
}

#[test]
fn fetch_core_selects_requested_activity_period() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-period.db"));
    let base_url = spawn_embedded_with_options(options).expect("spawn embedded server");
    let client = client_for(&base_url).expect("client");
    let info = client.get_info().expect("info");
    let bucket = format!("aw-watcher-window_{}", info.hostname);
    client
        .create_bucket_simple(&bucket, "currentwindow")
        .expect("create window bucket");
    let base = Utc::now() - chrono::Duration::days(3);
    let mut data = serde_json::Map::new();
    data.insert("app".into(), "Code".into());
    data.insert("title".into(), "period fixture".into());
    client
        .insert_events(
            &bucket,
            vec![
                Event::new(
                    base + chrono::Duration::hours(2),
                    chrono::Duration::minutes(5),
                    data.clone(),
                ),
                Event::new(
                    base + chrono::Duration::days(1) + chrono::Duration::minutes(1),
                    chrono::Duration::minutes(7),
                    data,
                ),
            ],
        )
        .expect("insert period events");

    let request = aw_app::model::CoreRequest {
        host: Some(info.hostname.clone()),
        start: base,
        end: base + chrono::Duration::days(1),
        period_length: None,
        period_date: None,
        filter_afk: false,
        include_audible: false,
        include_stopwatch: true,
        filter_category: None,
        filter_categories: vec![],
    };
    let core = aw_app::api::fetch_core(&base_url, &request).expect("fetch core");
    let events = core.window_events_for(&info.hostname);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].duration, chrono::Duration::minutes(5));
}

fn spawn_test_server(name: &str) -> (tempfile::TempDir, String) {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join(format!("{name}.db")));
    let base_url = spawn_embedded_with_options(options).expect("spawn embedded server");
    (tempdir, base_url)
}

fn create_bucket_for_host(
    client: &aw_client_rust::blocking::AwClient,
    id: &str,
    kind: &str,
    host: &str,
) {
    client
        .create_bucket(&Bucket {
            bid: None,
            id: id.into(),
            _type: kind.into(),
            client: "test".into(),
            hostname: host.into(),
            created: None,
            data: serde_json::Map::new(),
            metadata: BucketMetadata::default(),
            events: None,
            last_updated: None,
        })
        .unwrap_or_else(|err| panic!("create bucket {id}: {err}"));
}

fn data(pairs: &[(&str, serde_json::Value)]) -> serde_json::Map<String, serde_json::Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).into(), value.clone()))
        .collect()
}

fn core_request(
    host: Option<String>,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
) -> aw_app::model::CoreRequest {
    aw_app::model::CoreRequest {
        host,
        start,
        end,
        period_length: None,
        period_date: None,
        filter_afk: true,
        include_audible: false,
        include_stopwatch: true,
        filter_category: None,
        filter_categories: vec![],
    }
}

#[test]
fn embedded_desktop_query_uses_actual_synced_ids_and_unknown_fallbacks() {
    let (_tempdir, base_url) = spawn_test_server("synced-desktop");
    let client = client_for(&base_url).expect("client");
    let info = client.get_info().expect("info");
    let host = info.hostname;
    let start = Utc::now() - Duration::hours(2);
    let end = start + Duration::minutes(40);
    let window = format!("aw-watcher-window_{host}-synced-from-{host}");
    let afk = format!("aw-watcher-afk_{host}-synced-from-{host}");
    create_bucket_for_host(&client, &window, "currentwindow", &host);
    create_bucket_for_host(&client, &afk, "afkstatus", &host);
    create_bucket_for_host(
        &client,
        "aw-watcher-web-chrome",
        "web.tab.current",
        "unknown",
    );
    create_bucket_for_host(&client, "aw-watcher-vim", "app.editor.activity", "unknown");
    create_bucket_for_host(&client, "aw-stopwatch", "general.stopwatch", "unknown");

    client
        .insert_events(
            &window,
            vec![Event::new(
                start + Duration::minutes(10),
                Duration::minutes(10),
                data(&[
                    ("app", "Google Chrome".into()),
                    ("title", "GitHub - browser".into()),
                ]),
            )],
        )
        .expect("insert window");
    client
        .insert_events(
            &afk,
            vec![Event::new(
                start,
                Duration::minutes(35),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");
    client
        .insert_events(
            "aw-watcher-web-chrome",
            vec![Event::new(
                start + Duration::minutes(10),
                Duration::minutes(10),
                data(&[
                    ("url", "https://github.com/activitywatch".into()),
                    ("title", "GitHub - browser".into()),
                    ("audible", false.into()),
                ]),
            )],
        )
        .expect("insert browser");
    client
        .insert_events(
            "aw-watcher-vim",
            vec![Event::new(
                start + Duration::minutes(5),
                Duration::minutes(2),
                data(&[
                    ("file", "main.rs".into()),
                    ("project", "activitywatch".into()),
                    ("language", "rust".into()),
                ]),
            )],
        )
        .expect("insert editor");
    client
        .insert_events(
            "aw-stopwatch",
            vec![Event::new(
                start + Duration::minutes(12),
                Duration::seconds(90),
                data(&[("label", "manual work".into())]),
            )],
        )
        .expect("insert stopwatch");

    let core = aw_app::api::fetch_core(&base_url, &core_request(Some(host.clone()), start, end))
        .expect("fetch core");
    let activity = &core.activity_query;
    assert!(activity.is_object(), "activity query failed: {activity}");
    assert_eq!(activity["window"]["duration"].as_f64(), Some(600.0));
    assert_eq!(activity["browser"]["duration"].as_f64(), Some(600.0));
    assert_eq!(core.editor_query["duration"].as_f64(), Some(120.0));
    assert_eq!(
        activity["stopwatch"]["stopwatch_events"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

#[test]
fn embedded_android_and_ios_queries_follow_source_type_differences() {
    let (_tempdir, base_url) = spawn_test_server("mobile-source-types");
    let client = client_for(&base_url).expect("client");
    let start = Utc::now() - Duration::hours(2);
    let end = start + Duration::minutes(30);

    create_bucket_for_host(
        &client,
        "aw-watcher-android_phone",
        "currentwindow",
        "phone",
    );
    client
        .insert_events(
            "aw-watcher-android_phone",
            vec![Event::new(
                start + Duration::minutes(2),
                Duration::minutes(4),
                data(&[
                    ("app", "Firefox".into()),
                    ("classname", "org.mozilla.firefox".into()),
                    ("package", "org.mozilla.firefox".into()),
                ]),
            )],
        )
        .expect("insert android");

    create_bucket_for_host(&client, "aw-import-screentime_ios", "app", "iosphone");
    client
        .insert_events(
            "aw-import-screentime_ios",
            vec![Event::new(
                start + Duration::minutes(3),
                Duration::minutes(5),
                data(&[("app", "Safari".into()), ("title", "Safari".into())]),
            )],
        )
        .expect("insert ios");

    let settings = serde_json::json!({});
    let android = aw_app::api::android_activity_query(
        &client,
        &client.get_buckets().expect("buckets"),
        &settings,
        "phone",
        start,
        end,
        vec![],
    )
    .expect("android query");
    assert_eq!(android["window"]["duration"].as_f64(), Some(240.0));
    assert!(
        android["window"]["title_events"]
            .as_array()
            .is_some_and(|events| !events.is_empty()),
        "Android title merge must use classname/package keys: {android}"
    );

    let ios = aw_app::api::android_activity_query(
        &client,
        &client.get_buckets().expect("buckets"),
        &settings,
        "iosphone",
        start,
        end,
        vec![],
    )
    .expect("ios query");
    assert_eq!(ios["window"]["duration"].as_f64(), Some(300.0));
    assert!(
        ios["window"]["title_events"]
            .as_array()
            .is_some_and(|events| !events.is_empty()),
        "iOS title merge must use app/title keys: {ios}"
    );
}

#[test]
fn embedded_multidevice_union_uses_ordered_hosts_without_double_counting_overlap() {
    let (_tempdir, base_url) = spawn_test_server("multidevice-overlap");
    let client = client_for(&base_url).expect("client");
    let start = Utc::now() - Duration::hours(2);
    let end = start + Duration::minutes(25);
    create_bucket_for_host(&client, "aw-watcher-window_lap", "currentwindow", "lap");
    create_bucket_for_host(&client, "aw-watcher-afk_lap", "afkstatus", "lap");
    create_bucket_for_host(
        &client,
        "aw-watcher-android_phone",
        "currentwindow",
        "phone",
    );
    client
        .insert_events(
            "aw-watcher-window_lap",
            vec![Event::new(
                start + Duration::minutes(5),
                Duration::minutes(10),
                data(&[("app", "Code".into()), ("title", "main.rs".into())]),
            )],
        )
        .expect("insert window");
    client
        .insert_events(
            "aw-watcher-afk_lap",
            vec![Event::new(
                start,
                Duration::minutes(20),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");
    client
        .insert_events(
            "aw-watcher-android_phone",
            vec![Event::new(
                start + Duration::minutes(5),
                Duration::minutes(10),
                data(&[
                    ("app", "Phone App".into()),
                    ("classname", "phone.app".into()),
                    ("package", "phone.app".into()),
                ]),
            )],
        )
        .expect("insert android");

    let core = aw_app::api::fetch_core(&base_url, &core_request(Some("@all".into()), start, end))
        .expect("fetch multidevice core");
    assert_eq!(core.query_hosts, vec!["lap", "phone"]);
    let activity = &core.activity_query;
    assert!(activity.is_object(), "multidevice query failed: {activity}");
    assert_eq!(activity["window"]["duration"].as_f64(), Some(600.0));
    assert_eq!(
        activity["window"]["host_durations"]
            .as_array()
            .map(Vec::len),
        Some(2),
        "host_durations missing: {activity}"
    );
}

#[test]
fn embedded_active_history_covers_31_periods_around_selected_day() {
    let (_tempdir, base_url) = spawn_test_server("active-history");
    let client = client_for(&base_url).expect("client");
    let logical_today = aw_app::model::today_with_offset("04:00")
        .format("%Y-%m-%d")
        .to_string();
    let (day_start, day_end) = aw_app::model::local_period_range(Some(&logical_today), "day");
    create_bucket_for_host(&client, "aw-watcher-window_lap", "currentwindow", "lap");
    create_bucket_for_host(&client, "aw-watcher-afk_lap", "afkstatus", "lap");
    client
        .insert_events(
            "aw-watcher-window_lap",
            vec![Event::new(
                day_start + Duration::minutes(5),
                Duration::minutes(10),
                data(&[("app", "Code".into()), ("title", "main.rs".into())]),
            )],
        )
        .expect("insert window");
    client
        .insert_events(
            "aw-watcher-afk_lap",
            vec![Event::new(
                day_start,
                Duration::minutes(20),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");

    let mut request = core_request(Some("lap".into()), day_start, day_end);
    request.period_length = Some("day".into());
    request.period_date = Some(logical_today);
    let core = aw_app::api::fetch_core(&base_url, &request).expect("fetch core");
    assert_eq!(core.active_history.len(), 31);
    let selected = &core.active_history[15];
    assert_eq!(selected.start, day_start);
    assert_eq!(selected.end, day_end);
    assert_eq!(
        selected
            .events
            .iter()
            .map(|event| event.duration.num_seconds())
            .sum::<i64>(),
        20 * 60,
        "selected active history: {:?}",
        selected.events
    );
}

#[test]
fn embedded_timeline_afk_filter_query_clips_window_events() {
    let (_tempdir, base_url) = spawn_test_server("timeline-afk-filter");
    let client = client_for(&base_url).expect("client");
    let start = chrono::DateTime::parse_from_rfc3339("2026-12-10T10:00:00Z")
        .expect("time")
        .with_timezone(&Utc);
    let end = start + Duration::hours(1);
    create_bucket_for_host(&client, "aw-watcher-window_lap", "currentwindow", "lap");
    create_bucket_for_host(&client, "aw-watcher-afk_lap", "afkstatus", "lap");
    client
        .insert_events(
            "aw-watcher-window_lap",
            vec![Event::new(
                start,
                Duration::minutes(10),
                data(&[("app", "Code".into()), ("title", "main.rs".into())]),
            )],
        )
        .expect("insert window");
    client
        .insert_events(
            "aw-watcher-afk_lap",
            vec![Event::new(
                start + Duration::minutes(2),
                Duration::minutes(4),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");

    let statements = aw_app::canonical_queries::timeline_afk_filter_query(
        "aw-watcher-window_lap",
        "aw-watcher-afk_lap",
        None,
    );
    let result = client
        .query(&statements.join("\n"), vec![(start, end)])
        .expect("query");
    let events: Vec<Event> = serde_json::from_value(result[0].clone()).expect("events");
    assert_eq!(events.len(), 1, "events: {events:?}");
    assert_eq!(events[0].timestamp, start + Duration::minutes(2));
    assert_eq!(events[0].duration.num_seconds(), 4 * 60);
    assert_eq!(
        events[0].data.get("app").and_then(|v| v.as_str()),
        Some("Code")
    );
}

#[test]
fn embedded_category_timeline_query_uses_canonical_afk_filtering() {
    let (_tempdir, base_url) = spawn_test_server("category-timeline");
    let client = client_for(&base_url).expect("client");
    let start = chrono::DateTime::parse_from_rfc3339("2026-12-10T10:00:00Z")
        .expect("time")
        .with_timezone(&Utc);
    let end = start + Duration::hours(1);
    create_bucket_for_host(&client, "aw-watcher-window_lap", "currentwindow", "lap");
    create_bucket_for_host(&client, "aw-watcher-afk_lap", "afkstatus", "lap");
    client
        .insert_events(
            "aw-watcher-window_lap",
            vec![Event::new(
                start,
                Duration::minutes(10),
                data(&[("app", "Code".into()), ("title", "main.rs".into())]),
            )],
        )
        .expect("insert window");
    client
        .insert_events(
            "aw-watcher-afk_lap",
            vec![Event::new(
                start,
                Duration::minutes(5),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");

    let buckets = vec![
        aw_app::canonical_queries::TimelineQueryBucket::new(
            "aw-watcher-window_lap",
            "currentwindow",
            "lap",
        ),
        aw_app::canonical_queries::TimelineQueryBucket::new(
            "aw-watcher-afk_lap",
            "afkstatus",
            "lap",
        ),
    ];
    let visible = vec![buckets[0].clone()];
    let params = aw_app::canonical_queries::CategoryTimelineParams {
        categories: Some(vec![(
            vec!["Work".into()],
            serde_json::json!({"type": "regex", "regex": "Code"}),
        )]),
        filter_categories: Vec::new(),
        always_active_pattern: None,
    };
    let statements =
        aw_app::canonical_queries::category_timeline_query(&visible, &buckets, &params)
            .expect("timeline query");
    let result = client
        .query(&statements.join("\n"), vec![(start, end)])
        .expect("query");
    let events: Vec<Event> = serde_json::from_value(result[0].clone()).expect("events");
    assert_eq!(events.len(), 1, "events: {events:?}");
    assert_eq!(events[0].duration.num_seconds(), 5 * 60);
    assert_eq!(
        events[0].data.get("$category"),
        Some(&serde_json::json!(["Work"]))
    );
}

#[test]
fn embedded_category_timeline_query_gives_earlier_sources_overlap_priority() {
    let (_tempdir, base_url) = spawn_test_server("category-timeline-overlap");
    let client = client_for(&base_url).expect("client");
    let start = chrono::DateTime::parse_from_rfc3339("2026-12-10T10:00:00Z")
        .expect("time")
        .with_timezone(&Utc);
    let end = start + Duration::hours(1);
    create_bucket_for_host(&client, "aw-watcher-window_lap", "currentwindow", "lap");
    create_bucket_for_host(&client, "aw-import-screentime_phone", "app", "phone");
    client
        .insert_events(
            "aw-watcher-window_lap",
            vec![Event::new(
                start,
                Duration::minutes(10),
                data(&[("app", "Code".into()), ("title", "desktop".into())]),
            )],
        )
        .expect("insert desktop");
    client
        .insert_events(
            "aw-import-screentime_phone",
            vec![Event::new(
                start + Duration::minutes(5),
                Duration::minutes(10),
                data(&[
                    ("app", "com.example.mobile".into()),
                    ("title", "Mobile".into()),
                ]),
            )],
        )
        .expect("insert mobile");

    let desktop = aw_app::canonical_queries::TimelineQueryBucket::new(
        "aw-watcher-window_lap",
        "currentwindow",
        "lap",
    );
    let mobile = aw_app::canonical_queries::TimelineQueryBucket::new(
        "aw-import-screentime_phone",
        "app",
        "phone",
    );
    let all = vec![desktop.clone(), mobile.clone()];
    let visible = vec![desktop, mobile];
    let params = aw_app::canonical_queries::CategoryTimelineParams {
        categories: Some(vec![
            (
                vec!["Work".into()],
                serde_json::json!({"type": "regex", "regex": "Code"}),
            ),
            (
                vec!["Media".into()],
                serde_json::json!({"type": "regex", "regex": "Mobile|com.example.mobile"}),
            ),
        ]),
        filter_categories: Vec::new(),
        always_active_pattern: None,
    };
    let statements = aw_app::canonical_queries::category_timeline_query(&visible, &all, &params)
        .expect("timeline query");
    let result = client
        .query(&statements.join("\n"), vec![(start, end)])
        .expect("query");
    let events: Vec<Event> = serde_json::from_value(result[0].clone()).expect("events");
    let durations = events
        .iter()
        .map(|event| {
            (
                event.timestamp,
                event.duration.num_seconds(),
                event
                    .data
                    .get("$category")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        durations,
        vec![
            (start, 10 * 60, serde_json::json!(["Work"])),
            (
                start + Duration::minutes(10),
                5 * 60,
                serde_json::json!(["Media"])
            ),
        ],
        "events: {events:?}"
    );
}

#[test]
fn embedded_category_by_period_queries_hourly_canonical_categories() {
    let (_tempdir, base_url) = spawn_test_server("category-history");
    let client = client_for(&base_url).expect("client");
    let yesterday = (aw_app::model::today_with_offset("04:00") - Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let (day_start, day_end) = aw_app::model::local_period_range(Some(&yesterday), "day");
    create_bucket_for_host(&client, "aw-watcher-window_lap", "currentwindow", "lap");
    create_bucket_for_host(&client, "aw-watcher-afk_lap", "afkstatus", "lap");
    client
        .insert_events(
            "aw-watcher-window_lap",
            vec![Event::new(
                day_start + Duration::minutes(5),
                Duration::minutes(10),
                data(&[("app", "Code".into()), ("title", "main.rs".into())]),
            )],
        )
        .expect("insert window");
    client
        .insert_events(
            "aw-watcher-afk_lap",
            vec![Event::new(
                day_start,
                Duration::minutes(20),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");

    let mut request = core_request(Some("lap".into()), day_start, day_end);
    request.period_length = Some("day".into());
    request.period_date = Some(yesterday);
    let core = aw_app::api::fetch_core(&base_url, &request).expect("fetch core");
    assert_eq!(core.category_by_period.len(), 24);
    let event_start = day_start + Duration::minutes(5);
    let bucket = core
        .category_by_period
        .iter()
        .find(|period| period.start <= event_start && event_start < period.end)
        .expect("hour bucket");
    assert_eq!(
        bucket
            .events
            .iter()
            .map(|event| event.duration.num_seconds())
            .sum::<i64>(),
        10 * 60,
        "category bucket: {:?}",
        bucket.events
    );
    assert!(
        bucket
            .events
            .iter()
            .all(|event| event.data.contains_key("$category")),
        "canonical category missing: {:?}",
        bucket.events
    );
}

#[test]
fn embedded_multidevice_screentime_names_remap_bundle_ids() {
    let (_tempdir, base_url) = spawn_test_server("multidevice-screentime");
    let client = client_for(&base_url).expect("client");
    let start = Utc::now() - Duration::hours(2);
    let end = start + Duration::minutes(25);
    create_bucket_for_host(&client, "aw-watcher-window_lap", "currentwindow", "lap");
    create_bucket_for_host(&client, "aw-watcher-afk_lap", "afkstatus", "lap");
    create_bucket_for_host(&client, "aw-import-screentime_ios", "app", "ios");
    client
        .insert_events(
            "aw-watcher-window_lap",
            vec![Event::new(
                start + Duration::minutes(1),
                Duration::minutes(5),
                data(&[("app", "Code".into()), ("title", "main.rs".into())]),
            )],
        )
        .expect("insert window");
    client
        .insert_events(
            "aw-watcher-afk_lap",
            vec![Event::new(
                start,
                Duration::minutes(20),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");
    client
        .insert_events(
            "aw-import-screentime_ios",
            vec![Event::new(
                start + Duration::minutes(7),
                Duration::minutes(4),
                data(&[
                    ("app", "com.apple.MobileSMS".into()),
                    ("title", "Messages".into()),
                ]),
            )],
        )
        .expect("insert screentime");

    let core = aw_app::api::fetch_core(&base_url, &core_request(Some("@all".into()), start, end))
        .expect("fetch multidevice core");
    let app_events = core.activity_query["window"]["app_events"]
        .as_array()
        .expect("app events array");
    assert!(
        app_events.iter().any(|event| {
            event["data"]["app"] == "Messages"
                && event["data"]["classname"] == "com.apple.MobileSMS"
        }),
        "ScreenTime bundle id was not remapped: {}",
        core.activity_query
    );
}

#[test]
fn embedded_category_filter_includes_uncategorized_and_descendant_paths() {
    let (_tempdir, base_url) = spawn_test_server("category-filter");
    let client = client_for(&base_url).expect("client");
    let info = client.get_info().expect("info");
    let host = info.hostname;
    let start = Utc::now() - Duration::hours(2);
    let end = start + Duration::minutes(30);
    create_bucket_for_host(
        &client,
        &format!("aw-watcher-window_{host}"),
        "currentwindow",
        &host,
    );
    create_bucket_for_host(
        &client,
        &format!("aw-watcher-afk_{host}"),
        "afkstatus",
        &host,
    );
    client
        .insert_events(
            &format!("aw-watcher-window_{host}"),
            vec![
                Event::new(
                    start + Duration::minutes(1),
                    Duration::minutes(4),
                    data(&[("app", "RustApp".into()), ("title", "compiler".into())]),
                ),
                Event::new(
                    start + Duration::minutes(7),
                    Duration::minutes(3),
                    data(&[("app", "Other".into()), ("title", "misc".into())]),
                ),
            ],
        )
        .expect("insert windows");
    client
        .insert_events(
            &format!("aw-watcher-afk_{host}"),
            vec![Event::new(
                start,
                Duration::minutes(25),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk");
    client.set_setting("classes", &serde_json::json!([
        {"name":["Work","Programming"],"rule":{"type":"regex","regex":"RustApp","ignore_case":true}}
    ])).expect("set classes");

    let mut request = core_request(Some(host), start, end);
    request.filter_categories = vec![vec!["Work".into(), "Programming".into()]];
    let categorized = aw_app::api::fetch_core(&base_url, &request).expect("fetch categorized");
    assert_eq!(
        categorized.activity_query["window"]["duration"].as_f64(),
        Some(240.0)
    );

    request.filter_categories.clear();
    request.filter_category = Some("Work".into());
    let expanded = aw_app::api::fetch_core(&base_url, &request).expect("fetch expanded filter");
    assert_eq!(
        expanded.activity_query["window"]["duration"].as_f64(),
        Some(240.0)
    );

    request.filter_category = None;
    request.filter_categories = vec![vec!["Uncategorized".into()]];
    let uncategorized = aw_app::api::fetch_core(&base_url, &request).expect("fetch uncategorized");
    assert_eq!(
        uncategorized.activity_query["window"]["duration"].as_f64(),
        Some(180.0)
    );
}

#[test]
fn embedded_ai_summary_context_uses_canonical_query_results() {
    let (_tempdir, base_url) = spawn_test_server("ai-summary-context");
    let client = client_for(&base_url).expect("client");
    let host = client.get_info().expect("info").hostname;
    let start = Utc::now() - Duration::hours(2);
    let end = start + Duration::minutes(30);
    let window = format!("aw-watcher-window_{host}");
    let afk = format!("aw-watcher-afk_{host}");
    let browser = format!("aw-watcher-web-firefox_{host}");
    create_bucket_for_host(&client, &window, "currentwindow", &host);
    create_bucket_for_host(&client, &afk, "afkstatus", &host);
    create_bucket_for_host(&client, &browser, "web.tab.current", &host);
    client
        .insert_events(
            &window,
            vec![
                Event::new(
                    start + Duration::minutes(1),
                    Duration::minutes(4),
                    data(&[("app", "firefox".into()), ("title", "Example".into())]),
                ),
                Event::new(
                    start + Duration::minutes(7),
                    Duration::minutes(3),
                    data(&[("app", "Other".into()), ("title", "misc".into())]),
                ),
            ],
        )
        .expect("insert window events");
    client
        .insert_events(
            &afk,
            vec![Event::new(
                start,
                Duration::minutes(5),
                data(&[("status", "not-afk".into())]),
            )],
        )
        .expect("insert afk events");
    client
        .insert_events(
            &browser,
            vec![Event::new(
                start + Duration::minutes(1),
                Duration::minutes(2),
                data(&[
                    ("url", "https://example.com/path?q=1".into()),
                    ("title", "Example".into()),
                ]),
            )],
        )
        .expect("insert browser events");
    client
        .set_setting(
            "classes",
            &serde_json::json!([
                {"name":["Work","Programming"],"rule":{"type":"regex","regex":"firefox","ignore_case":true}}
            ]),
        )
        .expect("set classes");

    let core = aw_app::api::fetch_core(&base_url, &core_request(Some(host.clone()), start, end))
        .expect("fetch core");
    let output = aw_app::pages::ai_summary::build_context(&core, &base_url, &host, 1, false, false)
        .expect("build AI summary context");
    assert!(
        output.contains("Tracked: 7m — active after AFK filtering: 4m (57%)"),
        "{output}"
    );
    assert!(
        output.contains("  Work > Programming: 4m (100%)"),
        "{output}"
    );
    assert!(output.contains("  example.com: 2m (100%)"), "{output}");
    assert!(!output.contains("misc"), "{output}");
}

#[test]
fn embedded_all_time_starts_at_earliest_relevant_event() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-alltime.db"));
    let base_url = spawn_embedded_with_options(options).expect("spawn embedded server");
    let client = client_for(&base_url).expect("client");
    let info = client.get_info().expect("info");

    let window_bucket = format!("aw-watcher-window_{}", info.hostname);
    client
        .create_bucket_simple(&window_bucket, "currentwindow")
        .expect("create window bucket");
    let old_timestamp = Utc::now() - Duration::days(40);
    let mut data = serde_json::Map::new();
    data.insert("app".into(), "Code".into());
    data.insert("title".into(), "old activity".into());
    client
        .insert_events(
            &window_bucket,
            vec![Event::new(old_timestamp, Duration::minutes(5), data)],
        )
        .expect("insert old window event");

    let mut request = aw_app::model::CoreRequest::local_day();
    request.host = Some(info.hostname);
    request.period_length = Some("all".into());
    request.period_date = None;
    let core = aw_app::api::fetch_core(&base_url, &request).expect("fetch all-time core");
    assert!(core.day_start <= old_timestamp);
    assert!(
        core.day_end - core.day_start >= Duration::days(39),
        "all-time span was only {:?}",
        core.day_end - core.day_start
    );
}

#[test]
fn embedded_core_fetch_does_not_truncate_large_bucket_ranges() {
    let (_tempdir, base_url) = spawn_test_server("large-core-range");
    let client = client_for(&base_url).expect("client");
    let info = client.get_info().expect("info");
    let bucket = format!("aw-watcher-window_{}", info.hostname);
    create_bucket_for_host(&client, &bucket, "currentwindow", &info.hostname);
    let start = Utc::now() - Duration::hours(2);
    let mut row = serde_json::Map::new();
    row.insert("app".into(), "Code".into());
    row.insert("title".into(), "large range".into());
    let events = (0..5001)
        .map(|index| {
            Event::new(
                start + Duration::milliseconds(index),
                Duration::milliseconds(1),
                row.clone(),
            )
        })
        .collect::<Vec<_>>();
    client
        .insert_events(&bucket, events)
        .expect("insert large range");

    let mut request = core_request(
        Some(info.hostname),
        start - Duration::minutes(1),
        start + Duration::minutes(1),
    );
    request.end = start + Duration::seconds(10);
    let core = aw_app::api::fetch_core(&base_url, &request).expect("fetch core");
    assert_eq!(core.bucket_events(&bucket).len(), 5001);
}

#[test]
fn embedded_all_time_custom_bucket_events_cover_older_imported_data() {
    let (_tempdir, base_url) = spawn_test_server("alltime-custom-range");
    let client = client_for(&base_url).expect("client");
    let info = client.get_info().expect("info");
    let window = format!("aw-watcher-window_{}", info.hostname);
    create_bucket_for_host(&client, &window, "currentwindow", &info.hostname);
    create_bucket_for_host(
        &client,
        "imported-custom",
        "custom.imported",
        &info.hostname,
    );

    let recent = Utc::now() - Duration::hours(2);
    let old = Utc::now() - Duration::days(40);
    let mut row = serde_json::Map::new();
    row.insert("value".into(), "old imported row".into());
    client
        .insert_events(
            &window,
            vec![Event::new(recent, Duration::minutes(5), row.clone())],
        )
        .expect("insert recent window event");
    client
        .insert_events(
            "imported-custom",
            vec![Event::new(old, Duration::minutes(5), row)],
        )
        .expect("insert old custom event");

    let mut request = core_request(Some(info.hostname), recent, Utc::now());
    request.period_length = Some("all".into());
    request.period_date = None;
    let core = aw_app::api::fetch_core(&base_url, &request).expect("fetch all-time core");
    assert_eq!(core.bucket_events("imported-custom").len(), 1);
}

struct LogicalDayBoundaryEvents {
    window: String,
    inside: chrono::DateTime<Utc>,
    day_start: chrono::DateTime<Utc>,
    day_end: chrono::DateTime<Utc>,
}

fn seed_logical_day_boundary_events(
    client: &aw_client_rust::blocking::AwClient,
    host: &str,
) -> LogicalDayBoundaryEvents {
    let mut start_of_day = (chrono::Local::now() - Duration::hours(8))
        .format("%H:%M")
        .to_string();
    if start_of_day == "00:00" {
        start_of_day = "00:01".into();
    }
    client
        .set_setting("startOfDay", &serde_json::json!(start_of_day))
        .expect("set custom startOfDay");
    let logical_today = aw_app::model::today_with_offset(&start_of_day)
        .format("%Y-%m-%d")
        .to_string();
    let (day_start, day_end) = aw_app::model::local_period_range_with_settings(
        Some(&logical_today),
        "day",
        &start_of_day,
        "Monday",
    );
    let window = format!("aw-watcher-window_{host}");
    create_bucket_for_host(client, &window, "currentwindow", host);
    let outside = day_start - Duration::hours(2);
    let inside = day_start + Duration::minutes(5);
    let row = data(&[("app", "Code".into()), ("title", "main.rs".into())]);
    client
        .insert_events(
            &window,
            vec![
                Event::new(outside, Duration::minutes(62), row.clone()),
                Event::new(inside, Duration::minutes(62), row),
            ],
        )
        .expect("insert boundary window events");
    LogicalDayBoundaryEvents {
        window,
        inside,
        day_start,
        day_end,
    }
}

#[test]
fn embedded_day_activity_total_ignores_events_outside_logical_day() {
    let (_tempdir, base_url) = spawn_test_server("activity-logical-day-total");
    let client = client_for(&base_url).expect("client");
    let info = client.get_info().expect("info");
    assert_ne!(info.hostname, "oracle-host");
    seed_logical_day_boundary_events(&client, "oracle-host");

    let mut core = aw_app::api::fetch_core(&base_url, &aw_app::model::CoreRequest::local_day())
        .expect("fetch local-day core");
    assert!(
        core.activity_query.get("window").is_none(),
        "fixture host must exercise the raw-event fallback: {}",
        core.activity_query
    );
    core.settings["locale"] = serde_json::json!("en");

    let mut app = aw_app::AppState::new(base_url);
    app.route = aw_app::routes::Route::Activity {
        host: "oracle-host".into(),
        period_length: Some("day".into()),
        date: None,
        view_id: None,
        category: None,
    };
    app.core = aw_app::model::Load::Ready(core);
    let mut runtime = rune::Runtime::new(
        app,
        |s: &aw_app::AppState, cx: &mut rune::Cx<aw_app::AppState>| {
            aw_app::shell::shell(s, cx, aw_app::theme::theme(false))
        },
        (1400.0, 1000.0),
        rune::Env::new(true, 1.0),
    );
    runtime.frame(0.0);
    runtime.frame(0.016);
    let texts = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .collect::<Vec<_>>();
    assert!(
        texts.iter().any(|text| text.starts_with("Time active")),
        "Activity header missing: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "1h 2m 0s"),
        "Activity total should include only the event inside the logical day: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "2h 4m 0s"),
        "Activity total doubled outside-day history: {texts:?}"
    );
}

#[test]
fn embedded_local_day_core_fetch_is_bounded_to_logical_day() {
    let (_tempdir, base_url) = spawn_test_server("core-logical-day-range");
    let client = client_for(&base_url).expect("client");
    let fixture = seed_logical_day_boundary_events(&client, "oracle-host");

    let core = aw_app::api::fetch_core(&base_url, &aw_app::model::CoreRequest::local_day())
        .expect("fetch local-day core");
    let events = core.bucket_events(&fixture.window);
    assert_eq!(
        events.len(),
        1,
        "raw core cache leaked events outside the selected logical day: {events:?}"
    );
    assert_eq!(events[0].timestamp, fixture.inside);
    assert_eq!(core.day_start, fixture.day_start);
    assert_eq!(core.day_end, fixture.day_end);
}
