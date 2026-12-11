#![forbid(unsafe_code)]

use aw_app::api::client_for;
use aw_app::server::{EmbeddedServerOptions, spawn_embedded_controlled};
use aw_models::Event;
use chrono::Utc;

#[test]
#[ignore = "performance smoke is run explicitly"]
fn embedded_server_performance_smoke() {
    let started = std::time::Instant::now();
    let tempdir = tempfile::tempdir().expect("tempdir");
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-perf.db"));
    let server = aw_app::server::spawn_embedded_controlled(options).expect("spawn server");
    let startup_ms = started.elapsed().as_secs_f64() * 1000.0;
    let client = client_for(&server.url).expect("client");
    let info = client.get_info().expect("info");
    let window_bucket = format!("aw-watcher-window_{}", info.hostname);
    let afk_bucket = format!("aw-watcher-afk_{}", info.hostname);
    client
        .create_bucket_simple(&window_bucket, "currentwindow")
        .expect("create window bucket");
    client
        .create_bucket_simple(&afk_bucket, "afkstatus")
        .expect("create afk bucket");

    let base = Utc::now() - chrono::Duration::hours(12);
    let insert_started = std::time::Instant::now();
    let events = (0..1000)
        .map(|index| {
            let mut data = serde_json::Map::new();
            data.insert("app".into(), format!("App{}", index % 12).into());
            data.insert("title".into(), format!("Document {}", index % 40).into());
            Event::new(
                base + chrono::Duration::seconds(index * 30),
                chrono::Duration::seconds(25),
                data,
            )
        })
        .collect::<Vec<_>>();
    client
        .insert_events(&window_bucket, events)
        .expect("insert window events");
    let mut afk_data = serde_json::Map::new();
    afk_data.insert("status".into(), "not-afk".into());
    client
        .insert_events(
            &afk_bucket,
            vec![Event::new(base, chrono::Duration::hours(12), afk_data)],
        )
        .expect("insert afk events");
    let insert_ms = insert_started.elapsed().as_secs_f64() * 1000.0;

    let query_started = std::time::Instant::now();
    let mut duration = 0.0;
    for _ in 0..20 {
        let result = aw_app::api::desktop_activity_query(
            &client,
            &client.get_buckets().expect("buckets"),
            &serde_json::Value::Null,
            &info.hostname,
            base,
            base + chrono::Duration::hours(8),
            true,
            false,
            vec![],
        )
        .expect("canonical query");
        duration = result["window"]["duration"].as_f64().unwrap_or(0.0);
    }
    let query_ms = query_started.elapsed().as_secs_f64() * 1000.0 / 20.0;
    assert!(duration > 0.0);

    let shutdown_started = std::time::Instant::now();
    server.shutdown().expect("shutdown");
    let shutdown_ms = shutdown_started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "startup_ms={startup_ms:.1} insert_1000_ms={insert_ms:.1} canonical_query_mean_ms={query_ms:.1} shutdown_ms={shutdown_ms:.1}"
    );
}
