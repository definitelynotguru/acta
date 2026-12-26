use std::cell::RefCell;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Local, NaiveDate, TimeZone, Timelike, Utc};
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, Cx, El, Key, Latest, LineCap, Shape, TextEdit, Tx, canvas, col, el, row, spacer,
    text,
};
use rune_kit::Spinner;
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::model::{data_string, event_seconds};
use crate::pages::query::controls::{
    AW_CALENDAR, AW_CLOCK, AW_TAGS, icon_chip, small_button, small_secondary_button,
};
use crate::theme::AwTheme;
use crate::ui;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use productivity_ui::{
    alert, button, choice_row, field_label, input, input_fill, outline_button, save_text_file,
    select_menu, select_menu_fill_md,
};

pub(crate) type ReportLoad = (
    String,
    Result<(Vec<Event>, u128, DateTime<Utc>, DateTime<Utc>), String>,
);

pub struct State {
    pub pattern: TextEdit,
    pub start: TextEdit,
    pub end: TextEdit,
    pub show_options: bool,
    pub filter_afk: bool,
    /// Selected hostname, stored by identity rather than dropdown position.
    /// Empty means upstream's initial first-known-host default.
    pub hostname: String,
    /// 0 = existing categories, 1 = custom regular expression.
    pub mode_index: usize,
    /// Selected category paths, matching upstream's tags control.
    pub selected_categories: Vec<Vec<String>>,
    /// 0 event list, 1 timeline, 2 summary, 3 raw JSON.
    pub vis_method: usize,
    pub summary_key: TextEdit,
    pub event_list_limit: usize,
    pub event_list_expanded: bool,
    result: RefCell<Vec<Event>>,
    /// Exact query interval belonging to the currently displayed result. The
    /// editable date fields can move on after generation; upstream keeps the
    /// resolved result's period for the timeline barchart, so the answer
    /// carries this snapshot with it.
    result_period: RefCell<Option<(DateTime<Utc>, DateTime<Utc>)>>,
    /// Category taxonomy/colors cloned when the current result was submitted.
    /// Upstream freezes `classes` with the other generation inputs, so later
    /// category edits must not recolor an already generated report.
    result_classes: RefCell<Option<Vec<crate::pages::settings::categories::CatEdit>>>,
    error: RefCell<String>,
    query_ms: RefCell<Option<u128>>,
    /// Visible report-timeline window inside `result_period`.
    pub timeline_view_start: Option<DateTime<Utc>>,
    pub timeline_view_end: Option<DateTime<Utc>>,
    pub timeline_selected_event: Option<String>,
    pub timeline_selected_key: Option<String>,
    /// Window captured at pointer-down for vis-timeline-style drag panning.
    pub timeline_drag_origin: Option<(DateTime<Utc>, DateTime<Utc>)>,
    /// Independent viewport/selection for SelectableEventView's optional second
    /// VisTimeline instance. Upstream constructs separate widgets even though
    /// they initially show the same window.
    pub secondary_timeline_view_start: Option<DateTime<Utc>>,
    pub secondary_timeline_view_end: Option<DateTime<Utc>>,
    pub secondary_timeline_selected_event: Option<String>,
    pub secondary_timeline_selected_key: Option<String>,
    pub secondary_timeline_drag_origin: Option<(DateTime<Utc>, DateTime<Utc>)>,
    /// Fluid content width measured by layout, like vis-timeline's width.
    pub visual_width: f32,
    /// Latest canonical report query. The answer key is a fingerprint of every
    /// control and core input that shaped the request, so central polling can
    /// discard it when the user edited the report inputs while it was running.
    pub loader: Latest<ReportLoad>,
    pub generating: bool,
}

impl Default for State {
    fn default() -> Self {
        let today = crate::clock::now_local().date_naive();
        let yesterday = (today - chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        let tomorrow = (today + chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        Self {
            pattern: TextEdit::default(),
            start: { TextEdit::new(yesterday) },
            end: { TextEdit::new(tomorrow) },
            show_options: false,
            filter_afk: true,
            hostname: String::new(),
            mode_index: 0,
            selected_categories: Vec::new(),
            vis_method: 0,
            summary_key: TextEdit::new("title"),
            event_list_limit: 100,
            event_list_expanded: false,
            result: RefCell::new(Vec::new()),
            result_period: RefCell::new(None),
            result_classes: RefCell::new(None),
            error: RefCell::new(String::new()),
            query_ms: RefCell::new(None),
            timeline_view_start: None,
            timeline_view_end: None,
            timeline_selected_event: None,
            timeline_selected_key: None,
            timeline_drag_origin: None,
            secondary_timeline_view_start: None,
            secondary_timeline_view_end: None,
            secondary_timeline_selected_event: None,
            secondary_timeline_selected_key: None,
            secondary_timeline_drag_origin: None,
            visual_width: 0.0,
            loader: Latest::default(),
            generating: false,
        }
    }
}

fn parse_day(day: &str, _end: bool) -> Option<chrono::DateTime<Utc>> {
    let date = NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?;
    // Browser date inputs hand moment() a plain `YYYY-MM-DD` string, which is
    // local midnight for both endpoints. The stop date is therefore exclusive.
    let naive = date.and_hms_opt(0, 0, 0)?;
    Some(
        Local
            .from_local_datetime(&naive)
            .single()?
            .with_timezone(&Utc),
    )
}

fn host_buckets(core: &crate::model::CoreData, host: &str) -> Option<(String, String)> {
    let mut window = None;
    let mut afk = None;
    for bucket in core.buckets.values() {
        if bucket.hostname != host {
            continue;
        }
        if bucket._type == "currentwindow"
            && !bucket.id.starts_with("aw-watcher-android")
            && window.is_none()
        {
            window = Some(bucket.id.clone());
        }
        if bucket._type == "afkstatus" && afk.is_none() {
            afk = Some(bucket.id.clone());
        }
    }
    // Upstream desktopBucketIds falls back to the conventional watcher id
    // when no AFK bucket is loaded. The server then reports the missing bucket
    // instead of AFK filtering being silently skipped.
    Some((
        window?,
        afk.unwrap_or_else(|| format!("aw-watcher-afk_{host}")),
    ))
}

fn effective_host(hosts: &[String], state: &State) -> String {
    if !state.hostname.is_empty() && hosts.iter().any(|host| host == &state.hostname) {
        state.hostname.clone()
    } else {
        hosts.first().cloned().unwrap_or_default()
    }
}

fn input_key_with_core(s: &AppState, core: &crate::model::CoreData) -> Option<String> {
    let state = &s.pages.report;
    let hosts = core.hostnames();
    let host = effective_host(&hosts, state);
    let (window_bucket, afk_bucket) = host_buckets(core, &host)?;
    let classes = if state.mode_index == 1 {
        serde_json::Value::Null
    } else {
        serde_json::Value::Array(
            crate::pages::activity::categorize::effective_category_entries(&core.settings),
        )
    };
    Some(
        json!({
            "server_url": s.server_url.as_str(),
            "host": host,
            "window_bucket": window_bucket,
            "afk_bucket": afk_bucket,
            "start": state.start.text.as_str(),
            "end": state.end.text.as_str(),
            "filter_afk": state.filter_afk,
            "mode_index": state.mode_index,
            "pattern": state.pattern.text.as_str(),
            "selected_categories": &state.selected_categories,
            "classes": classes,
        })
        .to_string(),
    )
}

/// Fingerprint of the report inputs as they currently stand. Central polling
/// compares this with the key carried by a worker answer before applying it.
pub(crate) fn current_input_key(s: &AppState) -> Option<String> {
    input_key_with_core(s, s.core_ready()?)
}

#[derive(Debug)]
struct PreparedReport {
    key: String,
    server_url: String,
    query: String,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

fn effective_report_classes(
    settings: &serde_json::Value,
) -> Vec<crate::pages::settings::categories::CatEdit> {
    let entries = crate::pages::activity::categorize::effective_category_entries(settings);
    let parsed =
        crate::pages::settings::categories::parse_classes(&serde_json::Value::Array(entries));
    crate::pages::settings::categories::create_missing_parents(&parsed)
}

fn selected_rules(
    specs: &[crate::pages::settings::categories::CatEdit],
    selected_categories: &[Vec<String>],
) -> Vec<crate::pages::settings::categories::CatEdit> {
    specs
        .iter()
        .filter(|cat| {
            !cat.rule_none
                && selected_categories.iter().any(|path| {
                    !path.is_empty()
                        && path.len() <= cat.name.len()
                        && path
                            .iter()
                            .enumerate()
                            .all(|(i, part)| cat.name[i] == *part)
                })
        })
        .cloned()
        .collect()
}

fn can_generate(state: &State, specs: &[crate::pages::settings::categories::CatEdit]) -> bool {
    if state.mode_index == 1 {
        // Custom mode always emits one synthetic `searched` rule, even when
        // its regex is empty or whitespace.
        true
    } else {
        !selected_rules(specs, &state.selected_categories).is_empty()
    }
}

fn display_report_classes(s: &AppState) -> Vec<crate::pages::settings::categories::CatEdit> {
    if let Some(classes) = s.pages.report.result_classes.borrow().as_ref() {
        return classes.clone();
    }
    s.core_ready()
        .map(|core| effective_report_classes(&core.settings))
        .unwrap_or_else(crate::pages::settings::categories::default_classes)
}

fn prepare_report(s: &AppState) -> Result<PreparedReport, String> {
    let locale = crate::effective_locale(s);
    let state = &s.pages.report;
    let Some(core) = s.core_ready() else {
        return Err(crate::i18n::tr(&crate::effective_locale(s), "common.requestFailed").into());
    };
    let hosts = core.hostnames();
    let host = effective_host(&hosts, state);
    let Some((window_bucket, afk_bucket)) = host_buckets(core, &host) else {
        return Err(crate::i18n::tr(&locale, "report.noWindowBucket").into());
    };
    let invalid_period = || "Report end must be after its start.".to_string();
    let (Some(start), Some(end)) = (
        parse_day(&state.start.text, false),
        parse_day(&state.end.text, true),
    ) else {
        return Err(invalid_period());
    };
    if end <= start {
        return Err(invalid_period());
    }
    // `SelectCategoriesOrPattern` either emits the custom regex as a synthetic
    // `searched` category, or emits every selected category plus descendants
    // that actually have regex rules. The filter then uses all emitted paths.
    let (rules_value, filter_paths) = if state.mode_index == 1 {
        let pattern = state.pattern.text.clone();
        (
            json!([[["searched"], {"type":"regex","regex":pattern}]]),
            vec![vec!["searched".to_string()]],
        )
    } else {
        let specs = effective_report_classes(&core.settings);
        let selected = selected_rules(&specs, &state.selected_categories);
        if selected.is_empty() {
            return Err(crate::i18n::tr(&locale, "report.chooseCategory").into());
        }
        let rules = selected
            .iter()
            .map(|cat| {
                json!([
                    cat.name.clone(),
                    cat.to_json()
                        .get("rule")
                        .cloned()
                        .unwrap_or(json!({"type":"none"}))
                ])
            })
            .collect::<Vec<_>>();
        let paths = selected
            .iter()
            .map(|cat| cat.name.clone())
            .collect::<Vec<_>>();
        (json!(rules), paths)
    };
    let categories = rules_value.to_string().replace("\\\\", "\\");
    let filter_categories = json!(filter_paths).to_string();
    let mut query = format!("events = flood(query_bucket({:?}));\n", window_bucket);
    if state.filter_afk && !afk_bucket.is_empty() {
        query.push_str(&format!(
            "not_afk = flood(query_bucket({:?}));\nnot_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);\nevents = filter_period_intersect(events, not_afk);\n",
            afk_bucket
        ));
    }
    query.push_str(&format!(
        "events = categorize(events, {categories});\nevents = filter_keyvals(events, \"$category\", {filter_categories});\nRETURN = events;"
    ));
    Ok(PreparedReport {
        key: input_key_with_core(s, core).unwrap_or_default(),
        server_url: s.server_url.clone(),
        query,
        start,
        end,
    })
}

fn generate_report(s: &mut AppState) {
    // Upstream does not clear a prior error when generation starts: the error
    // is replaced by a failure and cleared only by a successful result. The
    // previous successful result and query time likewise remain visible while
    // the new request is in flight.
    let prepared = match prepare_report(s) {
        Ok(prepared) => prepared,
        Err(message) => {
            let state = &mut s.pages.report;
            state.loader.cancel();
            state.generating = false;
            *state.error.borrow_mut() = message;
            return;
        }
    };
    if let Some(core) = s.core_ready() {
        *s.pages.report.result_classes.borrow_mut() =
            Some(effective_report_classes(&core.settings));
    }
    s.pages.report.generating = true;
    s.pages.report.loader.request(
        (
            prepared.server_url,
            prepared.key,
            prepared.query,
            prepared.start,
            prepared.end,
        ),
        |(server_url, key, query, start, end)| {
            let started = std::time::Instant::now();
            let result = client_for(&server_url)
                .and_then(|client| {
                    client
                        .query(&query, vec![(start, end)])
                        .map_err(|err| err.to_string())
                })
                .map(|mut values| {
                    let mut events = values
                        .pop()
                        .and_then(|value| serde_json::from_value::<Vec<Event>>(value).ok())
                        .unwrap_or_default();
                    // Upstream displays newest events first (`orderBy timestamp desc`).
                    events.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
                    (events, started.elapsed().as_millis(), start, end)
                });
            (key, result)
        },
    );
}

/// Apply one worker answer on the UI thread. Upstream clones all input
/// controls before awaiting, so later edits do not invalidate this generation;
/// only a newer submission (including one failing validation) supersedes it.
pub(crate) fn apply_result(
    s: &mut AppState,
    _key: String,
    result: Result<(Vec<Event>, u128, DateTime<Utc>, DateTime<Utc>), String>,
) {
    let state = &mut s.pages.report;
    state.generating = false;
    match result {
        Ok((events, query_ms, period_start, period_end)) => {
            let primary_window = report_timeline_window_extent(&events, 500);
            let secondary_window = report_timeline_window_extent(&events, usize::MAX);
            *state.result.borrow_mut() = events;
            *state.result_period.borrow_mut() = Some((period_start, period_end));
            *state.query_ms.borrow_mut() = Some(query_ms);
            let (primary_start, primary_end) = primary_window.unwrap_or((period_start, period_end));
            state.timeline_view_start = Some(primary_start);
            state.timeline_view_end = Some(primary_end);
            state.timeline_selected_event = None;
            state.timeline_selected_key = None;
            state.timeline_drag_origin = None;
            let (secondary_start, secondary_end) =
                secondary_window.unwrap_or((period_start, period_end));
            state.secondary_timeline_view_start = Some(secondary_start);
            state.secondary_timeline_view_end = Some(secondary_end);
            state.secondary_timeline_selected_event = None;
            state.secondary_timeline_selected_key = None;
            state.secondary_timeline_drag_origin = None;
            state.event_list_limit = 100;
            state.error.borrow_mut().clear();
        }
        Err(err) => {
            // Report.vue assigns `this.result` only after a successful query. A
            // failed regeneration therefore leaves the previous events, chart,
            // timeline windows and selections on screen while the error alert is
            // shown above the controls.
            *state.error.borrow_mut() = err;
        }
    }
}

fn csv_cell(value: &str) -> String {
    // Upstream neutralizes formula-like cells even after leading spreadsheet
    // whitespace (`CSV_FORMULA_PATTERN = /^[ \t\r\n]*[=+\-@]/`). Window titles
    // are untrusted, so this is part of export behavior rather than formatting.
    let formula_like = value
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '=' | '+' | '-' | '@'));
    let neutral = if formula_like {
        format!("'{value}")
    } else {
        value.to_string()
    };
    let escaped = neutral.replace('"', "\"\"");
    // PapaParse quotes formula-neutralized values, delimiters, CR/LF/quotes,
    // a byte-order mark, and cells whose first or last character is a literal
    // space. Otherwise ordinary text remains unquoted.
    let needs_quotes = formula_like
        || escaped.contains(',')
        || escaped.contains('\r')
        || escaped.contains('\n')
        || escaped.contains('"')
        || escaped.contains('\u{feff}')
        || escaped.starts_with(' ')
        || escaped.ends_with(' ');
    if needs_quotes {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

fn js_csv_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(value) => value.clone(),
        serde_json::Value::Array(items) => {
            items.iter().map(js_csv_value).collect::<Vec<_>>().join(",")
        }
        serde_json::Value::Object(_) => "[object Object]".into(),
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(value) => js_json_number(value),
    }
}

fn category_csv_value(event: &Event) -> String {
    // JavaScript `String(array)` joins entries with commas and does not include
    // brackets. PapaParse then quotes the cell when needed.
    event
        .data
        .get("$category")
        .and_then(|value| value.as_array())
        .map(|parts| parts.iter().map(js_csv_value).collect::<Vec<_>>().join(","))
        .unwrap_or_default()
}

fn report_csv(events: &[Event]) -> String {
    let mut rows = vec!["timestamp,duration,category,app,title".to_string()];
    for event in events {
        let category = category_csv_value(event);
        rows.push(
            [
                event.timestamp.to_rfc3339(),
                event_seconds(event).to_string(),
                csv_cell(&category),
                csv_cell(&event.data.get("app").map(js_csv_value).unwrap_or_default()),
                csv_cell(
                    &event
                        .data
                        .get("title")
                        .map(js_csv_value)
                        .unwrap_or_default(),
                ),
            ]
            .join(","),
        );
    }
    // PapaParse's default newline is CRLF and it does not append a trailing
    // newline after the final record. Its object-with-fields empty-data edge
    // does leave one CRLF after the header.
    if events.is_empty() {
        rows[0].push_str("\r\n");
    }
    rows.join("\r\n")
}

fn encoded_srgb_channels(color: Color) -> [f64; 3] {
    [
        f64::from(rune::color::srgb_encode(color.r).clamp(0.0, 1.0)),
        f64::from(rune::color::srgb_encode(color.g).clamp(0.0, 1.0)),
        f64::from(rune::color::srgb_encode(color.b).clamp(0.0, 1.0)),
    ]
}

fn color_from_srgb_channels(r: f64, g: f64, b: f64, a: f64) -> Color {
    let channel = |value: f64| rune::color::srgb_decode((value.clamp(0.0, 255.0) / 255.0) as f32);
    Color {
        r: channel(r),
        g: channel(g),
        b: channel(b),
        a: a.clamp(0.0, 1.0) as f32,
    }
}

fn rgb_to_hsl_degrees(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let min = r.min(g).min(b);
    let max = r.max(g).max(b);
    let delta = max - min;
    let mut hue = if delta == 0.0 {
        0.0
    } else if r == max {
        (g - b) / delta
    } else if g == max {
        2.0 + (b - r) / delta
    } else {
        4.0 + (r - g) / delta
    };
    hue = (hue * 60.0).min(360.0);
    if hue < 0.0 {
        hue += 360.0;
    }
    let lightness = (min + max) / 2.0;
    let saturation = if delta == 0.0 {
        0.0
    } else if lightness <= 0.5 {
        delta / (max + min)
    } else {
        delta / (2.0 - max - min)
    };
    (hue, saturation * 100.0, lightness * 100.0)
}

fn hsl_to_rgb_channels(h: f64, s: f64, l: f64) -> [f64; 3] {
    let h = h / 360.0;
    let s = s / 100.0;
    let l = l / 100.0;
    if s == 0.0 {
        let value = l * 255.0;
        return [value, value, value];
    }
    let t2 = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let t1 = 2.0 * l - t2;
    let mut rgb = [0.0; 3];
    for (index, value) in rgb.iter_mut().enumerate() {
        let mut t3 = h + (1.0 - index as f64) / 3.0;
        if t3 < 0.0 {
            t3 += 1.0;
        }
        if t3 > 1.0 {
            t3 -= 1.0;
        }
        let channel = if 6.0 * t3 < 1.0 {
            t1 + (t2 - t1) * 6.0 * t3
        } else if 2.0 * t3 < 1.0 {
            t2
        } else if 3.0 * t3 < 2.0 {
            t1 + (t2 - t1) * (2.0 / 3.0 - t3) * 6.0
        } else {
            t1
        };
        *value = channel * 255.0;
    }
    rgb
}

/// The `color` package's `.darken(ratio)` used for vis item borders: reduce
/// HSL lightness by that proportion in encoded sRGB space, then convert back.
fn upstream_darken(color: Color, ratio: f64) -> Color {
    let [r, g, b] = encoded_srgb_channels(color);
    let (h, s, l) = rgb_to_hsl_degrees(r, g, b);
    let l = l - l * ratio;
    let [r, g, b] = hsl_to_rgb_channels(h, s, l);
    let mut darkened = color_from_srgb_channels(r, g, b, f64::from(color.a));
    darkened.a = color.a;
    darkened
}

/// JavaScript's `hashcode` from `util/color.ts`, including UTF-16 code units
/// and 32-bit wrapping. It selects the same four-colour D3 ordinal scale.
fn upstream_hashcode(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |hash, unit| {
        hash.wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(unit as i32)
    })
}

/// Upstream `getColorFromString`: a small custom-name table, otherwise one of
/// `#90CAF9`, `#FFE082`, `#EF9A9A`, `#A5D6A7` selected by the string hash.
fn upstream_color_from_string(value: &str) -> Color {
    let key = value.to_lowercase();
    let rgb = crate::theme::rgb;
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
        "localhost" | "uncategorized" => return rgb(204, 204, 204),
        "github.com" => return rgb(238, 187, 255),
        "stackoverflow.com" => return rgb(248, 174, 116),
        "google.com" | "google.se" => return rgb(0, 170, 255),
        "messenger.com" | "facebook.com" => return rgb(116, 143, 201),
        _ => {}
    }
    const PALETTE: [(u8, u8, u8); 4] = [
        (144, 202, 249),
        (255, 224, 130),
        (239, 154, 154),
        (165, 214, 167),
    ];
    let index = (upstream_hashcode(&key) % 20).unsigned_abs() as usize % PALETTE.len();
    let (r, g, b) = PALETTE[index];
    rgb(r, g, b)
}

/// JavaScript string slicing counts UTF-16 code units. When a slice ends after
/// the first half of a surrogate pair, browsers expose that unrepresentable
/// half-surrogate as U+FFFD; mirror that closest representable behavior.
fn js_utf16_prefix(value: &str, max_units: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for ch in value.chars() {
        let len = ch.len_utf16();
        if units + len <= max_units {
            units += len;
            out.push(ch);
        } else {
            // JavaScript can keep the first half of a surrogate pair in the
            // sliced string. HTML/SVG text rendering exposes that lone
            // surrogate as U+FFFD, the closest representable Rust scalar.
            if len == 2 && units < max_units {
                out.push('\u{fffd}');
            }
            break;
        }
    }
    out
}

/// `getTitleAttr` for the placeholder `{type: 'search'}` bucket upstream
/// creates when Report passes bare events to VisTimeline.
fn report_title_attr(event: &Event) -> String {
    if let Some(title) = data_string(event, "title") {
        return title.to_string();
    }
    if event.data.len() == 1
        && let Some(value) = event.data.values().next().and_then(|value| value.as_str())
    {
        return js_utf16_prefix(value, 50);
    }
    String::new()
}

fn report_event_color(event: &Event) -> Color {
    upstream_color_from_string(&report_title_attr(event))
}

fn category_path(event: &Event) -> Vec<String> {
    event
        .data
        .get("$category")
        .and_then(|value| value.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn category_color(path: &[String], specs: &[crate::pages::settings::categories::CatEdit]) -> Color {
    let uncategorized = crate::theme::rgb(204, 204, 204);
    let Some(mut current) = specs.iter().find(|cat| cat.name == path).cloned() else {
        return uncategorized;
    };
    loop {
        if let Some(hex) = current.color.as_deref() {
            return crate::pages::settings::categories::swatch_color(hex);
        }
        if current.name.len() <= 1 {
            return uncategorized;
        }
        let parent = current.name[..current.name.len() - 1].to_vec();
        let Some(parent_cat) = specs.iter().find(|cat| cat.name == parent).cloned() else {
            return uncategorized;
        };
        current = parent_cat;
    }
}

#[derive(Clone, Debug)]
struct ReportTimelineItem {
    event: Event,
    start_ms: i64,
    end_ms: i64,
    /// Index in the caller's event array before chronological sorting. This is
    /// the fallback component vis-timeline uses in item ids for events without
    /// a datastore id.
    source_index: usize,
    lane: usize,
}

/// Index report events for drawing. This mirrors upstream's caller-visible
/// slice, chronological ordering, invalid/short-event filtering and stable item
/// identity. The provisional temporal lane assigned here is refined for the
/// actual viewport by `assign_visible_timeline_lanes` before painting.
fn report_timeline_items_limited(
    events: &[Event],
    limit: usize,
) -> (Vec<ReportTimelineItem>, usize) {
    let mut ordered = events
        .iter()
        .take(limit)
        .enumerate()
        .filter(|(_, event)| event_seconds(event) > 1.0)
        .map(|(index, event)| (index, event.clone()))
        .collect::<Vec<_>>();
    ordered.sort_by(|(_, a), (_, b)| a.timestamp.cmp(&b.timestamp));
    let mut lane_ends = Vec::<i64>::new();
    let mut items = Vec::new();
    for (source_index, event) in ordered {
        let start_ms = event.timestamp.timestamp_millis();
        let end_ms = start_ms + (event_seconds(&event) * 1000.0).round() as i64;
        if end_ms <= start_ms {
            continue;
        }
        let lane = lane_ends
            .iter()
            .position(|lane_end| *lane_end <= start_ms)
            .unwrap_or_else(|| {
                lane_ends.push(i64::MIN);
                lane_ends.len() - 1
            });
        lane_ends[lane] = end_ms;
        items.push(ReportTimelineItem {
            event,
            start_ms,
            end_ms,
            source_index,
            lane,
        });
    }
    (items, lane_ends.len().max(1))
}

fn report_timeline_items(events: &[Event]) -> (Vec<ReportTimelineItem>, usize) {
    report_timeline_items_limited(events, 500)
}

fn report_timeline_item_key(instance_key: &str, item: &ReportTimelineItem) -> String {
    if let Some(id) = item.event.id {
        format!("report-timeline-item-{instance_key}-id-{id}")
    } else {
        format!(
            "report-timeline-item-{instance_key}-{}-{}",
            item.event.timestamp.timestamp_millis(),
            item.source_index
        )
    }
}

/// Assign lanes for the currently visible window using vis-timeline's spatial
/// collision rule. Horizontal collision is measured in pixels and includes the
/// default ten-pixel item margin, so chronologically touching events can still
/// require separate lanes when zoomed out, while the same events can collapse
/// back onto one lane when zooming in creates a wide enough gap. Items outside
/// the window do not participate in the group's height or lane placement.
fn assign_visible_timeline_lanes(
    items: &mut [ReportTimelineItem],
    view_start: DateTime<Utc>,
    view_end: DateTime<Utc>,
    plot_w: f32,
) -> usize {
    let range_ms = (view_end - view_start).num_milliseconds().max(1) as f64;
    let x_for =
        |ms: i64| (ms - view_start.timestamp_millis()) as f64 / range_ms * f64::from(plot_w);
    let mut lane_right_edges = Vec::<f64>::new();
    for item in items.iter_mut() {
        item.lane = 0;
        if item.end_ms <= view_start.timestamp_millis()
            || item.start_ms >= view_end.timestamp_millis()
        {
            continue;
        }
        let left = x_for(item.start_ms);
        let right = x_for(item.end_ms);
        let width = (((right - left) * 1000.0).round() / 1000.0).max(1.0);
        let right_with_margin = left + width + 10.0;
        let lane = lane_right_edges
            .iter()
            .position(|edge| left >= *edge - 0.001)
            .unwrap_or_else(|| {
                lane_right_edges.push(f64::MIN);
                lane_right_edges.len() - 1
            });
        lane_right_edges[lane] = right_with_margin;
        item.lane = lane;
    }
    lane_right_edges.len().max(1)
}

/// Initial vis-timeline window for a report result. Neither Report's first
/// timeline nor SelectableEventView's second one passes `queriedInterval`, so
/// upstream fits the filtered event extent (`index.entries[0].start` through
/// the maximum indexed end), not the requested report period. The input slice
/// matters: the first timeline receives at most 500 events, while the second
/// receives the whole result.
fn report_timeline_window_extent(
    events: &[Event],
    limit: usize,
) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let mut start_ms = i64::MAX;
    let mut end_ms = i64::MIN;
    for event in events.iter().take(limit) {
        if event_seconds(event) <= 1.0 {
            continue;
        }
        let start = event.timestamp.timestamp_millis();
        let end = start + (event_seconds(event) * 1000.0).round() as i64;
        if end <= start {
            continue;
        }
        start_ms = start_ms.min(start);
        end_ms = end_ms.max(end);
    }
    match (
        DateTime::<Utc>::from_timestamp_millis(start_ms),
        DateTime::<Utc>::from_timestamp_millis(end_ms),
    ) {
        (Some(start), Some(end)) if end_ms > start_ms => Some((start, end)),
        _ => None,
    }
}

fn report_axis_step(seconds: f64) -> f64 {
    if seconds <= 6.0 * 3600.0 {
        15.0 * 60.0
    } else if seconds <= 12.0 * 3600.0 {
        30.0 * 60.0
    } else if seconds <= 24.0 * 3600.0 {
        3600.0
    } else if seconds <= 3.0 * 24.0 * 3600.0 {
        6.0 * 3600.0
    } else if seconds <= 14.0 * 24.0 * 3600.0 {
        24.0 * 3600.0
    } else if seconds <= 70.0 * 24.0 * 3600.0 {
        7.0 * 24.0 * 3600.0
    } else {
        31.0 * 24.0 * 3600.0
    }
}

fn pan_window(
    _query_start: DateTime<Utc>,
    _query_end: DateTime<Utc>,
    view_start: DateTime<Utc>,
    view_end: DateTime<Utc>,
    seconds: f64,
) -> (DateTime<Utc>, DateTime<Utc>) {
    // Report's VisTimeline instances do not pass `queriedInterval`, so upstream
    // sets no min/max scroll bounds. Horizontal panning is a pure translation
    // even when it leaves the report period or the event extent.
    let shift = chrono::Duration::milliseconds((seconds * 1000.0).round() as i64);
    (view_start + shift, view_end + shift)
}

fn zoom_window(
    query_start: DateTime<Utc>,
    query_end: DateTime<Utc>,
    view_start: DateTime<Utc>,
    view_end: DateTime<Utc>,
    factor: f64,
    pointer_fraction: f64,
) -> (DateTime<Utc>, DateTime<Utc>) {
    // vis-timeline options in VisTimeline.vue. The upstream source labels the
    // first value "10min" but actually writes `1000 * 60` (one minute); the
    // written value is what the widget enforces. No report-period min/max bound
    // is installed because Report does not pass `queriedInterval`.
    let _ = (query_start, query_end);
    let min_seconds = 60.0;
    let max_seconds = 24.0 * 31.0 * 3.0 * 3600.0;
    let old_seconds = (view_end - view_start).num_milliseconds().max(1) as f64 / 1000.0;
    let new_seconds = (old_seconds * factor).clamp(min_seconds, max_seconds);
    let anchor_seconds =
        view_start.timestamp_millis() as f64 / 1000.0 + old_seconds * pointer_fraction;
    let width_ms = (new_seconds * 1000.0).round() as i64;
    let new_start_ms = ((anchor_seconds - new_seconds * pointer_fraction) * 1000.0).round() as i64;
    let new_end_ms = new_start_ms + width_ms;
    match (
        DateTime::<Utc>::from_timestamp_millis(new_start_ms),
        DateTime::<Utc>::from_timestamp_millis(new_end_ms),
    ) {
        (Some(start), Some(end)) => (start, end),
        _ => (view_start, view_end),
    }
}

/// Upstream `seconds_to_duration`: hour/minute/second suffixes come from the
/// active Vue i18n catalog while the numeric layout remains fixed.
fn localized_duration(locale: &str, seconds: f64) -> String {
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

fn report_tooltip(locale: &str, event: &Event) -> String {
    let start = event.timestamp.with_timezone(&Local);
    let stop = (event.timestamp + event.duration).with_timezone(&Local);
    let same_day = start.date_naive() == stop.date_naive();
    let (start_text, stop_text) = if same_day {
        (
            start.format("%H:%M:%S").to_string(),
            stop.format("%H:%M:%S").to_string(),
        )
    } else {
        (
            start.format("%Y-%m-%d %H:%M:%S").to_string(),
            stop.format("%Y-%m-%d %H:%M:%S").to_string(),
        )
    };
    let data = js_json_compact(&serde_json::Value::Object(event.data.clone()));
    format!(
        "Start: {start_text}\nStop: {stop_text}\nDuration: {}\nData: {data}",
        localized_duration(locale, event_seconds(event))
    )
}

fn color_luminosity(color: Color) -> f32 {
    // Rune channels are linear-light, matching the WCAG luminosity calculation
    // used by the upstream `color` package's contrast comparison.
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

fn color_contrast(a: Color, b: Color) -> f32 {
    let la = color_luminosity(a);
    let lb = color_luminosity(b);
    if la > lb {
        (la + 0.05) / (lb + 0.05)
    } else {
        (lb + 0.05) / (la + 0.05)
    }
}

fn summary_in_bar_ink(bar: Color) -> (Color, Color) {
    let dark = crate::theme::rgb(51, 51, 51);
    if color_contrast(bar, dark) >= color_contrast(bar, Color::WHITE) {
        (dark, dark)
    } else {
        (Color::WHITE, crate::theme::rgb(238, 238, 238))
    }
}

/// Report's key-based `aw-summary`. Upstream draws the first five events in
/// input order (it does not aggregate them), scales every positive-duration bar
/// to the first positive entry, truncates labels at 80 UTF-16 units, and paints
/// the label twice: dark outside the bar and a contrast colour only inside it.
fn report_summary_chart(
    entries: Vec<(String, f64, Color)>,
    no_data_label: &str,
    width: f32,
    locale: &str,
    t: AwTheme,
) -> El {
    let rows = entries
        .into_iter()
        .take(5)
        .filter(|(_, duration, _)| *duration > 0.0)
        .collect::<Vec<_>>();
    let out = col()
        .key("report-summary-chart")
        .w_full()
        .radius(2.0)
        .border(1.0, t.border_light);
    let Some(longest) = rows.first().map(|(_, duration, _)| *duration) else {
        return out.h(100.0).child(
            text(no_data_label.to_string())
                .font(TextStyle::new(20.0, 400.0))
                .color(t.text_muted)
                .absolute(0.0, 10.0),
        );
    };

    let chart_w = (width - 2.0).max(20.0);
    let chart_h = rows.len() as f32 * 51.0 - 5.0;
    let mut body = col().w_full().h(chart_h);
    for (index, (label, duration, color)) in rows.into_iter().enumerate() {
        let frac = (duration / longest).clamp(0.0, 1.0) as f32;
        let bar_w = (chart_w * frac).max(1.0);
        let y = index as f32 * 51.0;
        let display_label = if label.encode_utf16().count() > 80 {
            format!("{}…", js_utf16_prefix(&label, 79))
        } else {
            label.clone()
        };
        let duration_text = localized_duration(locale, duration);
        let (name_ink, duration_ink) = summary_in_bar_ink(color);
        let tooltip = format!("{label}\n{duration_text}");
        let mut row_el = el()
            .key(format!("report-summary-row-{index}"))
            .w_full()
            .h(46.0)
            .absolute(0.0, y)
            .clip_x()
            .help(tooltip)
            .child(
                el().absolute(0.0, 0.0)
                    .size(bar_w, 46.0)
                    .radius(5.0)
                    .fill(color)
                    .hover_fill(upstream_darken(color, 0.1)),
            )
            // The outside copies are clipped to the region after the bar; the
            // negative x offsets keep them glyph-aligned with the in-bar copies.
            // This is Rune's equivalent of upstream's pair of SVG clipPaths.
            .child(
                el().absolute(bar_w, 0.0)
                    .size((chart_w - bar_w).max(0.0), 46.0)
                    .clip_x()
                    .child(
                        text(display_label.clone())
                            .font(TextStyle::new(14.0, 400.0).lh(21.0))
                            .color(t.text)
                            .absolute(5.0 - bar_w, 4.0),
                    )
                    .child(
                        text(duration_text.clone())
                            .font(TextStyle::new(11.0, 400.0).lh(13.0))
                            .color(t.text_muted)
                            .absolute(5.0 - bar_w, 26.0),
                    ),
            );
        let inside = el()
            .absolute(0.0, 0.0)
            .size(bar_w, 46.0)
            .clip_x()
            .child(
                text(display_label)
                    .font(TextStyle::new(14.0, 400.0).lh(21.0))
                    .color(name_ink)
                    .absolute(5.0, 4.0),
            )
            .child(
                text(duration_text)
                    .font(TextStyle::new(11.0, 400.0).lh(13.0))
                    .color(duration_ink)
                    .absolute(5.0, 26.0),
            );
        row_el = row_el.child(inside);
        body = body.child(row_el);
    }
    out.h(chart_h).child(body)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportTimelineInstance {
    Primary,
    Secondary,
}

fn instance_window(
    state: &State,
    instance: ReportTimelineInstance,
    query_start: DateTime<Utc>,
    query_end: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    match instance {
        ReportTimelineInstance::Primary => (
            state.timeline_view_start.unwrap_or(query_start),
            state.timeline_view_end.unwrap_or(query_end),
        ),
        ReportTimelineInstance::Secondary => (
            state.secondary_timeline_view_start.unwrap_or(query_start),
            state.secondary_timeline_view_end.unwrap_or(query_end),
        ),
    }
}

fn set_instance_window(
    state: &mut State,
    instance: ReportTimelineInstance,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) {
    match instance {
        ReportTimelineInstance::Primary => {
            state.timeline_view_start = Some(start);
            state.timeline_view_end = Some(end);
        }
        ReportTimelineInstance::Secondary => {
            state.secondary_timeline_view_start = Some(start);
            state.secondary_timeline_view_end = Some(end);
        }
    }
}

fn instance_drag_origin(
    state: &State,
    instance: ReportTimelineInstance,
) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    match instance {
        ReportTimelineInstance::Primary => state.timeline_drag_origin,
        ReportTimelineInstance::Secondary => state.secondary_timeline_drag_origin,
    }
}

fn set_instance_drag_origin(
    state: &mut State,
    instance: ReportTimelineInstance,
    origin: Option<(DateTime<Utc>, DateTime<Utc>)>,
) {
    match instance {
        ReportTimelineInstance::Primary => state.timeline_drag_origin = origin,
        ReportTimelineInstance::Secondary => state.secondary_timeline_drag_origin = origin,
    }
}

fn report_timeline_canvas(
    instance: ReportTimelineInstance,
    events: &[Event],
    query_start: DateTime<Utc>,
    _query_end: DateTime<Utc>,
    view_start: DateTime<Utc>,
    view_end: DateTime<Utc>,
    selected_key: &Option<String>,
    selected_detail: &Option<String>,
    width: f32,
    locale: &str,
    t: AwTheme,
) -> El {
    let width = width.max(360.0);
    let instance_key = match instance {
        ReportTimelineInstance::Primary => "primary",
        ReportTimelineInstance::Secondary => "secondary",
    };
    let plot_x = 1.0;
    let plot_w = width - 2.0;
    let (mut items, _) = match instance {
        ReportTimelineInstance::Primary => report_timeline_items(events),
        ReportTimelineInstance::Secondary => report_timeline_items_limited(events, usize::MAX),
    };
    let lane_count = assign_visible_timeline_lanes(&mut items, view_start, view_end, plot_w);
    // A vis range item is content (about 24 px line height) plus 5 px vertical
    // padding and borders, and vis-timeline's default margins leave 10 px at
    // the top, 10 px between colliding lanes and half the vertical margin at
    // the bottom. Keep those metrics fixed instead of squeezing lanes when a
    // dense window needs more of them.
    let lane_h = 36.0;
    let lane_gap = 10.0;
    let plot_h = 10.0 + lane_count as f32 * lane_h + (lane_count - 1) as f32 * lane_gap + 5.0;
    let axis_h = 54.0;
    let height = plot_h + axis_h + 2.0;
    let range_ms = (view_end - view_start).num_milliseconds().max(1) as f64;
    let x_for =
        |ms: i64| plot_x + plot_w * ((ms - view_start.timestamp_millis()) as f64 / range_ms) as f32;

    let axis_line = t.border;
    let minor_grid = t.border_light;
    let axis_text = t.text_muted;
    let mut shape = Shape::new().rounded_rect([0.0, 0.0, width, height - 1.0], 3.0, t.surface);
    shape = shape.stroke_with(
        vec![
            [0.5, 0.5],
            [width - 1.0, 0.5],
            [width - 1.0, height - 1.0],
            [0.5, height - 1.0],
            [0.5, 0.5],
        ],
        true,
        1.0,
        LineCap::Butt,
        t.border,
    );

    // vis-timeline's vertical time grid. Hour boundaries are major lines.
    let range_seconds = range_ms / 1000.0;
    let step = report_axis_step(range_seconds);
    let step_seconds = step as i64;
    let elapsed_steps = (view_start - query_start)
        .num_seconds()
        .div_euclid(step_seconds);
    let first_tick = query_start.timestamp() + elapsed_steps * step_seconds;
    let mut tick = first_tick;
    while tick <= view_end.timestamp() {
        if tick >= view_start.timestamp()
            && let Some(ts) = DateTime::<Utc>::from_timestamp(tick, 0)
        {
            let x = x_for(ts.timestamp_millis());
            if x <= width - 1.0 {
                let major = ts.with_timezone(&Local).minute() == 0;
                shape = shape.line(
                    [x, 1.0],
                    [x, plot_h],
                    1.0,
                    LineCap::Butt,
                    if major { axis_line } else { minor_grid },
                );
            }
        }
        tick += step as i64;
    }
    shape = shape.line(
        [0.0, plot_h],
        [width, plot_h],
        1.0,
        LineCap::Butt,
        axis_line,
    );

    // Event rectangles are all vector geometry in one layer. Borders are a
    // slightly larger rounded rect behind the fill, matching vis-item's darkened
    // border without needing one canvas per event.
    for item in &items {
        let item_start = item.start_ms.max(view_start.timestamp_millis());
        let item_end = item.end_ms.min(view_end.timestamp_millis());
        if item_end <= item_start {
            continue;
        }
        let x = x_for(item_start).max(plot_x);
        let x2 = x_for(item_end).min(plot_x + plot_w);
        let bar_w = (x2 - x).max(2.0);
        let y = 10.0 + item.lane as f32 * (lane_h + lane_gap);
        let color = report_event_color(&item.event);
        let key = report_timeline_item_key(instance_key, item);
        let selected = selected_key.as_deref() == Some(key.as_str());
        // vis-timeline's `.vis-selected` class replaces both the fill and the
        // border rather than merely outlining the existing colour.
        let fill = if selected { t.primary_soft } else { color };
        let border = if selected {
            t.primary
        } else {
            upstream_darken(color, 0.3)
        };
        let border_pad = 0.8;
        shape = shape.rounded_rect(
            [
                (x - border_pad + 0.8).max(0.0),
                (y - border_pad + 0.8).max(0.0),
                bar_w + 2.0 * (border_pad - 0.8),
                lane_h + 2.0 * (border_pad - 0.8),
            ],
            2.0,
            border,
        );
        shape = shape.rounded_rect([x, y, bar_w, lane_h], 2.0, fill);
    }

    let mut overlay = el()
        .w_full()
        .h(height)
        .key(match instance {
            ReportTimelineInstance::Primary => "report-vis-timeline-primary",
            ReportTimelineInstance::Secondary => "report-vis-timeline-secondary",
        })
        .focusable(true)
        .focus_on_press()
        .label("Timeline visualization")
        .child(
            canvas(shape.view_box(width, height))
                .size(width, height)
                .absolute(0.0, 0.0),
        );

    // Labels and independently focusable hit targets. Rune's native help is the
    // tooltip; pressing pins the same upstream table as a detail card because
    // the placeholder search bucket has no editable stored event.
    for (item_index, item) in items.iter().enumerate() {
        let item_start = item.start_ms.max(view_start.timestamp_millis());
        let item_end = item.end_ms.min(view_end.timestamp_millis());
        if item_end <= item_start {
            continue;
        }
        let x = x_for(item_start).max(plot_x);
        let x2 = x_for(item_end).min(plot_x + plot_w);
        let bar_w = (x2 - x).max(2.0);
        let y = 10.0 + item.lane as f32 * (lane_h + lane_gap);
        let label = report_title_attr(&item.event);
        let ink = crate::theme::ink_on(report_event_color(&item.event));
        if bar_w > 44.0 && !label.is_empty() {
            overlay = overlay.child(
                text(label.clone())
                    .font(type_::label())
                    .color(ink)
                    .absolute(x + 5.0, y + lane_h / 2.0 - 7.0)
                    .w(bar_w - 8.0)
                    .truncate(),
            );
        }
        let detail = report_tooltip(locale, &item.event);
        let key = report_timeline_item_key(instance_key, item);
        let press_detail = detail.clone();
        let press_key = key.clone();
        overlay = overlay.child(
            el().key(format!("report-timeline-hit-{item_index}-{key}"))
                .role("button")
                .label(if label.is_empty() { "event" } else { &label })
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .absolute(x, y)
                .size(bar_w, lane_h)
                .help(detail)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    if instance == ReportTimelineInstance::Secondary {
                        s.pages.report.secondary_timeline_selected_event =
                            Some(press_detail.clone());
                        s.pages.report.secondary_timeline_selected_key = Some(press_key.clone());
                    } else {
                        s.pages.report.timeline_selected_event = Some(press_detail.clone());
                        s.pages.report.timeline_selected_key = Some(press_key.clone());
                    }
                }),
        );
    }

    // Clock labels for sub-day scales. At day-or-larger scales vis-timeline's
    // useful information is the major date label, not a repeated "00:00".
    if step < 24.0 * 3600.0 {
        let mut tick = first_tick;
        while tick <= view_end.timestamp() {
            if tick >= view_start.timestamp()
                && let Some(ts) = DateTime::<Utc>::from_timestamp(tick, 0)
            {
                let x = x_for(ts.timestamp_millis());
                if x < width - 20.0 {
                    overlay = overlay.child(
                        text(ts.with_timezone(&Local).format("%H:%M").to_string())
                            .font(type_::small())
                            .color(axis_text)
                            .absolute(x - 18.0, plot_h + 5.0)
                            .w(42.0),
                    );
                }
            }
            tick += step as i64;
        }
    }

    if step >= 24.0 * 3600.0 {
        let mut tick = first_tick;
        while tick <= view_end.timestamp() {
            if tick >= view_start.timestamp()
                && let Some(ts) = DateTime::<Utc>::from_timestamp(tick, 0)
            {
                let x = x_for(ts.timestamp_millis()) + 3.0;
                let local = ts.with_timezone(&Local);
                let label = if step >= 7.0 * 24.0 * 3600.0 {
                    local.format("%-d %b %Y").to_string()
                } else {
                    local.format("%a %-d %b").to_string()
                };
                if x.is_finite() && x < width - 40.0 {
                    overlay = overlay.child(
                        text(label)
                            .font(type_::small())
                            .color(axis_text)
                            .absolute(x, plot_h + 29.0),
                    );
                }
            }
            tick += step as i64;
        }
    } else {
        let start_day = view_start.with_timezone(&Local).date_naive();
        let end_day = view_end.with_timezone(&Local).date_naive();
        let mut day = start_day;
        while day <= end_day {
            let midnight = day
                .and_hms_opt(0, 0, 0)
                .and_then(|naive| Local.from_local_datetime(&naive).single())
                .map(|dt| dt.with_timezone(&Utc));
            let x = if day == start_day {
                plot_x + 3.0
            } else if let Some(midnight) = midnight {
                x_for(midnight.timestamp_millis()) + 3.0
            } else {
                f32::NAN
            };
            if x.is_finite() && x < width - 40.0 {
                overlay = overlay.child(
                    text(day.format("%a %-d %B").to_string())
                        .font(type_::small())
                        .color(axis_text)
                        .absolute(x, plot_h + 29.0),
                );
            }
            day += chrono::Duration::days(1);
        }
    }

    if let Some(selected) = selected_detail {
        overlay = overlay.child(
            el().absolute(8.0, height - 48.0)
                .max_w((width - 16.0).max(200.0))
                .padding(7.0)
                .radius(4.0)
                .fill(t.surface)
                .border(1.0, t.border)
                .child(
                    text(selected.clone())
                        .font(type_::mono_caption())
                        .color(t.text),
                ),
        );
    }

    overlay
        .on_wheel(move |s: &mut AppState, ev, _| {
            let period = s.pages.report.result_period.borrow().clone();
            let Some((query_start, query_end)) = period else {
                return false;
            };
            let state = &mut s.pages.report;
            let (view_start, view_end) = instance_window(state, instance, query_start, query_end);
            if ev.dx.abs() > ev.dy.abs() {
                // Dominant horizontal wheel input pans by vis-timeline's 1/20th
                // of the current window per 120 wheel units.
                let window_seconds =
                    (view_end - view_start).num_milliseconds().max(1) as f64 / 1000.0;
                let (start, end) = pan_window(
                    query_start,
                    query_end,
                    view_start,
                    view_end,
                    ev.dx as f64 / 120.0 * window_seconds / 20.0,
                );
                set_instance_window(state, instance, start, end);
            } else {
                // With vis-timeline's default `zoomFriction: 5`, one discrete
                // wheel step scales by 1/(1+1/5) in and 1+1/5 out.
                let factor = if ev.dy < 0.0 { 5.0 / 6.0 } else { 1.2 };
                let frac = ((ev.x - plot_x) / plot_w.max(1.0)).clamp(0.0, 1.0) as f64;
                let (start, end) =
                    zoom_window(query_start, query_end, view_start, view_end, factor, frac);
                set_instance_window(state, instance, start, end);
            }
            true
        })
        .on_drag(
            move |s: &mut AppState, drag: &mut rune::Drag, tx: &mut Tx| {
                let period = s.pages.report.result_period.borrow().clone();
                let Some((query_start, query_end)) = period else {
                    return;
                };
                match drag.phase {
                    rune::Phase::Down => {
                        let state = &mut s.pages.report;
                        let origin = instance_window(state, instance, query_start, query_end);
                        set_instance_drag_origin(state, instance, Some(origin));
                    }
                    rune::Phase::Move => {
                        let state = &mut s.pages.report;
                        if let Some((origin_start, origin_end)) =
                            instance_drag_origin(state, instance)
                        {
                            let window_seconds =
                                (origin_end - origin_start).num_milliseconds().max(1) as f64
                                    / 1000.0;
                            // Dragging the content right moves the visible time
                            // window left, as in vis-timeline's panning.
                            let seconds = -drag.dx as f64 / plot_w.max(1.0) as f64 * window_seconds;
                            let (start, end) = pan_window(
                                query_start,
                                query_end,
                                origin_start,
                                origin_end,
                                seconds,
                            );
                            set_instance_window(state, instance, start, end);
                            tx.instant();
                        }
                    }
                    rune::Phase::Up => {
                        set_instance_drag_origin(&mut s.pages.report, instance, None);
                    }
                }
            },
        )
        .on_key(move |s: &mut AppState, ev: &rune::KeyEvent, _| {
            let period = s.pages.report.result_period.borrow().clone();
            let Some((query_start, query_end)) = period else {
                return false;
            };
            let state = &mut s.pages.report;
            let (view_start, view_end) = instance_window(state, instance, query_start, query_end);
            let window_seconds = (view_end - view_start).num_milliseconds().max(1) as f64 / 1000.0;
            let next = match ev.key {
                Key::Left => Some(pan_window(
                    query_start,
                    query_end,
                    view_start,
                    view_end,
                    -window_seconds / 10.0,
                )),
                Key::Right => Some(pan_window(
                    query_start,
                    query_end,
                    view_start,
                    view_end,
                    window_seconds / 10.0,
                )),
                Key::Up => Some(zoom_window(
                    query_start,
                    query_end,
                    view_start,
                    view_end,
                    5.0 / 6.0,
                    0.5,
                )),
                Key::Down => Some(zoom_window(
                    query_start,
                    query_end,
                    view_start,
                    view_end,
                    1.2,
                    0.5,
                )),
                _ => None,
            };
            let Some((start, end)) = next else {
                return false;
            };
            set_instance_window(state, instance, start, end);
            true
        })
}

#[derive(Clone, Debug, PartialEq)]
struct ReportChartDataset {
    label: String,
    path: Vec<String>,
    /// Hours of overlap in each bucket, exactly as `reportChartDatasets`.
    data: Vec<f64>,
}

fn add_local_day(time: DateTime<Utc>) -> DateTime<Utc> {
    let local = time.with_timezone(&Local);
    let naive = (local.date_naive() + chrono::Duration::days(1)).and_time(local.time());
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(next) => next.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(next, _) => next.with_timezone(&Utc),
        chrono::LocalResult::None => time + chrono::Duration::days(1),
    }
}

/// Exact-interval buckets used upstream for Report: elapsed hours up to one
/// day, local calendar days beyond that, with the final bucket clipped to
/// `end` (`timeperiodsForBarchart` on a millisecond TimePeriod).
fn report_chart_buckets(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let hourly = (end - start).num_milliseconds() <= 24 * 3600 * 1000;
    let mut buckets = Vec::new();
    let mut current = start;
    while current < end {
        let next = if hourly {
            current + chrono::Duration::hours(1)
        } else {
            add_local_day(current)
        }
        .min(end);
        buckets.push((current, next));
        current = next;
    }
    buckets
}

fn report_chart_datasets(
    events: &[Event],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<ReportChartDataset> {
    let buckets = report_chart_buckets(start, end);
    let mut datasets = Vec::<ReportChartDataset>::new();
    for event in events {
        let path = category_path(event);
        let label = if event.data.get("$category").is_some() {
            path.join(" > ")
        } else {
            "Uncategorized".to_string()
        };
        let index = match datasets.iter().position(|dataset| dataset.path == path) {
            Some(index) => index,
            None => {
                datasets.push(ReportChartDataset {
                    label,
                    path,
                    data: vec![0.0; buckets.len()],
                });
                datasets.len() - 1
            }
        };
        let event_start = event.timestamp.timestamp_millis() as f64;
        let event_end = event_start + event_seconds(event) * 1000.0;
        for (bucket_index, (bucket_start, bucket_end)) in buckets.iter().enumerate() {
            let overlap = (event_end.min(bucket_end.timestamp_millis() as f64)
                - event_start.max(bucket_start.timestamp_millis() as f64))
            .max(0.0);
            datasets[index].data[bucket_index] += overlap / 3_600_000.0;
        }
    }
    datasets
}

fn report_bucket_label(start: DateTime<Utc>, hourly: bool) -> String {
    let local = start.with_timezone(&Local);
    if hourly {
        if local.minute() == 0 {
            local.format("%-H").to_string()
        } else {
            local.format("%-H:%M").to_string()
        }
    } else if local.hour() == 0 && local.minute() == 0 {
        local.format("%Y-%m-%d").to_string()
    } else {
        local.format("%Y-%m-%d %H:%M").to_string()
    }
}

fn hour_tick_label(hours: f64) -> String {
    if hours == 0.0 {
        "0".into()
    } else if hours < 1.0 {
        format!("{}m", (hours * 60.0).round() as i64)
    } else if (hours - hours.round()).abs() < 0.001 {
        format!("{}h", hours.round() as i64)
    } else {
        let mut number = format!("{hours:.2}");
        while number.ends_with('0') {
            number.pop();
        }
        if number.ends_with('.') {
            number.pop();
        }
        format!("{number}h")
    }
}

/// Stacked category-by-period chart corresponding to upstream
/// `aw-timeline-barchart` at height 100. Legend is hidden upstream; category
/// identity is carried by the same inherited category colors and native help.
fn report_barchart(
    events: &[Event],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    specs: &[crate::pages::settings::categories::CatEdit],
    width: f32,
    t: AwTheme,
) -> El {
    let width = width.max(360.0);
    let axis_w = 38.0;
    let bottom_h = 22.0;
    let plot_h = 72.0;
    let height = plot_h + bottom_h + 6.0;
    let plot_x = axis_w;
    let plot_w = width - axis_w - 4.0;
    let buckets = report_chart_buckets(start, end);
    let mut datasets = report_chart_datasets(events, start, end);
    datasets.sort_by(|a, b| a.label.cmp(&b.label));
    let totals = (0..buckets.len())
        .map(|index| {
            datasets
                .iter()
                .map(|dataset| dataset.data.get(index).copied().unwrap_or(0.0))
                .sum::<f64>()
        })
        .collect::<Vec<_>>();
    let hourly = (end - start).num_milliseconds() <= 24 * 3600 * 1000;
    let data_max = totals.iter().copied().fold(0.0, f64::max);
    let y_max = if hourly {
        data_max.max(1.0)
    } else {
        data_max.max(0.001)
    };
    let axis_line = t.border;
    let grid = t.border_light;
    let mut shape = Shape::new();
    let y_ticks: Vec<f64> = if hourly {
        vec![0.0, 0.25, 0.5, 0.75, 1.0]
    } else {
        vec![0.0, y_max / 2.0, y_max]
    };
    for value in &y_ticks {
        let y = plot_h - ((*value / y_max).clamp(0.0, 1.0) as f32 * (plot_h - 8.0));
        shape = shape.line([plot_x, y], [width - 2.0, y], 1.0, LineCap::Butt, grid);
    }
    shape = shape.line(
        [plot_x, plot_h],
        [width - 2.0, plot_h],
        1.0,
        LineCap::Butt,
        axis_line,
    );
    shape = shape.line(
        [plot_x, 4.0],
        [plot_x, plot_h],
        1.0,
        LineCap::Butt,
        axis_line,
    );

    let count = buckets.len().max(1) as f32;
    let band = plot_w / count;
    let bar_w = (band * 0.78).max(0.7);
    let plot_bottom = plot_h;
    let usable_h = plot_h - 8.0;
    for (bucket_index, _bucket) in buckets.iter().enumerate() {
        let x = plot_x + bucket_index as f32 * band + (band - bar_w) / 2.0;
        let mut y_cursor = plot_bottom;
        for dataset in &datasets {
            let value = dataset.data.get(bucket_index).copied().unwrap_or(0.0);
            if value <= 0.0 {
                continue;
            }
            let h = (value / y_max) as f32 * usable_h;
            y_cursor -= h;
            let color = category_color(&dataset.path, specs);
            shape = shape.rounded_rect([x, y_cursor, bar_w, h.max(0.5)], 0.5, color);
        }
    }

    let mut out = el()
        .w_full()
        .h(height)
        .key("report-timeline-barchart")
        .label("Stacked report timeline chart")
        .child(
            canvas(shape.view_box(width, height))
                .size(width, height)
                .absolute(0.0, 0.0),
        );

    for value in &y_ticks {
        let y = plot_h - ((*value / y_max).clamp(0.0, 1.0) as f32 * (plot_h - 8.0));
        out = out.child(
            text(hour_tick_label(*value))
                .font(type_::small())
                .color(t.text_muted)
                .absolute(2.0, y - 7.0)
                .w(31.0),
        );
    }

    // Chart.js chooses a small subset of category labels at this density. Keep
    // the first label and stride the rest to about nine visible labels.
    let stride = (buckets.len().max(1) + 8) / 9;
    for (index, (bucket_start, _)) in buckets.iter().enumerate() {
        if index % stride.max(1) != 0 {
            continue;
        }
        let center = plot_x + index as f32 * band + band / 2.0;
        out = out.child(
            text(report_bucket_label(*bucket_start, hourly))
                .font(type_::small())
                .color(t.text_muted)
                .absolute((center - 31.0).max(plot_x), plot_h + 5.0)
                .w(72.0)
                .truncate(),
        );
    }

    // Segment hit targets are cheap at normal report resolutions and give the
    // same h:mm value tooltip as Chart.js. At extreme densities the vector
    // chart remains complete but per-sliver hit targets are omitted.
    if band >= 4.0 {
        for (bucket_index, (bucket_start, bucket_end)) in buckets.iter().enumerate() {
            let x = plot_x + bucket_index as f32 * band + (band - bar_w) / 2.0;
            let mut y_cursor = plot_bottom;
            for dataset in &datasets {
                let value = dataset.data.get(bucket_index).copied().unwrap_or(0.0);
                if value <= 0.0 {
                    continue;
                }
                let h = (value / y_max) as f32 * usable_h;
                y_cursor -= h;
                let hours = value.floor() as i64;
                let minutes = ((value - hours as f64) * 60.0).round() as i64;
                let (hours, minutes) = if minutes == 60 {
                    (hours + 1, 0)
                } else {
                    (hours, minutes)
                };
                let tip = format!(
                    "{}\n{} – {}\n{}:{minutes:02}",
                    dataset.label,
                    report_bucket_label(*bucket_start, hourly),
                    report_bucket_label(*bucket_end, hourly),
                    hours
                );
                out = out.child(
                    el().key(format!(
                        "report-chart-hit-{}-{}",
                        bucket_index, dataset.label
                    ))
                    .absolute(x, y_cursor)
                    .size(bar_w, h.max(1.0))
                    .help(tip),
                );
            }
        }
    }
    out
}

/// Display-only translation of upstream's install-default category path
/// segments. Stored category paths remain English because they are query and
/// settings identities; this is `categoryPathLabel` from upstream.
fn category_segment_label(locale: &str, segment: &str) -> String {
    let key = match segment {
        "Audio" => Some("categoryNames.audio"),
        "Comms" => Some("categoryNames.comms"),
        "Email" => Some("categoryNames.email"),
        "Games" => Some("categoryNames.games"),
        "IM" => Some("categoryNames.im"),
        "Image" => Some("categoryNames.image"),
        "Media" => Some("categoryNames.media"),
        "Music" => Some("categoryNames.music"),
        "Programming" => Some("categoryNames.programming"),
        "Social Media" => Some("categoryNames.socialMedia"),
        "Uncategorized" => Some("common.uncategorized"),
        "Video" => Some("categoryNames.video"),
        "Work" => Some("categoryNames.work"),
        _ => None,
    };
    key.map(|key| crate::i18n::tr(locale, key).to_string())
        .unwrap_or_else(|| segment.to_string())
}

fn category_path_label(locale: &str, path: &[String]) -> String {
    path.iter()
        .map(|segment| category_segment_label(locale, segment))
        .collect::<Vec<_>>()
        .join(" > ")
}

fn report_event_values(events: &[Event]) -> Vec<serde_json::Value> {
    events
        .iter()
        .filter_map(|event| serde_json::to_value(event).ok())
        .collect()
}

fn js_json_number(number: &serde_json::Number) -> String {
    if let Some(float) = number.as_f64() {
        if float == 0.0 {
            return "0".into();
        }
        if float.is_finite() && float.fract() == 0.0 && float.abs() < 1e21 {
            return format!("{float:.0}");
        }
    }
    number.to_string()
}

/// Serialize like Vue/JavaScript's interpolation of the event array. That is
/// `JSON.stringify(value, null, 2)` semantically; most importantly integral
/// numbers such as a 42-second duration print as `42`, not serde_json's typed
/// float spelling `42.0`.
fn js_json_pretty(value: &serde_json::Value, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let child_pad = " ".repeat(indent + 2);
    match value {
        serde_json::Value::Null => "null".into(),
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(number) => js_json_number(number),
        serde_json::Value::String(value) => serde_json::to_string(value).unwrap_or_default(),
        serde_json::Value::Array(items) => {
            if items.is_empty() {
                return "[]".into();
            }
            let body = items
                .iter()
                .map(|item| format!("{child_pad}{}", js_json_pretty(item, indent + 2)))
                .collect::<Vec<_>>()
                .join(",\n");
            format!("[\n{body}\n{pad}]")
        }
        serde_json::Value::Object(entries) => {
            if entries.is_empty() {
                return "{}".into();
            }
            let body = entries
                .iter()
                .map(|(key, item)| {
                    format!(
                        "{child_pad}{}: {}",
                        serde_json::to_string(key).unwrap_or_default(),
                        js_json_pretty(item, indent + 2)
                    )
                })
                .collect::<Vec<_>>()
                .join(",\n");
            format!("{{\n{body}\n{pad}}}")
        }
    }
}

fn js_json_compact(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "null".into(),
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(number) => js_json_number(number),
        serde_json::Value::String(value) => serde_json::to_string(value).unwrap_or_default(),
        serde_json::Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(js_json_compact)
                .collect::<Vec<_>>()
                .join(",")
        ),
        serde_json::Value::Object(entries) => format!(
            "{{{}}}",
            entries
                .iter()
                .map(|(key, item)| format!(
                    "{}:{}",
                    serde_json::to_string(key).unwrap_or_default(),
                    js_json_compact(item)
                ))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

fn report_events_json(events: &[Event]) -> String {
    let value = serde_json::to_value(events).unwrap_or_else(|_| serde_json::json!([]));
    js_json_pretty(&value, 0)
}

fn report_summary_data_text(value: &serde_json::Value) -> String {
    if let serde_json::Value::Number(number) = value {
        js_json_number(number)
    } else {
        crate::pages::query::summary_event_data_text(value)
    }
}

fn moment_style_humanize(seconds: f64) -> String {
    let past = seconds >= 0.0;
    let s = seconds.abs();
    let phrase = if s < 45.0 {
        "a few seconds".to_string()
    } else if s < 90.0 {
        "a minute".to_string()
    } else if s < 45.0 * 60.0 {
        format!("{} minutes", (s / 60.0).round() as i64)
    } else if s < 90.0 * 60.0 {
        "an hour".to_string()
    } else if s < 22.0 * 3600.0 {
        format!("{} hours", (s / 3600.0).round() as i64)
    } else if s < 36.0 * 3600.0 {
        "a day".to_string()
    } else if s < 26.0 * 86400.0 {
        format!("{} days", (s / 86400.0).round() as i64)
    } else if s < 45.0 * 86400.0 {
        "a month".to_string()
    } else if s < 320.0 * 86400.0 {
        format!("{} months", (s / (30.0 * 86400.0)).round() as i64)
    } else if s < 548.0 * 86400.0 {
        "a year".to_string()
    } else {
        format!("{} years", (s / (365.0 * 86400.0)).round() as i64)
    };
    if past {
        format!("{phrase} ago")
    } else {
        format!("in {phrase}")
    }
}

/// Upstream `friendlydate`, including its observable future-date quirk: every
/// timestamp at most sixty seconds in the future also takes the literal
/// `"Ns ago"` branch with a negative N, because the comparison has no lower
/// bound.
fn report_friendly_event_time(timestamp: &str) -> String {
    let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(timestamp) else {
        return timestamp.to_string();
    };
    let seconds =
        (crate::clock::now_utc() - parsed.with_timezone(&Utc)).num_milliseconds() as f64 / 1000.0;
    if seconds <= 60.0 {
        format!("{}s ago", seconds.round() as i64)
    } else {
        moment_style_humanize(seconds)
    }
}

/// Upstream `EventList.vue`: a bordered card of compact icon-tagged event
/// fields, initially 100 rows in a 25em viewport, with Show-more/Expand
/// controls. Report's synthetic search events are not editable upstream, so
/// no edit action is shown.
fn report_event_list(events: &[serde_json::Value], state: &State, locale: &str, t: AwTheme) -> El {
    let total = events.len();
    let shown = total.min(state.event_list_limit);
    let mut rows = col().role("list").w_full();
    for (index, event) in events.iter().take(shown).enumerate() {
        let timestamp = event
            .get("timestamp")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let mut row_el = row()
            .key(format!("report-event-{index}"))
            .role("listitem")
            .w_full()
            .gap(4.0)
            .px(4.0)
            .py(4.0);
        if index + 1 < shown {
            row_el = row_el.border_sides([0.0, 0.0, 1.0, 0.0], t.border_light);
        }
        row_el = row_el
            .child(
                icon_chip(&AW_CALENDAR, report_friendly_event_time(timestamp), t).help(timestamp),
            )
            .child(icon_chip(
                &AW_CLOCK,
                localized_duration(
                    locale,
                    event
                        .get("duration")
                        .and_then(|value| value.as_f64())
                        .unwrap_or(0.0),
                ),
                t,
            ));
        if let Some(data) = event.get("data").and_then(|value| value.as_object()) {
            for (key, value) in crate::json_order::upstream_json_entries(data) {
                let rendered = crate::pages::query::render_event_data_value(value);
                row_el = row_el.child(icon_chip(&AW_TAGS, format!("{key}: {rendered}"), t));
            }
        }
        rows = rows.child(row_el);
    }

    let mut body = col().w_full();
    if state.event_list_expanded {
        body = body.child(col().w_full().scroll_x().child(rows));
    } else {
        body = body.child(col().w_full().h(400.0).scroll_xy().child(rows));
    }
    if total > shown {
        let count = (total - shown).min(100).to_string();
        body = body.child(row().center().child(small_button(
            "report-show-more-events",
            crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.eventList.showMore"),
                &[("count", &count)],
            ),
            t,
            |s, _| s.pages.report.event_list_limit += 100,
        )));
    }

    col()
        .w_full()
        .border(1.0, t.border)
        .radius(4.0)
        .child(
            row()
                .w_full()
                .px(20.0)
                .py(12.0)
                .center_y()
                .gap(16.0)
                .fill(t.surface_muted)
                .child(
                    text(crate::i18n::tr(locale, "ui.eventList.title"))
                        .font(type_::h4())
                        .color(t.text),
                )
                .child({
                    let shown_count = shown.to_string();
                    let total_count = total.to_string();
                    text(crate::i18n::interpolate(
                        crate::i18n::tr(locale, "ui.eventList.showing"),
                        &[("shown", &shown_count), ("total", &total_count)],
                    ))
                    .font(type_::body())
                    .color(t.text_muted)
                })
                .child(spacer())
                .child(small_secondary_button(
                    "report-expand-events",
                    if state.event_list_expanded {
                        crate::i18n::tr(locale, "ui.eventList.condense")
                    } else {
                        crate::i18n::tr(locale, "ui.eventList.expand")
                    },
                    t,
                    |s, _| s.pages.report.event_list_expanded = !s.pages.report.event_list_expanded,
                )),
        )
        .child(body)
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.report;
    let hosts = s
        .core_ready()
        .map(|core| core.hostnames())
        .unwrap_or_default();
    let _has_pattern = !state.pattern.text.trim().is_empty();
    let events = state.result.borrow().clone();
    let event_values = report_event_values(&events);
    let error = state.error.borrow().clone();
    let has_error = !error.is_empty();
    let query_ms = *state.query_ms.borrow();
    let export_json = report_events_json(&events);
    let export_csv = report_csv(&events);
    let settings_json = s.core_ready().map(|core| core.settings.clone());
    let category_specs = display_report_classes(s);
    let category_paths: Vec<Vec<String>> = category_specs
        .iter()
        .map(|category| category.name.clone())
        .collect();
    let category_menu: Vec<(String, String)> = category_paths
        .iter()
        .enumerate()
        .map(|(index, path)| (index.to_string(), category_path_label(&locale, path)))
        .collect();
    let category_paths_for_pick = category_paths.clone();
    let filter_control: El = if state.mode_index == 1 {
        input_fill(
            "report-pattern",
            &state.pattern,
            crate::i18n::tr(&locale, "ui.search.regexPlaceholder"),
            t,
            |s: &mut AppState| &mut s.pages.report.pattern,
        )
    } else {
        select_menu_fill_md(
            "report-category-select",
            crate::i18n::tr(&locale, "ui.selectCategories.chooseTag"),
            category_menu,
            "",
            t,
            move |s: &mut AppState, picked, _tx| {
                if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                    if let Some(path) = category_paths_for_pick.get(index) {
                        if !s.pages.report.selected_categories.contains(path) {
                            s.pages.report.selected_categories.push(path.clone());
                        }
                    }
                }
            },
        )
    };
    let can_generate = can_generate(state, &category_specs);

    let mut page = crate::shell::page_card("page-report", t)
        .gap(0.0)
        .child(ui::page_header(
            crate::i18n::tr(&locale, "report.title"),
            Some(crate::i18n::tr(&locale, "report.description").to_string()),
            rune::spacer(),
            t,
        ))
        .child(row().w_full().mt(12.0).child(ui::notice(
            "report-early-dev",
            ui::NoticeTone::Warning,
            crate::i18n::tr(&locale, "report.earlyDev").to_string(),
            t,
        )));
    if !error.is_empty() {
        page = page.child(row().w_full().mt(10.0).child(alert("danger", error, t)));
    }

    let mode_select = select_menu(
        "report-category-mode",
        if state.mode_index == 1 {
            crate::i18n::tr(&locale, "ui.selectCategories.customRegex")
        } else {
            crate::i18n::tr(&locale, "ui.selectCategories.useExisting")
        },
        240.0,
        vec![
            (
                "categories".into(),
                crate::i18n::tr(&locale, "ui.selectCategories.useExisting").into(),
            ),
            (
                "regex".into(),
                crate::i18n::tr(&locale, "ui.selectCategories.customRegex").into(),
            ),
        ],
        if state.mode_index == 1 {
            "regex"
        } else {
            "categories"
        },
        t,
        |s: &mut AppState, picked, _tx| {
            s.pages.report.mode_index = if picked == Some("regex") { 1 } else { 0 };
        },
    );

    page = page.child(
        col().w_full().mt(14.0).gap(8.0).child(
            row()
                .w_full()
                .items_end()
                .flex_wrap()
                .gap(10.0)
                .child(
                    col()
                        .w(240.0)
                        .shrink()
                        .gap(0.0)
                        .child(field_label(
                            crate::i18n::tr(&locale, "report.mode"),
                            None,
                            t,
                        ))
                        .child(mode_select),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(240.0)
                        .gap(0.0)
                        .child(field_label(
                            crate::i18n::tr(&locale, "report.filter"),
                            None,
                            t,
                        ))
                        .child(filter_control),
                )
                .child(button(
                    "report-generate",
                    crate::i18n::tr(&locale, "report.generate"),
                    t.primary,
                    can_generate,
                    t,
                    |s: &mut AppState, _tx| generate_report(s),
                )),
        ),
    );

    if state.mode_index == 0 && !state.selected_categories.is_empty() {
        let mut badges = row().w_full().gap(4.0).center_y().flex_wrap().mt(8.0);
        for (index, path) in state.selected_categories.iter().enumerate() {
            let label = category_path_label(&locale, path);
            badges = badges.child(
                ui::pressable(
                    format!("report-category-tag-{index}"),
                    format!("Remove {label}"),
                )
                .h(22.0)
                .px(6.0)
                .center_y()
                .radius(ui::RADIUS_CONTROL)
                .fill(t.primary_soft)
                .border(1.0, t.primary.alpha(0.35))
                .focus_ring(2.0, 2.0, t.primary)
                .child(
                    text(format!("{label} ×"))
                        .font(type_::small())
                        .color(t.text),
                )
                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                    if index < s.pages.report.selected_categories.len() {
                        s.pages.report.selected_categories.remove(index);
                    }
                }),
            );
        }
        page = page.child(badges);
    }

    let hostname = if hosts.is_empty() {
        "unknown".to_string()
    } else {
        effective_host(&hosts, state)
    };
    page = page.child(
        row()
            .w_full()
            .mt(10.0)
            .center_y()
            .gap(8.0)
            .child(
                row()
                    .center_y()
                    .gap(5.0)
                    .child(rune::icon(&ui::icons::HOST, 13.0).color(t.quiet))
                    .child(
                        text(format!(
                            "{}: {hostname}",
                            crate::i18n::tr(&locale, "ui.search.hostname")
                        ))
                        .font(type_::label())
                        .color(t.text_muted),
                    ),
            )
            .child(rune::spacer())
            .child(
                ui::pressable(
                    "report-toggle-options",
                    if state.show_options {
                        crate::i18n::tr(&locale, "ui.search.hideOptions")
                    } else {
                        crate::i18n::tr(&locale, "ui.search.showOptions")
                    },
                )
                .h(28.0)
                .px(8.0)
                .center_y()
                .radius(ui::RADIUS_CONTROL)
                .fill(rune::Color::TRANSPARENT)
                .hover_fill(t.surface_muted)
                .focus_ring(2.0, 2.0, t.primary)
                .child(
                    text(format!(
                        "{} {}",
                        if state.show_options { "▴" } else { "▾" },
                        if state.show_options {
                            crate::i18n::tr(&locale, "ui.search.hideOptions")
                        } else {
                            crate::i18n::tr(&locale, "ui.search.showOptions")
                        }
                    ))
                    .font(type_::label())
                    .color(t.text_muted),
                )
                .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
                    s.pages.report.show_options = !s.pages.report.show_options
                }),
            ),
    );

    if state.show_options {
        let host_options: Vec<&str> = hosts.iter().map(String::as_str).collect();
        // Rune has no native select element in this revision; host choices are shown
        // as equivalent segmented controls.
        let leaked: Vec<&'static str> = host_options
            .iter()
            .map(|v| Box::leak(v.to_string().into_boxed_str()) as &'static str)
            .collect();
        let options = if leaked.is_empty() {
            vec!["unknown"]
        } else {
            leaked
        };
        page = page.child(
            col()
                .w_full()
                .items_start()
                .flex_wrap()
                .gap(14.0)
                .mt(10.0)
                .px(12.0)
                .py(12.0)
                .fill(t.surface_muted)
                .border(1.0, t.border_light)
                .radius(ui::RADIUS_CONTROL)
                .child(
                    col()
                        .gap(5.0)
                        .child(field_label(
                            crate::i18n::tr(&locale, "ui.queryOptions.hostname"),
                            None,
                            t,
                        ))
                        .child(choice_row(
                            "report-host",
                            &options,
                            hosts
                                .iter()
                                .position(|host| *host == effective_host(&hosts, state))
                                .unwrap_or(0),
                            t,
                            |index, s, _tx| {
                                let hosts = s
                                    .core_ready()
                                    .map(|core| core.hostnames())
                                    .unwrap_or_default();
                                if let Some(host) = hosts.get(index) {
                                    s.pages.report.hostname = host.clone();
                                }
                            },
                        )),
                )
                .child(
                    col()
                        .gap(5.0)
                        .child(field_label(
                            crate::i18n::tr(&locale, "query.start"),
                            None,
                            t,
                        ))
                        .child(input(
                            "report-start",
                            &state.start,
                            "YYYY-MM-DD",
                            140.0,
                            t,
                            |s: &mut AppState| &mut s.pages.report.start,
                        )),
                )
                .child(
                    col()
                        .gap(5.0)
                        .child(field_label(crate::i18n::tr(&locale, "query.end"), None, t))
                        .child(input(
                            "report-end",
                            &state.end,
                            "YYYY-MM-DD",
                            140.0,
                            t,
                            |s: &mut AppState| &mut s.pages.report.end,
                        )),
                )
                .child(
                    col()
                        .gap(5.0)
                        .child(field_label(
                            crate::i18n::tr(&locale, "ui.queryOptions.toggles"),
                            None,
                            t,
                        ))
                        .child(ui::chip_button(
                            "report-filter-afk",
                            crate::i18n::tr(&locale, "ui.queryOptions.excludeAfkHelp"),
                            state.filter_afk,
                            t,
                            |s: &mut AppState, _tx| {
                                s.pages.report.filter_afk = !s.pages.report.filter_afk
                            },
                        )),
                ),
        );
    }

    if state.generating {
        let kit = crate::theme::control_kit();
        page = page.child(
            row()
                .center_y()
                .gap(8.0)
                .mt(12.0)
                .child(Spinner::new().size(16.0).color(t.primary).build(&kit))
                .child(
                    text(crate::i18n::tr(&locale, "ui.search.searching"))
                        .font(type_::label())
                        .color(t.text_muted),
                ),
        );
    } else if query_ms.is_none() && !has_error {
        page = page.child(ui::empty_state(
            "report-empty",
            crate::i18n::tr(&locale, "report.empty"),
            None,
            t,
        ));
    }

    // Vue uses `v-if="events != null"`: a successful empty array is still a
    // result. It shows the zero-count header, export controls, empty timeline,
    // selectable visualization and the extend-by-week row; only the barchart is
    // absent because it has no datasets.
    if query_ms.is_some() {
        let seconds = query_ms
            .map(|ms| format!("{:.2}", ms as f64 / 1000.0))
            .unwrap_or_else(|| "0.00".into());
        let export_csv_for_button = export_csv.clone();
        let export_json_for_button = export_json.clone();
        page = page
            .child(ui::rule(t).mt(18.0).mb(8.0))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.0)
                    .flex_wrap()
                    .child(
                        text(crate::i18n::interpolate(
                            crate::i18n::tr(&locale, "report.foundEvents"),
                            &[("count", &events.len().to_string()), ("seconds", &seconds)],
                        ))
                        .font(type_::label())
                        .color(t.text_muted)
                        .grow(1.0),
                    )
                    .child(
                        text(crate::i18n::tr(&locale, "ui.report.exportAs"))
                            .font(type_::label())
                            .color(t.quiet),
                    )
                    .child(outline_button(
                        "report-export-csv",
                        crate::i18n::tr(&locale, "report.csv"),
                        true,
                        t,
                        move |_s, tx| {
                            save_text_file(tx, "events.csv", "csv", export_csv_for_button.clone())
                        },
                    ))
                    .child(outline_button(
                        "report-export-json",
                        crate::i18n::tr(&locale, "ui.report.json"),
                        true,
                        t,
                        move |_s, tx| {
                            save_text_file(
                                tx,
                                "events.json",
                                "json",
                                export_json_for_button.clone(),
                            )
                        },
                    )),
            )
            .child(ui::rule(t).mt(8.0));

        // Report.vue always shows the vis-timeline and the category-by-period
        // barchart above SelectableEventView. They use the exact period carried
        // by the resolved answer, not the editable date controls' current value.
        let visual_width = if state.visual_width > 10.0 {
            state.visual_width
        } else {
            1090.0
        };
        if let Some((period_start, period_end)) = state.result_period.borrow().clone() {
            let view_start = state.timeline_view_start.unwrap_or(period_start);
            let view_end = state.timeline_view_end.unwrap_or(period_end);
            let timeline_frame = el()
                .key("report-timeline-frame")
                .w_full()
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(ui::section_head(
                            crate::i18n::tr(&locale, "report.timeline"),
                            None,
                            t,
                        ))
                        .child(report_timeline_canvas(
                            ReportTimelineInstance::Primary,
                            &events,
                            period_start,
                            period_end,
                            view_start,
                            view_end,
                            &state.timeline_selected_key,
                            &state.timeline_selected_event,
                            visual_width,
                            &locale,
                            t,
                        )),
                )
                .on_layout(|s: &mut AppState, [_x, _y, w, _h]| {
                    if (s.pages.report.visual_width - w).abs() > 0.5 {
                        s.pages.report.visual_width = w;
                    }
                });
            page = page.child(timeline_frame.mt(8.0));
            if events.len() > 500 {
                page = page.child(
                    text({
                        let total = events.len().to_string();
                        crate::i18n::interpolate(
                            crate::i18n::tr(&locale, "ui.report.recentEvents"),
                            &[("shown", "500"), ("total", &total)],
                        )
                    })
                    .font(type_::label())
                    .color(t.quiet)
                    .mt(4.0),
                );
            }
            if !report_chart_datasets(&events, period_start, period_end).is_empty() {
                page = page.child(ui::rule(t).mt(14.0).mb(8.0)).child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(ui::section_head(
                            crate::i18n::tr(&locale, "report.barchart"),
                            None,
                            t,
                        ))
                        .child(
                            el().key("report-barchart-frame")
                                .w_full()
                                .child(report_barchart(
                                    &events,
                                    period_start,
                                    period_end,
                                    &category_specs,
                                    visual_width,
                                    t,
                                ))
                                .on_layout(|s: &mut AppState, [_x, _y, w, _h]| {
                                    if (s.pages.report.visual_width - w).abs() > 0.5 {
                                        s.pages.report.visual_width = w;
                                    }
                                }),
                        ),
                );
            }
            page = page.child(ui::rule(t).mt(14.0).mb(8.0));
        }

        let view_labels = [
            crate::i18n::tr(&locale, "ui.eventView.eventList"),
            crate::i18n::tr(&locale, "ui.eventView.timeline"),
            crate::i18n::tr(&locale, "ui.eventView.summary"),
            crate::i18n::tr(&locale, "ui.eventView.rawJson"),
        ];
        let mut view_tabs = row()
            .key("report-vis-method")
            .role("tablist")
            .gap(16.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light);
        for (index, label) in view_labels.iter().enumerate() {
            view_tabs = view_tabs.child(ui::tab_button(
                format!("report-vis-method-{index}"),
                *label,
                state.vis_method.min(3) == index,
                t,
                move |s: &mut AppState, _tx| {
                    s.pages.report.vis_method = index;
                },
            ));
        }
        page = page.child(view_tabs);

        match state.vis_method.min(3) {
            1 => {
                // SelectableEventView's timeline method is a second,
                // independently interactive VisTimeline around the same
                // placeholder search bucket.
                if let Some((period_start, period_end)) = state.result_period.borrow().clone() {
                    let view_start = state.secondary_timeline_view_start.unwrap_or(period_start);
                    let view_end = state.secondary_timeline_view_end.unwrap_or(period_end);
                    page = page.child(
                        report_timeline_canvas(
                            ReportTimelineInstance::Secondary,
                            &events,
                            period_start,
                            period_end,
                            view_start,
                            view_end,
                            &state.secondary_timeline_selected_key,
                            &state.secondary_timeline_selected_event,
                            visual_width,
                            &locale,
                            t,
                        )
                        .mt(10.0),
                    );
                }
            }
            2 => {
                page = page.child(
                    row().w_full().items_end().mt(10.0).mb(10.0).child(
                        col()
                            .w_full()
                            .gap(0.0)
                            .child(field_label(
                                crate::i18n::tr(&locale, "ui.eventView.dataKey"),
                                None,
                                t,
                            ))
                            .child(input_fill(
                                "report-summary-key",
                                &state.summary_key,
                                crate::i18n::tr(&locale, "ui.eventView.dataKey"),
                                t,
                                |s: &mut AppState| &mut s.pages.report.summary_key,
                            )),
                    ),
                );
                let key = state.summary_key.text.trim().to_string();
                let entries = event_values
                    .iter()
                    .map(|event| {
                        let label = event
                            .get("data")
                            .and_then(|data| data.get(&key))
                            .map(report_summary_data_text)
                            .unwrap_or_default();
                        let color = crate::pages::query::summary_event_color(
                            &event,
                            &key,
                            settings_json.as_ref(),
                        );
                        (
                            label,
                            event
                                .get("duration")
                                .and_then(|value| value.as_f64())
                                .unwrap_or(0.0),
                            color,
                        )
                    })
                    .collect::<Vec<_>>();
                // Upstream SelectableEventView uses aw-summary here: horizontal
                // proportional bars for the first five result events, not a table.
                page = page.child(report_summary_chart(
                    entries,
                    crate::i18n::tr(&locale, "visualizations.noData"),
                    visual_width,
                    &locale,
                    t,
                ));
            }
            3 => {
                page = page.child(
                    el().w_full()
                        .mt(10.0)
                        .px(12.0)
                        .py(10.0)
                        .fill(t.surface_muted)
                        .border(1.0, t.border_light)
                        .radius(ui::RADIUS_CONTROL)
                        .child(
                            text(report_events_json(&events))
                                .font(type_::mono_small())
                                .color(t.text_muted)
                                .w_full()
                                .wrap(),
                        ),
                );
            }
            _ => {
                page = page.child(report_event_list(&event_values, state, &locale, t).mt(10.0));
            }
        }
        page = page.child(ui::rule(t).mt(14.0).mb(10.0)).child(
            row()
                .w_full()
                .center_y()
                .flex_wrap()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(&locale, "search.notFound"))
                        .font(type_::label())
                        .color(t.text_muted),
                )
                .child(outline_button(
                    "report-add-week",
                    crate::i18n::tr(&locale, "search.addWeekBtn"),
                    true,
                    t,
                    |s: &mut AppState, _tx| {
                        if let Some(date) =
                            NaiveDate::parse_from_str(s.pages.report.start.text.trim(), "%Y-%m-%d")
                                .ok()
                        {
                            s.pages.report.start.replace_text(
                                (date - chrono::Duration::days(7))
                                    .format("%Y-%m-%d")
                                    .to_string(),
                            );
                            generate_report(s);
                        }
                    },
                )),
        );
    }

    page
}

#[cfg(test)]
mod tests {
    use super::{
        apply_result, assign_visible_timeline_lanes, category_csv_value, csv_cell,
        current_input_key, pan_window, parse_day, prepare_report, report_chart_buckets,
        report_chart_datasets, report_csv, report_event_color, report_events_json,
        report_friendly_event_time, report_timeline_items, report_timeline_window_extent,
        report_title_attr, upstream_darken, zoom_window,
    };
    use aw_models::Event;
    use serde_json::json;

    fn fixture_app() -> crate::AppState {
        let mut app = crate::AppState::new("http://127.0.0.1:5600".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app
    }

    #[test]
    fn csv_formula_neutralization_includes_leading_spreadsheet_whitespace() {
        assert_eq!(csv_cell("=cmd"), "\"'=cmd\"");
        assert_eq!(csv_cell(" \t+cmd"), "\"' \t+cmd\"");
        assert_eq!(csv_cell("ordinary"), "ordinary");
    }

    #[test]
    fn report_csv_formats_category_like_upstream_string_array() {
        let event = Event::new(
            crate::clock::now_utc(),
            chrono::Duration::seconds(42),
            json!({"app":"code","title":"x","$category":["Work","Programming"]})
                .as_object()
                .unwrap()
                .clone(),
        );
        assert_eq!(category_csv_value(&event), "Work,Programming");
        let csv = report_csv(&[event]);
        assert!(csv.contains("\"Work,Programming\""));
        assert!(csv.contains(",\"Work,Programming\",code,x"), "{csv:?}");
        assert!(csv.starts_with("timestamp,duration,category,app,title\r\n"));
        assert!(!csv.ends_with('\n'));
        assert_eq!(report_csv(&[]), "timestamp,duration,category,app,title\r\n");
    }

    #[test]
    fn raw_json_uses_javascript_integral_number_spelling() {
        let event = fixture_event(120, 42, json!({"title":"x"}));
        let rendered = report_events_json(&[event]);
        assert!(rendered.contains("\"duration\": 42"), "{rendered}");
        assert!(!rendered.contains("\"duration\": 42.0"), "{rendered}");
    }

    #[test]
    fn input_key_tracks_report_control_changes() {
        let mut app = fixture_app();
        let key = current_input_key(&app).unwrap();
        assert_eq!(key, current_input_key(&app).unwrap());
        app.pages.report.filter_afk = false;
        assert_ne!(key, current_input_key(&app).unwrap());
        app.pages.report.filter_afk = true;
        assert_eq!(key, current_input_key(&app).unwrap());
        app.pages
            .report
            .start
            .replace_text("2000-01-01".to_string());
        assert_ne!(key, current_input_key(&app).unwrap());
    }

    #[test]
    fn input_key_tracks_effective_category_sets() {
        let mut app = fixture_app();
        if let crate::model::Load::Ready(core) = &mut app.core {
            core.settings = json!({
                "active_set_ids": ["primary"],
                "category_sets": [{"id":"primary","categories":[
                    {"name":["Work"],"rule":{"type":"regex","regex":"one"}}
                ]}],
                "classes": []
            });
        }
        let before = current_input_key(&app).unwrap();
        if let crate::model::Load::Ready(core) = &mut app.core {
            core.settings["category_sets"][0]["categories"][0]["rule"]["regex"] = json!("two");
        }
        assert_ne!(before, current_input_key(&app).unwrap());
    }

    #[test]
    fn editing_inputs_does_not_discard_cloned_result_answer() {
        let mut app = fixture_app();
        let stale_key = current_input_key(&app).unwrap();
        app.pages.report.generating = true;
        app.pages.report.filter_afk = false;
        let event = Event::new(
            crate::clock::now_utc(),
            chrono::Duration::seconds(42),
            json!({"app":"code","title":"x"})
                .as_object()
                .unwrap()
                .clone(),
        );
        let period_start = chrono::DateTime::from_timestamp(1_704_067_200, 0).unwrap();
        let period_end = chrono::DateTime::from_timestamp(1_704_153_599, 0).unwrap();
        apply_result(
            &mut app,
            stale_key,
            Ok((vec![event.clone()], 12, period_start, period_end)),
        );
        assert!(!app.pages.report.generating);
        assert_eq!(app.pages.report.result.borrow().len(), 1);
        assert_eq!(*app.pages.report.query_ms.borrow(), Some(12));

        let current_key = current_input_key(&app).unwrap();
        apply_result(
            &mut app,
            current_key,
            Ok((vec![event], 99, period_start, period_end)),
        );
        assert_eq!(app.pages.report.result.borrow().len(), 1);
        assert_eq!(*app.pages.report.query_ms.borrow(), Some(99));
        assert_eq!(
            *app.pages.report.result_period.borrow(),
            Some((period_start, period_end))
        );
        let event_start = chrono::DateTime::from_timestamp_millis(
            app.pages.report.result.borrow()[0]
                .timestamp
                .timestamp_millis(),
        )
        .unwrap();
        assert_eq!(app.pages.report.timeline_view_start, Some(event_start));
        assert_eq!(
            app.pages.report.timeline_view_end,
            Some(event_start + chrono::Duration::seconds(42))
        );
    }

    #[test]
    fn failed_regeneration_retains_previous_result_like_upstream() {
        let mut app = fixture_app();
        let key = current_input_key(&app).unwrap();
        let event = fixture_event(120, 42, json!({"app":"code","title":"x"}));
        let period_start = chrono::DateTime::from_timestamp(1_704_067_200, 0).unwrap();
        let period_end = chrono::DateTime::from_timestamp(1_704_153_599, 0).unwrap();
        apply_result(
            &mut app,
            key.clone(),
            Ok((vec![event], 12, period_start, period_end)),
        );
        let original_window = (
            app.pages.report.timeline_view_start,
            app.pages.report.timeline_view_end,
        );

        apply_result(&mut app, key, Err("offline".into()));

        assert_eq!(app.pages.report.error.borrow().as_str(), "offline");
        assert_eq!(app.pages.report.result.borrow().len(), 1);
        assert_eq!(*app.pages.report.query_ms.borrow(), Some(12));
        assert_eq!(
            *app.pages.report.result_period.borrow(),
            Some((period_start, period_end))
        );
        assert_eq!(
            (
                app.pages.report.timeline_view_start,
                app.pages.report.timeline_view_end,
            ),
            original_window
        );
    }

    #[test]
    fn prepare_category_query_uses_active_category_sets() {
        let mut app = fixture_app();
        if let crate::model::Load::Ready(core) = &mut app.core {
            core.settings = json!({
                "active_set_ids": ["primary"],
                "category_sets": [{"id":"primary","categories":[
                    {"name":["Deep","Work"],"rule":{"type":"regex","regex":"setwork"}}
                ]}],
                "classes": []
            });
        }
        app.pages.report.selected_categories = vec![vec!["Deep".into()]];
        let prepared = prepare_report(&app).unwrap();
        assert!(prepared.query.contains("setwork"), "{}", prepared.query);
        assert!(
            prepared.query.contains(r#"["Deep","Work"]"#),
            "{}",
            prepared.query
        );
    }

    #[test]
    fn report_category_options_complete_missing_parents_from_active_sets() {
        let settings = json!({
            "active_set_ids": ["primary"],
            "category_sets": [{"id":"primary","categories":[
                {"name":["Deep","Work"],"rule":{"type":"regex","regex":"setwork"}}
            ]}],
            "classes": []
        });
        let names: Vec<Vec<String>> = super::effective_report_classes(&settings)
            .into_iter()
            .map(|category| category.name)
            .collect();
        assert!(names.contains(&vec!["Deep".to_string()]));
        assert!(names.contains(&vec!["Deep".to_string(), "Work".to_string()]));
    }

    #[test]
    fn report_defaults_and_date_validation_match_query_options() {
        let mut app = fixture_app();
        let today = crate::clock::now_local().date_naive();
        assert_eq!(
            app.pages.report.start.text,
            (today - chrono::Duration::days(1))
                .format("%Y-%m-%d")
                .to_string()
        );
        assert_eq!(
            app.pages.report.end.text,
            (today + chrono::Duration::days(1))
                .format("%Y-%m-%d")
                .to_string()
        );

        app.pages.report.mode_index = 1;
        app.pages.report.pattern.replace_text("x");
        app.pages.report.start.replace_text("2000-01-02");
        app.pages.report.end.replace_text("2000-01-04");
        let prepared = prepare_report(&app).expect("valid report");
        assert_eq!(prepared.start, parse_day("2000-01-02", false).unwrap());
        // HTML date input values are moment() dates at local midnight; the
        // stop date is exclusive rather than nearly all of that day.
        assert_eq!(prepared.end, parse_day("2000-01-04", false).unwrap());

        app.pages.report.start.replace_text("not-a-date");
        assert_eq!(
            prepare_report(&app).unwrap_err(),
            "Report end must be after its start."
        );
    }

    #[test]
    fn selected_host_survives_host_order_changes() {
        let mut state = super::State::default();
        state.hostname = "host-c".into();
        assert_eq!(
            super::effective_host(&["host-b".into(), "host-c".into()], &state),
            "host-c"
        );
        assert_eq!(
            super::effective_host(&["host-a".into(), "host-b".into(), "host-c".into()], &state),
            "host-c"
        );
    }

    #[test]
    fn generate_enablement_matches_emitted_rules_like_upstream() {
        let mut state = super::State::default();
        state.mode_index = 1;
        assert!(super::can_generate(&state, &[]));
        state.pattern.replace_text("   ".to_string());
        assert!(super::can_generate(&state, &[]));

        state.mode_index = 0;
        state.selected_categories = vec![vec!["Plain".into()]];
        let specs = crate::pages::settings::categories::parse_classes(&serde_json::json!([
            {"name":["Plain"], "rule":{"type":"none"}},
            {"name":["Work"], "rule":{"type":"regex","regex":"work"}}
        ]));
        assert!(!super::can_generate(&state, &specs));
        state.selected_categories = vec![vec!["Work".into()]];
        assert!(super::can_generate(&state, &specs));
    }

    #[test]
    fn generated_report_keeps_category_colors_from_submission() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.report.selected_categories = vec![vec!["Work".into()]];
        super::generate_report(&mut app);
        assert!(app.pages.report.loader.is_busy());

        let original = super::display_report_classes(&app).clone();
        {
            let core = match &mut app.core {
                crate::model::Load::Ready(core) => core,
                _ => unreachable!(),
            };
            core.settings["classes"][0]["color"] = serde_json::json!("#000000");
        }
        let current = super::display_report_classes(&app).clone();
        assert_eq!(current[0].color, original[0].color);
    }

    #[test]
    fn editing_controls_during_generation_does_not_discard_cloned_result_inputs() {
        let mut app = fixture_app();
        app.pages.report.mode_index = 1;
        app.pages.report.pattern.replace_text("x".to_string());
        let prepared = prepare_report(&app).unwrap();
        app.pages
            .report
            .pattern
            .replace_text("edited while loading".to_string());

        apply_result(
            &mut app,
            prepared.key,
            Ok((
                vec![fixture_event(0, 10, json!({"title":"kept"}))],
                12,
                crate::clock::now_utc(),
                crate::clock::now_utc(),
            )),
        );

        assert_eq!(app.pages.report.result.borrow().len(), 1);
    }

    #[test]
    fn missing_afk_bucket_uses_upstream_conventional_fallback_in_query() {
        let mut app = fixture_app();
        if let crate::model::Load::Ready(core) = &mut app.core {
            core.buckets.retain(|_, bucket| bucket._type != "afkstatus");
        }
        app.pages.report.mode_index = 1;
        app.pages.report.pattern.replace_text("x".to_string());

        let prepared = prepare_report(&app).unwrap();

        assert!(prepared.query.contains("aw-watcher-afk_oracle-host"));
        assert!(prepared.query.contains("filter_period_intersect"));
    }

    #[test]
    fn prepare_custom_regex_query_preserves_expansion_afk_and_period_validation() {
        let mut app = fixture_app();
        app.pages.report.mode_index = 1;
        app.pages
            .report
            .pattern
            .replace_text("Work|Code".to_string());
        let prepared = prepare_report(&app).unwrap();
        assert!(prepared.query.contains("filter_period_intersect"));
        assert!(prepared.query.contains("[\"searched\"]"));
        assert!(prepared.query.contains("\"regex\":\"Work|Code\""));

        app.pages
            .report
            .start
            .replace_text("2000-01-02".to_string());
        app.pages.report.end.replace_text("2000-01-01".to_string());
        assert_eq!(
            prepare_report(&app).unwrap_err(),
            "Report end must be after its start."
        );
    }

    fn fixture_event(start_seconds: i64, duration_seconds: i64, data: serde_json::Value) -> Event {
        Event::new(
            chrono::DateTime::from_timestamp(1_704_067_200 + start_seconds, 0).unwrap(),
            chrono::Duration::seconds(duration_seconds),
            data.as_object().unwrap().clone(),
        )
    }

    #[test]
    fn timeline_layout_sorts_filters_short_events_and_assigns_overlap_lanes() {
        let a = fixture_event(0, 10, json!({"title":"a"}));
        let b = fixture_event(5, 10, json!({"title":"b"}));
        let c = fixture_event(10, 10, json!({"title":"c"}));
        let short = fixture_event(20, 0, json!({"title":"short"}));
        // Input is intentionally in Report's newest-first display order.
        let (items, lane_count) = report_timeline_items(&[c.clone(), b.clone(), a.clone(), short]);
        assert_eq!(lane_count, 2);
        assert_eq!(
            items
                .iter()
                .map(|item| {
                    (
                        item.start_ms,
                        item.end_ms,
                        item.lane,
                        item.event.data["title"].as_str().unwrap().to_string(),
                    )
                })
                .collect::<Vec<_>>(),
            vec![
                (
                    a.timestamp.timestamp_millis(),
                    a.timestamp.timestamp_millis() + 10_000,
                    0,
                    "a".into()
                ),
                (
                    b.timestamp.timestamp_millis(),
                    b.timestamp.timestamp_millis() + 10_000,
                    1,
                    "b".into()
                ),
                (
                    c.timestamp.timestamp_millis(),
                    c.timestamp.timestamp_millis() + 10_000,
                    0,
                    "c".into()
                ),
            ]
        );
    }

    #[test]
    fn report_chart_buckets_clip_final_hour_and_day_like_upstream_exact_intervals() {
        let start = chrono::DateTime::from_timestamp(1_704_067_200, 0).unwrap();
        let end = start + chrono::Duration::seconds(86_399);
        let hourly = report_chart_buckets(start, end);
        assert_eq!(hourly.len(), 24);
        assert_eq!(hourly[0].1 - hourly[0].0, chrono::Duration::hours(1));
        assert_eq!(
            hourly[23].1 - hourly[23].0,
            chrono::Duration::seconds(3_599)
        );

        let long_end = start + chrono::Duration::hours(36);
        let daily = report_chart_buckets(start, long_end);
        assert_eq!(daily.len(), 2);
        assert_eq!(daily[0].1 - daily[0].0, chrono::Duration::hours(24));
        assert_eq!(daily[1].1 - daily[1].0, chrono::Duration::hours(12));
    }

    #[test]
    fn report_chart_datasets_split_event_overlap_into_hour_fractions() {
        let start = chrono::DateTime::from_timestamp(1_704_067_200, 0).unwrap();
        let end = start + chrono::Duration::hours(4);
        let event = fixture_event(
            1_800,
            7_200,
            json!({"title":"x","$category":["Work","Programming"]}),
        );
        let datasets = report_chart_datasets(&[event], start, end);
        assert_eq!(datasets.len(), 1);
        assert_eq!(datasets[0].label, "Work > Programming");
        assert_eq!(datasets[0].data.len(), 4);
        assert!((datasets[0].data[0] - 0.5).abs() < 0.000_001);
        assert!((datasets[0].data[1] - 1.0).abs() < 0.000_001);
        assert!((datasets[0].data[2] - 0.5).abs() < 0.000_001);
        assert_eq!(datasets[0].data[3], 0.0);
    }

    #[test]
    fn report_window_pan_is_unbounded_and_zoom_uses_written_upstream_limits() {
        let query_start = chrono::DateTime::from_timestamp(1_704_067_200, 0).unwrap();
        let query_end = query_start + chrono::Duration::hours(24);
        let full = pan_window(query_start, query_end, query_start, query_end, -600.0);
        assert_eq!(
            full,
            (
                query_start - chrono::Duration::seconds(600),
                query_end - chrono::Duration::seconds(600)
            )
        );

        let view_start = query_start + chrono::Duration::hours(1);
        let view_end = query_start + chrono::Duration::hours(2);
        assert_eq!(
            pan_window(query_start, query_end, view_start, view_end, -7_200.0),
            (
                view_start - chrono::Duration::hours(2),
                view_end - chrono::Duration::hours(2)
            )
        );

        let wide_start = query_start + chrono::Duration::hours(4);
        let wide_end = query_start + chrono::Duration::hours(8);
        let zoomed = zoom_window(query_start, query_end, wide_start, wide_end, 0.5, 0.25);
        assert_eq!(
            zoomed,
            (
                query_start + chrono::Duration::minutes(270),
                query_start + chrono::Duration::minutes(390)
            )
        );

        // `zoomMin` is written as `1000 * 60` upstream despite its stale
        // "10min" comment: a two-hour window cannot zoom below one minute.
        let tiny = zoom_window(query_start, query_end, wide_start, wide_end, 0.001, 0.5);
        assert_eq!(tiny.1 - tiny.0, chrono::Duration::seconds(60));

        // No report-period bound is installed. Zooming out stops only at the
        // written 93-day vis-timeline maximum and remains pointer-anchored.
        let huge = zoom_window(query_start, query_end, wide_start, wide_end, 1000.0, 0.5);
        assert_eq!(
            huge.1 - huge.0,
            chrono::Duration::seconds(24 * 31 * 3 * 3600)
        );
        assert_eq!(
            huge.0 + (huge.1 - huge.0) / 2,
            wide_start + (wide_end - wide_start) / 2
        );
    }

    #[test]
    fn visible_timeline_lanes_use_pixel_margin_and_ignore_offscreen_events() {
        let a = fixture_event(0, 10, json!({"title":"a"}));
        let b = fixture_event(15, 10, json!({"title":"b"}));
        let offscreen = fixture_event(2_000, 500, json!({"title":"offscreen"}));
        let (mut items, _) = report_timeline_items(&[b.clone(), a.clone(), offscreen]);
        let view_start = chrono::DateTime::from_timestamp(1_704_067_200, 0).unwrap();

        let zoomed_out_end = view_start + chrono::Duration::seconds(1_000);
        let lanes = assign_visible_timeline_lanes(&mut items, view_start, zoomed_out_end, 1_000.0);
        assert_eq!(lanes, 2);
        assert_eq!(items[0].lane, 0);
        assert_eq!(items[1].lane, 1);

        let zoomed_in_end = view_start + chrono::Duration::seconds(100);
        let lanes = assign_visible_timeline_lanes(&mut items, view_start, zoomed_in_end, 1_000.0);
        assert_eq!(lanes, 1);
        assert_eq!(items[0].lane, 0);
        assert_eq!(items[1].lane, 0);
    }

    #[test]
    fn timeline_window_extent_uses_filtered_events_and_caller_slice() {
        let newest = fixture_event(3_600, 60, json!({"title":"newest"}));
        let older = fixture_event(0, 120, json!({"title":"older"}));
        let short = fixture_event(7_200, 1, json!({"title":"short"}));
        // Newest-first input is what Report passes to both timelines. A limit
        // of one represents the first timeline's `events.slice(0, 500)` seam;
        // the unlimited second timeline sees the older event too.
        let events = vec![newest.clone(), short, older.clone()];
        let base = chrono::DateTime::from_timestamp(1_704_067_200, 0).unwrap();
        assert_eq!(
            report_timeline_window_extent(&events, 1),
            Some((
                base + chrono::Duration::seconds(3_600),
                base + chrono::Duration::seconds(3_660),
            ))
        );
        assert_eq!(
            report_timeline_window_extent(&events, usize::MAX),
            Some((base, base + chrono::Duration::seconds(3_660),))
        );
    }

    #[test]
    fn timeline_title_slice_counts_utf16_units_without_half_surrogates() {
        let title = format!("{}😀tail", "x".repeat(49));
        let event = fixture_event(0, 60, json!({"only": title}));
        assert_eq!(
            report_title_attr(&event),
            format!("{}\u{fffd}", "x".repeat(49))
        );
    }

    #[test]
    fn timeline_custom_colors_include_upstream_lightened_values() {
        let event = fixture_event(0, 60, json!({"title":"stackoverflow.com"}));
        assert_eq!(report_event_color(&event), crate::theme::rgb(248, 174, 116));
        let event = fixture_event(0, 60, json!({"title":"messenger.com"}));
        assert_eq!(report_event_color(&event), crate::theme::rgb(116, 143, 201));
    }

    #[test]
    fn event_list_friendly_time_keeps_upstream_future_quirk() {
        let future = (crate::clock::now_utc() + chrono::Duration::seconds(30)).to_rfc3339();
        let rendered = report_friendly_event_time(&future);
        assert!(rendered.ends_with("s ago"), "{rendered}");
        assert!(rendered.starts_with('-'), "{rendered}");
    }

    #[test]
    fn timeline_border_uses_color_package_darken_ratio() {
        let darkened = upstream_darken(crate::theme::rgb(255, 0, 0), 0.3);
        let red = f64::from(rune::color::srgb_encode(darkened.r));
        assert!((red - 178.5 / 255.0).abs() < 0.0001, "red={red}");
        assert!(rune::color::srgb_encode(darkened.g).abs() < 0.0001);
        assert!(rune::color::srgb_encode(darkened.b).abs() < 0.0001);
    }
}
