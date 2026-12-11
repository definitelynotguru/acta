use aw_app::api::{client_for, desktop_activity_query};
use aw_app::server::{EmbeddedServerOptions, spawn_embedded_controlled};
use aw_models::Event;
use chrono::Utc;

fn main() {
    let tempdir = tempfile::tempdir().unwrap();
    let port = aw_app::free_port("127.0.0.1");
    let mut options = EmbeddedServerOptions::new("testing", "127.0.0.1", port);
    options.database_path = Some(tempdir.path().join("aw-inspect.db"));
    let server = aw_app::server::spawn_embedded_controlled(options).unwrap();
    let client = client_for(&server.url).unwrap();
    let info = client.get_info().unwrap();
    let window_bucket = format!("aw-watcher-window_{}", info.hostname);
    let afk_bucket = format!("aw-watcher-afk_{}", info.hostname);
    client
        .create_bucket_simple(&window_bucket, "currentwindow")
        .unwrap();
    client
        .create_bucket_simple(&afk_bucket, "afkstatus")
        .unwrap();
    let start = Utc::now() - chrono::Duration::minutes(10);
    let mut wd = serde_json::Map::new();
    wd.insert("app".into(), "Code".into());
    wd.insert("title".into(), "GitHub - ActivityWatch".into());
    client
        .insert_events(
            &window_bucket,
            vec![Event::new(start, chrono::Duration::seconds(300), wd)],
        )
        .unwrap();
    let mut ad = serde_json::Map::new();
    ad.insert("status".into(), "not-afk".into());
    client
        .insert_events(
            &afk_bucket,
            vec![Event::new(start, chrono::Duration::seconds(600), ad)],
        )
        .unwrap();
    let result = desktop_activity_query(
        &client,
        &client.get_buckets().unwrap(),
        &serde_json::Value::Null,
        &info.hostname,
        start - chrono::Duration::minutes(1),
        Utc::now() + chrono::Duration::minutes(1),
        true,
        false,
        vec![],
    )
    .unwrap();
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
    let event_value = result["window"]["app_events"][0].clone();
    println!(
        "parsed-event={}",
        serde_json::from_value::<Event>(event_value).is_ok()
    );
    server.shutdown().unwrap();
}
