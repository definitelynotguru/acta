#![forbid(unsafe_code)]

use active_win_pos_rs::get_active_window;
use aw_client::Client;
use aw_core::{Bucket, Event, event_json};
use chrono::{Duration, Utc};
use clap::Parser;
use std::thread::sleep;

#[derive(Parser, Debug)]
#[command(about = "ActivityWatch active-window watcher in Rust")]
struct Args {
    #[arg(long, default_value = "http://127.0.0.1:5600")]
    server: String,
    #[arg(long, default_value_t = 1.0)]
    poll_time: f64,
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let host = hostname_string();
    let bucket_id = format!("aw-watcher-window_{host}");
    let client = Client::new(args.server);
    client.create_bucket(&Bucket::new(
        &bucket_id,
        "currentwindow",
        "aw-watcher-window",
        "!local",
    ))?;
    let pulse = pulsetime(args.poll_time);

    loop {
        let event = match get_active_window() {
            Ok(window) => Event::new(
                Utc::now(),
                Duration::zero(),
                event_json(&window.app_name, &window.title),
            ),
            Err(()) => Event::new(
                Utc::now(),
                Duration::zero(),
                event_json("unknown", "unknown"),
            ),
        };
        if let Err(err) = client.heartbeat(&bucket_id, &event, pulse) {
            eprintln!("heartbeat failed: {err}");
        }
        sleep(std::time::Duration::from_secs_f64(args.poll_time.max(0.1)));
    }
}
