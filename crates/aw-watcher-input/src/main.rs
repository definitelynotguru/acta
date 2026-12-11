mod input;
mod logging;
mod platform;

use aw_client_rust::blocking::AwClient;
use aw_models::Event;
use chrono::{DateTime, Duration, Utc};
use clap::Parser;
use input::{InputAggregator, InputData, heartbeat_pulsetime};
use logging::Logger;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration as StdDuration, Instant};

const POLL_TIME: f64 = 5.0;
const BUCKET_TYPE: &str = "os.hid.input";

#[derive(Parser, Debug)]
#[command(about = "Track aggregated keyboard presses and mouse activity.")]
struct Args {
    #[arg(long, help = "Hostname of the aw-server to connect to")]
    host: Option<String>,
    #[arg(long, help = "Port of the aw-server to connect to")]
    port: Option<u16>,
    #[arg(long)]
    testing: bool,
}

fn connect(args: &Args) -> Result<(AwClient, f64), Box<dyn std::error::Error>> {
    // Match aw-client-python: host and port fall back independently to the
    // active aw-client.toml profile.
    let config = aw_client_rust::config::load_config(args.testing);
    let host = args
        .host
        .clone()
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| config.hostname.clone());
    let port = args.port.filter(|port| *port != 0).unwrap_or(config.port);
    let client = AwClient::new(&host, port, "aw-watcher-input")?;
    Ok((client, config.commit_interval))
}

/// Return a UTC clock with Python datetime's microsecond precision.
fn python_now() -> DateTime<Utc> {
    let now = Utc::now() + Duration::nanoseconds(500);
    now - Duration::nanoseconds((now.timestamp_subsec_nanos() % 1_000) as i64)
}

fn unix_seconds(now: DateTime<Utc>) -> f64 {
    now.timestamp() as f64 + f64::from(now.timestamp_subsec_nanos()) / 1_000_000_000.0
}

/// Compute the upstream wall-clock-aligned sleep:
/// `poll_time - datetime.now().timestamp() % poll_time`, clamped to [0, poll].
pub fn seconds_until_next_poll(now_seconds: f64, poll_time: f64) -> f64 {
    if poll_time <= 0.0 || !poll_time.is_finite() || !now_seconds.is_finite() {
        return 0.0;
    }
    // Python's % is Euclidean for a positive divisor, unlike Rust's `%`.
    let remainder = now_seconds.rem_euclid(poll_time);
    (poll_time - remainder).clamp(0.0, poll_time)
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
        sleep((total - elapsed).min(StdDuration::from_millis(10)));
    }
}

fn floor_to_milliseconds(timestamp: DateTime<Utc>) -> DateTime<Utc> {
    timestamp - Duration::nanoseconds((timestamp.timestamp_subsec_nanos() % 1_000_000) as i64)
}

/// Build the exact event boundary shape: timestamp at the previous poll,
/// duration until the current one, and aggregate-only data.
fn input_event(last_run: DateTime<Utc>, now: DateTime<Utc>, data: InputData) -> Event {
    Event::new(
        floor_to_milliseconds(last_run),
        now.signed_duration_since(last_run),
        data.to_json(),
    )
}

fn prepare_bucket(client: &AwClient, bucket_id: &str) -> Result<(), Box<dyn std::error::Error>> {
    // Unlike the AFK and window watchers, upstream aw-watcher-input explicitly
    // waits for the server, starts its queue, and creates this bucket as a
    // direct (non-queued) request before listening. Preserve that stricter
    // startup contract: bucket creation failure is fatal here rather than
    // being retried offline.
    client.wait_for_start()?;
    client.create_bucket_simple(bucket_id, BUCKET_TYPE)?;
    Ok(())
}

fn run(args: &Args, logger: &Logger) -> Result<(), Box<dyn std::error::Error>> {
    logger.info("Starting watcher...");
    let (client, commit_interval) = connect(args)?;
    let bucket_id = format!("aw-watcher-input_{}", client.hostname);

    prepare_bucket(&client, &bucket_id)?;

    let queue = client.request_queue(args.testing)?;
    queue.set_commit_interval(commit_interval);

    let aggregator = Arc::new(InputAggregator::new());
    let listener = platform::InputListener::start(Arc::clone(&aggregator));

    let mut now = python_now();
    loop {
        if platform::interrupted() {
            logger.info("aw-watcher-input stopped by keyboard interrupt");
            break;
        }
        if let Some(err) = listener.take_error() {
            logger.error(&format!("input listener stopped: {err}"));
        }

        let last_run = now;
        let sleep_seconds = seconds_until_next_poll(unix_seconds(python_now()), POLL_TIME);
        if interruptible_sleep(sleep_seconds) {
            logger.info("aw-watcher-input stopped by keyboard interrupt");
            break;
        }
        now = python_now();

        let data = aggregator.next_event();
        let event = input_event(last_run, now, data);
        let pulsetime = heartbeat_pulsetime(&data, POLL_TIME);
        if data.is_all_zero() {
            logger.info("No new input");
        } else {
            logger.info(&format!(
                "New input: presses={} clicks={} deltaX={} deltaY={} scrollX={} scrollY={}",
                data.presses, data.clicks, data.delta_x, data.delta_y, data.scroll_x, data.scroll_y
            ));
        }
        if let Err(err) = queue.heartbeat(&bucket_id, &event, pulsetime) {
            // RequestQueue retains the pending merged heartbeat if the queue
            // file write fails, so keep watching and retry on a later beat.
            logger.error(&format!("Failed to queue heartbeat, retrying later: {err}"));
        }
    }

    // Dropping the queue flushes merged heartbeats into the persistent offline
    // queue file; its worker retries delivery whenever the server is reachable.
    drop(queue);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    platform::install_interrupt_handler();
    let logger = Logger::new();
    run(&args, &logger)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn cli_accepts_exact_upstream_options() {
        let args = Args::try_parse_from([
            "aw-watcher-input",
            "--host",
            "127.0.0.1",
            "--port",
            "5666",
            "--testing",
        ])
        .unwrap();
        assert_eq!(args.host.as_deref(), Some("127.0.0.1"));
        assert_eq!(args.port, Some(5666));
        assert!(args.testing);
    }

    #[test]
    fn cli_has_no_watcher_specific_poll_or_timeout_override() {
        assert!(Args::try_parse_from(["aw-watcher-input", "--poll-time", "1"]).is_err());
        assert!(Args::try_parse_from(["aw-watcher-input", "--timeout", "1"]).is_err());
        assert!(Args::try_parse_from(["aw-watcher-input", "--verbose"]).is_err());
    }

    #[test]
    fn cadence_aligns_to_wall_clock_like_python() {
        assert_eq!(seconds_until_next_poll(101.0, 5.0), 4.0);
        assert_eq!(seconds_until_next_poll(105.0, 5.0), 5.0);
        assert_eq!(seconds_until_next_poll(-1.0, 5.0), 1.0);
    }

    #[test]
    fn cadence_is_clamped_for_nonfinite_or_weird_time() {
        assert_eq!(seconds_until_next_poll(f64::NAN, 5.0), 0.0);
        assert_eq!(seconds_until_next_poll(1.0, 0.0), 0.0);
        assert!(seconds_until_next_poll(1e100, 5.0) <= 5.0);
    }

    #[test]
    fn watcher_clock_is_microsecond_precision_like_python() {
        assert_eq!(python_now().timestamp_subsec_nanos() % 1_000, 0);
    }

    #[test]
    fn event_spans_previous_poll_to_current_poll() {
        let start =
            Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap() + Duration::nanoseconds(999);
        let end = start + Duration::seconds(5);
        let data = InputData {
            presses: 1,
            ..InputData::default()
        };
        let event = input_event(start, end, data);
        assert_eq!(event.timestamp.timestamp_subsec_nanos() % 1_000_000, 0);
        assert_eq!(event.duration, Duration::seconds(5));
        assert_eq!(event.data["presses"], serde_json::Value::from(1));
    }

    #[test]
    fn startup_waits_for_info_then_creates_bucket_directly() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let server_requests = Arc::clone(&requests);
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                let mut content_length = 0usize;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            content_length = value.trim().parse().unwrap();
                        }
                    }
                }
                let mut body = vec![0; content_length];
                reader.read_exact(&mut body).unwrap();
                server_requests
                    .lock()
                    .unwrap()
                    .push(request_line.trim().to_string());
                let (status, response_body) = if request_line.starts_with("GET ") {
                    (
                        "200 OK",
                        r#"{"hostname":"host","version":"v0.0.0","testing":true,"device_id":"device"}"#.to_string(),
                    )
                } else {
                    ("200 OK", String::new())
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                    response_body.len()
                );
                reader.get_mut().write_all(response.as_bytes()).unwrap();
            }
        });

        let client = AwClient::new("127.0.0.1", port, "aw-watcher-input").unwrap();
        prepare_bucket(&client, "aw-watcher-input_host").unwrap();
        server.join().unwrap();
        assert_eq!(
            *requests.lock().unwrap(),
            [
                "GET /api/0/info HTTP/1.1",
                "POST /api/0/buckets/aw-watcher-input_host HTTP/1.1"
            ]
        );
    }
}
