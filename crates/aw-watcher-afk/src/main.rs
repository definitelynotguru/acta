#![forbid(unsafe_code)]

use aw_client::Client;
use aw_core::{Bucket, Event};
use chrono::{Duration, Utc};
use clap::Parser;
use serde_json::{Map, Value};
use std::thread::sleep;
use user_idle::UserIdle;

#[derive(Parser, Debug)]
#[command(about = "ActivityWatch AFK watcher in Rust")]
struct Args {
    #[arg(long, default_value = "http://127.0.0.1:5600")]
    server: String,
    #[arg(long, default_value_t = 1.0)]
    poll_time: f64,
    #[arg(long, default_value_t = 180.0)]
    timeout: f64,
}

fn hostname_string() -> String {
    hostname::get()
        .ok()
        .and_then(|name| name.into_string().ok())
        .unwrap_or_else(|| "unknown".into())
}

fn pulsetime(poll_time: f64) -> f64 {
    (poll_time * 1.5).max(poll_time + 1.0)
}

fn status_event(afk: bool) -> Event {
    let mut data = Map::new();
    data.insert(
        "status".into(),
        Value::String(if afk { "afk" } else { "not-afk" }.into()),
    );
    Event::new(Utc::now(), Duration::zero(), data)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let host = hostname_string();
    let bucket_id = format!("aw-watcher-afk_{host}");
    let client = Client::new(args.server);
    client.create_bucket(&Bucket::new(
        &bucket_id,
        "afkstatus",
        "aw-watcher-afk",
        "!local",
    ))?;
    let pulse = pulsetime(args.poll_time);

    loop {
        let idle_seconds = UserIdle::get_time()
            .map(|idle| idle.as_seconds() as f64)
            .unwrap_or(0.0);
        let event = status_event(idle_seconds >= args.timeout);
        if let Err(err) = client.heartbeat(&bucket_id, &event, pulse) {
            eprintln!("heartbeat failed: {err}");
        }
        sleep(std::time::Duration::from_secs_f64(args.poll_time.max(0.1)));
    }
}
