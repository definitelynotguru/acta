use std::collections::HashMap;
use std::rc::Rc;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Local, Utc};
use regex::Regex;
use rune::{Color, Cursor, El, Icon, PopupMenu, Tx, col, el, icon, row, text};

use crate::AppState;
use crate::model::{CoreData, data_string, event_seconds};
use crate::theme::{AwTheme, rgb};

/// Font Awesome's filter glyph.
pub static FILTER_ICON: Icon = Icon::svg(
    "aw-filter",
    r#"<svg viewBox="0 0 512 512"><path d="M488 0c21.4 0 32 25.9 17 41l-184.9 185v262c0 19.5-22 30.7-37.8 19.7l-80-56c-6.4-4.5-10.2-11.8-10.2-19.7v-206.1l-184.9-185c-15.1-15.1-4.3-41 17-41h463.9z" fill="currentColor"/></svg>"#,
);

/// Font Awesome's sync glyph, used by the time-interval refresh button.
pub static SYNC_ICON: Icon = Icon::svg(
    "aw-sync",
    r#"<svg viewBox="0 0 512 512"><path d="M440.6 12.6c0-0.2 0-0.4 0-0.6 0-6.6 5.4-12 12-12h47.4c6.6 0 12 5.4 12 12v200.3c0 6.6-5.4 12-12 12h-200.2c-6.6 0-12-5.4-12-12v-47.4 0c0-6.6 5.4-12 12-12 0.2 0 0.4 0 0.6 0l101.5 4.9c-28.9-42.9-94.3-77.8-146-77.8-76.5 0-153.1 60.3-171 134.7-1.2 5.1-6.4 9.3-11.7 9.3h-49c-6.6 0-12-5.4-12-12 0-0.6 0.1-1.6 0.2-2.2 21.6-114.9 122.4-201.8 243.5-201.8h0.3c63.2 0 147.7 39.1 188.5 87.3zM255.8 432c76.5 0 153.1-60.4 171-134.7 1.2-5.1 6.4-9.3 11.7-9.3h49c6.6 0 12 5.4 12 12 0 0.6-0.1 1.6-0.2 2.2-21.6 114.9-122.4 201.8-243.6 201.8h-0.2c-63.1 0-147.5-39.1-188.4-87.2l4.1 82.6c0 0.2 0 0.4 0 0.6 0 6.6-5.4 12-12 12h0-47.3c-6.6 0-12-5.4-12-12v-200.3c0-6.6 5.4-12 12-12h200.2c6.6 0 12 5.4 12 12v47.4 0c0 6.6-5.4 12-12 12-0.2 0-0.4 0-0.6 0l-101.8-4.9c28.8 42.9 94.1 77.8 145.8 77.8h0.2z" fill="currentColor"/></svg>"#,
);

/// Font Awesome's magnifying glass, used by the Generate buttons upstream.
pub static SEARCH_ICON: Icon = Icon::svg(
    "aw-search",
    r#"<svg viewBox="0 0 512 512"><path d="M505 442.7L405.3 343c-4.5-4.5-10.6-7-17-7H372c27.6-35.3 44-79.7 44-128C416 93.1 322.9 0 208 0S0 93.1 0 208s93.1 208 208 208c48.3 0 92.7-16.4 128-44v16.3c0 6.4 2.5 12.5 7 17l99.7 99.7c9.4 9.4 24.6 9.4 33.9 0l28.3-28.3c9.4-9.4 9.4-24.6.1-34zM208 336c-70.7 0-128-57.2-128-128 0-70.7 57.2-128 128-128 70.7 0 128 57.2 128 128 0 70.7-57.2 128-128 128z" fill="currentColor"/></svg>"#,
);

/// BootstrapVue's angle-double-down marker in the options disclosure buttons.
pub static ANGLE_DOUBLE_DOWN_ICON: Icon = Icon::svg(
    "aw-angle-double-down",
    r#"<svg viewBox="0 0 320 512"><path d="M143 256.3l-136-136c-9.4-9.4-9.4-24.6 0-33.9l22.6-22.6c9.4-9.4 24.6-9.4 33.9 0l96.4 96.4 96.4-96.4c9.4-9.4 24.6-9.4 33.9 0l22.8 22.5c9.4 9.4 9.4 24.6 0 33.9l-136 136c-9.4 9.5-24.6 9.5-34 0.1zM177 448.3c-9.4 9.4-24.6 9.4-34-0.1l-136-136c-9.4-9.3-9.4-24.5 0-33.9l22.7-22.6c-9.3-9.4 24.5-9.4 33.9 0l96.4 96.4 96.5-96.3c9.3-9.4 24.5-9.4 33.9 0l22.6 22.6c9.4 9.3 9.4 24.5 0 33.9z" fill="currentColor"/></svg>"#,
);

/// Matching angle-double-up marker for an open options disclosure.
pub static ANGLE_DOUBLE_UP_ICON: Icon = Icon::svg(
    "aw-angle-double-up",
    r#"<svg viewBox="0 0 320 512"><path d="M177 255.7l136 136c9.4 9.4 9.4 24.6 0 33.9l-22.6 22.6c-9.4 9.4-24.6 9.4-33.9 0l-96.5-96.3-96.4 96.4c-9.4 9.4-24.6 9.4-33.9 0l-22.7-22.6c-9.4-9.4-9.4-24.6 0-33.9l136-136c9.4-9.5 24.6-9.5 34-0.1zM143 63.7c9.4-9.4 24.6-9.4 33.8 0l136 136c9.4 9.3 9.4 24.5 0 33.9l-22.6 22.6c-9.3 9.4-24.5 9.4-33.9 0l-96.4-96.4-96.4 96.4c-9.3 9.4-24.5 9.4-33.9 0l-22.6-22.6c-9.4-9.3-9.4-24.5 0-33.9z" fill="currentColor"/></svg>"#,
);

pub fn hex_color(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(rgb(r, g, b))
}

pub fn color_hex(color: Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.b.clamp(0.0, 1.0) * 255.0).round() as u8
    )
}

fn hashcode(value: &str) -> i32 {
    let mut hash = 0i32;
    // JavaScript iterates UTF-16 code units. charCodeAt therefore sees two
    // surrogate halves for astral characters, not one Unicode scalar value.
    for unit in value.encode_utf16() {
        hash = hash
            .wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(unit as i32);
    }
    hash
}

/// Port of `getColorFromString` in aw-webui's util/color.ts.
pub fn color_from_string(value: &str) -> Color {
    let key = value.to_lowercase();
    match key.as_str() {
        "afk" => return rgb(238, 238, 238),
        "not-afk" => return rgb(119, 255, 102),
        "hibernating" => return rgb(221, 221, 102),
        "google-chrome" => return rgb(106, 167, 254),
        "chromium" => return rgb(136, 204, 255),
        "firefox" => return rgb(255, 153, 68),
        "spotify" => return rgb(85, 255, 170),
        "alacritty" => return rgb(255, 221, 136),
        "vue" => return rgb(85, 221, 153),
        "python" => return rgb(51, 102, 153),
        "javascript" => return rgb(255, 102, 187),
        "localhost" => return rgb(204, 204, 204),
        "github.com" => return rgb(238, 187, 255),
        "stackoverflow.com" => return rgb(248, 174, 116),
        "google.com" | "google.se" => return rgb(0, 170, 255),
        "messenger.com" | "facebook.com" => return rgb(116, 143, 201),
        "uncategorized" => return rgb(204, 204, 204),
        _ => {}
    }
    let scale = [
        rgb(144, 202, 249),
        rgb(255, 224, 130),
        rgb(239, 154, 154),
        rgb(165, 214, 167),
    ];
    scale[(hashcode(&key).unsigned_abs() % 20) as usize % scale.len()]
}

#[derive(Clone, Debug)]
pub struct CategoryDef {
    pub path: Vec<String>,
    pub regex: Option<String>,
    pub ignore_case: bool,
    pub color: Option<Color>,
}

fn category(
    path: &[&str],
    regex: Option<&str>,
    ignore_case: bool,
    color: Option<Color>,
) -> CategoryDef {
    CategoryDef {
        path: path.iter().map(|s| (*s).to_string()).collect(),
        regex: regex.map(str::to_string),
        ignore_case,
        color,
    }
}

/// The install defaults from util/classes.ts. Settings-defined classes are appended and, because
/// deeper paths win before earlier paths, user-defined specific categories can still take precedence.
pub fn default_categories() -> Vec<CategoryDef> {
    vec![
        category(
            &["Work"],
            Some("Google Docs|Google Sheets|libreoffice|ReText|TextEdit|^Pages$|Obsidian"),
            false,
            hex_color("#4ADE80"),
        ),
        category(
            &["Work", "Programming"],
            Some(
                "GitHub|Stack Overflow|BitBucket|Gitlab|vim|Spyder|^kate$|Ghidra|Scite|iTerm|Visual Studio Code",
            ),
            false,
            None,
        ),
        category(
            &["Work", "Programming", "ActivityWatch"],
            Some("ActivityWatch|aw-"),
            true,
            None,
        ),
        category(&["Work", "Image"], Some("GIMP|Inkscape"), false, None),
        category(&["Work", "Video"], Some("Kdenlive"), false, None),
        category(&["Work", "Audio"], Some("Audacity"), false, None),
        category(&["Work", "3D"], Some("Blender"), false, None),
        category(&["Media"], None, false, hex_color("#F87171")),
        category(
            &["Media", "Games"],
            Some("Minecraft|RimWorld"),
            false,
            hex_color("#FB923C"),
        ),
        category(
            &["Media", "Video"],
            Some("YouTube|Plex|VLC"),
            false,
            hex_color("#F87171"),
        ),
        category(
            &["Media", "Social Media"],
            Some("reddit|Facebook|Twitter|Instagram|devRant|LinkedIn|Hacker News"),
            true,
            hex_color("#FACC15"),
        ),
        category(
            &["Media", "Music"],
            Some("Spotify|Deezer|Amazon Music"),
            true,
            hex_color("#A3E635"),
        ),
        category(&["Comms"], None, false, hex_color("#67E8F9")),
        category(
            &["Comms", "IM"],
            Some(
                "Messenger|Telegram|Signal|WhatsApp|Rambox|Slack|Riot|Element|Discord|Nheko|NeoChat|Mattermost|^Texts$",
            ),
            false,
            None,
        ),
        category(
            &["Comms", "Email"],
            Some("Gmail|Thunderbird|mutt|alpine|Superhuman"),
            false,
            None,
        ),
        category(&["Uncategorized"], None, false, hex_color("#CCCCCC")),
    ]
}

fn settings_categories(settings: &serde_json::Value) -> Vec<CategoryDef> {
    crate::pages::activity::categorize::effective_category_entries(settings)
        .iter()
        .filter_map(|value| {
            let path = value
                .get("name")
                .and_then(|v| v.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|part| part.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .filter(|path: &Vec<String>| !path.is_empty())?;
            let rule = value.get("rule");
            let regex = rule
                .and_then(|r| r.get("regex"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let ignore_case = rule
                .and_then(|r| r.get("ignore_case"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let color = value
                .get("data")
                .and_then(|data| data.get("color"))
                .and_then(|v| v.as_str())
                .map(|color| {
                    crate::pages::activity::categorize::migrated_default_color(&path, color)
                })
                .and_then(hex_color);
            Some(CategoryDef {
                path,
                regex,
                ignore_case,
                color,
            })
        })
        .collect()
}

pub fn categories(settings: &serde_json::Value) -> Vec<CategoryDef> {
    settings_categories(settings)
}

pub fn category_color(path: &[String], cats: &[CategoryDef]) -> Color {
    for depth in (1..=path.len()).rev() {
        // User/settings classes are appended after the install defaults. Like a primary
        // category set in upstream, they override the same path while default child
        // categories remain available, so search from the end.
        if let Some(cat) = cats.iter().rev().find(|cat| cat.path == path[..depth]) {
            if let Some(color) = cat.color {
                return color;
            }
        }
    }
    rgb(204, 204, 204)
}

/// Port of upstream `getCategoryColorFromEvent`: categorizable bucket types
/// use `matchString` over their combined categorization string, unmatched
/// categorizable events use the configured fallback color, and other bucket
/// types fall back to their title hash color.
pub fn categorize_event(
    bucket_type: &str,
    event: &Event,
    settings: &serde_json::Value,
) -> (Vec<String>, Color) {
    let classes = crate::pages::activity::categorize::load_classes(settings);
    let subject = match bucket_type {
        "currentwindow" => Some(format!(
            "{}\n{}",
            data_string(event, "app").unwrap_or(""),
            data_string(event, "title").unwrap_or("")
        )),
        "web.tab.current" => Some(format!(
            "{}\n{}",
            data_string(event, "title").unwrap_or(""),
            data_string(event, "url").unwrap_or("")
        )),
        kind if kind.starts_with("app.editor") => {
            Some(data_string(event, "file").unwrap_or("").to_string())
        }
        kind if kind.starts_with("general.stopwatch") => {
            Some(data_string(event, "label").unwrap_or("").to_string())
        }
        _ => None,
    };

    if let Some(subject) = subject {
        if let Some(path) =
            crate::pages::activity::categorize::match_string(&classes, &subject, Some(event))
        {
            let color = crate::pages::activity::categorize::color_for_category(
                &classes,
                &path,
                rgb(204, 204, 204),
            );
            return (path, color);
        }
        let use_fallback = settings
            .get("useColorFallback")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let color = if use_fallback {
            color_from_string(&subject)
        } else {
            rgb(204, 204, 204)
        };
        return (vec!["Uncategorized".into()], color);
    }

    if bucket_type == "afkstatus" {
        let status = data_string(event, "status").unwrap_or("unknown");
        return (vec![status.into()], color_from_string(status));
    }
    (
        vec!["Uncategorized".into()],
        color_from_string(&title_for_event(bucket_type, event)),
    )
}

pub fn title_for_event(bucket_type: &str, event: &Event) -> String {
    match bucket_type {
        "currentwindow" => data_string(event, "app").unwrap_or("").to_string(),
        "web.tab.current" => {
            let url = data_string(event, "url").unwrap_or("");
            url.split("://")
                .nth(1)
                .and_then(|rest| rest.split('/').next())
                .map(|host| host.strip_prefix("www.").unwrap_or(host).to_string())
                .filter(|host| !host.is_empty())
                .unwrap_or_else(|| url.to_string())
        }
        "afkstatus" => data_string(event, "status").unwrap_or("").to_string(),
        kind if kind.starts_with("app.editor") => data_string(event, "file")
            .and_then(|file| file.rsplit('/').next())
            .unwrap_or("")
            .to_string(),
        kind if kind.starts_with("general.stopwatch") => {
            data_string(event, "label").unwrap_or("").to_string()
        }
        _ => {
            if let Some(title) = data_string(event, "title") {
                return title.to_string();
            }
            if event.data.len() == 1
                && let Some(value) = event.data.values().next().and_then(|v| v.as_str())
            {
                let mut units = 0usize;
                return value
                    .chars()
                    .take_while(|c| {
                        units += c.len_utf16();
                        units <= 50
                    })
                    .collect();
            }
            String::new()
        }
    }
}

/// Expand `not-afk` events into the periods they cover, mirroring aw-server's `flood`.
/// Real AFK watchers often emit zero-duration status transitions, so a status lasts until
/// the following transition even when its stored duration is zero.
pub fn not_afk_periods(afk_events: &[Event]) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let mut sorted = afk_events.to_vec();
    sorted.sort_by_key(|event| event.timestamp);
    let mut periods = Vec::new();
    for (index, event) in sorted.iter().enumerate() {
        if data_string(event, "status") != Some("not-afk") {
            continue;
        }
        let mut end = event.timestamp + event.duration;
        if end <= event.timestamp {
            if let Some(next) = sorted.get(index + 1) {
                end = next.timestamp;
            }
        }
        if end > event.timestamp {
            periods.push((event.timestamp, end));
        }
    }
    periods
}

/// Active periods for one device host, matching the canonical query's
/// `not_afk = period_union(not_afk, matching app/title events)` behavior when
/// `alwaysActivePattern` is configured. Keeping this host-scoped matters in
/// multi-device buckets: one machine's activity must not make another machine
/// count as active.
pub fn active_periods_for_host(core: &CoreData, host: &str) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    active_periods_for_host_with_events(core, &core.events_by_bucket, host)
}

/// Variant used when a page has fetched events for a range outside the shared
/// core cache. Bucket metadata/settings still come from the core snapshot,
/// while event contents come from the supplied per-bucket map.
pub fn active_periods_for_host_with_events(
    core: &CoreData,
    events_by_bucket: &HashMap<String, Vec<Event>>,
    host: &str,
) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let mut afk_events = Vec::new();
    for bucket in core.buckets.values() {
        if bucket._type == "afkstatus" && bucket.hostname == host {
            afk_events.extend(
                events_by_bucket
                    .get(&bucket.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
                    .iter()
                    .cloned(),
            );
        }
    }
    afk_events.sort_by_key(|event| event.timestamp);
    let mut periods = not_afk_periods(&afk_events);
    let pattern = core
        .settings
        .get("alwaysActivePattern")
        .or_else(|| core.settings.get("always_active_pattern"))
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty());
    if let Some(pattern) = pattern
        && let Ok(re) = Regex::new(pattern)
    {
        for bucket in core.buckets.values() {
            if bucket.hostname != host || bucket._type != "currentwindow" {
                continue;
            }
            for event in events_by_bucket
                .get(&bucket.id)
                .map(Vec::as_slice)
                .unwrap_or(&[])
            {
                let matches = data_string(event, "app").is_some_and(|value| re.is_match(value))
                    || data_string(event, "title").is_some_and(|value| re.is_match(value));
                let end = event_end(event);
                if matches && end > event.timestamp {
                    periods.push((event.timestamp, end));
                }
            }
        }
    }
    periods.sort_by_key(|(start, _)| *start);
    let mut merged: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
    for (start, end) in periods {
        if end <= start {
            continue;
        }
        if let Some((_, last_end)) = merged.last_mut()
            && start <= *last_end
        {
            *last_end = (*last_end).max(end);
            continue;
        }
        merged.push((start, end));
    }
    merged
}

/// Clip an event to the periods when the user was not AFK, as the upstream
/// `filter_period_intersect` query transform does. One window event can therefore
/// become several shorter active fragments.
pub fn filter_period_intersect(
    event: &Event,
    periods: &[(DateTime<Utc>, DateTime<Utc>)],
) -> Vec<Event> {
    let event_end = event.timestamp + event.duration;
    let mut out = Vec::new();
    for (start, end) in periods {
        let clipped_start = event.timestamp.max(*start);
        let clipped_end = event_end.min(*end);
        if clipped_end > clipped_start {
            let mut clipped = event.clone();
            clipped.timestamp = clipped_start;
            clipped.duration = clipped_end - clipped_start;
            out.push(clipped);
        }
    }
    out
}

pub fn event_end(event: &Event) -> DateTime<Utc> {
    event.timestamp + event.duration
}

/// Exact `seconds_to_duration` behavior from upstream: every component is floored,
/// rather than rounding fractional totals up to the next second.
pub fn friendly_duration(seconds: f64, locale: &str) -> String {
    let hours = (seconds / 3600.0).floor() as i64;
    let minutes = ((seconds / 60.0) % 60.0).floor() as i64;
    let secs = (seconds % 60.0).floor() as i64;
    let hour_unit = crate::i18n::tr(locale, "common.durationHours");
    let minute_unit = crate::i18n::tr(locale, "common.durationMinutes");
    let second_unit = crate::i18n::tr(locale, "common.durationSeconds");
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}{hour_unit}"));
        parts.push(format!("{minutes}{minute_unit}"));
    } else if minutes > 0 {
        parts.push(format!("{minutes}{minute_unit}"));
    }
    parts.push(format!("{secs}{second_unit}"));
    parts.join(" ")
}

pub fn format_clock(ts: DateTime<Utc>) -> String {
    ts.with_timezone(&Local).format("%H:%M").to_string()
}

pub fn format_datetime(ts: DateTime<Utc>) -> String {
    ts.with_timezone(&Local)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

pub fn short_bucket_label(bucket_id: &str) -> String {
    let head = bucket_id.split('_').next().unwrap_or(bucket_id);
    let body = head
        .strip_prefix("aw-watcher-")
        .or_else(|| head.strip_prefix("aw-"))
        .unwrap_or(head);
    if body.is_empty() || body == head {
        bucket_id.to_string()
    } else {
        body.to_string()
    }
}

fn button_styled(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    idle_text: Color,
    idle_fill: Color,
    idle_border: Color,
    active_fill: Color,
    pad_x: f32,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .focus_on_press()
        .press_on_return()
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .h(31.0)
        .px(pad_x)
        .center()
        .radius(3.0)
        .fill(if selected { active_fill } else { idle_fill })
        .hover_fill(if selected { active_fill } else { idle_fill })
        .border(1.0, if selected { active_fill } else { idle_border })
        .opacity(if enabled { 1.0 } else { 0.65 })
        .child(text(label).font(type_::label()).color(if selected {
            Color::WHITE
        } else {
            idle_text
        }))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
}

fn select_box(key: &'static str, value: String, width: f32, t: AwTheme) -> El {
    el().key(key)
        .w(width)
        .h(31.0)
        .px(8.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .center_y()
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(value)
                        .font(type_::body())
                        .color(t.text)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(text("⌄").font(type_::label()).color(t.text)),
        )
}

/// Bootstrap `select.form-control-sm` backed by Rune's native popup menu.
/// `options` are `(stable id, visible label)` pairs; `selected` is the stable id.
pub fn select_menu(
    key: &'static str,
    value: impl Into<String>,
    width: f32,
    options: Vec<(String, String)>,
    selected: impl Into<String>,
    t: AwTheme,
    on_pick: impl Fn(&mut AppState, Option<&str>, &mut Tx) + 'static,
) -> El {
    let value = value.into();
    let selected = selected.into();
    let on_pick = Rc::new(on_pick);
    select_box(key, value, width, t)
        .role("button")
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let menu = PopupMenu::picker(options.clone(), selected.as_str());
            let on_pick = on_pick.clone();
            tx.popup_menu(menu, key, move |s: &mut AppState, picked, tx: &mut Tx| {
                (*on_pick)(s, picked, tx);
            });
        })
}

/// All selectable category paths, including ancestor prefixes, sorted by their
/// visible `A > B` label exactly like upstream `allCategoriesSelect`.
pub fn all_category_options(settings: &serde_json::Value) -> Vec<Vec<String>> {
    let mut unique = std::collections::HashSet::new();
    let mut paths = Vec::new();
    for category in categories(settings) {
        for end in 1..=category.path.len() {
            let path = category.path[..end].to_vec();
            if unique.insert(path.join("\u{1f}")) {
                paths.push(path);
            }
        }
    }
    paths.sort_by_key(|path| path.join(" > "));
    paths
}

/// Bootstrap's `btn-outline-secondary btn-sm`, the treatment used by the
/// timeline mode and view radio groups.
pub fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_styled(
        key,
        label,
        selected,
        rgb(108, 117, 125),
        Color::WHITE,
        rgb(108, 117, 125),
        rgb(108, 117, 125),
        8.0,
        true,
        on_press,
    )
}

/// Bootstrap's `btn-outline-dark btn-sm`.
pub fn button_dark(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_styled(
        key,
        label,
        selected,
        rgb(52, 58, 64),
        Color::WHITE,
        rgb(52, 58, 64),
        rgb(52, 58, 64),
        8.0,
        true,
        on_press,
    )
}

/// Bootstrap's `btn-outline-dark btn-sm` with HTML-disabled button behavior
/// when `enabled` is false: dimmed, unfocusable and non-interactive.
pub fn button_dark_enabled(
    key: impl Into<String>,
    label: impl Into<String>,
    enabled: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_styled(
        key,
        label,
        false,
        rgb(52, 58, 64),
        Color::WHITE,
        rgb(52, 58, 64),
        rgb(52, 58, 64),
        8.0,
        enabled,
        on_press,
    )
}

/// Bootstrap's `btn-outline-dark btn-sm px-3`, used by the Trends period and
/// granularity button groups.
pub fn button_dark_px3(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_styled(
        key,
        label,
        selected,
        rgb(52, 58, 64),
        Color::WHITE,
        rgb(52, 58, 64),
        rgb(52, 58, 64),
        12.0,
        true,
        on_press,
    )
}

/// Bootstrap's `btn-light btn-sm` quick-duration treatment. The checked state
/// is customized upstream to `#495057` in `InputTimeInterval.vue`.
pub fn button_light(
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    button_styled(
        key,
        label,
        selected,
        rgb(33, 37, 41),
        rgb(248, 249, 250),
        rgb(248, 249, 250),
        rgb(73, 80, 87),
        8.0,
        true,
        on_press,
    )
}

/// A text-bearing small button with an icon, matching Bootstrap's 4px icon/text gap.
pub fn icon_button_dark(
    key: impl Into<String>,
    button_icon: &'static Icon,
    label: impl Into<String>,
    selected: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let fg = if selected {
        Color::WHITE
    } else {
        rgb(52, 58, 64)
    };
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(31.0)
        .px(8.0)
        .center_y()
        .radius(3.0)
        .fill(if selected {
            rgb(52, 58, 64)
        } else {
            Color::WHITE
        })
        .border(1.0, rgb(52, 58, 64))
        .child(
            row()
                .center_y()
                .gap(5.0)
                .child(icon(button_icon, 12.0).color(fg))
                .child(text(label).font(type_::label()).color(fg)),
        )
        .on_press(on_press)
}

pub fn small_chip(label: impl Into<String>, t: AwTheme) -> El {
    row()
        .center_y()
        .h(31.0)
        .px(10.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(222, 226, 230))
        .border_layout()
        .child(
            text(label.into())
                .font(rune::tok::TextStyle::new(14.0, 400.0).lh(17.5))
                .color(t.text_muted),
        )
}

pub fn clickable_chip(
    key: &'static str,
    label: impl Into<String>,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .h(31.0)
        .px(10.0)
        .radius(4.0)
        .fill(t.surface)
        .hover_fill(t.surface_muted)
        .border(1.0, rgb(222, 226, 230))
        .child(text(label).font(type_::label()).color(t.text))
        .on_press(on_press)
}

pub fn warning_alert(message: impl Into<String>, _t: AwTheme) -> El {
    el().w_full()
        .px(20.0)
        .py(12.0)
        .radius(4.0)
        .fill(rgb(255, 243, 205))
        .border(1.0, rgb(255, 238, 186))
        .border_layout()
        .child(
            text(message.into())
                .font(type_::body())
                .color(rgb(133, 100, 4)),
        )
}

pub fn danger_alert(message: impl Into<String>, _t: AwTheme) -> El {
    el().w_full()
        .px(20.0)
        .py(12.0)
        .radius(4.0)
        .fill(rgb(248, 215, 218))
        .border(1.0, rgb(245, 198, 203))
        .border_layout()
        .child(
            text(message.into())
                .font(type_::body())
                .color(rgb(114, 28, 36)),
        )
}

pub fn info_alert(message: impl Into<String>, t: AwTheme) -> El {
    el().w_full()
        .px(20.0)
        .py(12.0)
        .radius(4.0)
        .fill(t.info)
        .border(1.0, t.border_light)
        .child(text(message.into()).font(type_::body()).color(t.text))
}

pub fn checkbox_row(
    key: &'static str,
    label: &'static str,
    checked: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let fallback_label;
    let accessible_label = if label.is_empty() {
        fallback_label = key.replace('-', " ");
        fallback_label.as_str()
    } else {
        label
    };
    row()
        .key(key)
        .role("checkbox")
        .label(accessible_label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .gap(7.0)
        .child(
            el().size(16.0, 16.0)
                .radius(3.0)
                .fill(if checked { t.primary } else { t.surface })
                .border(
                    1.0,
                    if checked {
                        t.primary
                    } else {
                        rgb(206, 212, 218)
                    },
                )
                .center()
                .child(if checked {
                    text("✓").font(type_::label()).color(Color::WHITE)
                } else {
                    text("").font(type_::label())
                }),
        )
        .child(text(label).font(type_::body()).color(t.text))
        .on_press(on_press)
}

pub fn rect_points(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

pub fn ring_segment(
    cx: f32,
    cy: f32,
    outer: f32,
    inner: f32,
    start_deg: f32,
    end_deg: f32,
) -> rune::Path {
    let mut path = rune::Path::new();
    let steps = 48;
    for i in 0..=steps {
        let angle = (start_deg + (end_deg - start_deg) * i as f32 / steps as f32).to_radians();
        let p = [cx + angle.cos() * outer, cy + angle.sin() * outer];
        path = if i == 0 {
            path.move_to(p)
        } else {
            path.line_to(p)
        };
    }
    for i in (0..=steps).rev() {
        let angle = (start_deg + (end_deg - start_deg) * i as f32 / steps as f32).to_radians();
        path = path.line_to([cx + angle.cos() * inner, cy + angle.sin() * inner]);
    }
    path.close()
}

pub fn polar(cx: f32, cy: f32, radius: f32, angle: f32) -> [f32; 2] {
    [cx + radius * angle.cos(), cy + radius * angle.sin()]
}

pub fn event_duration(event: &Event) -> f64 {
    event_seconds(event)
}

pub fn empty_col_key(key: &'static str) -> El {
    col().key(key).w_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(data: serde_json::Value) -> Event {
        Event::new(
            DateTime::<Utc>::from_timestamp(0, 0).unwrap(),
            chrono::Duration::seconds(1),
            data.as_object().unwrap().clone(),
        )
    }

    #[test]
    fn upstream_match_string_rank_and_select_keys_drive_event_category() {
        let settings = serde_json::json!({"classes": [
            {"name":["Root"],"rule":{"type":"regex","regex":"code","priority":100}},
            {"name":["A","B","C","D","Deep"],"rule":{"type":"regex","regex":"code"}}
        ]});
        let ev = event(serde_json::json!({"app":"code","title":""}));
        assert_eq!(
            categorize_event("currentwindow", &ev, &settings).0,
            vec!["Root"]
        );

        let settings = serde_json::json!({"classes": [
            {"name":["Terminal"],"rule":{"type":"regex","regex":"^main.rs$","select_keys":["app"]}}
        ]});
        let ev = event(serde_json::json!({"app":"shell","title":"main.rs"}));
        assert_eq!(
            categorize_event("currentwindow", &ev, &settings).0,
            vec!["Uncategorized"]
        );
    }

    #[test]
    fn categories_use_active_sets_instead_of_overlaying_install_defaults() {
        let settings = serde_json::json!({
            "active_set_ids": ["primary"],
            "category_sets": [{"id":"primary","categories":[
                {"name":["Custom"],"rule":{"type":"regex","regex":"custom"},"data":{"color":"#123456"}}
            ]}],
            "classes": []
        });
        let cats = categories(&settings);
        assert!(cats.iter().any(|cat| cat.path == vec!["Custom"]));
        assert!(!cats.iter().any(|cat| cat.path == vec!["Work"]));
    }

    #[test]
    fn upstream_unmatched_categorizable_events_use_configured_fallback_color() {
        let settings = serde_json::json!({"classes": [], "useColorFallback": true});
        let ev = event(serde_json::json!({"app":"unknown-app","title":"unknown-title"}));
        let (_, color) = categorize_event("currentwindow", &ev, &settings);
        assert_eq!(color, color_from_string("unknown-app\nunknown-title"));

        let settings = serde_json::json!({"classes": [], "useColorFallback": false});
        let (_, color) = categorize_event("currentwindow", &ev, &settings);
        assert_eq!(color, rgb(204, 204, 204));
    }

    #[test]
    fn upstream_unknown_bucket_color_uses_title_attr_hash() {
        let settings = serde_json::json!({"classes": []});
        let ev = event(serde_json::json!({"title":"mystery title"}));
        let (_, color) = categorize_event("custom.type", &ev, &settings);
        assert_eq!(color, color_from_string("mystery title"));
    }
}
