#![forbid(unsafe_code)]

use aw_client::Client;
use aw_core::{Event, Usage};
use aw_server::{ServerState, spawn_server};
use aw_store::Store;
use chrono::Utc;
use rune::tok::{self, Theme, radius, type_};
use rune::{
    App, AppSpec, Color, Cursor, Cx, El, Latest, ScrollSpec, Tx, col, el, hairline, row, spacer,
    text,
};
use std::sync::Arc;

const REFRESH_SECONDS: f64 = 10.0;

struct Args {
    server: Option<String>,
    listen: std::net::SocketAddr,
    rune_args: Vec<String>,
}

fn parse_args() -> Args {
    let mut server = None;
    let mut listen = "127.0.0.1:5600".parse().expect("default listen address");
    let mut rune_args = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = args.next(),
            "--listen" => {
                if let Some(value) = args.next() {
                    listen = value.parse().expect("invalid --listen address");
                }
            }
            _ => rune_args.push(arg),
        }
    }
    Args {
        server,
        listen,
        rune_args,
    }
}

#[derive(Clone, Debug)]
struct Snapshot {
    server_version: String,
    hostname: String,
    bucket_count: usize,
    event_count: usize,
    active_seconds: i64,
    afk_seconds: i64,
    usage: Vec<Usage>,
    latest_events: Vec<Event>,
}

#[derive(Clone, Debug)]
enum Load {
    Loading,
    Ready(Snapshot),
    Error(String),
}

struct State {
    server_url: String,
    load: Load,
    loader: Latest<Result<Snapshot, String>>,
    next_refresh: f64,
}

impl State {
    fn new(server_url: String) -> Self {
        Self {
            server_url,
            load: Load::Loading,
            loader: Latest::default(),
            next_refresh: f64::MAX,
        }
    }

    fn begin_refresh(&mut self, now: f64) {
        if self.loader.is_pending() {
            return;
        }
        self.next_refresh = now + REFRESH_SECONDS;
        let server_url = self.server_url.clone();
        self.loader.request(server_url, |server_url| {
            fetch_snapshot(&server_url).map_err(|err| err.to_string())
        });
    }
}

fn fetch_snapshot(server_url: &str) -> Result<Snapshot, aw_client::ClientError> {
    let client = Client::new(server_url);
    let info = client.info()?;
    let buckets = client.buckets()?;
    let local_now = chrono::Local::now();
    let start_of_day = local_now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .map(|start| start.with_timezone(&Utc));
    let mut window_events = Vec::new();
    let mut afk_events = Vec::new();

    for bucket in buckets.values() {
        match bucket.kind.as_str() {
            "currentwindow" => {
                window_events.extend(client.events(&bucket.id, start_of_day, None, None)?);
            }
            "afkstatus" => {
                afk_events.extend(client.events(&bucket.id, start_of_day, None, None)?);
            }
            _ => {}
        }
    }

    window_events.sort_by_key(|event| event.timestamp);
    afk_events.sort_by_key(|event| event.timestamp);
    let active_seconds = window_events
        .iter()
        .map(|event| event.duration.num_nanoseconds().unwrap_or(0))
        .sum::<i64>()
        / 1_000_000_000;
    let afk_seconds = afk_events
        .iter()
        .filter(|event| event.data_string("status") == Some("afk"))
        .map(|event| event.duration.num_nanoseconds().unwrap_or(0))
        .sum::<i64>()
        / 1_000_000_000;
    let usage = aw_core::sum_durations_by_key(&window_events, "app");
    let event_count = window_events.len() + afk_events.len();
    window_events.reverse();
    window_events.truncate(24);

    Ok(Snapshot {
        server_version: info.version,
        hostname: info.hostname,
        bucket_count: buckets.len(),
        event_count,
        active_seconds,
        afk_seconds,
        usage,
        latest_events: window_events,
    })
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(result) = s.loader.take() {
        s.load = match result {
            Ok(snapshot) => Load::Ready(snapshot),
            Err(message) => Load::Error(message),
        };
        tx.instant();
        changed = true;
    }
    if now >= s.next_refresh {
        s.begin_refresh(now);
        changed = true;
    }
    if changed {
        tx.wake_after(std::time::Duration::from_secs_f64(REFRESH_SECONDS));
    }
    changed
}

fn action_button(key: &'static str, label: &'static str, t: Theme, dark: bool) -> El {
    let accent = tok::accent(0, dark);
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(30.0)
        .px(12.0)
        .center()
        .radius(radius::SM)
        .fill(t.control_off)
        .hover_fill(t.hover)
        .press_fill(t.press)
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if dark { t.text } else { accent }),
        )
}

fn format_duration(seconds: i64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

fn stat_card(
    key: &'static str,
    label: &'static str,
    value: String,
    detail: String,
    t: Theme,
) -> El {
    col()
        .key(key)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .padding(16.0)
        .gap(5.0)
        .radius(radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(text(label).font(type_::SECTION).color(t.text_secondary))
        .child(text(value).font(type_::TITLE).color(t.text))
        .child(text(detail).font(type_::LABEL).color(t.text_secondary))
}

fn usage_row(index: usize, usage: &Usage, max_seconds: f64, t: Theme, dark: bool) -> El {
    let accent = tok::accent(index % 8, dark);
    let fraction = if max_seconds > 0.0 {
        (usage.seconds / max_seconds).clamp(0.015, 1.0) as f32
    } else {
        0.015
    };
    col()
        .key(format!("usage-{index}"))
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(
                    text(usage.key.clone())
                        .font(type_::BODY)
                        .color(t.text)
                        .shrink(),
                )
                .child(
                    text(format_duration(usage.seconds as i64))
                        .font(type_::MONO_CAPTION)
                        .color(t.text_secondary),
                ),
        )
        .child(
            row()
                .w_full()
                .h(5.0)
                .radius(2.5)
                .fill(t.control_off)
                .child(el().grow(fraction).h_full().radius(2.5).fill(accent))
                .child(el().grow((1.0 - fraction).max(0.001)).h_full()),
        )
}

fn event_row(index: usize, event: &Event, t: Theme) -> El {
    let app = event.data_string("app").unwrap_or("unknown");
    let title = event.data_string("title").unwrap_or("");
    col()
        .key(format!("event-{index}"))
        .w_full()
        .padding(8.0)
        .gap(2.0)
        .radius(radius::SM)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text(app).font(type_::LABEL).color(t.text).shrink())
                .child(
                    text(
                        event
                            .timestamp
                            .with_timezone(&chrono::Local)
                            .format("%H:%M")
                            .to_string(),
                    )
                    .font(type_::MONO_CAPTION)
                    .color(t.text_secondary),
                ),
        )
        .child(
            text(title)
                .font(type_::LABEL)
                .color(t.text_secondary)
                .shrink(),
        )
}

fn dashboard(snapshot: &Snapshot, t: Theme, dark: bool) -> El {
    let usage = snapshot.usage.iter().take(8).collect::<Vec<_>>();
    let max_seconds = usage.first().map(|usage| usage.seconds).unwrap_or(0.0);
    let mut usage_list = col()
        .key("usage-list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(12.0)
        .scroll(ScrollSpec::default());
    for (index, item) in usage.iter().enumerate() {
        usage_list = usage_list.child(usage_row(index, item, max_seconds, t, dark));
    }
    if usage.is_empty() {
        usage_list = usage_list.child(
            el().w_full().h_full().center().child(
                text("No application activity yet. Start aw-watcher-window.")
                    .font(type_::BODY)
                    .color(t.text_secondary),
            ),
        );
    }

    let mut event_list = col()
        .key("event-list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(1.0)
        .scroll(ScrollSpec::default());
    for (index, event) in snapshot.latest_events.iter().enumerate() {
        event_list = event_list.child(event_row(index, event, t));
    }
    if snapshot.latest_events.is_empty() {
        event_list = event_list.child(
            el().w_full().h_full().center().child(
                text("Recent windows will appear here.")
                    .font(type_::BODY)
                    .color(t.text_secondary),
            ),
        );
    }

    col()
        .key("dashboard")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(stat_card(
                    "stat-active",
                    "ACTIVE TODAY",
                    format_duration(snapshot.active_seconds),
                    "tracked window time".into(),
                    t,
                ))
                .child(stat_card(
                    "stat-afk",
                    "AWAY",
                    format_duration(snapshot.afk_seconds),
                    "idle or locked".into(),
                    t,
                ))
                .child(stat_card(
                    "stat-events",
                    "EVENTS",
                    snapshot.event_count.to_string(),
                    "stored today".into(),
                    t,
                ))
                .child(stat_card(
                    "stat-buckets",
                    "BUCKETS",
                    snapshot.bucket_count.to_string(),
                    format!("on {}", snapshot.hostname),
                    t,
                )),
        )
        .child(
            row()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .gap(14.0)
                .child(
                    col()
                        .key("top-apps")
                        .role("region")
                        .label("Top applications")
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .min_h(0.0)
                        .padding(18.0)
                        .gap(16.0)
                        .radius(radius::MD)
                        .fill(t.card)
                        .border(1.0, t.card_border)
                        .child(
                            row()
                                .w_full()
                                .justify_between()
                                .child(text("Top applications").font(type_::TITLE).color(t.text))
                                .child(text("today").font(type_::LABEL).color(t.text_secondary)),
                        )
                        .child(usage_list),
                )
                .child(
                    col()
                        .key("latest-events")
                        .role("region")
                        .label("Latest events")
                        .w(330.0)
                        .shrink()
                        .min_h(0.0)
                        .padding(18.0)
                        .gap(12.0)
                        .radius(radius::MD)
                        .fill(t.card)
                        .border(1.0, t.card_border)
                        .child(text("Latest windows").font(type_::TITLE).color(t.text))
                        .child(hairline(t.separator).w_full())
                        .child(event_list),
                ),
        )
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let status = match &s.load {
        Load::Loading => "Loading".to_string(),
        Load::Ready(snapshot) => format!("Connected · {}", snapshot.server_version),
        Load::Error(_) => "Connection error".into(),
    };
    let status_color = match &s.load {
        Load::Loading => tok::accent(4, dark),
        Load::Ready(_) => Color {
            r: 0.30,
            g: 0.75,
            b: 0.48,
            a: 1.0,
        },
        Load::Error(_) => Color {
            r: 0.92,
            g: 0.32,
            b: 0.28,
            a: 1.0,
        },
    };

    let body = match &s.load {
        Load::Loading => el().key("loading").w_full().grow(1.0).center().child(
            text("Loading ActivityWatch data…")
                .font(type_::BODY)
                .color(t.text_secondary),
        ),
        Load::Ready(snapshot) => dashboard(snapshot, t, dark),
        Load::Error(message) => col()
            .key("error")
            .w_full()
            .grow(1.0)
            .center()
            .gap(10.0)
            .child(
                text("Could not load the local server")
                    .font(type_::TITLE)
                    .color(t.text),
            )
            .child(
                text(message.clone())
                    .font(type_::BODY)
                    .color(t.text_secondary),
            ),
    };

    col()
        .key("root")
        .w_full()
        .h_full()
        .padding(22.0)
        .gap(18.0)
        .fill(t.bg)
        .child(
            row()
                .key("header")
                .w_full()
                .center_y()
                .gap(14.0)
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(Color {
                            r: 0.18,
                            g: 0.43,
                            b: 0.92,
                            a: 1.0,
                        })
                        .center()
                        .child(text("AW").font(type_::SECTION).color(Color::WHITE)),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(text("ActivityWatch Rune").font(type_::TITLE).color(t.text))
                        .child(
                            text("local-first time telemetry")
                                .font(type_::LABEL)
                                .color(t.text_secondary),
                        ),
                )
                .child(spacer())
                .child(el().size(7.0, 7.0).radius(3.5).fill(status_color))
                .child(text(status).font(type_::LABEL).color(t.text_secondary))
                .child(action_button("refresh", "Refresh", t, dark).on_press(
                    |s: &mut State, tx: &mut Tx| {
                        tx.instant();
                        s.loader.cancel();
                        s.next_refresh = 0.0;
                        s.load = Load::Loading;
                    },
                )),
        )
        .child(body)
}

fn scene_loading(s: &mut State) {
    s.loader.cancel();
    s.load = Load::Loading;
}

fn scene_error(s: &mut State) {
    s.loader.cancel();
    s.load = Load::Error("connection refused".into());
}

fn scene_loaded(s: &mut State) {
    s.loader.cancel();
    let now = Utc::now();
    let mut latest_events = Vec::new();
    for (index, (app, title)) in [
        ("Code", "activitywatch-rune - main.rs"),
        ("Safari", "ActivityWatch documentation"),
        ("Terminal", "cargo test --workspace"),
    ]
    .into_iter()
    .enumerate()
    {
        latest_events.push(Event::new(
            now - chrono::Duration::minutes((index * 9 + 4) as i64),
            chrono::Duration::minutes(7),
            aw_core::event_json(app, title),
        ));
    }
    s.load = Load::Ready(Snapshot {
        server_version: "v0.1.0-rune".into(),
        hostname: "demo-host".into(),
        bucket_count: 2,
        event_count: 147,
        active_seconds: 13_740,
        afk_seconds: 1_830,
        usage: vec![
            Usage {
                key: "Code".into(),
                seconds: 7_260.0,
                events: 34,
            },
            Usage {
                key: "Safari".into(),
                seconds: 3_180.0,
                events: 21,
            },
            Usage {
                key: "Terminal".into(),
                seconds: 2_040.0,
                events: 17,
            },
            Usage {
                key: "Slack".into(),
                seconds: 1_260.0,
                events: 12,
            },
        ],
        latest_events,
    });
}

fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: &[
            ("loading", scene_loading),
            ("error", scene_error),
            ("loaded", scene_loaded),
        ],
        setup: Some(|s: &mut State, waker| s.loader.set_waker(waker)),
        poll: Some(poll),
        ..AppSpec::new("ActivityWatch Rune", (1060.0, 720.0), State::default, view)
    }
}

fn default_database_path() -> std::path::PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("activitywatch-rune")
        .join("activitywatch.db")
}

fn main() {
    let Args {
        server,
        listen,
        rune_args,
    } = parse_args();
    let server_url = if let Some(server) = server {
        server
    } else {
        let path = default_database_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create datastore directory");
        }
        let store = Arc::new(Store::open(&path).expect("open datastore"));
        let address =
            spawn_server(ServerState::new(store, false), listen).expect("start embedded server");
        format!("http://{address}")
    };

    let app = App::new(spec()).args(rune_args);
    let handle = app.handle();
    app.init(move || State::new(server_url))
        .on_ready(move |_| {
            handle.update(|s, tx| {
                tx.instant();
                s.begin_refresh(0.0);
            });
        })
        .run();
}

impl Default for State {
    fn default() -> Self {
        Self::new("http://127.0.0.1:5600".into())
    }
}
