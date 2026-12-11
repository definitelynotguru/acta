#![forbid(unsafe_code)]

use active_win_pos_rs::get_active_window;
use aw_client_rust::blocking::AwClient;
use aw_models::Event;
use chrono::{Duration, Utc};
use clap::Parser;
use regex::Regex;
use serde_json::{Map, Value};
use std::thread::sleep;

#[derive(Parser, Debug)]
#[command(about = "ActivityWatch active-window watcher in Rust")]
struct Args {
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    port: Option<u16>,
    #[arg(long)]
    testing: bool,
    #[arg(long)]
    verbose: bool,
    #[arg(long, default_value_t = 1.0)]
    poll_time: f64,
    #[arg(long)]
    exclude_title: bool,
    #[arg(long, value_delimiter = ' ')]
    exclude_titles: Vec<String>,
    #[arg(long, value_delimiter = ' ')]
    exclude_apps: Vec<String>,
}

fn compile_patterns(patterns: &[String]) -> Result<Vec<Regex>, regex::Error> {
    patterns
        .iter()
        .map(|pattern| Regex::new(&format!("(?i){pattern}")))
        .collect()
}

fn connect(args: &Args) -> Result<AwClient, Box<dyn std::error::Error>> {
    if args.host.is_none() && args.port.is_none() {
        return AwClient::from_config("aw-watcher-window", args.testing, None);
    }
    let host = args.host.as_deref().unwrap_or("127.0.0.1");
    let port = args.port.unwrap_or(if args.testing { 5666 } else { 5600 });
    AwClient::new(host, port, "aw-watcher-window")
}

fn pulsetime(poll_time: f64) -> f64 {
    (poll_time * 1.5).max(poll_time + 1.0)
}

fn event_data(app: String, title: String) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert("app".into(), Value::String(app));
    data.insert("title".into(), Value::String(title));
    data
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let client = connect(&args)?;
    let bucket_id = format!("aw-watcher-window_{}", client.hostname);
    let queue = client.request_queue(args.testing)?;
    queue.register_bucket(&bucket_id, "currentwindow");

    let exclude_titles = compile_patterns(&args.exclude_titles)?;
    let exclude_apps = compile_patterns(&args.exclude_apps)?;
    let pulse = pulsetime(args.poll_time);
    let mut chain_broken_by_exclusion = false;

    loop {
        let window = match get_active_window() {
            Ok(window) => Some((window.app_name, window.title)),
            Err(()) => None,
        };

        if let Some((app, mut title)) = window {
            if exclude_apps.iter().any(|pattern| pattern.is_match(&app)) {
                chain_broken_by_exclusion = true;
            } else {
                if args.exclude_title
                    || exclude_titles
                        .iter()
                        .any(|pattern| pattern.is_match(&title))
                {
                    title = "excluded".into();
                }
                let event = Event::new(Utc::now(), Duration::zero(), event_data(app, title));
                let heartbeat_pulsetime = if chain_broken_by_exclusion {
                    chain_broken_by_exclusion = false;
                    0.0
                } else {
                    pulse
                };
                if let Err(err) = queue.heartbeat(&bucket_id, &event, heartbeat_pulsetime) {
                    eprintln!("heartbeat queue write failed: {err}");
                }
            }
        }

        sleep(std::time::Duration::from_secs_f64(args.poll_time.max(0.1)));
    }
}
