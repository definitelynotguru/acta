//! Native ports of aw-webui's reusable notification and banner components.
//!
//! The pure decision functions in this module mirror the upstream components'
//! trigger rules exactly. The shell owns placement; settings writes use the
//! same camelCase aw-server keys as upstream's Pinia settings store.

use std::collections::{HashMap, HashSet};

use aw_models::Bucket;
use chrono::{DateTime, Duration, Utc};
use rune::prefs::Prefs;
use rune::tok::TextStyle;
use rune::{Cursor, El, Latest, Link, Span, Tx, col, el, rich, row, spacer, text};
use serde_json::Value;

use crate::AppState;
use crate::model::{Load, buckets_afk, buckets_window};
use crate::routes::{Route, SettingsGroup};
use crate::theme::{AwTheme, awtype as type_};
use crate::updater::Version;

pub const SHORT_BACKOFF_PERIOD_SECONDS: i64 = 24 * 60 * 60;
pub const LONG_BACKOFF_PERIOD_SECONDS: i64 = 5 * 24 * 60 * 60;
pub const BACKOFF_THRESHOLD: u32 = 5;
pub const INITIAL_WAIT_PERIOD_SECONDS: i64 = 7 * 24 * 60 * 60;
pub const USER_POLL_BACKOFF_PERIOD_SECONDS: i64 = 7 * 24 * 60 * 60;
pub const STALE_THRESHOLD_MINUTES: i64 = 5;
pub const WATCHER_DISMISSALS_KEY: &str = "aw-watcher-dismissals";
const PREFS_APP_ID: &str = "net.activitywatch.rune";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PollFollowUp {
    #[default]
    None,
    Positive,
    Negative,
}

/// User-visible transition upstream performs only after its settings POST
/// succeeds. `Bookkeeping` writes have no direct banner transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupWriteEffect {
    Bookkeeping,
    ShowReleaseBanner,
    ReleaseDisabled,
    ShowPollBanner,
    PollDisabled,
    PollSubmittedPositive,
    PollSubmittedNegative,
}

#[derive(Clone, Debug)]
pub struct StartupWriteInput {
    pub server_url: String,
    pub key: String,
    pub value: Value,
    pub previous: Option<Value>,
    pub effect: StartupWriteEffect,
}

#[derive(Clone, Debug)]
pub struct StartupWriteAnswer {
    pub input: StartupWriteInput,
    pub result: Result<(), String>,
}

pub struct State {
    /// One-shot upstream mount-time writes for release/poll backoff state.
    pub release_startup_evaluated: bool,
    pub poll_startup_evaluated: bool,
    pub startup_write_queue: Vec<StartupWriteInput>,
    pub startup_write_loader: Latest<StartupWriteAnswer>,
    /// Independent upstream GitHub latest-release lookup. This is deliberately
    /// separate from Acta's signed self-updater feed: NewReleaseNotification
    /// reminds about upstream ActivityWatch releases even when no installable
    /// updater artifact exists.
    pub release_feed_loader: Latest<Option<(String, Option<DateTime<Utc>>)>>,
    pub release_feed: Option<(String, Option<DateTime<Utc>>)>,
    pub release_feed_checked: bool,
    /// Component-local `isSaving` guards. Upstream ignores clicks while any
    /// save for that notification component is still in flight.
    pub release_saving: bool,
    pub poll_saving: bool,
    /// Component-local upstream `isVisible` state. Mount-time writes latch
    /// these only after their POST succeeds; merely recomputing the stored
    /// deadline would hide the banner because the backoff has already advanced.
    pub release_visible: bool,
    pub poll_visible: bool,
    /// Runtime-only close state. Upstream can hide these banners after having
    /// already advanced their server-side backoff in `mounted`.
    pub release_dismissed_session: bool,
    pub release_follow_up_visible: bool,
    pub poll_dismissed_session: bool,
    pub poll_follow_up: PollFollowUp,
    pub poll_rating: Option<u8>,
    /// Native backing store for upstream's `sessionStorage` key
    /// `aw-watcher-dismissals`.
    pub watcher_dismissed: Vec<String>,
    /// ErrorBoundary alerts are keyed by their message in the native port.
    pub error_dismissed: HashSet<String>,
}

impl Default for State {
    fn default() -> Self {
        // `aw-watcher-dismissals` is sessionStorage upstream, not permanent
        // preferences. Keep the same key while the app session is alive, but
        // always start a new native process with an empty session list.
        let mut session_prefs = Prefs::open(PREFS_APP_ID);
        let _ = session_prefs.remove(WATCHER_DISMISSALS_KEY);
        Self {
            release_startup_evaluated: false,
            poll_startup_evaluated: false,
            startup_write_queue: Vec::new(),
            startup_write_loader: Latest::default(),
            release_feed_loader: Latest::default(),
            release_feed: None,
            release_feed_checked: false,
            release_saving: false,
            poll_saving: false,
            release_visible: false,
            poll_visible: false,
            release_dismissed_session: false,
            release_follow_up_visible: false,
            poll_dismissed_session: false,
            poll_follow_up: PollFollowUp::None,
            poll_rating: None,
            watcher_dismissed: Vec::new(),
            error_dismissed: HashSet::new(),
        }
    }
}

fn upsert_settings_value(settings: &mut Value, key: &str, value: Value) {
    if let Some(object) = settings.as_object_mut() {
        object.insert(key.to_string(), value);
    }
}

fn rollback_settings_value(settings: &mut Value, key: &str, previous: Option<Value>) {
    if let Some(object) = settings.as_object_mut() {
        if let Some(previous) = previous {
            object.insert(key.to_string(), previous);
        } else {
            object.remove(key);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartupWritePlan {
    pub writes: Vec<(String, Value)>,
    pub release_evaluated: bool,
    pub poll_evaluated: bool,
}

/// Decide which mount-time writes upstream's two global notification
/// components would perform. Missing keys are seeded immediately; an existing
/// release key waits until the version metadata request has settled, exactly
/// as the upstream component waits for its independent GitHub request before
/// advancing backoff.
pub fn startup_write_plan(
    settings: &Value,
    current_version: &str,
    latest_version: Option<&str>,
    published_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    updater_settled: bool,
    release_evaluated: bool,
    poll_evaluated: bool,
) -> StartupWritePlan {
    let mut writes = Vec::new();
    let mut release_evaluated = release_evaluated;
    let mut poll_evaluated = poll_evaluated;

    if !poll_evaluated {
        if let Some(value) = user_poll_startup_write(settings, now) {
            writes.push(("userSatisfactionPollData".to_string(), value));
        }
        poll_evaluated = true;
    }

    let release_missing = settings.get("newReleaseCheckData").is_none();
    if !release_evaluated && (release_missing || updater_settled) {
        if let Some(value) = release_startup_write(
            settings,
            Some(current_version),
            latest_version,
            published_at,
            now,
        ) {
            writes.push(("newReleaseCheckData".to_string(), value));
        }
        release_evaluated = true;
    }

    StartupWritePlan {
        writes,
        release_evaluated,
        poll_evaluated,
    }
}

fn number_field(value: &Value, name: &str) -> Option<u64> {
    value.get(name).and_then(Value::as_u64)
}

/// Whether a release settings value is the upstream mount-time write that
/// corresponds to a visible reminder. Comparing the incremented counter keeps
/// later disable/settings writes (which preserve the old counter) distinct.
fn release_startup_write_shows_banner(
    settings: &Value,
    current_version: &str,
    latest_version: Option<&str>,
    published_at: Option<DateTime<Utc>>,
    value: &Value,
    now: DateTime<Utc>,
) -> bool {
    value.get("isEnabled").and_then(Value::as_bool) == Some(true)
        && release_decision(
            settings,
            Some(current_version),
            latest_version,
            published_at,
            now,
        )
        .is_some_and(|decision| {
            decision.visible
                && number_field(value, "timesChecked") == Some(u64::from(decision.times_checked))
                && number_field(value, "howOftenToCheck")
                    == Some(decision.how_often_to_check_seconds as u64)
        })
}

/// Whether a poll settings value is the upstream mount-time write that shows
/// the poll. The counter increment is the distinguishing observable transition.
fn user_poll_startup_write_shows_banner(
    settings: &Value,
    value: &Value,
    now: DateTime<Utc>,
) -> bool {
    user_poll_decision(settings, now).is_some_and(|decision| {
        decision.visible
            && number_field(value, "timesPollIsShown")
                == Some(u64::from(decision.times_poll_is_shown))
            && value.get("isEnabled").and_then(Value::as_bool) == Some(decision.is_enabled)
    })
}

fn startup_write_effect(s: &AppState, key: &str, value: &Value) -> StartupWriteEffect {
    let Some(core) = s.core_ready() else {
        return StartupWriteEffect::Bookkeeping;
    };
    let now = crate::clock::now_utc();
    match key {
        "newReleaseCheckData" => {
            let release = release_offer(s);
            let latest_version = release.as_ref().map(|(version, _)| version.as_str());
            let published_at = release
                .as_ref()
                .and_then(|(_, published)| published.clone());
            if release_startup_write_shows_banner(
                &core.settings,
                &core.server_version,
                latest_version,
                published_at,
                value,
                now,
            ) {
                StartupWriteEffect::ShowReleaseBanner
            } else {
                StartupWriteEffect::Bookkeeping
            }
        }
        "userSatisfactionPollData" => {
            if user_poll_startup_write_shows_banner(&core.settings, value, now) {
                StartupWriteEffect::ShowPollBanner
            } else {
                StartupWriteEffect::Bookkeeping
            }
        }
        _ => StartupWriteEffect::Bookkeeping,
    }
}

fn set_component_saving(state: &mut State, key: &str, saving: bool) {
    match key {
        "newReleaseCheckData" => state.release_saving = saving,
        "userSatisfactionPollData" => state.poll_saving = saving,
        _ => {}
    }
}

fn component_save_in_flight(state: &State, key: &str) -> bool {
    match key {
        "newReleaseCheckData" => state.release_saving,
        "userSatisfactionPollData" => state.poll_saving,
        _ => false,
    }
}

fn enqueue_write(s: &mut AppState, key: &str, value: Value, effect: StartupWriteEffect) {
    let previous = s
        .core_ready()
        .and_then(|core| core.settings.get(key).cloned());
    if let Load::Ready(core) = &mut s.core {
        upsert_settings_value(&mut core.settings, key, value.clone());
    }
    set_component_saving(&mut s.pages.notifications, key, true);
    s.pages
        .notifications
        .startup_write_queue
        .push(StartupWriteInput {
            server_url: s.server_url.clone(),
            key: key.to_string(),
            value,
            previous,
            effect,
        });
    pump_startup_writes(s);
}

/// Queue one upstream mount-time settings write and mirror its optimistic
/// Pinia state immediately. The worker writes one key at a time so concurrent
/// user settings writes never get replaced by notification bookkeeping.
pub fn enqueue_startup_write(s: &mut AppState, key: &str, value: Value) {
    let effect = startup_write_effect(s, key, &value);
    enqueue_write(s, key, value, effect);
}

pub fn pump_startup_writes(s: &mut AppState) {
    if s.pages.notifications.startup_write_loader.is_busy()
        || s.pages.notifications.startup_write_queue.is_empty()
    {
        return;
    }
    let input = s.pages.notifications.startup_write_queue.remove(0);
    s.pages
        .notifications
        .startup_write_loader
        .request(input, |input| {
            let result = crate::api::client_for(&input.server_url).and_then(|client| {
                client
                    .set_setting(&input.key, &input.value)
                    .map_err(|err| err.to_string())
            });
            StartupWriteAnswer { input, result }
        });
}

fn apply_startup_write_effect(state: &mut State, effect: StartupWriteEffect) {
    match effect {
        StartupWriteEffect::Bookkeeping => {}
        StartupWriteEffect::ShowReleaseBanner => {
            state.release_visible = true;
            state.release_dismissed_session = false;
        }
        StartupWriteEffect::ReleaseDisabled => {
            state.release_visible = false;
            state.release_dismissed_session = true;
            state.release_follow_up_visible = true;
        }
        StartupWriteEffect::ShowPollBanner => {
            state.poll_visible = true;
            state.poll_dismissed_session = false;
        }
        StartupWriteEffect::PollDisabled => {
            state.poll_visible = false;
            state.poll_dismissed_session = true;
        }
        StartupWriteEffect::PollSubmittedPositive => {
            state.poll_visible = false;
            state.poll_dismissed_session = true;
            state.poll_follow_up = PollFollowUp::Positive;
        }
        StartupWriteEffect::PollSubmittedNegative => {
            state.poll_visible = false;
            state.poll_dismissed_session = true;
            state.poll_follow_up = PollFollowUp::Negative;
        }
    }
}

/// Apply one finished write. Upstream rolls the optimistic object back when
/// the POST fails; only a successful POST may perform the component's visible
/// transition (`isVisible = true`, follow-up alerts, and their equivalents).
pub fn apply_startup_write_answer(s: &mut AppState, answer: StartupWriteAnswer) {
    let key = answer.input.key.clone();
    let more_for_key = s
        .pages
        .notifications
        .startup_write_queue
        .iter()
        .any(|input| input.key == key);
    if !more_for_key {
        set_component_saving(&mut s.pages.notifications, &key, false);
    }
    if answer.result.is_ok() {
        apply_startup_write_effect(&mut s.pages.notifications, answer.input.effect);
    } else if let Load::Ready(core) = &mut s.core {
        rollback_settings_value(
            &mut core.settings,
            &answer.input.key,
            answer.input.previous.clone(),
        );
    }
    pump_startup_writes(s);
}

fn prefs() -> Prefs {
    Prefs::open(PREFS_APP_ID)
}

fn parse_time(value: Option<&Value>) -> Option<DateTime<Utc>> {
    let value = value?;
    if let Some(raw) = value.as_str() {
        if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
            return Some(parsed.with_timezone(&Utc));
        }
        if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f") {
            return Some(parsed.and_utc());
        }
    }
    value
        .as_i64()
        .and_then(|milliseconds| DateTime::from_timestamp_millis(milliseconds))
}

fn setting_bool<'a>(settings: &'a Value, key: &str, name: &str, default: bool) -> bool {
    settings
        .get(key)
        .and_then(|data| data.get(name))
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

fn setting_u32(settings: &Value, key: &str, name: &str, default: u32) -> u32 {
    settings
        .get(key)
        .and_then(|data| data.get(name))
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(default)
}

fn setting_time(settings: &Value, key: &str, name: &str) -> Option<DateTime<Utc>> {
    settings
        .get(key)
        .and_then(|data| parse_time(data.get(name)))
}

pub(crate) fn parse_github_release_body(body: &str) -> Option<(String, Option<DateTime<Utc>>)> {
    let value: Value = serde_json::from_str(body).ok()?;
    let tag = value.get("tag_name")?.as_str()?;
    let version = clean_version_tag(tag)?;
    let published_at = value
        .get("published_at")
        .and_then(Value::as_str)
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|time| time.with_timezone(&Utc));
    Some((version, published_at))
}

fn fetch_github_release() -> Option<(String, Option<DateTime<Utc>>)> {
    let body = reqwest::blocking::Client::new()
        .get("https://api.github.com/repos/ActivityWatch/activitywatch/releases/latest")
        .header(reqwest::header::USER_AGENT, "Acta")
        .send()
        .ok()?
        .text()
        .ok()?;
    parse_github_release_body(&body)
}

pub(crate) fn start_release_feed_check(s: &mut AppState) {
    if s.pages.notifications.release_feed_checked
        || s.pages.notifications.release_feed_loader.is_busy()
    {
        return;
    }
    s.pages
        .notifications
        .release_feed_loader
        .request((), |()| fetch_github_release());
}

pub(crate) fn apply_release_feed_answer(
    s: &mut AppState,
    answer: Option<(String, Option<DateTime<Utc>>)>,
) {
    s.pages.notifications.release_feed = answer;
    s.pages.notifications.release_feed_checked = true;
}

/// Upstream `cleanVersionTag`: trim, remove `+build` metadata, remove the
/// space-separated server-type suffix, then require valid semver.
pub fn clean_version_tag(tag: &str) -> Option<String> {
    let tag = tag.trim();
    let plus_end = tag.find('+').unwrap_or(tag.len());
    let tag = &tag[..plus_end];
    let space_end = tag.find(' ').unwrap_or(tag.len());
    let tag = &tag[..space_end];
    Version::parse(tag).ok().map(|_| tag.to_string())
}

pub fn has_new_release(current_version: &str, latest_version: &str) -> bool {
    let (Some(current), Some(latest)) = (
        clean_version_tag(current_version).and_then(|v| Version::parse(&v).ok()),
        clean_version_tag(latest_version).and_then(|v| Version::parse(&v).ok()),
    ) else {
        return false;
    };
    current.compare_precedence(&latest) == std::cmp::Ordering::Less
}

pub fn release_is_ready(published_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    published_at.is_some_and(|published| now >= published + Duration::days(7))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseDecision {
    pub visible: bool,
    pub next_check_time: DateTime<Utc>,
    pub how_often_to_check_seconds: i64,
    pub times_checked: u32,
}

/// Exact state transition in upstream NewReleaseNotification.mounted once the
/// deadline has passed and both versions are known. `data_present` models
/// `_storedKeys.includes('newReleaseCheckData')`; a missing key is initialized
/// to the default future deadline and cannot be visible on that first pass.
pub fn release_decision(
    settings: &Value,
    current_version: Option<&str>,
    latest_version: Option<&str>,
    published_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<ReleaseDecision> {
    let data = settings.get("newReleaseCheckData")?;
    if !setting_bool(settings, "newReleaseCheckData", "isEnabled", true) {
        return None;
    }
    let next_check = setting_time(settings, "newReleaseCheckData", "nextCheckTime")?;
    if now < next_check {
        return None;
    }
    let visible = match (current_version, latest_version) {
        (Some(current), Some(latest)) => {
            has_new_release(current, latest) && release_is_ready(published_at, now)
        }
        _ => false,
    };
    let (times_checked, how_often) = if visible {
        let times = setting_u32(settings, "newReleaseCheckData", "timesChecked", 0)
            .saturating_add(1)
            .min(BACKOFF_THRESHOLD);
        let how_often = if times > BACKOFF_THRESHOLD - 1 {
            LONG_BACKOFF_PERIOD_SECONDS
        } else {
            SHORT_BACKOFF_PERIOD_SECONDS
        };
        (times, how_often)
    } else {
        (0, SHORT_BACKOFF_PERIOD_SECONDS)
    };
    let _unchanged_shape = data;
    Some(ReleaseDecision {
        visible,
        next_check_time: now + Duration::seconds(how_often),
        how_often_to_check_seconds: how_often,
        times_checked,
    })
}

/// The conservative visibility predicate available to the shell today. It is
/// exact for users who already have the upstream server key; first-run seeding
/// and advancing the backoff require the central one-shot mutation seam.
pub fn release_banner_due(settings: &Value, now: DateTime<Utc>) -> bool {
    settings.get("newReleaseCheckData").is_some()
        && setting_bool(settings, "newReleaseCheckData", "isEnabled", true)
        && setting_time(settings, "newReleaseCheckData", "nextCheckTime")
            .is_some_and(|next| now >= next)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollDecision {
    pub visible: bool,
    pub times_poll_is_shown: u32,
    pub next_poll_time: DateTime<Utc>,
    pub is_enabled: bool,
}

/// Exact UserSatisfactionPoll.mounted transition for an existing settings key.
pub fn user_poll_decision(settings: &Value, now: DateTime<Utc>) -> Option<PollDecision> {
    settings.get("userSatisfactionPollData")?;
    if !setting_bool(settings, "userSatisfactionPollData", "isEnabled", true) {
        return None;
    }
    let shown = setting_u32(settings, "userSatisfactionPollData", "timesPollIsShown", 0);
    if shown >= 3 {
        return Some(PollDecision {
            visible: false,
            times_poll_is_shown: shown,
            next_poll_time: setting_time(settings, "userSatisfactionPollData", "nextPollTime")
                .unwrap_or(now),
            is_enabled: false,
        });
    }
    let next = setting_time(settings, "userSatisfactionPollData", "nextPollTime")?;
    if now < next {
        return None;
    }
    let times_poll_is_shown = shown + 1;
    Some(PollDecision {
        visible: true,
        times_poll_is_shown,
        next_poll_time: now + Duration::seconds(USER_POLL_BACKOFF_PERIOD_SECONDS),
        is_enabled: times_poll_is_shown < 3,
    })
}

pub fn user_poll_banner_due(settings: &Value, now: DateTime<Utc>) -> bool {
    settings.get("userSatisfactionPollData").is_some()
        && setting_bool(settings, "userSatisfactionPollData", "isEnabled", true)
        && setting_u32(settings, "userSatisfactionPollData", "timesPollIsShown", 0) < 3
        && setting_time(settings, "userSatisfactionPollData", "nextPollTime")
            .is_some_and(|next| now >= next)
}

/// `JSON.stringify(moment())`/`Moment.toJSON()` uses ISO-8601 UTC with a `Z`
/// designator. Keep the server-side wire values in that shape because other
/// upstream web clients may read the same settings keys.
fn moment_wire_time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Default object upstream creates for the first run. Keeping this exact shape
/// here makes the central one-shot persistence seam a small mechanical wiring.
pub fn default_new_release_check_data(now: DateTime<Utc>) -> Value {
    serde_json::json!({
        "isEnabled": true,
        "nextCheckTime": moment_wire_time(now + Duration::seconds(SHORT_BACKOFF_PERIOD_SECONDS)),
        "howOftenToCheck": SHORT_BACKOFF_PERIOD_SECONDS,
        "timesChecked": 0,
    })
}

pub fn default_user_poll_data(now: DateTime<Utc>) -> Value {
    serde_json::json!({
        "isEnabled": true,
        "nextPollTime": moment_wire_time(now + Duration::seconds(INITIAL_WAIT_PERIOD_SECONDS)),
        "timesPollIsShown": 0,
    })
}

/// Write upstream NewReleaseNotification performs during `mounted`, given the
/// already fetched version metadata. This is the exact handoff point for the
/// central core-load/updater-completion seam.
pub fn release_startup_write(
    settings: &Value,
    current_version: Option<&str>,
    latest_version: Option<&str>,
    published_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<Value> {
    if settings.get("newReleaseCheckData").is_none() {
        return Some(default_new_release_check_data(now));
    }
    let decision = release_decision(settings, current_version, latest_version, published_at, now)?;
    let value = setting_with(
        settings.get("newReleaseCheckData"),
        serde_json::json!({
            "isEnabled": true,
            "nextCheckTime": moment_wire_time(decision.next_check_time),
            "howOftenToCheck": decision.how_often_to_check_seconds,
            "timesChecked": decision.times_checked,
        }),
    );
    Some(value)
}

/// Write upstream UserSatisfactionPoll performs during `mounted`. This is the
/// exact handoff point for the central settings-load seam.
pub fn user_poll_startup_write(settings: &Value, now: DateTime<Utc>) -> Option<Value> {
    if settings.get("userSatisfactionPollData").is_none() {
        return Some(default_user_poll_data(now));
    }
    if !setting_bool(settings, "userSatisfactionPollData", "isEnabled", true) {
        return None;
    }
    let shown = setting_u32(settings, "userSatisfactionPollData", "timesPollIsShown", 0);
    if shown >= 3 {
        return Some(setting_with(
            settings.get("userSatisfactionPollData"),
            serde_json::json!({"isEnabled": false}),
        ));
    }
    let decision = user_poll_decision(settings, now)?;
    Some(setting_with(
        settings.get("userSatisfactionPollData"),
        serde_json::json!({
            "timesPollIsShown": decision.times_poll_is_shown,
            "nextPollTime": moment_wire_time(decision.next_poll_time),
            "isEnabled": decision.is_enabled,
        }),
    ))
}

#[derive(Clone, Debug, PartialEq)]
pub struct UncategorizedVisibility {
    pub visible: bool,
    pub ratio: f64,
    pub total_seconds: f64,
}

/// Exact UncategorizedNotification visibility rule. `has_category_filter` is
/// the presence of the route's `category` query parameter in upstream.
pub fn uncategorized_visibility(
    settings: Option<&Value>,
    uncategorized_seconds: f64,
    total_seconds: f64,
    has_category_filter: bool,
) -> UncategorizedVisibility {
    let enabled = settings
        .and_then(|cfg| cfg.get("isEnabled"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let min_total = settings
        .and_then(|cfg| cfg.get("minTotalSeconds"))
        .and_then(Value::as_f64)
        .unwrap_or(60.0 * 60.0);
    let min_ratio = settings
        .and_then(|cfg| cfg.get("minRatio"))
        .and_then(Value::as_f64)
        .unwrap_or(0.3);
    let ratio = if total_seconds != 0.0 {
        uncategorized_seconds / total_seconds
    } else {
        0.0
    };
    UncategorizedVisibility {
        visible: enabled && total_seconds > min_total && ratio > min_ratio && !has_category_filter,
        ratio,
        total_seconds,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaleWatcher {
    pub watcher_type: &'static str,
    pub name: &'static str,
    pub minutes_ago: i64,
}

/// Exact WatcherLivenessBanner stale-selection algorithm for one host.
pub fn stale_watchers(
    buckets: &HashMap<String, Bucket>,
    host: &str,
    dismissed: &HashSet<String>,
    now: DateTime<Utc>,
) -> Vec<StaleWatcher> {
    let stale_ms = STALE_THRESHOLD_MINUTES * 60 * 1000;
    let window_ids = buckets_window(buckets, host);
    let afk_ids = buckets_afk(buckets, host);
    let all_core = window_ids
        .iter()
        .chain(afk_ids.iter())
        .cloned()
        .collect::<Vec<_>>();
    if all_core.is_empty() {
        return Vec::new();
    }
    let last_updated_ms = |id: &str| -> i64 {
        buckets
            .get(id)
            .and_then(|bucket| bucket.last_updated)
            .map(|time| time.timestamp_millis())
            .unwrap_or(0)
    };
    let now_ms = now.timestamp_millis();
    let has_current = all_core.iter().any(|id| {
        let updated = last_updated_ms(id);
        updated != 0 && now_ms - updated < stale_ms
    });
    if !has_current {
        return Vec::new();
    }
    let mut result = Vec::new();
    for (watcher_type, name, ids) in [
        ("window", "aw-watcher-window", window_ids),
        ("afk", "aw-watcher-afk", afk_ids),
    ] {
        if dismissed.contains(&format!("{host}:{watcher_type}")) || ids.is_empty() {
            continue;
        }
        let most_recent = ids.iter().map(|id| last_updated_ms(id)).max().unwrap_or(0);
        if most_recent == 0 {
            continue;
        }
        let age_ms = now_ms - most_recent;
        if age_ms >= stale_ms {
            result.push(StaleWatcher {
                watcher_type,
                name,
                minutes_ago: (age_ms as f64 / 60_000.0).round() as i64,
            });
        }
    }
    result
}

/// ErrorBoundary's message normalization. `ERR_CANCELED` is intentionally
/// swallowed upstream and returns `None` here.
pub fn error_boundary_message(
    code: Option<&str>,
    response_message: Option<&str>,
    name: Option<&str>,
    message: Option<&str>,
    fallback: &str,
) -> Option<String> {
    if code == Some("ERR_CANCELED") {
        return None;
    }
    if let Some(response_message) = response_message {
        return Some(response_message.to_string());
    }
    if let (Some(name), Some(message)) = (name, message) {
        return Some(format!(
            "{name}: {message}.\n\t\t\t\tSee dev console (F12) and/or server logs for more info."
        ));
    }
    Some(fallback.to_string())
}

fn alert_colors(variant: AlertVariant, t: AwTheme) -> (rune::Color, rune::Color, rune::Color) {
    let fg = alert_tone(variant, t);
    (fg, fg.alpha(0.10), fg.alpha(0.35))
}

fn alert_tone(variant: AlertVariant, t: AwTheme) -> rune::Color {
    match variant {
        AlertVariant::Info => t.primary,
        AlertVariant::Success => t.success,
        AlertVariant::Warning => t.warning,
        AlertVariant::Danger => t.danger,
    }
}

#[derive(Clone, Copy)]
enum AlertVariant {
    Info,
    Success,
    Warning,
    Danger,
}

fn alert_shell(key: impl Into<String>, variant: AlertVariant, t: AwTheme) -> El {
    let fg = alert_tone(variant, t);
    col()
        .key(key.into())
        .w_full()
        .my(8.0)
        .radius(4.0)
        .fill(fg.alpha(0.10))
        .border_sides([0.0, 0.0, 0.0, 3.0], fg)
        .px(12.0)
        .py(9.0)
}

fn alert_color(variant: AlertVariant, t: AwTheme) -> rune::Color {
    alert_tone(variant, t)
}

fn close_button(
    key: impl Into<String>,
    color: rune::Color,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    text("×")
        .font(TextStyle::new(20.0, 700.0).lh(20.0))
        .color(color)
        .key(key.into())
        .role("button")
        .label("Close")
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(4.0)
        .focus_ring(2.0, 2.0, color)
        .on_press(action)
}

fn alert_link(
    key: impl Into<String>,
    label: &'static str,
    color: rune::Color,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    text(label)
        .font(type_::body())
        .color(color)
        .key(key.into())
        .role("link")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(action)
}

fn body_text(content: impl Into<String>, color: rune::Color) -> El {
    text(content.into()).font(type_::body()).color(color).wrap()
}

fn open_url_action(url: &'static str) -> impl Fn(&mut AppState, &mut Tx) + 'static {
    move |_s: &mut AppState, tx: &mut Tx| {
        let _ = tx.open_url(url);
    }
}

enum Part {
    Word(&'static str),
    Link(&'static str, &'static str, &'static str),
}

fn flow(parts: &[Part], color: rune::Color, link_color: rune::Color) -> El {
    let mut content = String::new();
    let mut spans = Vec::new();
    let mut links = Vec::new();
    let mut urls = Vec::new();
    for part in parts {
        let (text_part, link) = match part {
            Part::Word(word) => (*word, None),
            Part::Link(key, label, url) => (*label, Some((*key, *url))),
        };
        let start = content.len();
        content.push_str(text_part);
        let end = content.len();
        if let Some((key, url)) = link {
            spans.push(Span::new(start, end).color(link_color));
            links.push(Link::new(start..end, key).href(url));
            urls.push((key, url));
        }
    }
    let mut out = rich(content, spans)
        .font(type_::small())
        .color(color)
        .w_full()
        .wrap();
    for link in links {
        out = out.link(link);
    }
    out.on_link(move |_s: &mut AppState, id: &str, tx: &mut Tx| {
        if let Some((_, url)) = urls.iter().find(|(key, _)| *key == id) {
            let _ = tx.open_url(url);
        }
    })
}

fn bullet(parts: &[Part], color: rune::Color, link_color: rune::Color) -> El {
    row()
        .items_start()
        .w_full()
        .child(
            el().w(14.0)
                .h(20.0)
                .center()
                .child(el().size(4.5, 4.5).radius(2.5).fill(color)),
        )
        .child(flow(parts, color, link_color).grow(1.0).shrink().min_w(0.0))
}

fn setting_with(server_value: Option<&Value>, patch: Value) -> Value {
    let mut object = server_value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Value::Object(patch) = patch {
        for (key, value) in patch {
            object.insert(key, value);
        }
    }
    Value::Object(object)
}

fn persist_setting(
    s: &mut AppState,
    key: &'static str,
    value: Value,
    effect: StartupWriteEffect,
) -> bool {
    if s.core_ready().is_none() || component_save_in_flight(&s.pages.notifications, key) {
        return false;
    }
    // Upstream awaits the POST before changing follow-up visibility, while the
    // Pinia value itself is optimistic. Queueing keeps the native UI
    // non-blocking; `apply_startup_write_answer` performs `effect` on success
    // and rolls the settings object back on rejection.
    enqueue_write(s, key, value, effect);
    true
}

fn disable_release_check(s: &mut AppState) {
    let existing = s
        .core_ready()
        .and_then(|core| core.settings.get("newReleaseCheckData"));
    let value = setting_with(existing, serde_json::json!({"isEnabled": false}));
    let _ = persist_setting(
        s,
        "newReleaseCheckData",
        value,
        StartupWriteEffect::ReleaseDisabled,
    );
}

fn disable_poll(s: &mut AppState) {
    let existing = s
        .core_ready()
        .and_then(|core| core.settings.get("userSatisfactionPollData"));
    let value = setting_with(existing, serde_json::json!({"isEnabled": false}));
    let _ = persist_setting(
        s,
        "userSatisfactionPollData",
        value,
        StartupWriteEffect::PollDisabled,
    );
}

fn submit_poll(s: &mut AppState) {
    let rating = s.pages.notifications.poll_rating;
    let existing = s
        .core_ready()
        .and_then(|core| core.settings.get("userSatisfactionPollData"));
    let value = setting_with(existing, serde_json::json!({"isEnabled": false}));
    // parseInt(null) is NaN in upstream and therefore follows the negative path.
    let effect = if rating.is_some_and(|rating| rating >= 6) {
        StartupWriteEffect::PollSubmittedPositive
    } else {
        StartupWriteEffect::PollSubmittedNegative
    };
    let _ = persist_setting(s, "userSatisfactionPollData", value, effect);
}

fn release_offer(s: &AppState) -> Option<(String, Option<DateTime<Utc>>)> {
    s.pages.notifications.release_feed.clone()
}

/// Upstream's close button is only `isVisible = false`: the mount-time write
/// has already advanced the backoff, so closing must not increment it again.
fn dismiss_release_banner(s: &mut AppState) {
    s.pages.notifications.release_visible = false;
    s.pages.notifications.release_dismissed_session = true;
}

/// Upstream's poll close button likewise performs no additional server write.
fn dismiss_poll_banner(s: &mut AppState) {
    s.pages.notifications.poll_visible = false;
    s.pages.notifications.poll_dismissed_session = true;
}

fn notification_label(locale: &str, key: &'static str) -> &'static str {
    crate::i18n::tr(locale, key)
}

fn release_available_text(locale: &str, version: &str) -> String {
    crate::i18n::interpolate(
        notification_label(locale, "ui.release.newAvailable"),
        &[("version", version)],
    )
}

fn new_release_banner(s: &AppState, locale: &str, t: AwTheme) -> El {
    let mut root = col().key("new-release-notification-root").w_full();
    let color = alert_color(AlertVariant::Info, t);
    let visible =
        s.pages.notifications.release_visible && !s.pages.notifications.release_dismissed_session;
    if visible {
        let Some((latest_version, _)) = release_offer(s) else {
            return root;
        };
        let content_row = row()
            .w_full()
            .wrap()
            .center_y()
            .child(body_text(
                format!("{} ", release_available_text(locale, &latest_version)),
                color,
            ))
            .child(alert_link(
                "release-download-link",
                notification_label(locale, "ui.release.download"),
                color,
                open_url_action("https://activitywatch.net/downloads/"),
            ))
            .child(body_text(
                format!(
                    ", {} ",
                    notification_label(locale, "ui.release.disablePrefix")
                ),
                color,
            ))
            .child(alert_link(
                "release-disable-link",
                notification_label(locale, "ui.release.disable"),
                color,
                |s: &mut AppState, _tx: &mut Tx| disable_release_check(s),
            ))
            .child(body_text(
                format!(
                    " {}",
                    notification_label(locale, "ui.release.disableSuffix")
                ),
                color,
            ));
        root = root.child(
            alert_shell("new-release-notification", AlertVariant::Info, t).child(
                row()
                    .w_full()
                    .items_start()
                    .child(content_row.grow(1.0).shrink().min_w(0.0))
                    .child(close_button(
                        "release-notification-close",
                        color,
                        |s: &mut AppState, _tx: &mut Tx| dismiss_release_banner(s),
                    )),
            ),
        );
    }
    if s.pages.notifications.release_follow_up_visible {
        let success = alert_color(AlertVariant::Success, t);
        root = root.child(
            alert_shell("new-release-disabled-followup", AlertVariant::Success, t).child(
                row()
                    .w_full()
                    .items_start()
                    .child(
                        row()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .wrap()
                            .child(body_text(
                                format!("{} ", notification_label(locale, "ui.release.disabled")),
                                success,
                            ))
                            .child(alert_link(
                                "release-settings-page-link",
                                notification_label(locale, "ui.release.settingsPage"),
                                success,
                                |s: &mut AppState, _tx: &mut Tx| {
                                    s.pages.notifications.release_follow_up_visible = false;
                                    s.set_route(Route::Settings {
                                        group: SettingsGroup::General,
                                        builder_open: false,
                                    });
                                },
                            ))
                            .child(body_text(".", success)),
                    )
                    .child(close_button(
                        "release-followup-close",
                        success,
                        |s: &mut AppState, _tx: &mut Tx| {
                            s.pages.notifications.release_follow_up_visible = false;
                        },
                    )),
            ),
        );
    }
    let _ = t;
    root
}

fn radio_option(index: u8, selected: Option<u8>, color: rune::Color, t: AwTheme) -> El {
    let selected_here = selected == Some(index);
    col()
        .key(format!("poll-option-{index}"))
        .w(30.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            // The upstream label wraps each radio's number, so the whole small
            // option group is clickable rather than only the circular input.
            s.pages.notifications.poll_rating = Some(index);
        })
        .child(
            el().key(format!("poll-radio-{index}"))
                .size(16.0, 16.0)
                .radius(8.0)
                .border(1.0, color)
                .fill(if selected_here { color } else { t.surface })
                .focus_ring(2.0, 2.0, t.primary)
                .role("radio")
                .label(format!("Rating {index}"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.notifications.poll_rating = Some(index);
                })
                .on_key(move |s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
                    let next = match ev.key {
                        rune::Key::Left | rune::Key::Up => {
                            if index == 1 {
                                10
                            } else {
                                index - 1
                            }
                        }
                        rune::Key::Right | rune::Key::Down => {
                            if index == 10 {
                                1
                            } else {
                                index + 1
                            }
                        }
                        _ => return false,
                    };
                    s.pages.notifications.poll_rating = Some(next);
                    tx.focus(format!("poll-radio-{next}"), true);
                    true
                }),
        )
        .child(
            text(index.to_string())
                .font(type_::small())
                .color(color)
                .mt(3.0),
        )
}

fn small_button(
    key: &'static str,
    label: &'static str,
    color: rune::Color,
    fill: rune::Color,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    text(label)
        .font(type_::tab())
        .color(color)
        .key(key)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(2.0)
        .fill(fill)
        .border(1.0, fill)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(action)
}

fn positive_follow_up(locale: &str, color: rune::Color, link: rune::Color) -> El {
    col()
        .w_full()
        .gap(2.0)
        .child(
            text(format!(
                "{}\n{}",
                notification_label(locale, "ui.userPoll.positiveIntro"),
                notification_label(locale, "ui.userPoll.positiveHelp")
            ))
            .font(type_::body())
            .color(color)
            .wrap(),
        )
        .child(bullet(
            &[
                Part::Word(notification_label(locale, "ui.userPoll.support")),
                Part::Word(" "),
                Part::Link(
                    "poll-patreon",
                    "Patreon",
                    "https://www.patreon.com/erikbjare",
                ),
                Part::Word(" / "),
                Part::Link(
                    "poll-open-collective",
                    "Open Collective",
                    "https://opencollective.com/activitywatch",
                ),
            ],
            color,
            link,
        ))
        .child(bullet(
            &[Part::Word(notification_label(
                locale,
                "ui.userPoll.tellFriends",
            ))],
            color,
            link,
        ))
        .child(bullet(
            &[
                Part::Word(notification_label(locale, "ui.userPoll.social")),
                Part::Word(" "),
                Part::Link(
                    "poll-twitter",
                    "Twitter",
                    "https://twitter.com/ActivityWatchIt",
                ),
                Part::Word(" / "),
                Part::Link(
                    "poll-facebook",
                    "Facebook",
                    "https://www.facebook.com/ActivityWatch",
                ),
            ],
            color,
            link,
        ))
        .child(bullet(
            &[
                Part::Word(notification_label(locale, "ui.userPoll.rate")),
                Part::Word(" "),
                Part::Link(
                    "poll-alternativeto",
                    "AlternativeTo",
                    "https://alternativeto.net/software/activitywatch/about/",
                ),
                Part::Word(" / "),
                Part::Link(
                    "poll-google-play",
                    "Google Play Store",
                    "https://play.google.com/store/apps/details?id=net.activitywatch.android",
                ),
            ],
            color,
            link,
        ))
        .child(bullet(
            &[
                Part::Word(notification_label(locale, "ui.userPoll.join")),
                Part::Word(" "),
                Part::Link("poll-discord", "Discord", "https://discord.gg/vDskV9q"),
            ],
            color,
            link,
        ))
        .child(bullet(
            &[
                Part::Word(notification_label(locale, "ui.userPoll.newsletter")),
                Part::Word(" "),
                Part::Link("poll-newsletter", "newsletter", "http://eepurl.com/cTU6QX"),
            ],
            color,
            link,
        ))
}

fn negative_follow_up(locale: &str, color: rune::Color, link: rune::Color) -> El {
    col()
        .w_full()
        .gap(2.0)
        .child(
            text(notification_label(locale, "ui.userPoll.negativeIntro"))
                .font(type_::body())
                .color(color)
                .wrap(),
        )
        .child(bullet(
            &[
                Part::Word(notification_label(locale, "ui.userPoll.feedback")),
                Part::Word(" "),
                Part::Link(
                    "poll-feedback-form",
                    "feedback form",
                    "https://forms.gle/q2N9K5RoERBV8kqPA",
                ),
            ],
            color,
            link,
        ))
        .child(bullet(
            &[
                Part::Word(notification_label(locale, "ui.userPoll.vote")),
                Part::Word(" "),
                Part::Link(
                    "poll-forum",
                    "forum",
                    "https://forum.activitywatch.net/c/features",
                ),
            ],
            color,
            link,
        ))
}

fn user_poll_banner(s: &AppState, locale: &str, t: AwTheme) -> El {
    let mut root = col().key("user-satisfaction-poll-root").w_full();
    let color = alert_color(AlertVariant::Info, t);
    let visible =
        s.pages.notifications.poll_visible && !s.pages.notifications.poll_dismissed_session;
    if visible {
        let mut options = row().w_full().justify_between().px(20.0).py(7.0);
        for index in 1..=10u8 {
            options = options.child(radio_option(
                index,
                s.pages.notifications.poll_rating,
                color,
                t,
            ));
        }
        root = root.child(
            alert_shell("user-satisfaction-poll", AlertVariant::Info, t)
                .child(
                    row()
                        .w_full()
                        .items_start()
                        .child(
                            text(notification_label(locale, "ui.userPoll.question"))
                                .font(type_::body())
                                .color(color)
                                .wrap()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(close_button(
                            "user-poll-close",
                            color,
                            |s: &mut AppState, _tx: &mut Tx| dismiss_poll_banner(s),
                        )),
                )
                .child(options)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(alert_link(
                            "user-poll-dont-show-again",
                            notification_label(locale, "ui.userPoll.dontShowAgain"),
                            color,
                            |s: &mut AppState, _tx: &mut Tx| disable_poll(s),
                        ))
                        .child(spacer())
                        .child(small_button(
                            "user-poll-submit",
                            notification_label(locale, "ui.userPoll.submit"),
                            t.on_selection,
                            t.primary,
                            |s: &mut AppState, _tx: &mut Tx| submit_poll(s),
                        )),
                ),
        );
    }
    let follow_up = s.pages.notifications.poll_follow_up;
    if follow_up != PollFollowUp::None {
        let body = if follow_up == PollFollowUp::Positive {
            positive_follow_up(locale, color, color)
        } else {
            negative_follow_up(locale, color, color)
        };
        root = root.child(
            alert_shell("user-poll-followup", AlertVariant::Info, t).child(
                row()
                    .w_full()
                    .items_start()
                    .child(body.grow(1.0).shrink().min_w(0.0))
                    .child(close_button(
                        "user-poll-followup-close",
                        color,
                        |s: &mut AppState, _tx: &mut Tx| {
                            s.pages.notifications.poll_follow_up = PollFollowUp::None;
                        },
                    )),
            ),
        );
    }
    root
}

fn watcher_banner(stale: &StaleWatcher, color: rune::Color, t: AwTheme) -> El {
    let minutes = if stale.minutes_ago == 1 {
        "1 minute".to_string()
    } else {
        format!("{} minutes", stale.minutes_ago)
    };
    alert_shell(
        format!("watcher-stale-{}", stale.watcher_type),
        AlertVariant::Warning,
        t,
    )
    .child(
        row()
            .w_full()
            .items_start()
            .child(
                row()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap()
                    .center_y()
                    .child(
                        text("Watcher stopped:")
                            .font(TextStyle::new(16.0, 700.0).lh(24.0))
                            .color(color),
                    )
                    .child(body_text(
                        format!(
                            " {} last reported {minutes} ago. Check the tray icon or ",
                            stale.name
                        ),
                        color,
                    ))
                    .child(alert_link(
                        format!("watcher-troubleshooting-link-{}", stale.watcher_type),
                        "restart the watcher",
                        color,
                        open_url_action(
                            "https://docs.activitywatch.net/en/latest/troubleshooting.html",
                        ),
                    ))
                    .child(body_text(".", color)),
            )
            .child(close_button(
                format!("watcher-dismiss-{}", stale.watcher_type),
                color,
                {
                    let watcher_type = stale.watcher_type;
                    move |s: &mut AppState, _tx: &mut Tx| {
                        let host = match &s.route {
                            Route::Activity { host, .. } => host.clone(),
                            _ => return,
                        };
                        let key = format!("{host}:{watcher_type}");
                        if !s.pages.notifications.watcher_dismissed.contains(&key) {
                            s.pages.notifications.watcher_dismissed.push(key);
                        }
                        let _ = prefs().set(
                            WATCHER_DISMISSALS_KEY,
                            &s.pages.notifications.watcher_dismissed,
                        );
                    }
                },
            )),
    )
}

pub(crate) fn watcher_liveness(s: &AppState, t: AwTheme) -> El {
    let mut root = col().key("watcher-liveness-root").w_full();
    let Route::Activity { host, .. } = &s.route else {
        return root;
    };
    let Some(core) = s.core_ready() else {
        return root;
    };
    let dismissed = s
        .pages
        .notifications
        .watcher_dismissed
        .iter()
        .cloned()
        .collect::<HashSet<_>>();
    let color = alert_color(AlertVariant::Warning, t);
    for stale in stale_watchers(&core.buckets, host, &dismissed, crate::clock::now_utc()) {
        root = root.child(watcher_banner(&stale, color, t));
    }
    root
}

fn error_boundary(s: &AppState, t: AwTheme) -> El {
    let mut root = col().key("error-boundary-root").w_full();
    let Load::Error(message) = &s.core else {
        return root;
    };
    if s.pages.notifications.error_dismissed.contains(message) {
        return root;
    }
    let color = alert_color(AlertVariant::Danger, t);
    let key_message = message.clone();
    root = root.child(
        alert_shell("error-boundary-alert", AlertVariant::Danger, t).child(
            row()
                .w_full()
                .items_start()
                .child(
                    body_text(message.clone(), color)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(close_button(
                    "error-boundary-close",
                    color,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.pages
                            .notifications
                            .error_dismissed
                            .insert(key_message.clone());
                    },
                )),
        ),
    );
    root
}

/// Global banner placement from upstream `App.vue`: ErrorBoundary alerts,
/// UserSatisfactionPoll, NewReleaseNotification, then the routed view. The
/// watcher banner belongs to Activity.vue immediately before the uncategorized
/// hint, which is already rendered inside the Activity page.
pub fn view(s: &AppState, _t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let mut root = col().key("global-notifications").w_full();
    if !matches!(s.route, Route::Home) {
        root = root.child(error_boundary(s, _t));
    }
    root.child(user_poll_banner(s, &locale, _t))
        .child(if cfg!(target_os = "android") {
            col().key("release-notification-disabled-android")
        } else {
            new_release_banner(s, &locale, _t)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_models::{Bucket, BucketMetadata};
    use chrono::TimeZone;

    fn at(day: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_700_000_000 + day * 86_400, 0).unwrap()
    }

    fn bucket(id: &str, bucket_type: &str, host: &str, updated: Option<DateTime<Utc>>) -> Bucket {
        Bucket {
            bid: None,
            id: id.into(),
            created: None,
            _type: bucket_type.into(),
            client: "test".into(),
            hostname: host.into(),
            data: serde_json::Map::new(),
            metadata: BucketMetadata::default(),
            events: None,
            last_updated: updated,
        }
    }

    #[test]
    fn clean_version_tag_matches_upstream_suffix_rules() {
        assert_eq!(clean_version_tag(" v0.8.1+c6433ea "), Some("v0.8.1".into()));
        assert_eq!(clean_version_tag("v0.8.0 (rust)"), Some("v0.8.0".into()));
        // Like `semver.valid`, incomplete versions fail closed.
        assert_eq!(clean_version_tag("v0.8.dev+c6433ea"), None);
        assert!(has_new_release("v0.8.0 (rust)", "v0.9.0+build"));
        assert!(!has_new_release("not semver", "v0.9.0"));
    }

    #[test]
    fn github_release_response_uses_cleaned_tag_and_publish_time() {
        let parsed = parse_github_release_body(
            r#"{"tag_name":"v0.13.2+build","published_at":"2026-01-02T03:04:05Z"}"#,
        )
        .expect("release");
        assert_eq!(parsed.0, "v0.13.2");
        assert_eq!(
            parsed.1,
            Some("2026-01-02T03:04:05Z".parse::<DateTime<Utc>>().unwrap())
        );
    }

    #[test]
    fn release_decision_uses_short_then_long_backoff_after_five_shows() {
        let now = at(0);
        let settings = serde_json::json!({
            "newReleaseCheckData": {
                "isEnabled": true,
                "nextCheckTime": (now - Duration::seconds(1)).to_rfc3339(),
                "timesChecked": 4,
                "howOftenToCheck": SHORT_BACKOFF_PERIOD_SECONDS
            }
        });
        let decision = release_decision(
            &settings,
            Some("v0.8.0"),
            Some("v0.9.0"),
            Some(now - Duration::days(8)),
            now,
        )
        .unwrap();
        assert!(decision.visible);
        assert_eq!(decision.times_checked, 5);
        assert_eq!(
            decision.how_often_to_check_seconds,
            LONG_BACKOFF_PERIOD_SECONDS
        );
        assert_eq!(decision.next_check_time, now + Duration::days(5));
    }

    #[test]
    fn release_requires_deadline_and_seven_day_age() {
        let now = at(0);
        let settings = serde_json::json!({
            "newReleaseCheckData": {
                "isEnabled": true,
                "nextCheckTime": (now - Duration::seconds(1)).to_rfc3339(),
                "timesChecked": 0
            }
        });
        let decision = release_decision(
            &settings,
            Some("v0.8.0"),
            Some("v0.9.0"),
            Some(now - Duration::days(6)),
            now,
        )
        .unwrap();
        assert!(!decision.visible);
        assert_eq!(decision.times_checked, 0);
        assert_eq!(
            decision.how_often_to_check_seconds,
            SHORT_BACKOFF_PERIOD_SECONDS
        );
    }

    #[test]
    fn poll_decision_increments_backoff_and_disables_after_third_show() {
        let now = at(0);
        let settings = serde_json::json!({
            "userSatisfactionPollData": {
                "isEnabled": true,
                "nextPollTime": (now - Duration::seconds(1)).to_rfc3339(),
                "timesPollIsShown": 2
            }
        });
        let decision = user_poll_decision(&settings, now).unwrap();
        assert!(decision.visible);
        assert_eq!(decision.times_poll_is_shown, 3);
        assert!(!decision.is_enabled);
        assert_eq!(decision.next_poll_time, now + Duration::days(7));
    }

    #[test]
    fn notification_copy_uses_upstream_locale_catalogs() {
        assert_eq!(
            release_available_text("de", "0.9.0"),
            "Eine neue Version, v0.9.0, ist verfügbar zum"
        );
        assert_eq!(notification_label("fr", "ui.userPoll.submit"), "Envoyer");
        assert_eq!(
            notification_label("en", "ui.userPoll.dontShowAgain"),
            "Don't show again"
        );
    }

    #[test]
    fn startup_write_plan_waits_for_release_version_check_but_not_missing_keys() {
        let now = at(0);
        let missing = serde_json::json!({});
        let plan = startup_write_plan(&missing, "v0.8.0", None, None, now, false, false, false);
        assert_eq!(plan.writes.len(), 2);
        assert!(plan.release_evaluated);
        assert!(plan.poll_evaluated);

        let existing = serde_json::json!({
            "newReleaseCheckData": {
                "isEnabled": true,
                "nextCheckTime": (now - Duration::seconds(1)).to_rfc3339(),
                "timesChecked": 0
            },
            "userSatisfactionPollData": {
                "isEnabled": true,
                "nextPollTime": (now - Duration::seconds(1)).to_rfc3339(),
                "timesPollIsShown": 0
            }
        });
        let waiting = startup_write_plan(&existing, "v0.8.0", None, None, now, false, false, false);
        assert_eq!(waiting.writes.len(), 1);
        assert!(!waiting.release_evaluated);
        assert!(waiting.poll_evaluated);
        let settled = startup_write_plan(
            &existing,
            "v0.8.0",
            Some("v0.9.0"),
            Some(now - Duration::days(8)),
            now,
            true,
            false,
            false,
        );
        assert_eq!(settled.writes.len(), 2);
        assert!(settled.release_evaluated);
    }

    #[test]
    fn optimistic_settings_write_rolls_back_missing_and_previous_values() {
        let mut settings = serde_json::json!({"existing": 1});
        upsert_settings_value(
            &mut settings,
            "newReleaseCheckData",
            serde_json::json!({"x": 2}),
        );
        assert_eq!(settings["newReleaseCheckData"], serde_json::json!({"x": 2}));
        rollback_settings_value(&mut settings, "newReleaseCheckData", None);
        assert!(settings.get("newReleaseCheckData").is_none());
        upsert_settings_value(&mut settings, "existing", serde_json::json!(3));
        rollback_settings_value(&mut settings, "existing", Some(serde_json::json!(1)));
        assert_eq!(settings["existing"], serde_json::json!(1));
    }

    #[test]
    fn startup_writes_seed_upstream_default_keys() {
        let now = at(0);
        let settings = serde_json::json!({});
        let release = release_startup_write(&settings, None, None, None, now).unwrap();
        assert_eq!(release["isEnabled"], true);
        assert_eq!(release["timesChecked"], 0);
        assert_eq!(
            release["nextCheckTime"],
            moment_wire_time(now + Duration::days(1))
        );
        let poll = user_poll_startup_write(&settings, now).unwrap();
        assert_eq!(poll["isEnabled"], true);
        assert_eq!(poll["timesPollIsShown"], 0);
        assert_eq!(
            poll["nextPollTime"],
            moment_wire_time(now + Duration::days(7))
        );
    }

    #[test]
    fn startup_write_visibility_is_detected_only_for_incremented_mount_writes() {
        let now = at(0);
        let settings = serde_json::json!({
            "newReleaseCheckData": {
                "isEnabled": true,
                "nextCheckTime": (now - Duration::seconds(1)).to_rfc3339(),
                "timesChecked": 0,
                "howOftenToCheck": SHORT_BACKOFF_PERIOD_SECONDS
            },
            "userSatisfactionPollData": {
                "isEnabled": true,
                "nextPollTime": (now - Duration::seconds(1)).to_rfc3339(),
                "timesPollIsShown": 0
            }
        });
        let release = release_startup_write(
            &settings,
            Some("v0.8.0"),
            Some("v0.9.0"),
            Some(now - Duration::days(8)),
            now,
        )
        .unwrap();
        assert!(release_startup_write_shows_banner(
            &settings,
            "v0.8.0",
            Some("v0.9.0"),
            Some(now - Duration::days(8)),
            &release,
            now,
        ));
        let disabled_release = setting_with(
            settings.get("newReleaseCheckData"),
            serde_json::json!({"isEnabled": false}),
        );
        assert!(!release_startup_write_shows_banner(
            &settings,
            "v0.8.0",
            Some("v0.9.0"),
            Some(now - Duration::days(8)),
            &disabled_release,
            now,
        ));

        let poll = user_poll_startup_write(&settings, now).unwrap();
        assert!(user_poll_startup_write_shows_banner(&settings, &poll, now));
        let disabled_poll = setting_with(
            settings.get("userSatisfactionPollData"),
            serde_json::json!({"isEnabled": false}),
        );
        assert!(!user_poll_startup_write_shows_banner(
            &settings,
            &disabled_poll,
            now
        ));
    }

    #[test]
    fn successful_write_effects_match_upstream_component_transitions() {
        let mut state = State {
            release_startup_evaluated: false,
            poll_startup_evaluated: false,
            startup_write_queue: Vec::new(),
            startup_write_loader: Latest::default(),
            release_feed_loader: Latest::default(),
            release_feed: None,
            release_feed_checked: false,
            release_saving: false,
            poll_saving: false,
            release_visible: false,
            poll_visible: false,
            release_dismissed_session: false,
            release_follow_up_visible: false,
            poll_dismissed_session: false,
            poll_follow_up: PollFollowUp::None,
            poll_rating: None,
            watcher_dismissed: Vec::new(),
            error_dismissed: HashSet::new(),
        };
        apply_startup_write_effect(&mut state, StartupWriteEffect::ShowReleaseBanner);
        assert!(state.release_visible);
        apply_startup_write_effect(&mut state, StartupWriteEffect::ReleaseDisabled);
        assert!(!state.release_visible);
        assert!(state.release_follow_up_visible);

        apply_startup_write_effect(&mut state, StartupWriteEffect::ShowPollBanner);
        assert!(state.poll_visible);
        apply_startup_write_effect(&mut state, StartupWriteEffect::PollSubmittedPositive);
        assert!(!state.poll_visible);
        assert_eq!(state.poll_follow_up, PollFollowUp::Positive);
    }

    #[test]
    fn poll_submit_is_ignored_while_its_settings_save_is_in_flight() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = Load::Ready(crate::fixtures::core_fixture());
        app.pages.notifications.poll_rating = Some(8);

        submit_poll(&mut app);
        assert!(app.pages.notifications.startup_write_loader.is_busy());
        submit_poll(&mut app);

        assert!(app.pages.notifications.startup_write_queue.is_empty());
        app.pages.notifications.startup_write_loader.cancel();
    }

    #[test]
    fn uncategorized_thresholds_are_strictly_greater_and_category_filter_hides() {
        let cfg =
            serde_json::json!({"isEnabled": true, "minTotalSeconds": 3600.0, "minRatio": 0.3});
        let visible = uncategorized_visibility(Some(&cfg), 1081.0, 3601.0, false);
        assert!(visible.visible);
        assert!(!uncategorized_visibility(Some(&cfg), 1081.0, 3601.0, true).visible);
        assert!(!uncategorized_visibility(Some(&cfg), 1080.0, 3600.0, false).visible);
    }

    #[test]
    fn stale_watchers_require_a_current_core_bucket_and_host_dismissal() {
        let now = at(0);
        let mut buckets = HashMap::new();
        buckets.insert(
            "aw-watcher-window_h".into(),
            bucket(
                "aw-watcher-window_h",
                "currentwindow",
                "h",
                Some(now - Duration::minutes(9)),
            ),
        );
        buckets.insert(
            "aw-watcher-afk_h".into(),
            bucket(
                "aw-watcher-afk_h",
                "afkstatus",
                "h",
                Some(now - Duration::minutes(1)),
            ),
        );
        let stale = stale_watchers(&buckets, "h", &HashSet::new(), now);
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].watcher_type, "window");
        assert_eq!(stale[0].minutes_ago, 9);
        let dismissed = HashSet::from(["h:window".to_string()]);
        assert!(stale_watchers(&buckets, "h", &dismissed, now).is_empty());
        for bucket in buckets.values_mut() {
            bucket.last_updated = Some(now - Duration::minutes(9));
        }
        assert!(stale_watchers(&buckets, "h", &HashSet::new(), now).is_empty());
    }

    #[test]
    fn error_boundary_normalizes_server_and_named_errors_and_ignores_cancellation() {
        assert_eq!(
            error_boundary_message(Some("ERR_CANCELED"), None, None, None, "x"),
            None
        );
        assert_eq!(
            error_boundary_message(
                None,
                Some("server said no"),
                Some("AxiosError"),
                Some("bad"),
                "x"
            ),
            Some("server said no".into())
        );
        assert_eq!(
            error_boundary_message(None, None, Some("TypeError"), Some("bad"), "x"),
            Some(
                "TypeError: bad.\n\t\t\t\tSee dev console (F12) and/or server logs for more info."
                    .into()
            )
        );
    }
}
