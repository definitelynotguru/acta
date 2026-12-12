use std::collections::{HashMap, HashSet};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::theme::awtype as type_;
use aw_models::Bucket;
use chrono::{DateTime, Local, NaiveDate, Utc};
use rune::prefs::Prefs;
use rune::{Cursor, Cx, El, Link, Span, Tx, col, el, rich, row, text};

use crate::AppState;
use crate::routes::{Route, SettingsGroup};
use crate::shell::{divider, page_card, page_title, section_title};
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
    let mut survey_parts = vec![Part::Link(
        "home-survey",
        crate::i18n::tr(&locale, "home.surveyFill"),
        "https://activitywatch.net/go/?src=inapp-survey&to=survey",
    )];
    survey_parts.push(Part::Word(" "));
    survey_parts.extend(words(crate::i18n::tr(&locale, "home.surveyOr")));
    survey_parts.push(Part::Word(" "));
    survey_parts.push(Part::Link(
        "home-vote-inline",
        crate::i18n::tr(&locale, "home.voteForum"),
        "https://activitywatch.net/go/?src=inapp-forum&to=forum",
    ));
    survey_parts.push(Part::Word(" "));
    survey_parts.extend(words(crate::i18n::tr(&locale, "home.surveySuffix")));
    let survey = flow(&survey_parts, t);

    let spread_items: Vec<El> = vec![
        bullet(
            {
                let mut p = words(crate::i18n::tr(&locale, "home.spreadReview"));
                p.push(Part::Word(" "));
                p.push(Part::Link(
                    "home-alternativeto",
                    "AlternativeTo",
                    "https://alternativeto.net/software/activitywatch/",
                ));
                p
            },
            t,
        ),
        bullet(
            {
                let mut p = words(crate::i18n::tr(&locale, "home.spreadVote"));
                p.push(Part::Word(" "));
                p.push(Part::Link(
                    "home-producthunt",
                    "ProductHunt",
                    "https://www.producthunt.com/posts/activitywatch",
                ));
                p
            },
            t,
        ),
        bullet(
            {
                let mut p = words(crate::i18n::tr(&locale, "home.spreadFollow"));
                p.push(Part::Word(" "));
                p.push(Part::Link(
                    "home-twitter",
                    "Twitter",
                    "https://twitter.com/ActivityWatchIt",
                ));
                p.push(Part::Word(" / "));
                p.push(Part::Link(
                    "home-facebook",
                    "Facebook",
                    "https://www.facebook.com/ActivityWatch",
                ));
                p
            },
            t,
        ),
        bullet(
            {
                let mut p = words(crate::i18n::tr(&locale, "home.spreadStar"));
                p.push(Part::Word(" "));
                p.push(Part::Link(
                    "home-github",
                    "GitHub",
                    "https://github.com/ActivityWatch/activitywatch",
                ));
                p
            },
            t,
        ),
    ];

    let donate_items: Vec<El> = vec![
        bullet(
            vec![Part::Link(
                "home-patreon",
                "Patreon",
                "https://www.patreon.com/erikbjare",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-opencollective",
                "Open Collective",
                "https://opencollective.com/activitywatch",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-liberapay",
                "Liberapay",
                "https://liberapay.com/ActivityWatch/",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-other-methods",
                crate::i18n::tr(&locale, "home.otherDonationMethods"),
                "https://activitywatch.net/donate/",
            )],
            t,
        ),
    ];

    let resource_items: Vec<El> = vec![
        bullet(
            vec![Part::Link(
                "home-website",
                crate::i18n::tr(&locale, "home.website"),
                "https://activitywatch.net/",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-docs",
                crate::i18n::tr(&locale, "home.documentation"),
                "https://docs.activitywatch.net/",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-forum",
                crate::i18n::tr(&locale, "home.forum"),
                "https://forum.activitywatch.net/",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-discord",
                crate::i18n::tr(&locale, "home.discord"),
                "https://discord.gg/vDskV9q",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-reddit",
                crate::i18n::tr(&locale, "home.reddit"),
                "https://www.reddit.com/r/activitywatch/",
            )],
            t,
        ),
        bullet(
            vec![Part::Link(
                "home-github-resource",
                "GitHub",
                "https://github.com/ActivityWatch/activitywatch",
            )],
            t,
        ),
    ];

    // Bootstrap's row is two equal `col-md-6` columns with a 30px gutter.
    // Flexible halves keep that geometry at the desktop width and allow the
    // pair to wrap instead of overflowing on narrow windows.
    let mut spread_col = col()
        .grow(1.0)
        .shrink()
        .min_w(320.0)
        .gap(0.0)
        .child(section_title(crate::i18n::tr(&locale, "home.spreadTitle"), t).mb(8.0))
        .child(
            text(crate::i18n::tr(&locale, "home.spread1"))
                .font(type_::body())
                .color(t.text)
                .w_full()
                .wrap()
                .mb(16.0),
        );
    for item in spread_items {
        spread_col = spread_col.child(item);
    }
    // Bootstrap's `<ul>` contributes its 1rem bottom margin to the row.
    spread_col = spread_col.pb(16.0);

    let mut support_col = col()
        .grow(1.0)
        .shrink()
        .min_w(320.0)
        .gap(0.0)
        .child(section_title(crate::i18n::tr(&locale, "home.supportTitle"), t).mb(8.0))
        .child({
            let mut parts = words(crate::i18n::tr(&locale, "home.subscribeIntro"));
            parts.push(Part::Word(" "));
            parts.push(Part::Link(
                "home-support",
                crate::i18n::tr(&locale, "home.subscribeCta"),
                "https://activitywatch.net/go/?src=inapp-home",
            ));
            flow(&parts, t).mb(16.0)
        })
        .child(
            text(crate::i18n::tr(&locale, "home.support1"))
                .font(type_::body())
                .color(t.text)
                .w_full()
                .wrap()
                .mb(16.0),
        );
    for item in donate_items {
        support_col = support_col.child(item);
    }
    // Bootstrap's `<ul>` bottom margin separates the donation list from the
    // final support paragraph.
    support_col = support_col.pb(16.0).child(
        {
            let mut parts = words(crate::i18n::tr(&locale, "home.support2"));
            parts.push(Part::Word(" "));
            parts.push(Part::Link(
                "home-donate",
                crate::i18n::tr(&locale, "home.donationPage"),
                "https://activitywatch.net/donate/",
            ));
            parts.push(Part::Word("."));
            flow(&parts, t)
        }
        .mt(16.0),
    );

    let mut resources_col = col()
        .grow(1.0)
        .shrink()
        .min_w(320.0)
        .gap(0.0)
        .child(section_title(crate::i18n::tr(&locale, "home.resourcesTitle"), t).mb(8.0));
    for item in resource_items {
        resources_col = resources_col.child(item);
    }
    resources_col = resources_col.pb(16.0);

    let working_col = col()
        .grow(1.0)
        .shrink()
        .min_w(320.0)
        .gap(0.0)
        .child(section_title(crate::i18n::tr(&locale, "home.workingOnTitle"), t).mb(8.0))
        .child({
            let mut parts = words(crate::i18n::tr(&locale, "home.workingOnPrefix"));
            parts.push(Part::Word(" "));
            parts.push(Part::Link(
                "home-dev-updates",
                crate::i18n::tr(&locale, "home.devUpdates"),
                "https://forum.activitywatch.net/c/news",
            ));
            parts.push(Part::Word(" "));
            parts.extend(words(crate::i18n::tr(&locale, "home.workingOnMiddle")));
            parts.push(Part::Word(" "));
            parts.push(Part::Link(
                "home-github-release",
                "GitHub",
                "https://github.com/ActivityWatch/activitywatch",
            ));
            parts.push(Part::Word(" "));
            parts.extend(words(crate::i18n::tr(&locale, "home.workingOnSuffix")));
            flow(&parts, t)
        })
        .pb(16.0);

    let now = Utc::now();
    let nudge_source = s.core_ready().and_then(|core| {
        let server_supporter = json_truthy(core.settings.get("supporter"));
        if !s.pages.home.supporter_nudge_evaluated
            || s.pages.home.supporter_nudge_hidden
            || server_supporter
            || legacy_supporter()
            || snooze_active(s.pages.home.supporter_nudge_snoozed_until.as_deref(), now)
        {
            None
        } else {
            s.pages.home.supporter_nudge_source
        }
    });

    let mut page = page_card("page-home", t).gap(0.0);
    if let Some(source) = nudge_source {
        page = page.child(supporter_nudge(source, &locale, t).mb(16.0));
    }
    page.child(page_title(crate::i18n::tr(&locale, "home.greeting"), t).mb(8.0))
        .child({
            let android = if cfg!(target_os = "android") {
                crate::i18n::tr(&locale, "home.introAndroid")
            } else {
                ""
            };
            text(crate::i18n::interpolate(
                crate::i18n::tr(&locale, "home.intro1"),
                &[("android", android)],
            ))
            .font(type_::body())
            .color(t.text)
            .w_full()
            .wrap()
            .mb(16.0)
        })
        .child(
            text(crate::i18n::tr(&locale, "home.intro3"))
                .font(type_::body())
                .color(t.text)
                .w_full()
                .wrap()
                .mb(16.0),
        )
        // Upstream deliberately removes the bottom margin from the thanks
        // paragraph, so the survey line follows immediately as the next line.
        // Grouping keeps the page-wide rhythm outside without inserting the
        // page gap between these two paragraphs.
        .child(
            col()
                .gap(0.0)
                .child(
                    text(crate::i18n::tr(&locale, "home.thanks"))
                        .font(type_::body())
                        .color(t.text),
                )
                .child(survey)
                .mb(16.0),
        )
        .child(divider(t).mb(16.0))
        .child(
            row()
                .w_full()
                .items_start()
                .flex_wrap()
                .gap(30.0)
                .child(spread_col)
                .child(support_col)
                .mb(16.0),
        )
        .child(divider(t).mb(16.0))
        .child(
            row()
                .w_full()
                .items_start()
                .flex_wrap()
                .gap(30.0)
                .child(resources_col)
                .child(working_col)
                .mb(16.0),
        )
        .child(divider(t).mb(16.0))
        .child(
            row()
                .w_full()
                .flex_wrap()
                .center_y()
                .child(
                    text(format!("{} ", crate::i18n::tr(&locale, "home.landingHint")))
                        .font(type_::small().italic())
                        .color(t.text),
                )
                .child(
                    text(crate::i18n::tr(&locale, "nav.settings"))
                        .font(type_::small().italic())
                        .color(t.primary)
                        .key("home-landing-settings")
                        .role("link")
                        .label(crate::i18n::tr(&locale, "nav.settings"))
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.set_route(Route::Settings {
                                group: SettingsGroup::General,
                                builder_open: false,
                            });
                        }),
                )
                .child(text(".").font(type_::small().italic()).color(t.text)),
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
