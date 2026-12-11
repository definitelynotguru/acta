#![forbid(unsafe_code)]

pub mod api;
pub mod fixtures;
pub mod model;
pub mod pages;
pub mod routes;
pub mod server;
pub mod shell;
pub mod theme;
pub mod visualizations;

use rune::{AppSpec, Cx, El, Latest, Tx};

use crate::model::{CoreData, Load};
use crate::routes::{Route, SettingsGroup};
use crate::theme::theme;

pub const REFRESH_SECONDS: f64 = 10.0;

pub struct AppState {
    pub server_url: String,
    pub route: Route,
    pub core: Load<CoreData>,
    pub core_loader: Latest<Result<CoreData, String>>,
    pub pages: pages::PageStates,
    pub next_refresh: f64,
    pub force_refresh: bool,
}

impl AppState {
    pub fn new(server_url: String) -> Self {
        Self {
            server_url,
            route: Route::Home,
            core: Load::Loading,
            core_loader: Latest::default(),
            pages: pages::PageStates::default(),
            next_refresh: f64::MAX,
            force_refresh: false,
        }
    }

    pub fn core_ready(&self) -> Option<&CoreData> {
        match &self.core {
            Load::Ready(core) => Some(core),
            _ => None,
        }
    }

    pub fn begin_refresh(&mut self, now: f64) {
        if self.core_loader.is_pending() {
            return;
        }
        self.force_refresh = false;
        self.next_refresh = now + REFRESH_SECONDS;
        let server_url = self.server_url.clone();
        self.core_loader.request(server_url, |server_url| {
            api::fetch_core(&server_url).map_err(|err| err.to_string())
        });
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new("http://127.0.0.1:5600".into())
    }
}

pub fn activity_route(host: &str) -> Route {
    Route::Activity {
        host: host.to_string(),
        period_length: Some("day".into()),
        date: None,
        view_id: None,
    }
}

pub fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.force_refresh {
        s.next_refresh = 0.0;
        changed = true;
    }
    if let Some(result) = s.core_loader.take() {
        s.core = match result {
            Ok(core) => Load::Ready(core),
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

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    shell::shell(s, cx, theme(false))
}

fn fixture_state(route: Route) -> impl Fn(&mut AppState) {
    move |s: &mut AppState| {
        s.core_loader.cancel();
        s.route = route.clone();
        s.core = Load::Ready(fixtures::core_fixture());
        s.next_refresh = f64::MAX;
    }
}

macro_rules! scene {
    ($name:ident, $route:expr) => {
        fn $name(s: &mut AppState) {
            fixture_state($route)(s)
        }
    };
}

scene!(scene_home, Route::Home);
scene!(scene_activity, activity_route("oracle-host"));
scene!(scene_buckets, Route::Buckets);
scene!(
    scene_bucket_detail,
    Route::Bucket {
        id: "aw-watcher-window_oracle-host".into(),
    }
);
scene!(scene_timeline, Route::Timeline);
scene!(scene_trends, Route::Trends { host: None });
scene!(scene_report, Route::Report);
scene!(scene_query, Route::Query);
scene!(scene_alerts, Route::Alerts);
scene!(scene_timespiral, Route::Timespiral);
scene!(
    scene_settings,
    Route::Settings {
        group: SettingsGroup::General,
    }
);
scene!(scene_category_builder, Route::CategoryBuilder);
scene!(scene_stopwatch, Route::Stopwatch);
scene!(scene_work_report, Route::WorkReport);
scene!(scene_billing, Route::Billing);
scene!(scene_ai_summary, Route::AISummary);
scene!(scene_search, Route::Search);
scene!(scene_graph, Route::Graph);
scene!(scene_dev, Route::Dev);

fn scene_loading(s: &mut AppState) {
    s.core_loader.cancel();
    s.route = Route::Home;
    s.core = Load::Loading;
}

fn scene_error(s: &mut AppState) {
    s.core_loader.cancel();
    s.route = Route::Home;
    s.core = Load::Error("connection refused".into());
}

pub fn spec() -> AppSpec<AppState> {
    AppSpec {
        scenes: &[
            ("loading", scene_loading),
            ("error", scene_error),
            ("home", scene_home),
            ("activity", scene_activity),
            ("buckets", scene_buckets),
            ("bucket-detail", scene_bucket_detail),
            ("timeline", scene_timeline),
            ("trends", scene_trends),
            ("report", scene_report),
            ("query", scene_query),
            ("alerts", scene_alerts),
            ("timespiral", scene_timespiral),
            ("settings", scene_settings),
            ("category-builder", scene_category_builder),
            ("stopwatch", scene_stopwatch),
            ("work-report", scene_work_report),
            ("billing", scene_billing),
            ("ai-summary", scene_ai_summary),
            ("search", scene_search),
            ("graph", scene_graph),
            ("dev", scene_dev),
        ],
        setup: Some(|s: &mut AppState, waker| s.core_loader.set_waker(waker)),
        poll: Some(poll),
        ..AppSpec::new("ActivityWatch", (1280.0, 900.0), AppState::default, view)
    }
}

pub fn free_port(host: &str) -> u16 {
    std::net::TcpListener::bind((host, 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .unwrap_or(5600)
}
