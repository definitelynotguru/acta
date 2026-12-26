use std::collections::BTreeMap;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Timelike, Utc};
use rune::{Cx, El, Latest, LineCap, Shape, TextPath, Tx, canvas, col, el, icon, row, text};

use crate::AppState;
use crate::model::{Load, data_string};
use crate::pages::timeline::viz::{polar, ring_segment};
use crate::shell::page_card;
use crate::theme::AwTheme;
use crate::ui;

#[derive(Default)]
pub struct State {
    pub selected_event: Option<String>,
    pub events_bucket: Option<String>,
    pub events: Vec<Event>,
    pub error: Option<String>,
    pub width: f32,
    pub loader: Latest<(String, Vec<Event>, Option<String>)>,
}

fn local_minus_calendar_days(ts: DateTime<Utc>, days: u64) -> DateTime<Utc> {
    let local = ts.with_timezone(&Local);
    let date = local
        .date_naive()
        .checked_sub_days(chrono::Days::new(days))
        .unwrap_or(local.date_naive());
    let naive = date.and_time(local.time());
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(value) => value.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(first, _) => first.with_timezone(&Utc),
        chrono::LocalResult::None => {
            // JavaScript Date arithmetic resolves a nonexistent wall time into
            // the first representable instant after the DST gap.
            (naive + chrono::Duration::hours(1))
                .and_local_timezone(Local)
                .single()
                .map(|value| value.with_timezone(&Utc))
                .unwrap_or(ts - Duration::days(days as i64))
        }
    }
}

fn local_start_of_day(ts: DateTime<Utc>) -> DateTime<Utc> {
    let local = ts.with_timezone(&Local);
    local
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(Local).single())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(ts)
}

fn next_local_midnight(ts: DateTime<Utc>) -> Option<DateTime<Utc>> {
    ts.with_timezone(&Local)
        .date_naive()
        .succ_opt()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .and_then(|naive| naive.and_local_timezone(Local).single())
        .map(|dt| dt.with_timezone(&Utc))
}

fn local_end_of_day(ts: DateTime<Utc>) -> DateTime<Utc> {
    // moment().endOf('day') is calendar-aware across DST transitions, not merely start+24h.
    next_local_midnight(ts)
        .map(|midnight| midnight - Duration::milliseconds(1))
        .unwrap_or_else(|| local_start_of_day(ts) + Duration::days(1) - Duration::milliseconds(1))
}

fn hour_start(ts: DateTime<Utc>) -> DateTime<Utc> {
    ts.with_timezone(&Local)
        .date_naive()
        .and_hms_opt(ts.with_timezone(&Local).hour(), 0, 0)
        .and_then(|naive| naive.and_local_timezone(Local).single())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(ts)
}

/// Split events crossing hour boundaries, following visualizations/Timespiral.vue.
fn split_events_on_hours(events: &[Event]) -> Vec<Event> {
    let mut out = Vec::new();
    for event in events {
        let start = event.timestamp;
        let end = event.timestamp + event.duration;
        if hour_start(start) == hour_start(end) || event.duration.num_milliseconds() <= 0 {
            out.push(event.clone());
            continue;
        }

        let first_end = hour_start(start) + Duration::hours(1);
        let mut first = event.clone();
        first.duration = first_end - start;
        out.push(first);

        let mut cursor = first_end;
        while cursor < hour_start(end) {
            let mut middle = event.clone();
            middle.timestamp = cursor;
            middle.duration = Duration::hours(1);
            out.push(middle);
            cursor += Duration::hours(1);
        }

        let mut last = event.clone();
        last.timestamp = hour_start(end);
        last.duration = end - last.timestamp;
        if last.duration.num_milliseconds() > 0 {
            out.push(last);
        }
    }
    out.sort_by_key(|event| event.timestamp);
    out.reverse();
    out
}

fn lerp_time(
    domain_start: DateTime<Utc>,
    domain_end: DateTime<Utc>,
    ts: DateTime<Utc>,
    a: f32,
    b: f32,
) -> f32 {
    let total = (domain_end - domain_start).num_milliseconds().max(1) as f32;
    let at = (ts - domain_start).num_milliseconds() as f32;
    a + (at / total) * (b - a)
}

const MAX_DAYS: i64 = 5;

#[derive(Clone, Copy, Debug)]
struct SpiralScales {
    domain_start: DateTime<Utc>,
    domain_end: DateTime<Utc>,
    span_seconds: f32,
    nb_spirals: f32,
    width: f32,
    scale: f32,
    margin: f32,
    thickness: f32,
    spacing: f32,
    min_radius: f32,
}

impl SpiralScales {
    fn new(domain_start: DateTime<Utc>, domain_end: DateTime<Utc>, width: f32) -> Self {
        let width = width.clamp(240.0, 600.0);
        let scale = width / 600.0;
        let thickness = (250.0 / MAX_DAYS as f32) * scale;
        let spacing = 20.0 * scale;
        let span_seconds = (domain_end - domain_start).num_seconds().max(1) as f32;
        Self {
            domain_start,
            domain_end,
            span_seconds,
            nb_spirals: (span_seconds / 86_400.0).ceil().max(1.0),
            width,
            scale,
            margin: 60.0 * scale,
            thickness,
            spacing,
            min_radius: thickness + spacing + 20.0 * scale,
        }
    }

    fn x_scale(&self, ts: DateTime<Utc>) -> f32 {
        ((ts - self.domain_start).num_milliseconds() as f32 / (self.span_seconds * 1000.0))
            * 2.0
            * std::f32::consts::PI
            * self.nb_spirals
    }

    fn y_scale(&self, ts: DateTime<Utc>) -> f32 {
        lerp_time(
            self.domain_start,
            self.domain_end,
            ts,
            self.min_radius + (self.width - self.margin) / 2.0
                - (self.thickness + self.spacing) * self.nb_spirals,
            (self.width - self.margin * 2.0) / 2.0,
        )
    }

    fn thick_scale(&self, ts: DateTime<Utc>) -> f32 {
        let ratio =
            (ts - self.domain_start).num_milliseconds() as f32 / (self.span_seconds * 1000.0);
        let inner = self.thickness / (MAX_DAYS as f32 - 1.0);
        inner + ratio.powi(2) * (self.thickness - inner)
    }
}

/// Prepare events and the time domain exactly as Timespiral.vue does: split hour-crossing
/// events, take the timestamp extent, end at local end-of-day, and use the upstream five-day
/// limiting branch. The upstream branch compares seconds with `max_days`, so any normal day
/// domain takes it; preserving that behavior avoids inventing a different five-day window.
fn spiral_model(events: &[Event], width: f32) -> Option<(Vec<Event>, SpiralScales)> {
    let mut events = split_events_on_hours(events);
    if events.is_empty() {
        return None;
    }
    let last = events.iter().map(|event| event.timestamp).max()?;
    let domain_end = local_end_of_day(last);
    let domain_start = domain_end - Duration::days(MAX_DAYS);
    events.retain(|event| event.timestamp > domain_start);
    if events.is_empty() {
        return None;
    }
    Some((events, SpiralScales::new(domain_start, domain_end, width)))
}

/// d3.timeDays(domain): local midnights strictly after the start and before the end. Using
/// real midnights rather than `domain_start + n days` fixes the minute-before-midnight drift
/// introduced by upstream's end-of-day domain arithmetic.
fn local_time_days(start: DateTime<Utc>, end: DateTime<Utc>) -> Vec<DateTime<Utc>> {
    let mut days = Vec::new();
    let mut date =
        next_local_midnight(start).unwrap_or_else(|| local_start_of_day(start) + Duration::days(1));
    while date < end {
        days.push(date);
        let Some(next) = next_local_midnight(date) else {
            break;
        };
        date = next;
    }
    days
}

fn compressed_event_angles(
    event: &Event,
    scales: &SpiralScales,
) -> Option<(f32, f32, DateTime<Utc>)> {
    let mut start_angle = scales.x_scale(event.timestamp);
    let mut end_angle = scales.x_scale(event.timestamp + event.duration);
    if end_angle <= start_angle {
        return None;
    }
    // Upstream compresses each hour segment toward its hour start by 5%, intentionally
    // opening small gaps at hour boundaries.
    let gap = 0.05;
    let hour = hour_start(event.timestamp);
    let hour_angle = scales.x_scale(hour);
    start_angle += (start_angle - hour_angle) * gap;
    end_angle -= (end_angle - hour_angle) * gap;
    Some((start_angle, end_angle, hour))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClockAnchor {
    Start,
    Middle,
    End,
}

/// Upstream drawClock placement. Its x and y radii deliberately differ (+10/+20), and only
/// 06:00/18:00 use outward text anchoring.
fn clock_label_geometry(
    hour: f32,
    minute: f32,
    radius: f32,
    unit: f32,
) -> ([f32; 2], ClockAnchor, f32) {
    let angle = 2.0 * std::f32::consts::PI * (hour / 24.0 + minute / 24.0 / 60.0)
        - std::f32::consts::FRAC_PI_2;
    (
        [
            (radius + 10.0 * unit) * angle.cos(),
            (radius + 20.0 * unit) * angle.sin(),
        ],
        if hour == 6.0 {
            ClockAnchor::Start
        } else if hour == 18.0 {
            ClockAnchor::End
        } else {
            ClockAnchor::Middle
        },
        angle,
    )
}

/// Upstream's SVG textPath for one date label. The arc starts at the top of
/// the midnight quadrant with radius `yScale(date+8h)`, uses the same
/// quarter-radius inflation as upstream's elliptical arc command, and ends on
/// the positive x axis at `yScale(date+14h)`. Rune's SVG path parser flattens
/// the same arc semantics, so the glyphs can follow the actual curve.
fn date_label_path(scales: &SpiralScales, date: DateTime<Utc>, cx: f32, cy: f32) -> rune::Path {
    let radius = scales.y_scale(date + Duration::hours(8));
    let radius_next_quad = scales.y_scale(date + Duration::hours(14));
    let radius_diff = (radius_next_quad - radius) / 4.0;
    let arc_radius = radius + radius_diff;
    let start_x = cx + 2.0 * scales.scale;
    let start_y = cy - radius;
    let end_x = cx + radius_next_quad;
    let d = format!(
        "M {start_x:.3},{start_y:.3} A {arc_radius:.3},{arc_radius:.3} 0 0 1 {end_x:.3},{cy:.3}"
    );
    rune::Path::from_svg(&d)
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

fn daily_status_rows(events: &[Event]) -> Vec<(NaiveDate, f64, f64, usize)> {
    let mut rows: BTreeMap<NaiveDate, (f64, f64, usize)> = BTreeMap::new();
    for event in events {
        let start_date = event.timestamp.with_timezone(&Local).date_naive();
        rows.entry(start_date).or_insert((0.0, 0.0, 0)).2 += 1;
        let mut cursor = event.timestamp;
        let end = event.timestamp + event.duration;
        let active = data_string(event, "status") == Some("not-afk");
        while cursor < end {
            let day_end = next_local_midnight(cursor).unwrap_or(end);
            let seg_end = end.min(day_end);
            let secs = (seg_end - cursor).num_milliseconds().max(0) as f64 / 1000.0;
            let day = cursor.with_timezone(&Local).date_naive();
            let entry = rows.entry(day).or_insert((0.0, 0.0, 0));
            if active {
                entry.0 += secs;
            } else {
                entry.1 += secs;
            }
            if seg_end <= cursor {
                break;
            }
            cursor = seg_end;
        }
    }
    rows.into_iter()
        .map(|(date, (active, afk, count))| (date, active, afk, count))
        .collect()
}

fn format_spiral_duration(seconds: f64) -> String {
    crate::model::format_duration(seconds)
}

fn timespiral_event_detail(locale: &str, event: &Event) -> String {
    let start = event.timestamp.with_timezone(&Local);
    let end = (event.timestamp + event.duration).with_timezone(&Local);
    let status = data_string(event, "status").unwrap_or("unknown");
    let end_label = if start.date_naive() == end.date_naive() {
        end.format("%H:%M:%S").to_string()
    } else {
        end.format("%Y-%m-%d %H:%M:%S").to_string()
    };
    format!(
        "{status}\n{} – {}\n{} {}",
        start.format("%Y-%m-%d %H:%M:%S"),
        end_label,
        crate::i18n::tr(locale, "ui.timeline.duration"),
        localized_duration(locale, event.duration.num_milliseconds() as f64 / 1000.0)
    )
}

/// Adaptive hit probes along an arc. They follow the curved segment closely without creating
/// one element per pixel on dense multi-day spirals.
fn arc_hit_probes(
    cx: f32,
    cy: f32,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    thickness: f32,
    scale: f32,
) -> Vec<([f32; 2], f32)> {
    let sweep = end_angle - start_angle;
    if sweep <= 0.0 {
        return Vec::new();
    }
    let arc_len = radius.max(1.0) * sweep;
    let count = (arc_len / (24.0 * scale).max(8.0)).ceil() as usize;
    let count = count.clamp(1, 5);
    let size = (thickness + 5.0 * scale).max(11.0 * scale);
    (0..count)
        .map(|index| {
            let at = if count == 1 {
                (start_angle + end_angle) / 2.0
            } else {
                start_angle + sweep * (index as f32 + 0.5) / count as f32
            };
            (
                polar(cx, cy, radius, at - std::f32::consts::FRAC_PI_2),
                size,
            )
        })
        .collect()
}

fn upstream_date_label(date: DateTime<Utc>) -> String {
    let local_date = date.with_timezone(&Local).date_naive();
    // Moment.js upstream uses `Y-M-D`: no zero padding on month or day.
    format!(
        "{}-{}-{}",
        local_date.year(),
        local_date.month(),
        local_date.day()
    )
}

fn afk_arc_color(t: AwTheme) -> rune::Color {
    t.quiet.alpha(0.45)
}

fn timespiral_shape(
    events: &[Event],
    width: f32,
    selected: Option<&str>,
    locale: &str,
    t: AwTheme,
) -> El {
    // The upstream SVG uses viewBox="0 0 600 600" with max-width:600px. Scale the
    // whole coordinate system rather than raster-scaling text, then compensate font
    // size the same bounded way Timespiral.vue's updateTextScale does.
    let width = width.clamp(240.0, 600.0);
    let height = width;
    let Some((events, scales)) = spiral_model(events, width) else {
        return el().w_full().h(80.0).center().child(
            text(crate::i18n::tr(locale, "timespiral.noEvents"))
                .font(type_::body())
                .color(t.text_muted),
        );
    };
    let scale = scales.scale;
    let cx = width / 2.0;
    let cy = width / 2.0;
    let font_scale = (600.0 / width).min(1.4) * scale;
    let circle = |x: f32, y: f32, radius: f32| {
        (0..20)
            .map(|i| {
                let angle = i as f32 / 20.0 * std::f32::consts::TAU;
                [x + radius * angle.cos(), y + radius * angle.sin()]
            })
            .collect::<Vec<_>>()
    };

    let mut shape = Shape::new();

    // Light spiral guide, drawn through quarter turns just like the upstream polyline. Use
    // the same clock-face angular origin as the arcs and ticks (twelve o'clock), avoiding the
    // quarter-turn mismatch that upstream's hand-written cosine/sine polyline has.
    let mut points = Vec::new();
    let quarter_turns = scales.nb_spirals * 4.0 - 1.0;
    let steps = (quarter_turns * 90.0) as usize;
    for i in 0..steps {
        let angle = i as f32 * std::f32::consts::PI / 2.0 / 90.0;
        let seconds =
            angle / (2.0 * std::f32::consts::PI * scales.nb_spirals) * scales.span_seconds;
        let ts = scales.domain_start + Duration::seconds(seconds as i64);
        let radius = scales.y_scale(ts) - scales.thick_scale(ts) / 4.0;
        points.push(polar(cx, cy, radius, angle - std::f32::consts::FRAC_PI_2));
    }
    shape = shape.stroke_with(points, false, 1.0 * scale, LineCap::Butt, t.border);

    // Event arcs, split on hour boundaries and thickened by their position on the spiral.
    // Probes are rectangular hit targets sampled along the curved arc; native path hit-testing
    // is the remaining Rune seam, but these preserve tooltip/selection reachability densely.
    let mut hit_probes = Vec::new();
    for (event_index, event) in events.iter().enumerate() {
        let Some((start_angle, end_angle, hour)) = compressed_event_angles(event, &scales) else {
            continue;
        };
        let radius = scales.y_scale(hour);
        let thickness = scales.thick_scale(hour);
        let color = if data_string(event, "status") == Some("not-afk") {
            t.primary.alpha(0.82)
        } else {
            afk_arc_color(t)
        };
        let path = ring_segment(
            cx,
            cy,
            radius + thickness / 2.0,
            (radius - thickness / 2.0).max(1.0),
            start_angle.to_degrees() - 90.0,
            end_angle.to_degrees() - 90.0,
        );
        shape = shape.fill_path(&path, color);
        // d3.arc uses cornerRadius(2). Round caps are the closest portable approximation in
        // Shape, and at upstream scale they are visually indistinguishable for hour segments.
        let cap_radius = (2.0 * scale).min(thickness / 2.0);
        if cap_radius > 0.2 {
            for angle in [start_angle, end_angle] {
                let p = polar(cx, cy, radius, angle - std::f32::consts::FRAC_PI_2);
                shape = shape.fill(circle(p[0], p[1], cap_radius), color);
            }
        }
        let detail = timespiral_event_detail(locale, event);
        if selected == Some(detail.as_str()) {
            shape = shape.stroke_path(&path, 1.8 * scale, LineCap::Round, t.text);
        }
        for (point, size) in
            arc_hit_probes(cx, cy, radius, start_angle, end_angle, thickness, scale)
        {
            hit_probes.push((event_index, point, size, detail.clone()));
        }
    }

    // Clock ticks at every three hours. White radial spokes remain limited to the quarter hours,
    // matching upstream sunburst-clock behavior.
    let max_radius = scales.y_scale(scales.domain_end);
    for hour in [0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0] {
        let angle = 2.0 * std::f32::consts::PI * hour / 24.0 - std::f32::consts::FRAC_PI_2;
        shape = shape.line(
            polar(cx, cy, max_radius - 5.0 * scale, angle),
            polar(cx, cy, max_radius + 5.0 * scale, angle),
            2.0 * scale,
            LineCap::Butt,
            t.border,
        );
        if matches!(hour, 0.0 | 6.0 | 12.0 | 18.0) {
            shape = shape.line(
                polar(cx, cy, 0.0, angle),
                polar(cx, cy, max_radius - 5.0 * scale, angle),
                1.0 * scale,
                LineCap::Butt,
                t.surface,
            );
        }
    }
    let now = crate::clock::now_local();
    let now_hour = now.hour() as f32;
    let now_minute = now.minute() as f32;
    let (_, _, now_angle) = clock_label_geometry(now_hour, now_minute, max_radius, scale);
    shape = shape.line(
        polar(cx, cy, max_radius - 5.0 * scale, now_angle),
        polar(cx, cy, max_radius + 5.0 * scale, now_angle),
        2.0 * scale,
        LineCap::Butt,
        t.border,
    );

    let mut root = el().key("timespiral-visualization").w(width).h(height);
    root = root.child(
        canvas(shape.view_box(width, height))
            .size(width, height)
            .absolute(0.0, 0.0),
    );

    for (index, point, size, detail) in hit_probes {
        let press_detail = detail.clone();
        let probe_x = point[0];
        let probe_y = point[1];
        root = root.child(
            el().key(format!("timespiral-hit-{index}-{probe_x:.1}-{probe_y:.1}"))
                .absolute(point[0] - size / 2.0, point[1] - size / 2.0)
                .size(size, size)
                .hit()
                .cursor(rune::Cursor::Pointer)
                .help(detail.clone())
                .label(detail)
                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                    s.pages.timespiral.selected_event =
                        if s.pages.timespiral.selected_event.as_deref()
                            == Some(press_detail.as_str())
                        {
                            None
                        } else {
                            Some(press_detail.clone())
                        };
                }),
        );
    }

    // Upstream draws tick-only marks at 03/09/15/21; text labels exist only at quarter hours.
    let clock_font = 16.0 * font_scale;
    for (hour, label) in [
        (0.0, Some("00:00")),
        (3.0, None),
        (6.0, Some("06:00")),
        (9.0, None),
        (12.0, Some("12:00")),
        (15.0, None),
        (18.0, Some("18:00")),
        (21.0, None),
    ] {
        let Some(label) = label else { continue };
        let (point, anchor, _) = clock_label_geometry(hour, 0.0, max_radius, scale);
        let label_width = label.chars().count() as f32 * clock_font * 0.55;
        let x = cx + point[0]
            - match anchor {
                ClockAnchor::Start => 0.0,
                ClockAnchor::Middle => label_width / 2.0,
                ClockAnchor::End => label_width,
            };
        root = root.child(
            text(label)
                .font(rune::tok::TextStyle::new(clock_font, 400.0))
                .color(t.text_muted)
                .absolute(x, cy + point[1] - clock_font * 0.55),
        );
    }

    let (point, anchor, _) = clock_label_geometry(now_hour, now_minute, max_radius, scale);
    let label_width = 3.0 * clock_font * 0.55;
    let x = cx + point[0]
        - match anchor {
            ClockAnchor::Start => 0.0,
            ClockAnchor::Middle => label_width / 2.0,
            ClockAnchor::End => label_width,
        };
    root = root.child(
        text("Now")
            .font(rune::tok::TextStyle::new(clock_font, 400.0))
            .color(t.text_muted)
            .absolute(x, cy + point[1] - clock_font * 0.55),
    );

    // Date labels follow the first quadrant of each midnight spiral arm on the
    // same curved SVG path as upstream. The text element spans the visualization
    // because TextPath coordinates are local to that element.
    for date in local_time_days(scales.domain_start, scales.domain_end) {
        let label = upstream_date_label(date);
        let font_factor = (scales.thick_scale(date) / scales.thickness).max(0.5);
        let path = date_label_path(&scales, date, cx, cy);
        root = root.child(
            text(label)
                .font(rune::tok::TextStyle::new(
                    16.0 * font_scale * font_factor,
                    400.0,
                ))
                .color(t.text_muted)
                .absolute(0.0, 0.0)
                .size(width, height)
                .text_path(TextPath::new(path)),
        );
    }

    root
}

fn selected_afk_bucket_id(core: &crate::model::CoreData) -> Option<String> {
    core.hostnames().first().and_then(|host| {
        let mut matches = core
            .buckets
            .values()
            .filter(|bucket| bucket._type == "afkstatus" && bucket.hostname == *host)
            .collect::<Vec<_>>();
        matches.sort_by_key(|bucket| bucket.id.clone());
        matches.first().map(|bucket| bucket.id.clone())
    })
}

/// Whether the page owns all server state it needs to paint its final loading
/// outcome. Headless settle uses this as well as `Latest::is_busy` because
/// the page-specific request can only be started after core data arrives.
pub(crate) fn data_ready(s: &AppState) -> bool {
    if !matches!(s.route, crate::routes::Route::Timespiral) {
        return true;
    }
    let Some(core) = s.core_ready() else {
        // A core error has no retryable page-local request; it is a terminal
        // outcome for settle purposes even though it is not data-ready UI.
        return !matches!(s.core, crate::model::Load::Loading);
    };
    let Some(bucket_id) = selected_afk_bucket_id(core) else {
        return true;
    };
    s.pages.timespiral.events_bucket.as_deref() == Some(bucket_id.as_str())
}

/// Fetch the same trailing seven days of raw AFK events as TimespiralView.vue. CoreData only
/// caches the currently selected Activity day, so this page owns its wider bucket snapshot.
pub fn refresh_timespiral(s: &mut AppState) {
    let bucket_id = {
        let Some(core) = (match &s.core {
            Load::Ready(core) => Some(core),
            _ => None,
        }) else {
            return;
        };
        selected_afk_bucket_id(core)
    };
    let Some(bucket_id) = bucket_id else {
        s.pages.timespiral.loader.cancel();
        s.pages.timespiral.events_bucket = None;
        s.pages.timespiral.events.clear();
        return;
    };
    s.pages.timespiral.events_bucket = None;
    s.pages.timespiral.events.clear();
    s.pages.timespiral.selected_event = None;
    s.pages.timespiral.error = None;
    let start = local_minus_calendar_days(crate::clock::now_utc(), 7);
    s.pages.timespiral.loader.request(
        (s.server_url.clone(), bucket_id, start),
        |(server_url, bucket_id, start)| match crate::api::client_for(&server_url).and_then(
            |client| {
                client
                    .get_events(&bucket_id, Some(start), None, None)
                    .map_err(|err| err.to_string())
            },
        ) {
            Ok(mut events) => {
                events.sort_by_key(|event| event.timestamp);
                (bucket_id, events, None)
            }
            Err(err) => (bucket_id, Vec::new(), Some(err)),
        },
    );
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let Some(core) = (match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }) else {
        return page_card("page-timespiral", t)
            .gap(0.0)
            .child(ui::page_header(
                crate::i18n::tr(&locale, "timespiral.title"),
                None,
                rune::spacer(),
                t,
            ))
            .child(ui::empty_state(
                "timespiral-loading",
                crate::i18n::tr(&locale, "common.loading"),
                None,
                t,
            ));
    };

    // TimespiralView deliberately queries only bucketsAFK(hosts[0]): an AFK bucket on
    // a secondary device is not a fallback when the first host has none.
    let first_host = core.hostnames().first().cloned();
    let bucket = first_host.as_ref().and_then(|host| {
        let mut matches = core
            .buckets
            .values()
            .filter(|bucket| bucket._type == "afkstatus" && bucket.hostname == *host)
            .collect::<Vec<_>>();
        matches.sort_by_key(|bucket| bucket.id.clone());
        matches.first().copied()
    });

    let mut root = page_card("page-timespiral", t)
        .gap(0.0)
        .child(ui::page_header(
            crate::i18n::tr(&locale, "timespiral.title"),
            None,
            rune::spacer(),
            t,
        ))
        .child(row().w_full().mt(10.0).child(ui::notice(
            "timespiral-wip",
            ui::NoticeTone::Warning,
            crate::i18n::tr(&locale, "timespiral.wip").to_string(),
            t,
        )));

    if let Some(bucket) = bucket {
        let loaded = s.pages.timespiral.events_bucket.as_deref() == Some(bucket.id.as_str());
        let events = if loaded {
            s.pages.timespiral.events.as_slice()
        } else {
            &[]
        };
        root = root.child(
            row()
                .w_full()
                .flex_wrap()
                .center_y()
                .gap(8.0)
                .mt(10.0)
                .child(
                    row()
                        .center_y()
                        .gap(5.0)
                        .child(icon(&ui::icons::DATABASE, 13.0).color(t.quiet))
                        .child(
                            text(crate::i18n::tr(&locale, "timespiral.bucketLabel"))
                                .font(type_::label())
                                .color(t.text_muted),
                        )
                        .child(
                            text(bucket.id.clone())
                                .font(type_::mono_small())
                                .color(t.text),
                        ),
                )
                .child(ui::legend_sep(t))
                .child(
                    text(format!(
                        "{} {}",
                        crate::i18n::tr(&locale, "timespiral.eventsLabel"),
                        events.len()
                    ))
                    .font(type_::label())
                    .color(t.text_muted),
                ),
        );
        if let Some(error) = &s.pages.timespiral.error {
            root = root.child(row().w_full().mt(10.0).child(ui::notice(
                "timespiral-load-error",
                ui::NoticeTone::Warning,
                crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "timespiral.loadError"),
                    &[("error", error.as_str())],
                ),
                t,
            )));
        }
        if s.pages.timespiral.loader.is_busy() {
            root = root.child(
                row().w_full().center_y().gap(8.0).mt(8.0).child(
                    text(crate::i18n::tr(&locale, "timespiral.loading"))
                        .font(type_::label())
                        .color(t.text_muted),
                ),
            );
        }

        let mut side = col().w(300.0).shrink().gap(12.0).child(
            col()
                .w_full()
                .gap(8.0)
                .px(12.0)
                .py(10.0)
                .fill(t.surface_muted)
                .border(1.0, t.border_light)
                .radius(ui::RADIUS_CONTROL)
                .child(
                    text(crate::i18n::tr(&locale, "timespiral.legend"))
                        .font(type_::label())
                        .color(t.text_muted),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(el().size(9.0, 9.0).fill(t.primary))
                        .child(
                            text(crate::i18n::tr(&locale, "timespiral.active"))
                                .font(type_::label())
                                .color(t.text),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(el().size(9.0, 9.0).fill(afk_arc_color(t)))
                        .child(
                            text(crate::i18n::tr(&locale, "timespiral.afk"))
                                .font(type_::label())
                                .color(t.text),
                        ),
                )
                .child(
                    text(crate::i18n::tr(&locale, "timespiral.dateScale"))
                        .font(type_::micro())
                        .color(t.quiet)
                        .wrap(),
                ),
        );
        if let Some(selected) = s.pages.timespiral.selected_event.as_deref() {
            side = side.child(
                col()
                    .key("timespiral-selection")
                    .w_full()
                    .gap(6.0)
                    .px(12.0)
                    .py(10.0)
                    .fill(t.surface)
                    .border(1.0, t.primary.alpha(0.45))
                    .radius(ui::RADIUS_CONTROL)
                    .child(
                        text(crate::i18n::tr(&locale, "timespiral.selected"))
                            .font(type_::label())
                            .color(t.text_muted),
                    )
                    .child(
                        text(selected.to_string())
                            .font(type_::mono_small())
                            .color(t.text)
                            .wrap(),
                    ),
            );
        } else if loaded {
            side = side.child(
                text(crate::i18n::tr(&locale, "timespiral.selectHint"))
                    .font(type_::label())
                    .color(t.quiet)
                    .wrap(),
            );
        }
        let rows = daily_status_rows(events);
        side = side.child(
            col()
                .w_full()
                .gap(4.0)
                .child(ui::section_head(
                    crate::i18n::tr(&locale, "timespiral.rows"),
                    None,
                    t,
                ))
                .child(if rows.is_empty() {
                    ui::empty_state(
                        "timespiral-empty",
                        crate::i18n::tr(&locale, "timespiral.noEvents"),
                        None,
                        t,
                    )
                } else {
                    let mut table = col().w_full().gap(0.0);
                    table = table.child(
                        row()
                            .w_full()
                            .h(26.0)
                            .center_y()
                            .gap(4.0)
                            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
                            .child(
                                text(crate::i18n::tr(&locale, "timespiral.date"))
                                    .font(type_::label())
                                    .color(t.text_muted)
                                    .grow(1.0),
                            )
                            .child(
                                text(crate::i18n::tr(&locale, "timespiral.activeShort"))
                                    .font(type_::label())
                                    .color(t.text_muted)
                                    .w(58.0)
                                    .align(rune::Align::End),
                            )
                            .child(
                                text(crate::i18n::tr(&locale, "timespiral.afkShort"))
                                    .font(type_::label())
                                    .color(t.text_muted)
                                    .w(52.0)
                                    .align(rune::Align::End),
                            )
                            .child(
                                text(crate::i18n::tr(&locale, "timespiral.events"))
                                    .font(type_::label())
                                    .color(t.text_muted)
                                    .w(38.0)
                                    .align(rune::Align::End),
                            ),
                    );
                    for (date, active, afk, count) in rows {
                        table = table.child(
                            row()
                                .w_full()
                                .min_h(28.0)
                                .center_y()
                                .gap(4.0)
                                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                                .child(
                                    text(date.format("%b %-d").to_string())
                                        .font(type_::label())
                                        .color(t.text)
                                        .grow(1.0),
                                )
                                .child(
                                    text(format_spiral_duration(active))
                                        .font(type_::label())
                                        .color(t.text)
                                        .w(58.0)
                                        .align(rune::Align::End),
                                )
                                .child(
                                    text(format_spiral_duration(afk))
                                        .font(type_::label())
                                        .color(t.text_muted)
                                        .w(52.0)
                                        .align(rune::Align::End),
                                )
                                .child(
                                    text(count.to_string())
                                        .font(type_::label())
                                        .color(t.quiet)
                                        .w(38.0)
                                        .align(rune::Align::End),
                                ),
                        );
                    }
                    table
                }),
        );

        let width = if s.pages.timespiral.width > 10.0 {
            s.pages.timespiral.width.min(600.0)
        } else {
            600.0
        };
        let spiral_col = col().grow(1.0).shrink().min_w(280.0).child(
            el().key("timespiral-width-frame")
                .w_full()
                .child(if loaded {
                    timespiral_shape(
                        events,
                        width,
                        s.pages.timespiral.selected_event.as_deref(),
                        &locale,
                        t,
                    )
                } else {
                    ui::empty_state(
                        "timespiral-waiting",
                        crate::i18n::tr(&locale, "timespiral.loading"),
                        None,
                        t,
                    )
                })
                .on_layout(|s: &mut AppState, [_x, _y, width, _height]| {
                    if (s.pages.timespiral.width - width).abs() > 0.5 {
                        s.pages.timespiral.width = width;
                    }
                }),
        );
        root = root.child(
            row()
                .w_full()
                .items_start()
                .flex_wrap()
                .gap(20.0)
                .mt(14.0)
                .child(spiral_col)
                .child(side),
        );
    } else {
        root = root.child(
            row()
                .w_full()
                .flex_wrap()
                .center_y()
                .gap(4.0)
                .mt(16.0)
                .child(
                    text(crate::i18n::tr(&locale, "timespiral.noAfkBucket"))
                        .font(type_::body())
                        .color(t.text_muted),
                )
                .child(
                    text("aw-watcher-afk")
                        .font(type_::body())
                        .color(t.primary)
                        .key("timespiral-watcher-docs")
                        .role("link")
                        .label("aw-watcher-afk")
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(rune::Cursor::Pointer)
                        .on_press(|_s: &mut AppState, tx: &mut Tx| {
                            let _ = tx
                                .open_url("https://docs.activitywatch.net/en/latest/watchers.html");
                        }),
                )
                .child(
                    text(crate::i18n::tr(&locale, "timespiral.noAfkBucketSuffix"))
                        .font(type_::body())
                        .color(t.text_muted),
                ),
        );
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_events_on_hours_preserves_duration_and_boundaries() {
        let timestamp = "2024-03-10T10:20:00Z".parse::<DateTime<Utc>>().unwrap();
        let event = Event {
            id: Some(1),
            timestamp,
            duration: Duration::minutes(150),
            data: serde_json::Map::new(),
        };
        let parts = split_events_on_hours(&[event.clone()]);
        assert!(parts.len() >= 3);
        let total_ms: i64 = parts
            .iter()
            .map(|part| part.duration.num_milliseconds())
            .sum();
        assert_eq!(total_ms, event.duration.num_milliseconds());
        assert!(parts.iter().all(|part| {
            part.duration.num_milliseconds() <= 0
                || hour_start(part.timestamp) == hour_start(part.timestamp + part.duration)
                || (part.timestamp + part.duration) == hour_start(part.timestamp + part.duration)
        }));
    }

    #[test]
    fn split_events_on_hours_keeps_single_hour_event_unchanged() {
        let timestamp = "2024-03-10T10:20:00Z".parse::<DateTime<Utc>>().unwrap();
        let event = Event {
            id: Some(1),
            timestamp,
            duration: Duration::minutes(20),
            data: serde_json::Map::new(),
        };
        let parts = split_events_on_hours(&[event.clone()]);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].timestamp, event.timestamp);
        assert_eq!(parts[0].duration, event.duration);
    }

    #[test]
    fn split_events_on_hours_preserves_subsecond_crossing_duration() {
        let noon = "2024-03-10T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let timestamp = local_start_of_day(noon)
            + Duration::hours(10)
            + Duration::minutes(59)
            + Duration::seconds(59)
            + Duration::milliseconds(500);
        let event = Event {
            id: Some(1),
            timestamp,
            duration: Duration::milliseconds(1_600),
            data: serde_json::Map::new(),
        };
        let parts = split_events_on_hours(&[event.clone()]);
        assert_eq!(parts.len(), 2);
        assert_eq!(
            parts
                .iter()
                .map(|part| part.duration.num_milliseconds())
                .sum::<i64>(),
            1_600
        );
    }

    #[test]
    fn data_ready_requires_snapshot_for_selected_afk_bucket() {
        let mut state = AppState::default();
        state.route = crate::routes::Route::Timespiral;
        state.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        assert!(!data_ready(&state));
        state.pages.timespiral.events_bucket = Some("aw-watcher-afk_oracle-host".into());
        assert!(data_ready(&state));
        state.pages.timespiral.events_bucket = Some("aw-watcher-afk_other-host".into());
        assert!(!data_ready(&state));
    }

    #[test]
    fn upstream_date_label_is_not_zero_padded() {
        let timestamp = "2024-03-04T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let local_date = timestamp.with_timezone(&Local).date_naive();
        assert_eq!(
            upstream_date_label(timestamp),
            format!(
                "{}-{}-{}",
                local_date.year(),
                local_date.month(),
                local_date.day()
            )
        );
        assert!(!upstream_date_label(timestamp).contains("-03-"));
    }

    fn test_scales() -> SpiralScales {
        let start = "2024-03-10T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        SpiralScales::new(
            start,
            start + Duration::days(5) - Duration::milliseconds(1),
            600.0,
        )
    }

    fn status_event(timestamp: DateTime<Utc>, minutes: i64, status: &str) -> Event {
        let mut data = serde_json::Map::new();
        data.insert("status".into(), serde_json::Value::String(status.into()));
        Event {
            id: Some(1),
            timestamp,
            duration: Duration::minutes(minutes),
            data,
        }
    }

    #[test]
    fn compressed_event_angles_inset_both_ends_within_hour() {
        let scales = test_scales();
        let timestamp = scales.domain_start + Duration::hours(10) + Duration::minutes(20);
        let event = status_event(timestamp, 20, "not-afk");
        let raw_start = scales.x_scale(event.timestamp);
        let raw_end = scales.x_scale(event.timestamp + event.duration);
        let (start, end, hour) = compressed_event_angles(&event, &scales).unwrap();
        assert_eq!(hour, hour_start(timestamp));
        assert!(start > raw_start);
        assert!(end < raw_end);
        assert!(start < end);
    }

    #[test]
    fn spiral_scales_match_upstream_density_and_monotonic_thickness() {
        let scales = test_scales();
        assert_eq!(scales.nb_spirals, 5.0);
        assert!(scales.thick_scale(scales.domain_start) < scales.thick_scale(scales.domain_end));
        assert!((scales.thick_scale(scales.domain_end) - scales.thickness).abs() < 0.01);
        assert!(scales.y_scale(scales.domain_start) < scales.y_scale(scales.domain_end));
    }

    #[test]
    fn local_time_days_returns_real_midnights_inside_domain() {
        let base = "2024-03-10T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let start = local_start_of_day(base) + Duration::hours(23);
        let end = start + Duration::days(3);
        let days = local_time_days(start, end);
        assert!(days.len() >= 2);
        assert!(days.iter().all(|day| {
            day.with_timezone(&Local).hour() == 0
                && day.with_timezone(&Local).minute() == 0
                && *day > start
                && *day < end
        }));
    }

    #[test]
    fn date_label_path_matches_upstream_svg_arc_endpoints() {
        let scales = test_scales();
        let date = local_start_of_day(scales.domain_start + Duration::days(1));
        let path = date_label_path(&scales, date, 300.0, 300.0);
        let radius = scales.y_scale(date + Duration::hours(8));
        let radius_next = scales.y_scale(date + Duration::hours(14));
        let start = path.sample_at(0.0).expect("nonempty date label path");
        let end = path
            .sample_at(path.length())
            .expect("date label path has an end");
        assert!((start.point[0] - 302.0).abs() < 0.5);
        assert!((start.point[1] - (300.0 - radius)).abs() < 0.5);
        assert!((end.point[0] - (300.0 + radius_next)).abs() < 0.5);
        assert!((end.point[1] - 300.0).abs() < 0.5);
    }

    #[test]
    fn clock_label_geometry_uses_upstream_asymmetric_offsets_and_anchors() {
        let (six, six_anchor, six_angle) = clock_label_geometry(6.0, 0.0, 240.0, 1.0);
        assert_eq!(six_anchor, ClockAnchor::Start);
        assert!((six[0] - 250.0).abs() < 0.01);
        assert!(six[1].abs() < 0.01);
        let (eighteen, eighteen_anchor, _) = clock_label_geometry(18.0, 0.0, 240.0, 1.0);
        assert_eq!(eighteen_anchor, ClockAnchor::End);
        assert!((eighteen[0] + 250.0).abs() < 0.01);
        let (midnight, midnight_anchor, midnight_angle) =
            clock_label_geometry(0.0, 0.0, 240.0, 1.0);
        assert_eq!(midnight_anchor, ClockAnchor::Middle);
        assert!((midnight[1] + 260.0).abs() < 0.01);
        assert!((six_angle - 0.0).abs() < 0.01);
        assert!((midnight_angle + std::f32::consts::FRAC_PI_2).abs() < 0.01);
    }

    #[test]
    fn arc_hit_probes_are_bounded_and_follow_arc() {
        let radius = 200.0;
        let probes = arc_hit_probes(
            300.0,
            300.0,
            radius,
            0.0,
            std::f32::consts::PI / 12.0,
            30.0,
            1.0,
        );
        assert!(probes.len() >= 2);
        assert!(probes.len() <= 5);
        for (point, _) in probes {
            let distance = (point[0] - 300.0).hypot(point[1] - 300.0);
            assert!((distance - radius).abs() < 0.01);
        }
    }

    #[test]
    fn localized_duration_units_follow_catalog() {
        assert_eq!(localized_duration("de", 5400.0), "1Std. 30Min. 0Sek.");
        assert_eq!(localized_duration("sv", 90.0), "1min 30s");
    }

    #[test]
    fn event_detail_contains_status_time_and_duration() {
        let timestamp = "2024-03-10T10:20:00Z".parse::<DateTime<Utc>>().unwrap();
        let detail = timespiral_event_detail("en", &status_event(timestamp, 90, "not-afk"));
        assert!(detail.contains("not-afk"));
        let expected_start = timestamp
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        assert!(detail.contains(&expected_start));
        assert!(detail.contains("1h 30m"));
    }
}
