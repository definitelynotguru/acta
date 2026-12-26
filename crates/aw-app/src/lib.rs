#![deny(unsafe_code)]

pub mod api;
pub mod app_config;
pub mod app_profile;
pub mod autostart;
pub mod canonical_queries;
mod clock;
mod collation;
pub mod fixtures;
pub mod i18n;
mod json_order;
pub mod lifecycle;
pub mod model;
pub mod module_alert;
mod number_input;
pub mod pages;
pub mod privacy;
mod process;
pub mod routes;
pub mod server;
pub mod shell;
pub mod shell_logging;
pub mod shell_notifications;
pub mod sync_integration;
pub mod theme;
pub mod ui;
pub mod updater;
pub mod updater_install;
pub mod updater_runtime;
pub mod updater_ui;
pub mod visualizations;

use rune::{AppSpec, Cx, Direction, El, Latest, Tx, WindowHandle};

use crate::model::{CoreData, CoreRequest, Load, local_period_range};
use crate::module_alert::ModuleAlertStatus;
use crate::routes::{Route, SettingsGroup};
use crate::theme::theme;

pub const REFRESH_SECONDS: f64 = 10.0;

static NEWSREADER_400: &[u8] = include_bytes!("../assets/fonts/newsreader-400.woff2");
static NEWSREADER_500: &[u8] = include_bytes!("../assets/fonts/newsreader-500.woff2");
static NEWSREADER_400_ITALIC: &[u8] = include_bytes!("../assets/fonts/newsreader-400-italic.woff2");
static PLEX_SANS_400: &[u8] = include_bytes!("../assets/fonts/ibm-plex-sans-400.woff2");
static PLEX_SANS_500: &[u8] = include_bytes!("../assets/fonts/ibm-plex-sans-500.woff2");
static PLEX_SANS_600: &[u8] = include_bytes!("../assets/fonts/ibm-plex-sans-600.woff2");
static APP_FONTS: &[&[u8]] = &[
    NEWSREADER_400,
    NEWSREADER_500,
    NEWSREADER_400_ITALIC,
    PLEX_SANS_400,
    PLEX_SANS_500,
    PLEX_SANS_600,
];

pub struct AppState {
    pub server_url: String,
    pub route: Route,
    pub core: Load<CoreData>,
    pub core_loader: Latest<Result<CoreData, String>>,
    pub pages: pages::PageStates,
    pub next_refresh: f64,
    pub force_refresh: bool,
    /// Explicit user-triggered Activity refresh. This is intentionally narrower
    /// than `force_refresh`, which data mutations also use; upstream only
    /// re-runs the expensive All-time earliest-event scan on the former.
    pub force_earliest_refresh: bool,
    pub open_nav_menu: Option<String>,
    pub nav_drawer_open: bool,
    pub module_alerts: std::collections::BTreeMap<String, ModuleAlertStatus>,
    pub module_alert_window: Option<WindowHandle>,
    pub embedded_server: Option<server::EmbeddedServer>,
    /// Whole-second clock slot used to wake visible time-of-day/running-time
    /// controls without repainting every frame on every route.
    pub visible_clock_slot: i64,
    /// Whether the startup landing-page redirect has been considered. This is
    /// deliberately one-shot so later manual navigation back to Home is not
    /// overridden by a saved preference.
    pub landing_applied: bool,
    pub popup_menu_request: Option<rune::PopupMenuRequest>,
    pub updater: updater_ui::UpdaterState,
}

pub fn set_popup_menu_request(s: &mut AppState, request: rune::PopupMenuRequest, _tx: &mut Tx) {
    s.popup_menu_request = Some(request);
}

pub(crate) fn category_navigation_guard_needed(from: &Route, to: &Route, dirty: bool) -> bool {
    dirty && from != to && matches!(from, Route::Settings { .. } | Route::CategoryBuilder)
}

#[cfg(test)]
thread_local! {
    static BROWSER_ALERTS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Present the native-modal equivalent of upstream's blocking browser
/// `alert(message)`. Desktop Rune forwards this to the platform dialog; in
/// headless tests the dialog is unsupported but the message is still captured
/// so interaction tests can assert exactly when upstream would have alerted.
pub(crate) fn browser_alert(message: impl Into<String>) {
    let message = message.into();
    #[cfg(test)]
    BROWSER_ALERTS.with(|alerts| alerts.borrow_mut().push(message.clone()));
    let _ = rune::MessageDialog::info(message).show();
}

#[cfg(test)]
pub(crate) fn take_browser_alerts() -> Vec<String> {
    BROWSER_ALERTS.with(|alerts| std::mem::take(&mut *alerts.borrow_mut()))
}

fn confirm_unsaved_category_leave(locale: &str) -> bool {
    rune::MessageDialog::warning(crate::i18n::tr(locale, "settings.unsavedCategoriesLeave"))
        .title(crate::i18n::tr(
            locale,
            "settings.unsavedCategoriesLeaveTitle",
        ))
        .button(rune::MessageButton::default_action(crate::i18n::tr(
            locale,
            "settings.unsavedCategoriesLeaveOk",
        )))
        .button(rune::MessageButton::cancel(crate::i18n::tr(
            locale,
            "settings.unsavedCategoriesLeaveCancel",
        )))
        .show()
        == Some(0)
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
            force_earliest_refresh: false,
            open_nav_menu: None,
            nav_drawer_open: false,
            module_alerts: std::collections::BTreeMap::new(),
            module_alert_window: None,
            embedded_server: None,
            visible_clock_slot: -1,
            landing_applied: false,
            popup_menu_request: None,
            updater: updater_ui::UpdaterState::default(),
        }
    }

    pub fn with_embedded_server(mut self, server: server::EmbeddedServer) -> Self {
        self.embedded_server = Some(server);
        self
    }

    pub fn set_route(&mut self, route: Route) {
        let locale = crate::effective_locale(self);
        self.set_route_with_confirmation(route, || confirm_unsaved_category_leave(&locale));
    }

    fn set_route_with_confirmation(&mut self, route: Route, confirm_leave: impl FnOnce() -> bool) {
        if self.route == route {
            return;
        }
        if category_navigation_guard_needed(
            &self.route,
            &route,
            self.pages.category_builder.editor.dirty,
        ) && !confirm_leave()
        {
            return;
        }
        let query_navigation = match &route {
            Route::Query { query } => Some(query.clone()),
            _ => None,
        };
        let bucket_navigation = match &route {
            Route::Bucket { id } => Some(id.clone()),
            _ => None,
        };
        let leaving_settings = matches!(self.route, Route::Settings { .. })
            && !matches!(route, Route::Settings { .. });
        let entering_search =
            matches!(route, Route::Search) && !matches!(self.route, Route::Search);
        let entering_report =
            matches!(route, Route::Report) && !matches!(self.route, Route::Report);
        let entering_ai_summary =
            matches!(route, Route::AISummary) && !matches!(self.route, Route::AISummary);
        let entering_timespiral =
            matches!(route, Route::Timespiral) && !matches!(self.route, Route::Timespiral);
        let entering_home = matches!(route, Route::Home) && !matches!(self.route, Route::Home);
        let entering_bucket_detail =
            matches!(route, Route::Bucket { .. }) && !matches!(self.route, Route::Bucket { .. });
        self.route = route;
        // BootstrapVue's sidebar closes on every route change.
        self.nav_drawer_open = false;
        if entering_search {
            // Search.vue's data() is recreated when its route component mounts.
            // Dropping the old Latest also makes any in-flight answer unobservable,
            // matching beforeDestroy's sequence invalidation.
            self.pages.search = Default::default();
        }
        if entering_report {
            self.pages.report = Default::default();
        }
        if entering_ai_summary {
            // Provider/model preferences are re-read by State::default, while
            // the non-persistent API key and generated data are discarded.
            self.pages.ai_summary = Default::default();
        }
        if entering_timespiral {
            // TimespiralView mounts with empty events/error and fetches the
            // trailing week again rather than reusing the prior visit's data.
            self.pages.timespiral = Default::default();
        }
        if entering_home {
            // Home.vue evaluates its supporter nudge once on mount. Engagement
            // accumulation itself is app/module state and intentionally persists.
            self.pages.home.supporter_nudge_evaluated = false;
            self.pages.home.supporter_nudge_source = None;
        }
        if entering_bucket_detail {
            // Bucket.vue/InputTimeInterval mount with a fresh default last-hour
            // selection. Directly switching bucket ids keeps the control state,
            // but leaving the route and mounting it again recreates it.
            self.pages.bucket_detail = Default::default();
        }
        if !matches!(self.route, Route::Activity { .. }) {
            let mut surfaces = self.pages.activity.custom_vis_surfaces.borrow_mut();
            let mut retired = self.pages.activity.custom_vis_retired.borrow_mut();
            for (_, surface) in surfaces.drain() {
                retired.push((std::time::Instant::now(), surface.retire()));
            }
        }
        let on_home = matches!(self.route, Route::Home);
        crate::pages::home::update_engagement_active(&mut self.pages.home, on_home);
        if let Some(query) = query_navigation {
            crate::pages::query::apply_route_query(self, query.as_deref());
        }
        if let Route::Activity { category, .. } = &self.route {
            self.pages.activity.filter_category = category
                .as_deref()
                .map(crate::pages::activity::route_category_to_filter);
        }
        if let Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: true,
        } = &self.route
        {
            self.pages.settings.builder_open = true;
            self.pages.settings.builder_mounted = true;
            self.pages.settings.builder_scroll_pending = true;
        }
        if leaving_settings {
            self.pages.settings.builder_open = false;
            self.pages.settings.builder_mounted = false;
            self.pages.settings.builder_scroll_pending = false;
            // Tree expansion is component-local upstream, unlike the global
            // category store's unsaved edits. Leaving the Settings route
            // unmounts it; switching groups does not because upstream uses v-show.
            self.pages.category_builder.editor.collapsed.clear();
            self.pages.category_builder.editor.expanded.clear();
        }
        if let Some(bucket_id) = bucket_navigation {
            crate::pages::bucket_detail::prefetch(self, &bucket_id);
        }
    }

    pub fn core_ready(&self) -> Option<&CoreData> {
        match &self.core {
            Load::Ready(core) => Some(core),
            _ => None,
        }
    }

    fn core_request(&self) -> CoreRequest {
        if let Route::Activity {
            host,
            period_length,
            date,
            ..
        } = &self.route
        {
            let (start, end) =
                local_period_range(date.as_deref(), period_length.as_deref().unwrap_or("day"));
            let filter_categories = self
                .pages
                .activity
                .filter_category
                .as_ref()
                .map(|category| {
                    vec![
                        category
                            .split(" > ")
                            .map(str::trim)
                            .map(str::to_string)
                            .collect::<Vec<_>>(),
                    ]
                })
                .unwrap_or_default();
            CoreRequest {
                host: Some(host.clone()),
                start,
                end,
                period_length: Some(period_length.clone().unwrap_or_else(|| "day".into())),
                period_date: date.clone(),
                filter_afk: self.pages.activity.filter_afk,
                include_audible: self.pages.activity.include_audible,
                include_stopwatch: self.pages.activity.include_stopwatch,
                filter_category: self.pages.activity.filter_category.clone(),
                filter_categories,
            }
        } else {
            CoreRequest::local_day()
        }
    }

    pub fn begin_refresh(&mut self, now: f64) {
        if self.core_loader.is_busy() && !self.force_refresh {
            return;
        }
        let force = self.force_earliest_refresh;
        self.force_refresh = false;
        self.force_earliest_refresh = false;
        self.next_refresh = now + REFRESH_SECONDS;
        let include_active_history = matches!(self.route, Route::Activity { .. });
        let input = (
            self.server_url.clone(),
            self.core_request(),
            force,
            include_active_history,
        );
        self.core_loader.request(
            input,
            |(server_url, request, force, include_active_history)| {
                api::fetch_core_with_force(&server_url, &request, force, include_active_history)
                    .map_err(|err| err.to_string())
            },
        );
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
        category: None,
    }
}

pub(crate) fn landing_route_for_local_path(path: Option<&str>) -> Route {
    // Upstream's `/` redirect returns `localStorage.landingpage || '/home'`
    // verbatim; even a corrupt custom value reaches the router (and therefore
    // NotFound) rather than being silently corrected.
    crate::routes::parse_route(path.unwrap_or("/home"))
}

pub fn cached_landing_route() -> Route {
    let path = rune::prefs::Prefs::open("net.activitywatch.rune").get::<String>("landingpage");
    landing_route_for_local_path(path.as_deref())
}

pub(crate) fn server_locale_for_local_cache(settings: &serde_json::Value) -> Option<&str> {
    settings
        .get("locale")
        .and_then(serde_json::Value::as_str)
        .filter(|locale| crate::i18n::is_supported_locale(locale))
}

fn visible_clock_slot(now: f64) -> i64 {
    now.max(0.0).floor() as i64
}

fn next_visible_clock_wake(now: f64) -> std::time::Duration {
    let now = now.max(0.0);
    let fraction = now.fract();
    let delay = if fraction == 0.0 { 1.0 } else { 1.0 - fraction };
    std::time::Duration::from_secs_f64(delay.max(0.001))
}

pub(crate) fn unsaved_category_close_response(
    dirty: bool,
    discard_confirmed: bool,
) -> rune::CloseResponse {
    if !dirty || discard_confirmed {
        rune::CloseResponse::Close
    } else {
        rune::CloseResponse::Defer
    }
}

fn confirm_discard_unsaved_categories() -> bool {
    rune::MessageDialog::warning("You have unsaved category changes")
        .title("Discard category changes?")
        .detail("Closing Acta now will discard the unsaved category tree edits.")
        .button(rune::MessageButton::destructive("Discard Changes"))
        .button(rune::MessageButton::cancel("Keep Editing"))
        .show()
        == Some(0)
}

/// Upstream CategorizationSettings uses beforeunload when
/// `classes_unsaved_changes` is set. The native equivalent gates both window
/// close and application quit behind an explicit destructive confirmation.
pub fn category_close_request(s: &mut AppState, _tx: &mut Tx) -> rune::CloseResponse {
    let dirty = s.pages.category_builder.editor.dirty;
    unsaved_category_close_response(dirty, dirty && confirm_discard_unsaved_categories())
}

pub fn category_quit_request(s: &mut AppState, _tx: &mut Tx) -> rune::QuitResponse {
    match category_close_request(s, _tx) {
        rune::CloseResponse::Close => rune::QuitResponse::Quit,
        rune::CloseResponse::Defer => rune::QuitResponse::Defer,
    }
}

fn update_home_engagement(s: &mut AppState) {
    let on_home = matches!(s.route, Route::Home);
    crate::pages::home::update_engagement_active(&mut s.pages.home, on_home);
}

/// Native analogue of upstream Home.vue's window focus listener. Focus changes
/// gate and flush the same local engagement counters.
pub fn window_focus_changed(s: &mut AppState, focused: bool, _tx: &mut Tx) {
    s.pages.home.window_focused = focused;
    update_home_engagement(s);
}

/// Native analogue of upstream Home.vue's visibilitychange listener.
pub fn window_visibility_changed(s: &mut AppState, visible: bool, _tx: &mut Tx) {
    s.pages.home.window_visible = visible;
    update_home_engagement(s);
    #[cfg(target_os = "linux")]
    if visible {
        crate::pages::activity::refresh_webviews_after_visibility_restore(s);
    }
}

fn evaluate_notification_startup_writes(s: &mut AppState) {
    let Some((settings, current_version)) = s
        .core_ready()
        .map(|core| (core.settings.clone(), core.server_version.clone()))
    else {
        return;
    };
    let now = crate::clock::now_utc();
    // The upstream component only contacts GitHub once an existing enabled
    // schedule is due. A missing key is first seeded into the future and does
    // not perform a release lookup on that mount.
    if crate::pages::notifications::release_banner_due(&settings, now) {
        crate::pages::notifications::start_release_feed_check(s);
    }
    let latest_release = s.pages.notifications.release_feed.clone();
    let latest_version = latest_release.as_ref().map(|(version, _)| version.clone());
    let published_at = latest_release
        .as_ref()
        .and_then(|(_, published)| *published);
    let release_settled = s.pages.notifications.release_feed_checked;
    let plan = crate::pages::notifications::startup_write_plan(
        &settings,
        &current_version,
        latest_version.as_deref(),
        published_at,
        now,
        release_settled,
        s.pages.notifications.release_startup_evaluated,
        s.pages.notifications.poll_startup_evaluated,
    );
    s.pages.notifications.release_startup_evaluated = plan.release_evaluated;
    s.pages.notifications.poll_startup_evaluated = plan.poll_evaluated;
    for (key, value) in plan.writes {
        crate::pages::notifications::enqueue_startup_write(s, &key, value);
    }
    crate::pages::notifications::pump_startup_writes(s);
}

pub fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(picker) = s.pages.bucket_detail.edit_datetime_picker.as_mut() {
        changed |= crate::pages::event_editor_datetime::apply_pending_scrolls("edit", picker, tx);
    }
    if let Some(picker) = s.pages.timeline.edit_datetime_picker.as_mut() {
        changed |=
            crate::pages::event_editor_datetime::apply_pending_scrolls("timeline-edit", picker, tx);
    }
    if let Some(picker) = s.pages.stopwatch.edit_datetime_picker.as_mut() {
        changed |= crate::pages::event_editor_datetime::apply_pending_scrolls(
            "stopwatch-edit",
            picker,
            tx,
        );
    }
    #[cfg(target_os = "linux")]
    {
        let (custom_vis_awake, custom_vis_changed) =
            crate::pages::activity::pump_custom_visualization_events(s);
        if custom_vis_changed {
            tx.instant();
            changed = true;
        }
        if custom_vis_awake {
            tx.wake_after(std::time::Duration::from_millis(16));
        }
    }
    if matches!(s.route, Route::Home) {
        crate::pages::home::flush_engagement(&mut s.pages.home);
        if s.pages.home.engagement_active_since.is_some() {
            // Upstream flushes engagement every five seconds independently of
            // the ten-second core refresh cadence.
            tx.wake_after(std::time::Duration::from_secs(5));
        }
    }
    if s.force_refresh {
        s.next_refresh = 0.0;
        changed = true;
    }
    if matches!(s.route, Route::Stopwatch) {
        crate::pages::stopwatch::ensure_events_loading(s);
        let slot = visible_clock_slot(now);
        if slot != s.visible_clock_slot {
            s.visible_clock_slot = slot;
            tx.instant();
            changed = true;
        }
        tx.wake_after(next_visible_clock_wake(now));
    }
    if let Some(answer) = s.updater.check_loader.take() {
        crate::updater_ui::apply_check_answer(s, answer, tx);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.updater.install_loader.take() {
        crate::updater_ui::apply_install_answer(s, answer, tx);
        tx.instant();
        changed = true;
    }
    if s.updater.install_loader.is_busy() {
        if crate::updater_ui::observe_progress(s) {
            tx.instant();
            changed = true;
        }
        tx.wake_after(std::time::Duration::from_millis(200));
    }
    if let Some(result) = s.core_loader.take() {
        match result {
            Ok(core) => {
                // Upstream's landing redirect is resolved from localStorage
                // before settings load; a later server response never navigates
                // the user away from the route they started on.
                if let Some(locale) = server_locale_for_local_cache(&core.settings) {
                    crate::pages::settings::categories::write_local_setting(
                        "locale",
                        &serde_json::Value::String(locale.to_string()),
                    );
                }
                s.core = Load::Ready(core);
                crate::pages::settings::sync_clean_inputs(s);
            }
            Err(message) => {
                s.core = Load::Error(message);
            }
        }
        crate::pages::buckets::finish_import_after_core_refresh(s);
        tx.instant();
        changed = true;
    }
    crate::pages::home::ensure_supporter_nudge_evaluated(s);
    if crate::pages::category_builder::builder_active(s) {
        crate::pages::category_builder::ensure_words(s);
    }
    if let Some((key, result)) = s.pages.category_builder.words_loader.take() {
        crate::pages::category_builder::apply_words_answer(s, key, result);
        tx.instant();
        changed = true;
    }
    if let Some((key, result)) = s.pages.timeline.category_loader.take() {
        let state = &mut s.pages.timeline;
        match result {
            Ok(events) => {
                state.category_events = events;
                state.category_events_error = None;
            }
            Err(error) => {
                state.category_events.clear();
                state.category_events_error = Some(error);
            }
        }
        state.category_query_key = Some(key);
        tx.instant();
        changed = true;
    }
    if let Some((key, events)) = s.pages.timeline.afk_loader.take() {
        let state = &mut s.pages.timeline;
        state.afk_events_by_bucket = events;
        state.afk_query_key = Some(key);
        tx.instant();
        changed = true;
    }
    if let Some((start, end, events_by_bucket, errors)) =
        s.pages.timeline.range_events_loader.take()
    {
        let state = &mut s.pages.timeline;
        state.range_events_by_bucket = events_by_bucket;
        state.range_events_start = Some(start);
        state.range_events_end = Some(end);
        state.range_events_error = if errors.is_empty() {
            None
        } else {
            Some(errors.join("\n"))
        };
        tx.instant();
        changed = true;
    }
    if let Some((_key, data, error)) = s.pages.trends.loader.take() {
        let state = &mut s.pages.trends;
        state.data = data;
        state.error = error;
        tx.instant();
        changed = true;
    }
    if let Some((events, nodes, links, elapsed, error)) = s.pages.graph.loader.take() {
        let state = &mut s.pages.graph;
        state.selected_node = None;
        state.events = events;
        state.nodes = nodes;
        state.links = links;
        state.query_time_seconds = elapsed;
        state.error = error;
        state.generated = true;
        tx.instant();
        changed = true;
    }
    if let Some((events, error)) = s.pages.query.query_loader.take() {
        let state = &mut s.pages.query;
        if let Some(events) = events {
            state.events = Some(events);
            state.event_list_limit = 100;
            state.selectable_timeline = Default::default();
        }
        state.error = error;
        tx.instant();
        changed = true;
    }
    if let Some((events, browser_events, error)) = s.pages.search.search_loader.take() {
        let state = &mut s.pages.search;
        state.events = Some(events);
        state.browser_events = Some(browser_events);
        state.error = error;
        state.searching = false;
        state.event_list_limit = 100;
        state.selectable_timeline = Default::default();
        tx.instant();
        changed = true;
    }
    if let Some((bucket_id, events, error)) = s.pages.timespiral.loader.take() {
        let state = &mut s.pages.timespiral;
        state.events = events;
        state.events_bucket = Some(bucket_id);
        state.error = error;
        tx.instant();
        changed = true;
    }
    if let Some((_bucket_id, count)) = s.pages.bucket_detail.detail_loader.take() {
        let state = &mut s.pages.bucket_detail;
        state.eventcount = count;
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.bucket_detail.range_loader.take()
        && crate::pages::bucket_detail::apply_range_answer(&mut s.pages.bucket_detail, answer)
    {
        tx.instant();
        changed = true;
    }
    if let Some((event_id, result)) = s.pages.bucket_detail.edit_load_loader.take() {
        let state = &mut s.pages.bucket_detail;
        state.edit_loading = false;
        state.edit = Some(match result {
            Ok(Some(event)) => crate::pages::bucket_detail::draft_from_event(&event),
            Ok(None) => crate::pages::bucket_detail::EditDraft {
                event_id,
                error: Some("Failed to load event: event no longer exists".into()),
                ..crate::pages::bucket_detail::EditDraft::default()
            },
            Err(error) => crate::pages::bucket_detail::EditDraft {
                event_id,
                error: Some(error),
                ..crate::pages::bucket_detail::EditDraft::default()
            },
        });
        tx.instant();
        changed = true;
    }
    if let Some((bucket_id, is_save, result)) = s.pages.bucket_detail.edit_mutation_loader.take() {
        let mut refresh_after_delete = false;
        {
            let state = &mut s.pages.bucket_detail;
            state.edit_busy = false;
            match result {
                Ok(success) => {
                    state.edit = None;
                    state.edit_busy_backup = None;
                    refresh_after_delete = matches!(
                        success,
                        crate::pages::bucket_detail::BucketMutationSuccess::Delete(_)
                    );
                    crate::pages::bucket_detail::apply_mutation_success(state, success);
                }
                Err(error) => {
                    let mut draft = state.edit_busy_backup.take().unwrap_or_default();
                    let _ = is_save;
                    draft.error = Some(error);
                    state.edit = Some(draft);
                }
            }
        }
        if refresh_after_delete {
            crate::pages::bucket_detail::refresh_after_delete(s, &bucket_id);
        }
        tx.instant();
        changed = true;
    }
    if let Some((bucket_id, event_id, result)) = s.pages.timeline.edit_load_loader.take() {
        let state = &mut s.pages.timeline;
        state.edit_loading = false;
        state.edit = Some(match result {
            Ok(Some(event)) => crate::pages::timeline::draft_from_event(&bucket_id, &event),
            Ok(None) => crate::pages::timeline::EditDraft {
                bucket_id,
                event_id,
                start: rune::TextEdit::default(),
                end: rune::TextEdit::default(),
                data_fields: Vec::new(),
                error: Some("Failed to load event: event no longer exists".into()),
                ready: false,
                ..Default::default()
            },
            Err(error) => crate::pages::timeline::EditDraft {
                bucket_id,
                event_id,
                start: rune::TextEdit::default(),
                end: rune::TextEdit::default(),
                data_fields: Vec::new(),
                error: Some(error),
                ready: false,
                ..Default::default()
            },
        });
        tx.instant();
        changed = true;
    }
    if let Some((bucket_id, is_save, result)) = s.pages.timeline.edit_mutation_loader.take() {
        let mut saved_refresh = false;
        {
            let state = &mut s.pages.timeline;
            state.edit_busy = false;
            match result {
                Ok(success) => {
                    state.edit = None;
                    state.edit_busy_backup = None;
                    if let crate::pages::timeline::TimelineMutationSuccess::Save(event) = success {
                        crate::pages::timeline::apply_saved_event_to_cache(
                            state, &bucket_id, &event,
                        );
                        if let crate::model::Load::Ready(core) = &mut s.core
                            && let Some(events) = core.events_by_bucket.get_mut(&bucket_id)
                            && let Some(existing) =
                                events.iter_mut().find(|existing| existing.id == event.id)
                        {
                            *existing = event;
                        }
                        saved_refresh = true;
                    }
                }
                Err(error) => {
                    let mut draft = state.edit_busy_backup.take().unwrap_or_else(|| {
                        crate::pages::timeline::EditDraft {
                            bucket_id: String::new(),
                            event_id: 0,
                            start: rune::TextEdit::default(),
                            end: rune::TextEdit::default(),
                            data_fields: Vec::new(),
                            error: None,
                            ready: false,
                            ..Default::default()
                        }
                    });
                    let _ = is_save;
                    draft.error = Some(error);
                    state.edit = Some(draft);
                }
            }
        }
        if saved_refresh {
            crate::pages::timeline::refresh_after_save(s);
        }
        tx.instant();
        changed = true;
    }
    if let Some(result) = s.pages.stopwatch.action_loader.take() {
        match result {
            Ok(success) => {
                crate::pages::stopwatch::apply_action_success(&s.pages.stopwatch, success);
                crate::pages::stopwatch::request_events_at_requested_limits(s);
                tx.instant();
                changed = true;
            }
            Err(error) => {
                // Upstream start/stop promises reject without assigning the
                // Stopwatch page's load error; the failure is console-only.
                log::warn!("stopwatch action failed: {error}");
            }
        }
    }
    if let Some(answer) = s.pages.stopwatch.events_loader.take() {
        if crate::pages::stopwatch::apply_events_answer(&s.pages.stopwatch, answer) {
            crate::pages::stopwatch::prefetch_event_drafts(s);
        }
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.stopwatch.event_prefetch_loader.take() {
        crate::pages::stopwatch::apply_prefetch_answer(&mut s.pages.stopwatch, answer);
        tx.instant();
        changed = true;
    }
    if let Some((event_id, result)) = s.pages.stopwatch.edit_load_loader.take() {
        let state = &mut s.pages.stopwatch;
        if state.edit_loading_id == Some(event_id) {
            state.edit_loading = false;
            state.edit_loading_id = None;
            state.edit = Some(crate::pages::stopwatch::edit_draft_from_load(
                event_id, result,
            ));
            tx.instant();
            changed = true;
        }
    }
    if let Some((is_save, result)) = s.pages.stopwatch.edit_mutation_loader.take() {
        let state = &mut s.pages.stopwatch;
        state.edit_busy = false;
        match result {
            Ok(success) => {
                state.edit = None;
                state.edit_busy_backup = None;
                crate::pages::stopwatch::apply_mutation_success(state, success);
                crate::pages::stopwatch::request_events_at_requested_limits(s);
            }
            Err(error) => {
                let mut draft = state.edit_busy_backup.take().unwrap_or_else(|| {
                    crate::pages::stopwatch::StopwatchEdit {
                        event_id: 0,
                        start: rune::TextEdit::default(),
                        end: rune::TextEdit::default(),
                        data_fields: Vec::new(),
                        error: None,
                        ready: false,
                        ..Default::default()
                    }
                });
                let _ = is_save;
                draft.error = Some(error);
                state.edit = Some(draft);
            }
        }
        tx.instant();
        changed = true;
    }
    if let Some((version, result)) = s.pages.ai_summary.loader.take() {
        crate::pages::ai_summary::apply_result(&mut s.pages.ai_summary, version, result);
        tx.instant();
        changed = true;
    }
    if let Some(fingerprint) = s
        .core_ready()
        .map(|core| crate::pages::ai_summary::invocation_fingerprint(&s.pages.ai_summary, core))
    {
        let changed_inputs = crate::pages::ai_summary::observe_invocation_inputs(
            &mut s.pages.ai_summary,
            fingerprint,
        );
        if changed_inputs {
            tx.instant();
            changed = true;
        }
    }
    if let Some(answer) = s.pages.alerts.check_loader.take() {
        crate::pages::alerts::apply_check_answer(&mut s.pages.alerts, answer);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.alerts.save_loader.take() {
        crate::pages::alerts::apply_save_answer(&mut s.pages.alerts, answer);
        tx.instant();
        changed = true;
    }
    if let Some((key, result)) = s.pages.report.loader.take() {
        crate::pages::report::apply_result(s, key, result);
        tx.instant();
        changed = true;
    }
    if let Some((key, result)) = s.pages.work_report.loader.take() {
        crate::pages::work_report::apply_result(s, key, result);
        tx.instant();
        changed = true;
    }
    if let Some((key, result)) = s.pages.billing.loader.take() {
        crate::pages::billing::apply_result(s, key, result);
        tx.instant();
        changed = true;
    }
    if matches!(s.route, Route::WorkReport)
        && crate::pages::work_report::ensure_hosts_initialized(s)
    {
        tx.instant();
        changed = true;
    }
    if matches!(s.route, Route::Billing) && crate::pages::billing::ensure_hosts_initialized(s) {
        tx.instant();
        changed = true;
    }
    let mut export_index = 0;
    while export_index < s.pages.buckets.export_loaders.len() {
        if let Some((request, result)) = s.pages.buckets.export_loaders[export_index].take() {
            s.pages.buckets.export_loaders.remove(export_index);
            crate::pages::buckets::apply_export_answer(s, request, result, tx);
            tx.instant();
            changed = true;
        } else {
            export_index += 1;
        }
    }
    let mut export_write_index = 0;
    while export_write_index < s.pages.buckets.export_write_loaders.len() {
        if let Some((request, result)) =
            s.pages.buckets.export_write_loaders[export_write_index].take()
        {
            s.pages
                .buckets
                .export_write_loaders
                .remove(export_write_index);
            crate::pages::buckets::apply_export_write_answer(s, request, result);
            tx.instant();
            changed = true;
        } else {
            export_write_index += 1;
        }
    }
    if let Some((request, result)) = s.pages.buckets.import_loader.take() {
        crate::pages::buckets::apply_import_answer(s, request, result);
        tx.instant();
        changed = true;
    }
    if let Some((request, result)) = s.pages.buckets.delete_loader.take() {
        crate::pages::buckets::apply_delete_answer(s, request, result);
        tx.instant();
        changed = true;
    }
    if let Some((answer, result)) = s.pages.buckets.validate_events_loader.take() {
        crate::pages::buckets::apply_tool_events_answer(s, answer, result);
        tx.instant();
        changed = true;
    }
    if let Some((answer, result)) = s.pages.buckets.merge_from_events_loader.take() {
        crate::pages::buckets::apply_tool_events_answer(s, answer, result);
        tx.instant();
        changed = true;
    }
    if let Some((answer, result)) = s.pages.buckets.merge_to_events_loader.take() {
        crate::pages::buckets::apply_tool_events_answer(s, answer, result);
        tx.instant();
        changed = true;
    }
    if let Some((answer, result)) = s.pages.buckets.merge_insert_loader.take() {
        crate::pages::buckets::apply_merge_insert_answer(s, answer, result);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.query.saved_query_mutation_loader.take() {
        crate::pages::query::apply_saved_query_mutation(s, answer);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.category_builder.editor.settings_write_loader.take() {
        crate::pages::settings::categories::apply_settings_write_answer(s, answer);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.category_builder.editor.classes_write_loader.take() {
        crate::pages::settings::categories::apply_classes_write_answer(s, answer);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.category_builder.editor.import_loader.take() {
        crate::pages::settings::categories::apply_import_answer(s, answer);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.category_builder.editor.export_loader.take() {
        crate::pages::settings::categories::apply_export_answer(s, answer);
        tx.instant();
        changed = true;
    }
    if let Some((snapshot, kind, result)) = s.pages.activity.views_save_loader.take() {
        crate::pages::activity::apply_views_save_answer(s, snapshot, kind, result);
        tx.instant();
        changed = true;
    }
    if let Some((edited_view_id, result)) = s.pages.activity.views_reload_loader.take() {
        crate::pages::activity::apply_views_reload_answer(s, edited_view_id, result);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.notifications.release_feed_loader.take() {
        crate::pages::notifications::apply_release_feed_answer(s, answer);
        tx.instant();
        changed = true;
    }
    if let Some(answer) = s.pages.notifications.startup_write_loader.take() {
        crate::pages::notifications::apply_startup_write_answer(s, answer);
        tx.instant();
        changed = true;
    }
    evaluate_notification_startup_writes(s);

    if s.pages.ai_summary.copied
        && s.pages
            .ai_summary
            .copied_at
            .is_some_and(|copied_at| copied_at.elapsed() >= std::time::Duration::from_secs(2))
    {
        s.pages.ai_summary.copied = false;
        s.pages.ai_summary.copied_at = None;
        tx.instant();
        changed = true;
    }
    if matches!(s.route, Route::Timespiral)
        && s.core_ready().is_some()
        && !s.pages.timespiral.loader.is_busy()
        && !crate::pages::timespiral::data_ready(s)
    {
        crate::pages::timespiral::refresh_timespiral(s);
        changed = true;
    }
    if crate::pages::graph::poll_graph_physics(s, tx) {
        changed = true;
    }
    if matches!(s.route, Route::Activity { .. })
        && !s.core_loader.is_busy()
        && s.core_ready()
            .is_some_and(|core| !core.active_history_loaded)
    {
        s.begin_refresh(now);
        changed = true;
    } else if now >= s.next_refresh {
        s.begin_refresh(now);
        changed = true;
    }
    if changed {
        tx.wake_after(std::time::Duration::from_secs_f64(REFRESH_SECONDS));
    }
    // Keep a short timer chain alive while any app request is active as a
    // backstop to the worker waker; `Latest::is_busy` also keeps landed but
    // untaken answers visible after upstream issue #6477.
    if async_work_busy(s) {
        tx.wake_after(std::time::Duration::from_millis(50));
    }
    changed
}

/// Whether app-managed background loads/mutations still need a headless
/// `--settle` capture to wait. `Latest::is_busy` includes both in-flight
/// requests and landed-but-untaken answers, as upstream recommends for
/// settle predicates. Keep this in sync with every `Latest` wired in
/// `AppSpec::setup`; workers themselves never block the interactive UI.
pub fn async_work_busy(s: &AppState) -> bool {
    matches!(s.core, Load::Loading)
        || s.core_loader.is_busy()
        || s.updater.check_loader.is_busy()
        || s.updater.install_loader.is_busy()
        || s.pages.stopwatch.events_loader.is_busy()
        || s.pages.stopwatch.action_loader.is_busy()
        || s.pages.stopwatch.event_prefetch_loader.is_busy()
        || s.pages.stopwatch.edit_load_loader.is_busy()
        || s.pages.stopwatch.edit_mutation_loader.is_busy()
        || s.pages.timeline.category_loader.is_busy()
        || s.pages.timeline.afk_loader.is_busy()
        || s.pages.timeline.range_events_loader.is_busy()
        || s.pages.timeline.edit_load_loader.is_busy()
        || s.pages.timeline.edit_mutation_loader.is_busy()
        || s.pages.trends.loader.is_busy()
        || s.pages.graph.loader.is_busy()
        || s.pages.query.query_loader.is_busy()
        || s.pages.search.search_loader.is_busy()
        || s.pages.timespiral.loader.is_busy()
        || s.pages.bucket_detail.detail_loader.is_busy()
        || s.pages.bucket_detail.range_loader.is_busy()
        || s.pages.bucket_detail.edit_load_loader.is_busy()
        || s.pages.bucket_detail.edit_mutation_loader.is_busy()
        || s.pages.ai_summary.loader.is_busy()
        || s.pages.activity.views_save_loader.is_busy()
        || s.pages.activity.views_reload_loader.is_busy()
        || s.pages.alerts.check_loader.is_busy()
        || s.pages.alerts.save_loader.is_busy()
        || s.pages.report.loader.is_busy()
        || s.pages.work_report.loader.is_busy()
        || s.pages.billing.loader.is_busy()
        || s.pages
            .buckets
            .export_loaders
            .iter()
            .any(rune::Latest::is_busy)
        || s.pages
            .buckets
            .export_write_loaders
            .iter()
            .any(rune::Latest::is_busy)
        || s.pages.buckets.import_loader.is_busy()
        || s.pages.buckets.delete_loader.is_busy()
        || s.pages.buckets.validate_events_loader.is_busy()
        || s.pages.buckets.merge_from_events_loader.is_busy()
        || s.pages.buckets.merge_to_events_loader.is_busy()
        || s.pages.buckets.merge_insert_loader.is_busy()
        || s.pages.query.saved_query_mutation_loader.is_busy()
        || s.pages.category_builder.words_loader.is_busy()
        || s.pages.category_builder.requested_key != s.pages.category_builder.words_key
        || s.pages.notifications.startup_write_loader.is_busy()
        || s.pages
            .category_builder
            .editor
            .settings_write_loader
            .is_busy()
        || s.pages
            .category_builder
            .editor
            .classes_write_loader
            .is_busy()
        || s.pages.category_builder.editor.import_loader.is_busy()
        || s.pages.category_builder.editor.export_loader.is_busy()
        || !crate::pages::timespiral::data_ready(s)
}

pub(crate) fn resolved_theme_dark(setting: &str, system_dark: bool) -> bool {
    match setting {
        "dark" => true,
        "light" => false,
        // Upstream treats every non-explicit value as auto.
        _ => system_dark,
    }
}

pub(crate) fn route_uses_full_container(route: &Route) -> bool {
    matches!(route, Route::Timeline | Route::Trends { .. })
}

/// Resolve upstream's contentWidth setting to the outer content max width.
/// Automatic mode (`0`) preserves Bootstrap's normal 1140px container while
/// full-container routes remain fluid. Invalid persisted values fall back to
/// automatic rather than clamping user data into a valid but unintended width.
pub(crate) fn resolved_content_width(
    setting: f64,
    full_container: bool,
    window_width: f32,
) -> Option<f32> {
    let valid_custom = setting.fract() == 0.0 && (600.0..=2400.0).contains(&setting);
    if valid_custom {
        return Some(setting as f32);
    }
    if full_container {
        return None;
    }
    // Bootstrap 4's `.container` breakpoints. Below `sm` the container is
    // fluid and therefore has no max-width at all.
    if window_width >= 1200.0 {
        Some(1140.0)
    } else if window_width >= 992.0 {
        Some(960.0)
    } else if window_width >= 768.0 {
        Some(720.0)
    } else if window_width >= 576.0 {
        Some(540.0)
    } else {
        None
    }
}

pub(crate) fn resolve_locale(configured: &str, system: &'static str) -> String {
    if crate::i18n::is_supported_locale(configured) {
        configured.to_string()
    } else {
        system.to_string()
    }
}

pub(crate) fn effective_locale(s: &AppState) -> String {
    let configured = crate::pages::settings::categories::effective_str(s, "locale", "");
    resolve_locale(&configured, crate::i18n::detect_system_locale())
}

/// Upstream accepts only whole percentages 80–150 for `textSize`; invalid
/// persisted values fall back to 100%.
pub(crate) fn text_size_scale(value: f64) -> f32 {
    if value.fract() == 0.0 && (80.0..=150.0).contains(&value) {
        (value / 100.0) as f32
    } else {
        1.0
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    // Upstream sets the document root font size as a percentage. Apply that
    // only to Acta's Bootstrap-derived type ramp rather than using browser-like
    // page zoom, so fixed reference-pixel layout dimensions do not scale.
    let text_size = crate::pages::settings::categories::effective_f64(s, "textSize", 100.0);
    crate::theme::awtype::set_root_text_scale(text_size_scale(text_size));
    let setting = crate::pages::settings::categories::effective_str(s, "theme", "auto");
    let resolved_dark = resolved_theme_dark(&setting, cx.system_dark());
    crate::theme::set_active_dark(resolved_dark);
    crate::theme::set_active_reduced_motion(cx.is_reduced_motion());
    let shell = shell::shell(s, cx, theme(resolved_dark));
    let configured = crate::pages::settings::categories::effective_str(s, "locale", "");
    let locale = resolve_locale(&configured, crate::i18n::detect_system_locale());
    if crate::i18n::is_rtl_locale(&locale) {
        rune::el()
            .key("rtl-root")
            .w_full()
            .h_full()
            .dir(Direction::Rtl)
            .child(shell)
    } else {
        shell
    }
}

fn server_scene_state(route: Route) -> impl Fn(&mut AppState) {
    move |s: &mut AppState| {
        // Oracle scenes are rendered against a real server. Do not substitute
        // the static fixture core here: pages with independent time controls
        // (notably Timeline's trailing "last duration" range) otherwise mix
        // fixture-day rows with wall-clock query ranges. Restart the core load
        // for the scene route and let `--settle` drain it before capture.
        s.core_loader.cancel();
        s.set_route(route.clone());
        s.core = Load::Loading;
        s.force_refresh = true;
        s.next_refresh = 0.0;
    }
}

macro_rules! scene {
    ($name:ident, $route:expr) => {
        fn $name(s: &mut AppState) {
            server_scene_state($route)(s)
        }
    };
}

scene!(scene_home, Route::Home);
scene!(
    scene_activity,
    Route::Activity {
        host: "oracle-host".into(),
        period_length: Some("day".into()),
        date: Some("2026-12-10".into()),
        view_id: None,
        category: None,
    }
);
fn scene_buckets(s: &mut AppState) {
    server_scene_state(Route::Buckets)(s);
    // The web oracle is a production build, while headless Acta normally runs
    // as a debug build. This capture-only opt-out hides upstream's dev-only
    // bucket tools without changing normal debug-build behavior.
    if std::env::var_os("AW_ORACLE_PRODUCTION").is_some() {
        s.pages.buckets.bucket_tools_hidden = true;
    }
}
scene!(
    scene_bucket_detail,
    Route::Bucket {
        id: "aw-watcher-window_oracle-host".into(),
    }
);
scene!(scene_timeline, Route::Timeline);
scene!(scene_trends, Route::Trends { host: None });
scene!(scene_report, Route::Report);
scene!(scene_query, Route::Query { query: None });
scene!(scene_alerts, Route::Alerts);
scene!(scene_timespiral, Route::Timespiral);
scene!(
    scene_settings,
    Route::Settings {
        group: SettingsGroup::General,
        builder_open: false,
    }
);
scene!(
    scene_settings_builder,
    Route::Settings {
        group: SettingsGroup::Categorization,
        builder_open: true,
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
scene!(
    scene_not_found,
    Route::NotFound {
        path: "/definitely-not-a-route".into(),
    }
);

fn scene_loading(s: &mut AppState) {
    s.core_loader.cancel();
    s.set_route(Route::Home);
    s.core = Load::Loading;
}

fn scene_error(s: &mut AppState) {
    s.core_loader.cancel();
    s.set_route(Route::Home);
    s.core = Load::Error("connection refused".into());
}

pub fn spec() -> AppSpec<AppState> {
    crate::clock::init_capture_clock();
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
            ("settings-builder", scene_settings_builder),
            ("category-builder", scene_category_builder),
            ("stopwatch", scene_stopwatch),
            ("work-report", scene_work_report),
            ("billing", scene_billing),
            ("ai-summary", scene_ai_summary),
            ("search", scene_search),
            ("graph", scene_graph),
            ("dev", scene_dev),
            ("not-found", scene_not_found),
        ],
        fonts: APP_FONTS,
        families: (
            "IBM Plex Sans, -apple-system, BlinkMacSystemFont, Segoe UI, Roboto, Helvetica Neue, Ubuntu, Noto Sans, Noto Color Emoji, sans-serif",
            "ui-monospace",
        ),
        setup: Some(|s: &mut AppState, waker| {
            let on_home = matches!(s.route, Route::Home);
            crate::pages::home::update_engagement_active(&mut s.pages.home, on_home);
            s.core_loader.set_waker(waker.clone());
            s.updater.check_loader.set_waker(waker.clone());
            s.updater.install_loader.set_waker(waker.clone());
            s.pages.stopwatch.events_loader.set_waker(waker.clone());
            s.pages.stopwatch.action_loader.set_waker(waker.clone());
            s.pages
                .stopwatch
                .event_prefetch_loader
                .set_waker(waker.clone());
            s.pages.stopwatch.edit_load_loader.set_waker(waker.clone());
            s.pages
                .stopwatch
                .edit_mutation_loader
                .set_waker(waker.clone());
            s.pages.timeline.category_loader.set_waker(waker.clone());
            s.pages.timeline.afk_loader.set_waker(waker.clone());
            s.pages
                .timeline
                .range_events_loader
                .set_waker(waker.clone());
            s.pages.timeline.edit_load_loader.set_waker(waker.clone());
            s.pages
                .timeline
                .edit_mutation_loader
                .set_waker(waker.clone());
            s.pages.trends.loader.set_waker(waker.clone());
            s.pages.graph.loader.set_waker(waker.clone());
            s.pages.query.query_loader.set_waker(waker.clone());
            s.pages.search.search_loader.set_waker(waker.clone());
            s.pages.timespiral.loader.set_waker(waker.clone());
            s.pages.bucket_detail.detail_loader.set_waker(waker.clone());
            s.pages.bucket_detail.range_loader.set_waker(waker.clone());
            s.pages
                .bucket_detail
                .edit_load_loader
                .set_waker(waker.clone());
            s.pages
                .bucket_detail
                .edit_mutation_loader
                .set_waker(waker.clone());
            s.pages.alerts.check_loader.set_waker(waker.clone());
            s.pages.alerts.save_loader.set_waker(waker.clone());
            s.pages.report.loader.set_waker(waker.clone());
            s.pages.work_report.loader.set_waker(waker.clone());
            s.pages.billing.loader.set_waker(waker.clone());
            s.pages.buckets.export_waker = Some(waker.clone());
            s.pages.buckets.import_loader.set_waker(waker.clone());
            s.pages.buckets.delete_loader.set_waker(waker.clone());
            s.pages
                .buckets
                .validate_events_loader
                .set_waker(waker.clone());
            s.pages
                .buckets
                .merge_from_events_loader
                .set_waker(waker.clone());
            s.pages
                .buckets
                .merge_to_events_loader
                .set_waker(waker.clone());
            s.pages.buckets.merge_insert_loader.set_waker(waker.clone());
            s.pages
                .query
                .saved_query_mutation_loader
                .set_waker(waker.clone());
            s.pages
                .notifications
                .startup_write_loader
                .set_waker(waker.clone());
            s.pages
                .notifications
                .release_feed_loader
                .set_waker(waker.clone());
            s.pages
                .category_builder
                .words_loader
                .set_waker(waker.clone());
            s.pages
                .category_builder
                .editor
                .settings_write_loader
                .set_waker(waker.clone());
            s.pages
                .category_builder
                .editor
                .classes_write_loader
                .set_waker(waker.clone());
            s.pages
                .category_builder
                .editor
                .import_loader
                .set_waker(waker.clone());
            s.pages
                .category_builder
                .editor
                .export_loader
                .set_waker(waker.clone());
            s.pages.activity.views_save_loader.set_waker(waker.clone());
            s.pages
                .activity
                .views_reload_loader
                .set_waker(waker.clone());
            s.pages.ai_summary.loader.set_waker(waker);
        }),
        poll: Some(poll),
        ..AppSpec::new("Acta", (1280.0, 900.0), AppState::default, view)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AppState, category_navigation_guard_needed, landing_route_for_local_path,
        next_visible_clock_wake, resolve_locale, resolved_content_width, resolved_theme_dark,
        server_locale_for_local_cache, text_size_scale, unsaved_category_close_response,
        visible_clock_slot,
    };
    use crate::routes::Route;

    #[test]
    fn text_size_scale_accepts_only_upstream_integer_percentages() {
        assert_eq!(text_size_scale(100.0), 1.0);
        assert_eq!(text_size_scale(80.0), 0.8);
        assert_eq!(text_size_scale(150.0), 1.5);
        assert_eq!(text_size_scale(79.0), 1.0);
        assert_eq!(text_size_scale(151.0), 1.0);
        assert_eq!(text_size_scale(100.5), 1.0);
        assert_eq!(text_size_scale(f64::NAN), 1.0);
    }

    #[test]
    fn visible_clock_advances_only_at_whole_seconds() {
        assert_eq!(visible_clock_slot(10.0), 10);
        assert_eq!(visible_clock_slot(10.999), 10);
        assert_eq!(visible_clock_slot(11.0), 11);
        assert_eq!(visible_clock_slot(-1.0), 0);
    }

    #[test]
    fn visible_clock_wake_targets_next_whole_second() {
        assert_eq!(next_visible_clock_wake(10.0).as_millis(), 1000);
        assert_eq!(next_visible_clock_wake(10.25).as_millis(), 750);
        assert_eq!(next_visible_clock_wake(10.999).as_millis(), 1);
    }

    #[test]
    fn unsaved_category_close_response_allows_only_clean_or_confirmed_discard() {
        assert_eq!(
            unsaved_category_close_response(false, false),
            rune::CloseResponse::Close
        );
        assert_eq!(
            unsaved_category_close_response(true, true),
            rune::CloseResponse::Close
        );
        assert_eq!(
            unsaved_category_close_response(true, false),
            rune::CloseResponse::Defer
        );
    }

    #[test]
    fn category_navigation_guard_applies_when_leaving_settings_or_builder_dirty() {
        assert!(category_navigation_guard_needed(
            &Route::Settings {
                group: crate::routes::SettingsGroup::General,
                builder_open: false,
            },
            &Route::Home,
            true
        ));
        assert!(category_navigation_guard_needed(
            &Route::CategoryBuilder,
            &Route::Home,
            true
        ));
        assert!(!category_navigation_guard_needed(
            &Route::CategoryBuilder,
            &Route::Home,
            false
        ));
        assert!(!category_navigation_guard_needed(
            &Route::Home,
            &Route::CategoryBuilder,
            true
        ));
    }

    #[test]
    fn dirty_category_navigation_can_be_cancelled_or_confirmed() {
        let mut state = AppState::default();
        state.route = Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        state.pages.category_builder.editor.dirty = true;

        state.set_route_with_confirmation(Route::Home, || false);
        assert_eq!(
            state.route,
            Route::Settings {
                group: crate::routes::SettingsGroup::Categorization,
                builder_open: false,
            }
        );

        state.set_route_with_confirmation(Route::Home, || true);
        assert_eq!(state.route, Route::Home);
    }

    #[test]
    fn set_route_applies_query_deep_link_once_per_navigation() {
        let mut state = AppState::default();
        state.set_route(Route::Query {
            query: Some("RETURN = [];".into()),
        });
        assert_eq!(state.pages.query.query_code.text, "RETURN = [];");

        state.pages.query.query_code.replace_text("RETURN = [1];");
        state.set_route(Route::Query {
            query: Some("RETURN = [];".into()),
        });
        assert_eq!(state.pages.query.query_code.text, "RETURN = [1];");

        state.set_route(Route::Home);
        state.set_route(Route::Query { query: None });
        assert_eq!(
            state.pages.query.query_code.text,
            crate::pages::query::DEFAULT_QUERY
        );
    }

    #[test]
    fn leaving_and_reentering_search_recreates_its_vue_component_state() {
        let mut state = AppState::default();
        state.set_route(Route::Search);
        state.pages.search.pattern.replace_text("error".to_string());
        state.pages.search.events = Some(vec![serde_json::json!({"old": true})]);
        state.pages.search.show_options = true;

        state.set_route(Route::Home);
        state.set_route(Route::Search);

        assert!(state.pages.search.pattern.text.is_empty());
        assert!(state.pages.search.events.is_none());
        assert!(!state.pages.search.show_options);
    }

    #[test]
    fn reentering_query_invalidates_a_request_started_before_leaving() {
        let mut state = AppState::default();
        state.set_route(Route::Query { query: None });
        state
            .pages
            .query
            .query_code
            .replace_text("RETURN = [];".to_string());
        crate::pages::query::execute_query(&mut state);
        assert!(state.pages.query.query_loader.is_busy());

        state.set_route(Route::Home);
        state.set_route(Route::Query { query: None });

        assert!(!state.pages.query.query_loader.is_busy());
    }

    #[test]
    fn leaving_and_reentering_report_or_ai_summary_recreates_component_state() {
        let mut state = AppState::default();
        state.set_route(Route::Report);
        state.pages.report.pattern.replace_text("draft".to_string());
        state.pages.report.generating = true;
        state.set_route(Route::Home);
        state.set_route(Route::Report);
        assert!(state.pages.report.pattern.text.is_empty());
        assert!(!state.pages.report.generating);

        state.set_route(Route::AISummary);
        state
            .pages
            .ai_summary
            .api_key
            .replace_text("sk-secret".to_string());
        *state.pages.ai_summary.response.borrow_mut() = "old response".into();
        state.set_route(Route::Home);
        state.set_route(Route::AISummary);
        assert!(state.pages.ai_summary.api_key.text.is_empty());
        assert!(state.pages.ai_summary.response.borrow().is_empty());
    }

    #[test]
    fn reentering_bucket_detail_recreates_interval_controls_with_fresh_last_hour() {
        let mut app = AppState::new("http://server".into());
        app.set_route_with_confirmation(crate::routes::Route::Bucket { id: "b".into() }, || true);
        app.pages.bucket_detail.last_duration_mode = false;
        app.pages.bucket_detail.duration_hours = 24.0;
        app.pages.bucket_detail.range_end =
            Some(crate::clock::now_utc() - chrono::Duration::hours(5));
        app.set_route_with_confirmation(crate::routes::Route::Home, || true);
        let before = crate::clock::now_utc();
        app.set_route_with_confirmation(crate::routes::Route::Bucket { id: "b".into() }, || true);
        assert!(app.pages.bucket_detail.last_duration_mode);
        assert_eq!(app.pages.bucket_detail.duration_hours, 1.0);
        let end = app.pages.bucket_detail.range_end.expect("fresh range end");
        assert!(end >= before - chrono::Duration::seconds(2));
    }

    #[test]
    fn leaving_and_reentering_timespiral_recreates_its_component_state() {
        let mut state = AppState::default();
        state.set_route(Route::Timespiral);
        state.pages.timespiral.events_bucket = Some("aw-watcher-afk_host".into());
        state.pages.timespiral.error = Some("old error".into());
        state.set_route(Route::Home);
        state.set_route(Route::Timespiral);
        assert_eq!(state.pages.timespiral.events_bucket, None);
        assert_eq!(state.pages.timespiral.error, None);
    }

    #[test]
    fn activity_category_deep_link_drives_filter_state() {
        let mut state = AppState::default();
        state.set_route(Route::Activity {
            host: "host".into(),
            period_length: Some("day".into()),
            date: Some("2026-12-10".into()),
            view_id: None,
            category: Some("Work>Email".into()),
        });
        assert_eq!(
            state.pages.activity.filter_category.as_deref(),
            Some("Work > Email")
        );

        state.pages.activity.filter_category = Some("Personal".into());
        state.set_route(Route::Activity {
            host: "host".into(),
            period_length: Some("day".into()),
            date: Some("2026-12-10".into()),
            view_id: Some("custom".into()),
            category: Some("Work>Email".into()),
        });
        assert_eq!(
            state.pages.activity.filter_category.as_deref(),
            Some("Work > Email")
        );

        state.set_route(Route::Home);
        state.set_route(Route::Activity {
            host: "host".into(),
            period_length: Some("day".into()),
            date: Some("2026-12-10".into()),
            view_id: None,
            category: None,
        });
        assert_eq!(state.pages.activity.filter_category, None);
    }

    #[test]
    fn settings_builder_deep_link_mounts_embedded_builder_once() {
        let mut state = AppState::default();
        state.set_route(Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: true,
        });
        assert!(state.pages.settings.builder_open);
        assert!(state.pages.settings.builder_mounted);

        state.pages.settings.builder_open = false;
        state.set_route(Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        });
        assert!(state.pages.settings.builder_mounted);
    }

    #[test]
    fn leaving_settings_resets_embedded_builder_local_state() {
        let mut state = AppState::default();
        state.set_route(Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: true,
        });
        assert!(state.pages.settings.builder_open);
        assert!(state.pages.settings.builder_mounted);

        state
            .pages
            .category_builder
            .editor
            .collapsed
            .insert("Work".into());
        state
            .pages
            .category_builder
            .editor
            .expanded
            .insert("Work\u{1}Programming".into());

        state.set_route(Route::Home);
        assert!(!state.pages.settings.builder_open);
        assert!(!state.pages.settings.builder_mounted);
        assert!(state.pages.category_builder.editor.collapsed.is_empty());
        assert!(state.pages.category_builder.editor.expanded.is_empty());
    }

    #[test]
    fn activity_route_refreshes_unloaded_history_without_duplicate_queries() {
        let mut core = crate::fixtures::core_fixture();
        core.active_history.clear();
        core.active_history_loaded = false;
        let mut state = AppState::default();
        state.server_url = "http://127.0.0.1:9".into();
        state.route = Route::Home;
        state.core = crate::model::Load::Ready(core);
        state.next_refresh = f64::MAX;
        let mut rt = rune::Runtime::new(
            state,
            |_: &AppState, _: &mut rune::Cx<AppState>| rune::el(),
            (200.0, 100.0),
            rune::Env::new(true, 1.0),
        );

        rt.update(|s, tx| {
            super::poll(s, 10.0, tx);
        });
        assert!(!rt.state.core_loader.is_busy());
        assert_eq!(rt.state.next_refresh, f64::MAX);

        rt.update(|s, tx| {
            s.route = Route::Activity {
                host: "oracle-host".into(),
                period_length: Some("day".into()),
                date: None,
                view_id: None,
                category: None,
            };
            super::poll(s, 10.0, tx);
        });
        assert!(rt.state.core_loader.is_busy());
        assert_eq!(rt.state.next_refresh, 10.0 + crate::REFRESH_SECONDS);
        rt.state.core_loader.cancel();

        let mut state = AppState::default();
        state.route = Route::Activity {
            host: "oracle-host".into(),
            period_length: Some("day".into()),
            date: None,
            view_id: None,
            category: None,
        };
        state.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        state.next_refresh = f64::MAX;
        let mut rt = rune::Runtime::new(
            state,
            |_: &AppState, _: &mut rune::Cx<AppState>| rune::el(),
            (200.0, 100.0),
            rune::Env::new(true, 1.0),
        );
        rt.update(|s, tx| {
            super::poll(s, 10.0, tx);
        });
        assert!(!rt.state.core_loader.is_busy());
        assert_eq!(rt.state.next_refresh, f64::MAX);
    }

    #[test]
    fn poll_starts_embedded_category_builder_word_loading() {
        let mut state = AppState::default();
        state.route = Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: true,
        };
        state.pages.settings.builder_open = true;
        state.pages.settings.builder_mounted = true;
        state.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        state.next_refresh = f64::MAX;
        let mut rt = rune::Runtime::new(
            state,
            |_: &AppState, _: &mut rune::Cx<AppState>| rune::el(),
            (200.0, 100.0),
            rune::Env::new(true, 1.0),
        );

        rt.update(|s, tx| {
            super::poll(s, 10.0, tx);
        });

        assert!(rt.state.pages.category_builder.requested_key.is_some());
    }

    #[test]
    fn locale_resolution_uses_supported_setting_then_detected_system_locale() {
        assert_eq!(resolve_locale("ar", "en"), "ar");
        assert_eq!(resolve_locale("unsupported", "ur"), "ur");
        assert_eq!(resolve_locale("", "en"), "en");
    }

    #[test]
    fn content_width_uses_route_defaults_in_automatic_mode() {
        assert_eq!(resolved_content_width(0.0, false, 1280.0), Some(1140.0));
        assert_eq!(resolved_content_width(0.0, false, 1100.0), Some(960.0));
        assert_eq!(resolved_content_width(0.0, false, 800.0), Some(720.0));
        assert_eq!(resolved_content_width(0.0, false, 600.0), Some(540.0));
        assert_eq!(resolved_content_width(0.0, false, 500.0), None);
        assert_eq!(resolved_content_width(0.0, true, 1280.0), None);
        assert_eq!(resolved_content_width(900.0, false, 1280.0), Some(900.0));
        assert_eq!(resolved_content_width(900.0, true, 1280.0), Some(900.0));
        assert_eq!(resolved_content_width(599.0, false, 1280.0), Some(1140.0));
        assert_eq!(resolved_content_width(900.5, false, 1280.0), Some(1140.0));
    }

    #[test]
    fn theme_setting_resolves_explicit_and_system_auto_modes() {
        assert!(resolved_theme_dark("dark", false));
        assert!(!resolved_theme_dark("light", true));
        assert!(resolved_theme_dark("auto", true));
        assert!(!resolved_theme_dark("auto", false));
        assert!(!resolved_theme_dark("unexpected", false));
    }

    #[test]
    fn navigating_to_bucket_starts_server_snapshot_loads() {
        let mut state = AppState::default();
        state.set_route(Route::Bucket {
            id: "aw-watcher-window_host".into(),
        });
        assert!(state.pages.bucket_detail.detail_loader.is_busy());
        assert!(state.pages.bucket_detail.range_loader.is_busy());
        assert_eq!(
            state.pages.bucket_detail.loaded_for.as_deref(),
            Some("aw-watcher-window_host")
        );
    }

    #[test]
    fn only_valid_server_locales_seed_the_immediate_locale_cache() {
        assert_eq!(
            server_locale_for_local_cache(&serde_json::json!({"locale": "ar"})),
            Some("ar")
        );
        assert_eq!(
            server_locale_for_local_cache(&serde_json::json!({"locale": "not-a-locale"})),
            None
        );
        assert_eq!(server_locale_for_local_cache(&serde_json::json!({})), None);
    }

    #[test]
    fn local_landing_redirect_preserves_even_unknown_paths_like_the_router() {
        assert_eq!(
            landing_route_for_local_path(Some("/timeline")),
            Route::Timeline
        );
        match landing_route_for_local_path(Some("/definitely-invalid")) {
            Route::NotFound { path } => assert_eq!(path, "/definitely-invalid"),
            route => panic!("unexpected route: {route:?}"),
        }
        assert_eq!(landing_route_for_local_path(None), Route::Home);
    }
}

pub fn free_port(host: &str) -> u16 {
    std::net::TcpListener::bind((host, 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .unwrap_or(5600)
}
