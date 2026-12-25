use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::theme::awtype as type_;
use aw_models::Bucket;
use chrono::{DateTime, Local, NaiveDate, Utc};
use rune::prefs::Prefs;
use rune::{Cursor, Cx, El, Link, Span, Tx, col, el, icon, rich, row, text};

use crate::AppState;
use crate::model::Load;
use crate::routes::{Route, SettingsGroup};
use crate::shell::{divider, page_card, page_title, section_title};
use crate::ui;
use crate::theme::{AwTheme, rgb};

/// A small filled round bullet marker, drawn rather than typeset so it does
/// not depend on font glyph coverage.
fn bullet_dot(t: AwTheme) -> El {
    // Bootstrap lists reserve a 40px inline-start gutter. The marker sits in
    // that gutter while the text starts at its end; reproducing only the dot
    // without the gutter makes Home look much denser than upstream.
    el().w(28.0)
        .h(24.0)
        .center()
        .child(el().size(5.5, 5.5).radius(3.0).fill(t.text))
}

/// Inline-flow content: words and links in a wrapping row, so long sentences
/// wrap the way the web UI's flowing text does. `parts` are either plain
/// words (rendered in the body color) or links. Spaces are part of the word
/// text, matching upstream typography.
enum Part {
    Word(&'static str),
    Link(&'static str, &'static str, &'static str),
}

fn flow(parts: &[Part], t: AwTheme) -> El {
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
            spans.push(Span::new(start, end).color(t.primary));
            links.push(Link::new(start..end, key).href(url));
            urls.push((key, url));
        }
    }
    let mut out = rich(content, spans)
        .font(type_::body())
        .color(t.text)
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

/// Split a static sentence into per-word parts keeping the spaces, so the
/// wrapping row can break lines at word boundaries.
fn words(sentence: &'static str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = sentence;
    while !rest.is_empty() {
        match rest.find(' ') {
            Some(index) => {
                parts.push(Part::Word(&rest[..index + 1]));
                rest = &rest[index + 1..];
            }
            None => {
                parts.push(Part::Word(rest));
                break;
            }
        }
    }
    parts
}

fn bullet(parts: Vec<Part>, t: AwTheme) -> El {
    row()
        .items_start()
        .w_full()
        .pl(10.0)
        .child(bullet_dot(t))
        .child(flow(&parts, t).grow(1.0).shrink().min_w(0.0))
}

const SNOOZE_DAYS: i64 = 90;
const POWER_USER_MIN_BUCKETS: usize = 6;
const POWER_USER_MIN_HOSTS: usize = 2;
const INSTALL_AGE_DAYS: i64 = 30;
const SNOOZE_KEY: &str = "aw-supporter-nudge-dismissed-until";
const LEGACY_SUPPORTER_KEY: &str = "aw-supporter";
const ENGAGED_DAYS_KEY: &str = "aw-engaged-days";
const ENGAGED_SECONDS_KEY: &str = "aw-engaged-seconds-today";
const ENGAGED_DAY_MIN_SECONDS: f64 = 10.0;
const ENGAGED_DAYS_LOOKBACK_DAYS: i64 = 30;
const ENGAGED_DAYS_THRESHOLD: usize = 5;
const PREFS_APP_ID: &str = "net.activitywatch.rune";

pub struct State {
    pub supporter_nudge_hidden: bool,
    pub supporter_nudge_snoozed_until: Option<String>,
    /// Cached result of the one evaluation upstream performs when Home mounts.
    /// Later bucket/settings refreshes do not make a previously ineligible
    /// prompt appear during the same mount.
    pub supporter_nudge_evaluated: bool,
    pub supporter_nudge_source: Option<&'static str>,
    /// Native-window analogues of the web UI's `document.hasFocus()` and
    /// `document.visibilityState === "visible"` gates for engagement tracking.
    pub window_focused: bool,
    pub window_visible: bool,
    pub engagement_active_since: Option<Instant>,
}

impl Default for State {
    fn default() -> Self {
        let prefs = Prefs::open(PREFS_APP_ID);
        Self {
            supporter_nudge_hidden: false,
            supporter_nudge_snoozed_until: prefs.get(SNOOZE_KEY),
            supporter_nudge_evaluated: false,
            supporter_nudge_source: None,
            // A newly opened native window is normally visible and focused;
            // Rune's focus/visibility callbacks refine both immediately when
            // that is not true.
            window_focused: true,
            window_visible: true,
            engagement_active_since: None,
        }
    }
}

fn prefs() -> Prefs {
    Prefs::open(PREFS_APP_ID)
}

fn snooze(state: &mut State) {
    state.supporter_nudge_hidden = true;
    let until = (Utc::now() + chrono::Duration::days(SNOOZE_DAYS)).to_rfc3339();
    state.supporter_nudge_snoozed_until = Some(until.clone());
    let _ = prefs().set(SNOOZE_KEY, &until);
}

fn snooze_active(snoozed_until: Option<&str>, now: DateTime<Utc>) -> bool {
    snoozed_until
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .is_some_and(|until| until.with_timezone(&Utc) > now)
}

fn legacy_supporter() -> bool {
    let prefs = prefs();
    // The web legacy key was the localStorage string 'true'. Acta's native
    // backing store writes a typed boolean for new migrations, so accept both
    // representations rather than reinterpreting the user's old answer.
    prefs.get::<bool>(LEGACY_SUPPORTER_KEY).unwrap_or(false)
        || prefs.get::<String>(LEGACY_SUPPORTER_KEY).as_deref() == Some("true")
}

/// JavaScript truthiness for the server-backed supporter flag. Upstream tests
/// `if (settingsStore.supporter)`, not `=== true`; normally this is a boolean,
/// but server settings are schemaless JSON and legacy clients can leave other
/// values behind.
fn json_truthy(value: Option<&serde_json::Value>) -> bool {
    use serde_json::Value;
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => {
            !(value.as_i64() == Some(0) || value.as_u64() == Some(0) || value.as_f64() == Some(0.0))
        }
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

fn engaged_days_in_lookback(days: &[String], now: DateTime<Utc>) -> Vec<String> {
    let cutoff =
        now.with_timezone(&Local).date_naive() - chrono::Duration::days(ENGAGED_DAYS_LOOKBACK_DAYS);
    let mut days = days
        .iter()
        .filter_map(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
        .filter(|day| *day >= cutoff)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    days.sort();
    days.into_iter()
        .map(|day| day.format("%Y-%m-%d").to_string())
        .collect()
}

fn engaged_days_within_lookback(days: &[String], now: DateTime<Utc>) -> usize {
    engaged_days_in_lookback(days, now).len()
}

fn read_engaged_days_within_lookback(now: DateTime<Utc>) -> Vec<String> {
    let days = prefs()
        .get::<Vec<String>>(ENGAGED_DAYS_KEY)
        .unwrap_or_default();
    engaged_days_in_lookback(&days, now)
}

fn record_engaged_day(today: &str, now: DateTime<Utc>) {
    let mut days = read_engaged_days_within_lookback(now);
    if days.iter().any(|day| day == today) {
        return;
    }
    days.push(today.to_string());
    days.sort();
    days.dedup();
    let _ = prefs().set(ENGAGED_DAYS_KEY, &days);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct EngagementAccrual {
    date: String,
    seconds: f64,
}

fn accrue_engagement_seconds(
    previous: Option<EngagementAccrual>,
    today: &str,
    elapsed: f64,
) -> EngagementAccrual {
    let prior = previous
        .filter(|accrual| accrual.date == today)
        .map(|accrual| accrual.seconds)
        .unwrap_or(0.0);
    let seconds = prior + elapsed.max(0.0);
    EngagementAccrual {
        date: today.to_string(),
        seconds,
    }
}

fn local_date_string(now: DateTime<Utc>) -> String {
    now.with_timezone(&Local)
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

/// Flush active Home viewing time using upstream's localStorage-only accrual.
/// Returning users do not need a server round trip for the regular-use nudge.
pub(crate) fn flush_engagement(state: &mut State) {
    let Some(active_since) = state.engagement_active_since else {
        return;
    };
    let now_instant = Instant::now();
    let elapsed = now_instant.duration_since(active_since).as_secs_f64();
    state.engagement_active_since = Some(now_instant);
    if elapsed <= 0.0 {
        return;
    }
    let now = Utc::now();
    let today = local_date_string(now);
    let mut store = prefs();
    let accrual = accrue_engagement_seconds(store.get(ENGAGED_SECONDS_KEY), &today, elapsed);
    let should_record = accrual.seconds >= ENGAGED_DAY_MIN_SECONDS;
    let _ = store.set(ENGAGED_SECONDS_KEY, &accrual);
    if should_record {
        record_engaged_day(&today, now);
    }
}

/// Match upstream `updateEngagementActive`: active means the Home page itself
/// is visible in a visible and focused window. Deactivation flushes once.
pub(crate) fn update_engagement_active(state: &mut State, on_home: bool) {
    let active = on_home && state.window_focused && state.window_visible;
    if active && state.engagement_active_since.is_none() {
        state.engagement_active_since = Some(Instant::now());
    } else if !active && state.engagement_active_since.is_some() {
        flush_engagement(state);
        state.engagement_active_since = None;
    }
}

fn has_regular_engagement(now: DateTime<Utc>) -> bool {
    let days = prefs()
        .get::<Vec<String>>(ENGAGED_DAYS_KEY)
        .unwrap_or_default();
    engaged_days_within_lookback(&days, now) >= ENGAGED_DAYS_THRESHOLD
}

fn supporter_nudge_source_with_engagement(
    buckets: &HashMap<String, Bucket>,
    now: DateTime<Utc>,
    regular_engagement: bool,
) -> Option<&'static str> {
    // Upstream abandons evaluation before every signal when the bucket load is
    // empty; retention alone must not resurrect the prompt in that case.
    if buckets.is_empty() {
        return None;
    }
    let hostnames = buckets
        .values()
        .map(|bucket| bucket.hostname.as_str())
        .filter(|hostname| !hostname.is_empty())
        .collect::<HashSet<_>>();
    if buckets.len() >= POWER_USER_MIN_BUCKETS || hostnames.len() >= POWER_USER_MIN_HOSTS {
        return Some("inapp-setup");
    }
    // Missing/invalid `created` values only disable the tenure signal upstream;
    // they do not prevent the independent regular-use fallback.
    if let Some(earliest) = buckets.values().filter_map(|bucket| bucket.created).min() {
        if now - earliest >= chrono::Duration::days(INSTALL_AGE_DAYS) {
            return Some("inapp-tenure");
        }
    }
    if regular_engagement {
        Some("inapp-regular")
    } else {
        None
    }
}

pub(crate) fn supporter_nudge_source(
    buckets: &HashMap<String, Bucket>,
    now: DateTime<Utc>,
) -> Option<&'static str> {
    supporter_nudge_source_with_engagement(buckets, now, has_regular_engagement(now))
}

fn nudge_button(
    key: &'static str,
    label: &'static str,
    fill: rune::Color,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    text(label)
        .font(type_::label())
        .color(rgb(255, 255, 255))
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(8.0)
        .py(4.0)
        .radius(4.0)
        .fill(fill)
        .border(1.0, fill)
        .border_layout()
        .on_press(move |s: &mut AppState, tx: &mut Tx| action(s, tx))
}

pub(crate) fn ensure_supporter_nudge_evaluated(s: &mut AppState) {
    if !matches!(s.route, Route::Home) || s.pages.home.supporter_nudge_evaluated {
        return;
    }
    let Some(core) = s.core_ready() else {
        return;
    };
    let now = Utc::now();
    let server_supporter = json_truthy(core.settings.get("supporter"));
    let source = if s.pages.home.supporter_nudge_hidden
        || server_supporter
        || legacy_supporter()
        || snooze_active(s.pages.home.supporter_nudge_snoozed_until.as_deref(), now)
    {
        None
    } else {
        supporter_nudge_source(&core.buckets, now)
    };
    let state = &mut s.pages.home;
    state.supporter_nudge_evaluated = true;
    state.supporter_nudge_source = source;
}

fn supporter_nudge(source: &'static str, locale: &str, t: AwTheme) -> El {
    let url = match source {
        "inapp-tenure" => "https://activitywatch.net/go/?src=inapp-tenure",
        "inapp-regular" => "https://activitywatch.net/go/?src=inapp-regular",
        _ => "https://activitywatch.net/go/?src=inapp-setup",
    };
    row()
        .key("home-supporter-nudge")
        .w_full()
        .items_center()
        .gap(0.0)
        .pl(20.0)
        .py(12.0)
        .radius(4.0)
        .fill(rgb(212, 237, 218))
        .border(1.0, rgb(195, 230, 203))
        .border_layout()
        .child(
            text(crate::i18n::tr(locale, "home.supporterNudge.message"))
                .font(type_::body())
                .color(rgb(21, 87, 36))
                .wrap(),
        )
        .child(
            nudge_button(
                "home-nudge-support",
                crate::i18n::tr(locale, "home.supporterNudge.support"),
                rgb(13, 110, 253),
                move |s, tx| {
                    snooze(&mut s.pages.home);
                    let _ = tx.open_url(url);
                },
            )
            .ml(8.0),
        )
        .child(
            text(crate::i18n::tr(locale, "home.supporterNudge.notNow"))
                .font(type_::label())
                .color(t.primary)
                .key("home-nudge-not-now")
                .role("button")
                .label(crate::i18n::tr(locale, "home.supporterNudge.notNow"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .px(8.0)
                .py(4.0)
                .border(1.0, rune::Color::TRANSPARENT)
                .border_layout()
                .on_press(|s: &mut AppState, _tx: &mut Tx| snooze(&mut s.pages.home))
                .ml(4.0),
        )
        .child(el().grow(1.0))
        .child(
            el().w(55.7)
                .h(31.0)
                .center()
                .key("home-nudge-close")
                .role("button")
                .label("Close supporter nudge")
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut AppState, _tx: &mut Tx| snooze(&mut s.pages.home))
                .child(text("×").font(type_::body()).color(rgb(21, 87, 36))),
        )
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let locale = locale.as_str();
    let tr = |key: &'static str| crate::i18n::tr(locale, key);
    let core = match &s.core {
        Load::Ready(core) => core,
        Load::Loading => {
            return page_card("page-home", t)
                .gap(0.0)
                .child(ui::page_header(
                    tr("home.overview.title"),
                    Some(tr("home.overview.loading").to_string()),
                    el(),
                    t,
                ))
                .child(ui::empty_state(
                    "home-loading",
                    tr("home.overview.loading"),
                    None,
                    t,
                ));
        }
        Load::Error(error) => {
            let retry = ui::button_ghost("home-retry", tr("home.overview.retry"), t, |s, _| {
                s.core_loader.cancel();
                s.core = Load::Loading;
                s.force_refresh = true;
                s.next_refresh = 0.0;
            });
            return page_card("page-home", t)
                .gap(0.0)
                .child(ui::page_header(
                    tr("home.overview.title"),
                    Some(tr("home.overview.subtitle").to_string()),
                    retry,
                    t,
                ))
                .child(
                    ui::notice(
                        "home-error",
                        ui::NoticeTone::Error,
                        format!("{}: {error}", tr("home.overview.errorTitle")),
                        t,
                    )
                    .mt(16.0),
                );
        }
    };

    let hosts = core.hostnames();
    let first_host = hosts
        .first()
        .cloned()
        .unwrap_or_else(|| core.hostname.clone());
    let bucket_count = core.buckets.len();
    let host_count = hosts.len();
    let controls = row()
        .center_y()
        .gap(8.0)
        .child(ui::button_primary(
            "home-open-activity",
            tr("home.overview.openActivity"),
            t,
            move |s, _| {
                s.set_route(crate::activity_route(&first_host));
            },
        ))
        .child(ui::button_ghost(
            "home-open-timeline",
            tr("home.overview.openTimeline"),
            t,
            |s, _| {
                s.set_route(Route::Timeline);
            },
        ));

    let mut by_host: BTreeMap<String, Vec<&Bucket>> = BTreeMap::new();
    for bucket in core.buckets.values() {
        by_host.entry(bucket.hostname.clone()).or_default().push(bucket);
    }
    for buckets in by_host.values_mut() {
        buckets.sort_by(|a, b| a.id.cmp(&b.id));
    }
    let mut ordered_hosts: Vec<String> = Vec::new();
    if !core.hostname.is_empty() {
        ordered_hosts.push(core.hostname.clone());
    }
    for host in hosts {
        if !ordered_hosts.contains(&host) {
            ordered_hosts.push(host);
        }
    }
    for host in by_host.keys() {
        if !ordered_hosts.contains(host) {
            ordered_hosts.push(host.clone());
        }
    }

    let last_event = core
        .buckets
        .values()
        .filter_map(|bucket| {
            bucket
                .last_updated
                .or_else(|| core.bucket_events(&bucket.id).iter().map(|e| e.timestamp).max())
        })
        .max()
        .map(|ts| ts.with_timezone(&Local).format("%b %-d, %H:%M").to_string());
    let last_event_value = last_event.clone().unwrap_or_else(|| "—".into());
    let sources_meta = crate::i18n::interpolate(
        tr("home.overview.sourcesMeta"),
        &[
            ("buckets", &bucket_count.to_string()),
            ("hosts", &host_count.to_string()),
        ],
    );

    let mut page = page_card("page-home", t)
        .gap(0.0)
        .child(ui::page_header(
            tr("home.overview.title"),
            Some(format!(
                "{} · {}",
                core.hostname,
                tr("home.overview.subtitle")
            )),
            controls,
            t,
        ))
        .child(
            ui::stat_strip(
                "home-stats",
                t,
                vec![
                    ui::stat(
                        tr("home.overview.host"),
                        core.hostname.clone(),
                        Some(tr("home.overview.connected").to_string()),
                        t,
                    ),
                    ui::stat(
                        tr("home.overview.buckets"),
                        bucket_count.to_string(),
                        Some(format!("{host_count} {}", tr("home.overview.hosts").to_lowercase())),
                        t,
                    ),
                    ui::stat(
                        tr("home.overview.lastEvent"),
                        last_event_value,
                        last_event.map(|_| tr("home.overview.localTime").to_string()),
                        t,
                    ),
                    ui::stat(
                        tr("home.overview.server"),
                        core.server_version.clone(),
                        None,
                        t,
                    ),
                ],
            )
            .mt(10.0),
        );

    let mut sources = col()
        .key("home-sources")
        .w_full()
        .mt(12.0)
        .gap(6.0)
        .child(ui::section_head(
            tr("home.overview.sources"),
            Some(sources_meta),
            t,
        ));
    if bucket_count == 0 {
        sources = sources.child(ui::empty_state(
            "home-empty-sources",
            format!(
                "{} {}",
                tr("home.overview.noSources"),
                tr("home.overview.noSourcesHelp")
            ),
            Some(ui::button_ghost(
                "home-browse-data",
                tr("home.overview.browseData"),
                t,
                |s, _| s.set_route(Route::Buckets),
            )),
            t,
        ));
    } else {
        for host in &ordered_hosts {
            let Some(buckets) = by_host.get(host) else {
                continue;
            };
            if buckets.is_empty() {
                continue;
            }
            sources = sources.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.0)
                    .mt(6.0)
                    .pb(4.0)
                    .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                    .child(icon(&ui::icons::HOST, 14.0).color(t.quiet))
                    .child(
                        text(host.clone())
                            .font(type_::strong())
                            .color(t.text),
                    )
                    .child(ui::section_meta(
                        format!(
                            "{} {}",
                            buckets.len(),
                            tr("home.overview.buckets").to_lowercase()
                        ),
                        t,
                    )),
            );
            for bucket in buckets {
                let id = bucket.id.clone();
                let route_id = id.clone();
                let updated = bucket
                    .last_updated
                    .or_else(|| {
                        core.bucket_events(&bucket.id)
                            .iter()
                            .map(|event| event.timestamp)
                            .max()
                    })
                    .map(|ts| ts.with_timezone(&Local).format("%b %-d, %H:%M").to_string())
                    .unwrap_or_else(|| tr("home.overview.none").to_string());
                sources = sources.child(
                    ui::pressable(format!("home-bucket-{}-{}", host, bucket.id), id.clone())
                        .w_full()
                        .min_h(32.0)
                        .px(8.0)
                        .py(4.0)
                        .center_y()
                        .gap(10.0)
                        .radius(ui::RADIUS_CONTROL)
                        .hover_fill(t.surface_muted)
                        .press_fill(t.recess)
                        .focus_ring(2.0, 2.0, t.primary)
                        .child(icon(&ui::icons::DATABASE, 14.0).color(t.quiet))
                        .child(
                            text(id)
                                .font(type_::mono_small())
                                .color(t.text)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            text(bucket._type.clone())
                                .font(type_::label())
                                .color(t.quiet),
                        )
                        .child(
                            text(updated)
                                .font(type_::label())
                                .color(t.quiet),
                        )
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.set_route(Route::Bucket {
                                id: route_id.clone(),
                            });
                        }),
                );
            }
        }
    }
    page = page.child(sources);

    page.child(
        row()
            .w_full()
            .mt(16.0)
            .pt(12.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.border_light)
            .center_y()
            .gap(12.0)
            .flex_wrap()
            .child(
                text(tr("home.overview.helpHint"))
                    .font(type_::label())
                    .color(t.text_muted)
                    .grow(1.0)
                    .shrink()
                    .min_w(220.0)
                    .wrap(),
            )
            .child(ui::button_quiet(
                "home-help-about",
                tr("home.overview.help"),
                t,
                |s, _| {
                    s.set_route(Route::Settings {
                        group: SettingsGroup::General,
                        builder_open: false,
                    });
                },
            )),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use aw_models::BucketMetadata;
    use serde_json::Map;

    fn bucket(id: &str, hostname: &str, created: DateTime<Utc>) -> Bucket {
        Bucket {
            bid: None,
            id: id.into(),
            _type: "test".into(),
            client: "test".into(),
            hostname: hostname.into(),
            created: Some(created),
            data: Map::new(),
            metadata: BucketMetadata::default(),
            events: None,
            last_updated: None,
        }
    }

    #[test]
    fn stopwatch_unknown_host_counts_toward_power_user_setup_like_upstream() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut buckets = HashMap::new();
        buckets.insert("window".into(), bucket("window", "oracle-host", now));
        buckets.insert("afk".into(), bucket("afk", "oracle-host", now));
        buckets.insert(
            "aw-stopwatch".into(),
            bucket("aw-stopwatch", "unknown", now),
        );
        assert_eq!(supporter_nudge_source(&buckets, now), Some("inapp-setup"));
    }

    #[test]
    fn single_new_host_has_no_nudge() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut buckets = HashMap::new();
        buckets.insert("window".into(), bucket("window", "oracle-host", now));
        assert_eq!(
            supporter_nudge_source_with_engagement(&buckets, now, false),
            None
        );
    }

    #[test]
    fn thirty_day_install_age_uses_tenure_source() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let created = now - chrono::Duration::days(30);
        let mut buckets = HashMap::new();
        buckets.insert("window".into(), bucket("window", "oracle-host", created));
        assert_eq!(supporter_nudge_source(&buckets, now), Some("inapp-tenure"));
    }

    #[test]
    fn regular_engagement_is_independent_of_missing_created_timestamps() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut buckets = HashMap::new();
        let mut createdless = bucket("window", "oracle-host", now);
        createdless.created = None;
        buckets.insert("window".into(), createdless);
        assert_eq!(
            supporter_nudge_source_with_engagement(&buckets, now, true),
            Some("inapp-regular")
        );
        assert_eq!(
            supporter_nudge_source_with_engagement(&HashMap::new(), now, true),
            None
        );
    }

    #[test]
    fn supporter_nudge_is_decided_once_per_home_mount() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.buckets.clear();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core.clone());
        ensure_supporter_nudge_evaluated(&mut app);
        assert!(app.pages.home.supporter_nudge_evaluated);
        assert_eq!(app.pages.home.supporter_nudge_source, None);

        core.buckets = (0..6)
            .map(|index| {
                let mut bucket = crate::fixtures::core_fixture()
                    .buckets
                    .values()
                    .next()
                    .unwrap()
                    .clone();
                bucket.id = format!("bucket-{index}");
                bucket.hostname = format!("host-{index}");
                (bucket.id.clone(), bucket)
            })
            .collect();
        app.core = crate::model::Load::Ready(core);
        ensure_supporter_nudge_evaluated(&mut app);
        assert_eq!(app.pages.home.supporter_nudge_source, None);
    }

    #[test]
    fn server_supporter_uses_upstream_javascript_truthiness() {
        assert!(!json_truthy(None));
        assert!(!json_truthy(Some(&serde_json::json!(false))));
        assert!(json_truthy(Some(&serde_json::json!(true))));
        // Nonempty strings are truthy upstream, even when their text says false.
        assert!(json_truthy(Some(&serde_json::json!("false"))));
        assert!(!json_truthy(Some(&serde_json::json!(""))));
        assert!(!json_truthy(Some(&serde_json::json!(0))));
        assert!(json_truthy(Some(&serde_json::json!(1))));
    }

    #[test]
    fn regular_engagement_counts_unique_days_in_rolling_window() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let days = vec![
            "2026-11-10".to_string(),
            "2026-11-20".to_string(),
            "2026-11-21".to_string(),
            "2026-11-22".to_string(),
            "2026-12-01".to_string(),
            "2026-12-01".to_string(),
            "2026-12-10".to_string(),
        ];
        assert_eq!(engaged_days_within_lookback(&days, now), 5);
    }

    #[test]
    fn engagement_seconds_accumulate_within_one_local_day() {
        let first = accrue_engagement_seconds(None, "2026-12-10", 4.0);
        assert_eq!(first.seconds, 4.0);
        assert!(first.seconds < ENGAGED_DAY_MIN_SECONDS);
        let second = accrue_engagement_seconds(Some(first), "2026-12-10", 6.1);
        assert_eq!(second.seconds, 10.1);
        assert!(second.seconds >= ENGAGED_DAY_MIN_SECONDS);
        let next_day = accrue_engagement_seconds(Some(second), "2026-12-11", 2.0);
        assert_eq!(next_day.seconds, 2.0);
        assert!(next_day.seconds < ENGAGED_DAY_MIN_SECONDS);
    }

    #[test]
    fn engagement_is_active_only_on_visible_focused_home() {
        let mut state = State::default();
        state.window_focused = true;
        state.window_visible = true;
        update_engagement_active(&mut state, true);
        assert!(state.engagement_active_since.is_some());
        update_engagement_active(&mut state, false);
        assert!(state.engagement_active_since.is_none());
    }

    #[test]
    fn future_snooze_is_active_and_expired_snooze_is_not() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(snooze_active(Some("2026-12-12T00:00:00+00:00"), now));
        assert!(!snooze_active(Some("2026-12-10T00:00:00+00:00"), now));
        assert!(!snooze_active(Some("not a date"), now));
    }
}
