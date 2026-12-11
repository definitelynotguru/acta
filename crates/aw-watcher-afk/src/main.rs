#![forbid(unsafe_code)]

use aw_client_rust::blocking::AwClient;
use aw_models::Event;
use chrono::{DateTime, Duration, Utc};
use clap::Parser;
use serde_json::{Map, Value};
use std::thread::sleep;
use user_idle::UserIdle;

#[derive(Parser, Debug)]
#[command(about = "ActivityWatch AFK watcher in Rust")]
struct Args {
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    port: Option<u16>,
    #[arg(long)]
    testing: bool,
    #[arg(long)]
    verbose: bool,
    #[arg(long)]
    poll_time: Option<f64>,
    #[arg(long)]
    timeout: Option<f64>,
}

fn connect(args: &Args) -> Result<AwClient, Box<dyn std::error::Error>> {
    if args.host.is_none() && args.port.is_none() {
        return AwClient::from_config("aw-watcher-afk", args.testing, None);
    }
    let host = args.host.as_deref().unwrap_or("127.0.0.1");
    let port = args.port.unwrap_or(if args.testing { 5666 } else { 5600 });
    AwClient::new(host, port, "aw-watcher-afk")
}

fn status_event(afk: bool, timestamp: DateTime<Utc>, duration: Duration) -> Event {
    let mut data = Map::new();
    data.insert(
        "status".into(),
        Value::String(if afk { "afk" } else { "not-afk" }.into()),
    );
    Event::new(timestamp, duration, data)
}

fn seconds_since_last_input() -> f64 {
    UserIdle::get_time()
        .map(|idle| idle.as_seconds() as f64)
        .unwrap_or(0.0)
}

fn is_screen_locked() -> bool {
    false
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let poll_time = args
        .poll_time
        .unwrap_or(if args.testing { 1.0 } else { 5.0 });
    let timeout = args
        .timeout
        .unwrap_or(if args.testing { 20.0 } else { 180.0 });
    assert!(timeout >= poll_time, "timeout must be >= poll_time");

    let client = connect(&args)?;
    let bucket_id = format!("aw-watcher-afk_{}", client.hostname);
    let queue = client.request_queue(args.testing)?;
    queue.register_bucket(&bucket_id, "afkstatus");
    let pulsetime = timeout + poll_time;
    let millisecond = Duration::milliseconds(1);

    let mut afk = false;
    let mut afk_start: Option<DateTime<Utc>> = None;
    let mut not_afk_start: Option<DateTime<Utc>> = None;

    loop {
        let now = Utc::now();
        let seconds_since_input = seconds_since_last_input();
        let locked = is_screen_locked();
        let mut last_input = now - Duration::milliseconds((seconds_since_input * 1000.0) as i64);
        if let Some(start) = not_afk_start {
            if last_input < start {
                last_input = start;
            }
        }

        if afk && !locked && seconds_since_input < timeout {
            let afk_end = if afk_start.is_some_and(|start| last_input <= start) {
                now
            } else {
                last_input
            };
            afk_start = None;
            not_afk_start = Some(afk_end);
            queue.heartbeat(
                &bucket_id,
                &status_event(true, afk_end, Duration::zero()),
                pulsetime,
            )?;
            queue.heartbeat(
                &bucket_id,
                &status_event(false, afk_end + millisecond, Duration::zero()),
                pulsetime,
            )?;
            afk = false;
        } else if !afk && (seconds_since_input >= timeout || locked) {
            let lock_triggered = locked && seconds_since_input < timeout;
            let start = if lock_triggered { now } else { last_input };
            afk_start = Some(start);
            not_afk_start = None;
            let afk_duration = if lock_triggered {
                0.0
            } else {
                now.signed_duration_since(start).num_milliseconds() as f64 / 1000.0
            };
            queue.heartbeat(
                &bucket_id,
                &status_event(false, start, Duration::zero()),
                pulsetime,
            )?;
            queue.heartbeat(
                &bucket_id,
                &status_event(
                    true,
                    start + millisecond,
                    Duration::milliseconds((afk_duration * 1000.0) as i64),
                ),
                pulsetime,
            )?;
            afk = true;
        } else if afk {
            let start = afk_start.unwrap_or(last_input);
            let duration = now.signed_duration_since(start);
            queue.heartbeat(
                &bucket_id,
                &status_event(true, start + millisecond, duration),
                pulsetime,
            )?;
        } else {
            let mut timestamp = last_input;
            if let Some(start) = not_afk_start {
                if timestamp < start + millisecond {
                    timestamp = start + millisecond;
                }
            }
            queue.heartbeat(
                &bucket_id,
                &status_event(false, timestamp, Duration::zero()),
                pulsetime,
            )?;
        }

        sleep(std::time::Duration::from_secs_f64(poll_time.max(0.1)));
    }
}
