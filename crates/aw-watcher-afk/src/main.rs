mod logging;
mod platform;
mod settings;
mod state;
mod unix_input;

use aw_client_rust::blocking::AwClient;
use aw_models::Event;
use chrono::{DateTime, Duration, Utc};
use clap::Parser;
use logging::Logger;
use serde_json::{Map, Value};
use settings::Settings;
use state::AfkStateMachine;
use std::thread::sleep;
use std::time::{Duration as StdDuration, Instant};

#[derive(Parser, Debug)]
#[command(about = "A watcher for keyboard and mouse input to detect AFK state.")]
struct Args {
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    port: Option<u16>,
    #[arg(long, help = "run in testing mode")]
    testing: bool,
    #[arg(long, help = "run with verbose logging")]
    verbose: bool,
    #[arg(long)]
    timeout: Option<f64>,
    #[arg(long)]
    poll_time: Option<f64>,
}

fn connect(args: &Args) -> Result<(AwClient, f64), Box<dyn std::error::Error>> {
    // As in the Python client, a missing host or port falls back to that value
    // from aw-client.toml independently; specifying one does not discard the
    // configured default for the other.
    let config = aw_client_rust::config::load_config(args.testing);
    let host = args
        .host
        .clone()
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| config.hostname.clone());
    let port = args.port.filter(|port| *port != 0).unwrap_or(config.port);
    let client = AwClient::new(&host, port, "aw-watcher-afk")?;
    Ok((client, config.commit_interval))
}

fn status_event(afk: bool, timestamp: DateTime<Utc>, duration: Duration) -> Event {
    let mut data = Map::new();
    data.insert(
        "status".into(),
        Value::String(if afk { "afk" } else { "not-afk" }.into()),
    );
    // aw-core's Event constructor floors timestamps to millisecond precision
    // for database compatibility. Keep sub-millisecond precision inside the
    // transition machine, but apply the same conversion at the event boundary.
    let timestamp =
        timestamp - Duration::nanoseconds((timestamp.timestamp_subsec_nanos() % 1_000_000) as i64);
    Event::new(timestamp, duration, data)
}

fn interruptible_sleep(seconds: f64) -> bool {
    if seconds <= 0.0 {
        return platform::interrupted();
    }
    let total = StdDuration::from_secs_f64(seconds);
    let start = Instant::now();
    loop {
        if platform::interrupted() {
            return true;
        }
        let elapsed = start.elapsed();
        if elapsed >= total {
            return false;
        }
        let remaining = total - elapsed;
        sleep(remaining.min(StdDuration::from_millis(10)));
    }
}

fn python_bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

fn python_now() -> DateTime<Utc> {
    // Python datetimes are microsecond-precision. Quantize Rust's nanosecond
    // clock so timestamps serialized to the server have the same shape as the
    // upstream watcher (for example `.368800Z`, never `.368800375Z`).
    let now = Utc::now() + Duration::nanoseconds(500);
    now - Duration::nanoseconds((now.timestamp_subsec_nanos() % 1_000) as i64)
}

fn run(args: &Args, settings: Settings, logger: &Logger) -> Result<(), Box<dyn std::error::Error>> {
    // Store the initial parent PID before entering the watch loop for orphan
    // detection, as AFKWatcher.__init__ does upstream.
    let initial_ppid = platform::parent_pid();
    let (client, commit_interval) = connect(args)?;
    let bucket_id = format!("aw-watcher-afk_{}", client.hostname);
    let queue = client.request_queue(args.testing)?;
    queue.set_commit_interval(commit_interval);

    logger.info_at_line("aw-watcher-afk started", 66);
    // Register before connecting: the queue creates the bucket and retries
    // delivery even if the server is still starting.
    queue.register_bucket(&bucket_id, "afkstatus");

    let pulsetime = settings.timeout + settings.poll_time;
    let mut machine = AfkStateMachine::new(settings.timeout);

    loop {
        if platform::interrupted() {
            logger.info_at_line("aw-watcher-afk stopped by keyboard interrupt", 189);
            break;
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let ppid = platform::parent_pid();
            if ppid != initial_ppid {
                logger.info_at_line(
                    &format!(
                        "afkwatcher stopped because parent process died (ppid changed from {initial_ppid} to {ppid})"
                    ),
                    88,
                );
                break;
            }
        }

        let now = python_now();
        let seconds_since_input = match platform::seconds_since_last_input() {
            Ok(seconds) => seconds,
            Err(err) => {
                if cfg!(target_os = "windows") {
                    logger.error_at_line(
                        &format!(
                            "seconds_since_last_input() failed; retrying without changing AFK state: {err}"
                        ),
                        100,
                    );
                    if interruptible_sleep(settings.poll_time) {
                        logger.info_at_line("aw-watcher-afk stopped by keyboard interrupt", 189);
                        break;
                    }
                    continue;
                }
                return Err(err.into());
            }
        };
        let locked = platform::is_screen_locked();
        logger.debug_at_line(
            &format!("Seconds since last input: {seconds_since_input}"),
            114,
        );
        logger.debug_at_line(&format!("Screen locked: {}", python_bool(locked)), 115);

        let was_afk = machine.is_afk();
        let pings = machine.observe(now, seconds_since_input, locked);
        if was_afk && !machine.is_afk() {
            logger.info_at_line("No longer AFK", 122);
        } else if !was_afk && machine.is_afk() {
            logger.info_at_line(
                &format!("Became AFK{}", if locked { " (screen locked)" } else { "" }),
                142,
            );
        }

        for ping in pings {
            let event = status_event(ping.afk, ping.timestamp, ping.duration);
            if let Err(err) = queue.heartbeat(&bucket_id, &event, pulsetime) {
                // The Rust queue keeps the pending merged heartbeat when a file
                // write fails, so the next heartbeat retries it. Match the
                // Python watcher by recording the failure rather than stopping.
                logger.warning(&format!("Failed to queue heartbeat, retrying later: {err}"));
            }
        }

        if interruptible_sleep(settings.poll_time) {
            logger.info_at_line("aw-watcher-afk stopped by keyboard interrupt", 189);
            break;
        }
    }

    // Dropping the queue flushes merged heartbeats to the persistent queue file.
    drop(queue);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    platform::install_interrupt_handler();

    // parse_args in upstream reads the watcher config before logging is set up.
    let config = settings::load_or_create_config(args.testing)?;
    let logger = Logger::new(args.verbose, args.testing);
    let settings = Settings::with_overrides(config, args.timeout, args.poll_time);

    run(&args, settings, &logger)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_accepts_upstream_long_options() {
        let args = Args::try_parse_from([
            "aw-watcher-afk",
            "--host",
            "127.0.0.1",
            "--port",
            "5666",
            "--testing",
            "--verbose",
            "--timeout",
            "20.5",
            "--poll-time",
            "1.5",
        ])
        .unwrap();
        assert_eq!(args.host.as_deref(), Some("127.0.0.1"));
        assert_eq!(args.port, Some(5666));
        assert!(args.testing);
        assert!(args.verbose);
        assert_eq!(args.timeout, Some(20.5));
        assert_eq!(args.poll_time, Some(1.5));
    }

    #[test]
    fn afk_event_data_matches_upstream_shape() {
        let afk = status_event(true, Utc::now(), Duration::zero());
        let not_afk = status_event(false, Utc::now(), Duration::zero());
        assert_eq!(
            afk.data.get("status"),
            Some(&Value::String("afk".to_string()))
        );
        assert_eq!(
            not_afk.data.get("status"),
            Some(&Value::String("not-afk".to_string()))
        );
    }

    #[test]
    fn watcher_clock_is_microsecond_precision_like_python() {
        assert_eq!(python_now().timestamp_subsec_nanos() % 1_000, 0);
    }

    #[test]
    fn event_timestamps_are_floored_to_milliseconds_like_aw_core() {
        let timestamp = python_now() + Duration::nanoseconds(999);
        let event = status_event(false, timestamp, Duration::zero());
        assert_eq!(event.timestamp.timestamp_subsec_nanos() % 1_000_000, 0);
        assert!(event.timestamp <= timestamp);
    }

    #[test]
    fn offline_queue_persists_registered_afk_heartbeat() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let client = AwClient::new("127.0.0.1", port, "aw-watcher-afk").unwrap();
        let directory =
            std::env::temp_dir().join(format!("aw-watcher-afk-test-{}-{port}", std::process::id()));
        let queue_path = directory.join("queue.jsonl");
        let bucket_id = format!("aw-watcher-afk_{}", client.hostname);
        let event = status_event(false, python_now(), Duration::zero());

        {
            let queue = client.request_queue_at(queue_path.clone()).unwrap();
            queue.register_bucket(&bucket_id, "afkstatus");
            queue.heartbeat(&bucket_id, &event, 185.0).unwrap();
            // Dropping flushes the pending pre-merged heartbeat to the durable
            // file even though no server is listening on this isolated port.
        }
        let raw = std::fs::read_to_string(&queue_path).unwrap();
        assert!(raw.contains("\"bucket_type\":\"afkstatus\""));
        assert!(raw.contains("\"status\":\"not-afk\""));

        {
            let reopened = client.request_queue_at(queue_path.clone()).unwrap();
            assert_eq!(reopened.len(), 1);
        }
        let _ = std::fs::remove_dir_all(directory);
    }
}
