use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{DateTime, Duration, Local, Timelike, Utc};
use rune::{Cx, El, Latest, LineCap, Shape, canvas, el, row, text};

use crate::AppState;
use crate::model::{Load, data_string};
use crate::pages::timeline::viz::{polar, ring_segment, warning_alert};
use crate::shell::{page_card, page_title};
use crate::theme::{AwTheme, rgb};

#[derive(Default)]
pub struct State {
    pub selected_event: Option<String>,
    pub events_bucket: Option<String>,
    pub events: Vec<Event>,
    pub error: Option<String>,
    pub width: f32,
    pub loader: Latest<(String, Vec<Event>, Option<String>)>,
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

fn local_end_of_day(ts: DateTime<Utc>) -> DateTime<Utc> {
    local_start_of_day(ts) + Duration::days(1) - Duration::milliseconds(1)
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
        if hour_start(start) == hour_start(end) || event.duration.num_seconds() <= 0 {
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

fn timespiral_shape(events: &[Event], width: f32, t: AwTheme) -> El {
    // The upstream SVG uses viewBox="0 0 600 600" with max-width:600px. Scale the
    // whole coordinate system rather than raster-scaling text, then compensate font
    // size the same bounded way Timespiral.vue's updateTextScale does.
    let width = width.clamp(240.0, 600.0);
    let scale = width / 600.0;
    let width = width;
    let height = width;
    let margin = 60.0 * scale;
    const MAX_DAYS: i64 = 5;
    let thickness = (250.0 / MAX_DAYS as f32) * scale;
    let spacing = 20.0 * scale;
    let min_radius = thickness + spacing + 20.0 * scale;
    let cx = width / 2.0;
    let cy = width / 2.0;
    let font_scale = (600.0 / width).min(1.4) * scale;

    // Timespiral.vue receives the raw bucket events directly; unlike query canonicalization
    // it does not flood zero-duration transitions into intervals.
    let mut events = split_events_on_hours(events);
    if events.is_empty() {
        return el().w_full().h(80.0).center().child(
            text("No events in the selected period.")
                .font(type_::BODY)
                .color(t.text_muted),
        );
    }

    let first = events.iter().map(|event| event.timestamp).min().unwrap();
    let last = events.iter().map(|event| event.timestamp).max().unwrap();
    let domain_end = local_end_of_day(last);
    // The upstream limiting branch compares seconds with `max_days`, so any non-instantaneous
    // domain takes this branch and the displayed domain is exactly the last five days.
    let _ = first;
    let domain_start = domain_end - Duration::days(MAX_DAYS);
    events.retain(|event| event.timestamp > domain_start);
    if events.is_empty() {
        return el().w_full().h(80.0).center().child(
            text("No events in the selected period.")
                .font(type_::BODY)
                .color(t.text_muted),
        );
    }
    let span_seconds = (domain_end - domain_start).num_seconds().max(1) as f32;
    let nb_spirals = (span_seconds / 86_400.0).ceil().max(1.0);

    let x_scale = |ts: DateTime<Utc>| {
        ((ts - domain_start).num_seconds() as f32 / span_seconds)
            * 2.0
            * std::f32::consts::PI
            * nb_spirals
    };
    let y_scale = |ts: DateTime<Utc>| {
        lerp_time(
            domain_start,
            domain_end,
            ts,
            min_radius + (width - margin) / 2.0 - (thickness + spacing) * nb_spirals,
            (width - margin * 2.0) / 2.0,
        )
    };
    let thick_scale = |ts: DateTime<Utc>| {
        let ratio = (ts - domain_start).num_seconds() as f32 / span_seconds;
        thickness / (MAX_DAYS as f32 - 1.0)
            + ratio.powi(2) * (thickness - thickness / (MAX_DAYS as f32 - 1.0))
    };

    let mut shape = Shape::new();

    // Light spiral guide, drawn through quarter turns just like the upstream polyline.
    let mut points = Vec::new();
    let quarter_turns = nb_spirals * 4.0 - 1.0;
    let steps = (quarter_turns * 90.0) as usize;
    for i in 0..steps {
        let angle = i as f32 * std::f32::consts::PI / 2.0 / 90.0;
        let seconds = angle / (2.0 * std::f32::consts::PI * nb_spirals) * span_seconds;
        let ts = domain_start + Duration::seconds(seconds as i64);
        let radius = y_scale(ts) - thick_scale(ts) / 4.0;
        // d3's angular zero is twelve o'clock. In screen coordinates positive angles sweep clockwise.
        points.push(polar(cx, cy, radius, angle - std::f32::consts::FRAC_PI_2));
    }
    shape = shape.stroke_with(
        points,
        false,
        1.0 * scale,
        LineCap::Butt,
        rgb(204, 204, 204),
    );

    // Event arcs, split on hour boundaries and thickened by their position on the spiral.
    for event in &events {
        let mut start_angle = x_scale(event.timestamp);
        let mut end_angle = x_scale(event.timestamp + event.duration);
        if end_angle <= start_angle {
            continue;
        }
        let gap = 0.05;
        let hour = hour_start(event.timestamp);
        let hour_angle = x_scale(hour);
        start_angle += (start_angle - hour_angle) * gap;
        end_angle -= (end_angle - hour_angle) * gap;
        let radius = y_scale(hour);
        let thickness = thick_scale(hour);
        let color = if data_string(event, "status") == Some("not-afk") {
            rgb(0, 221, 0).alpha(0.7)
        } else {
            rgb(204, 204, 204).alpha(0.7)
        };
        shape = shape.fill_path(
            &ring_segment(
                cx,
                cy,
                radius + thickness / 2.0,
                (radius - thickness / 2.0).max(1.0),
                start_angle.to_degrees() - 90.0,
                end_angle.to_degrees() - 90.0,
            ),
            color,
        );
    }

    // Clock ticks at every three hours.
    let max_radius = y_scale(domain_end);
    for hour in [0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0] {
        let angle = 2.0 * std::f32::consts::PI * hour / 24.0 - std::f32::consts::FRAC_PI_2;
        shape = shape.line(
            polar(cx, cy, max_radius - 5.0 * scale, angle),
            polar(cx, cy, max_radius + 5.0 * scale, angle),
            2.0 * scale,
            LineCap::Butt,
            rgb(204, 204, 204),
        );
        if matches!(hour, 0.0 | 6.0 | 12.0 | 18.0) {
            shape = shape.line(
                polar(cx, cy, 0.0, angle),
                polar(cx, cy, max_radius - 5.0 * scale, angle),
                2.0 * scale,
                LineCap::Butt,
                rgb(255, 255, 255),
            );
        }
    }

    let mut root = el().key("timespiral-visualization").w(width).h(height);
    root = root.child(
        canvas(shape.view_box(width, height))
            .size(width, height)
            .absolute(0.0, 0.0),
    );

    // Clock labels. 06:00/18:00 are anchored outward as in the SVG version.
    for (hour, label) in [
        (0.0, "00:00"),
        (3.0, "03:00"),
        (6.0, "06:00"),
        (9.0, "09:00"),
        (12.0, "12:00"),
        (15.0, "15:00"),
        (18.0, "18:00"),
        (21.0, "21:00"),
    ] {
        let angle = 2.0 * std::f32::consts::PI * hour / 24.0 - std::f32::consts::FRAC_PI_2;
        let p = polar(cx, cy, max_radius + 13.0 * scale, angle);
        root = root.child(
            text(label)
                .font(rune::tok::TextStyle::new(16.0 * font_scale, 400.0))
                .color(rgb(136, 136, 136))
                .absolute(p[0] - 22.0 * scale, p[1] - 9.0 * scale)
                .w(44.0 * scale)
                .center(),
        );
    }

    let now = Local::now();
    let now_angle =
        2.0 * std::f32::consts::PI * ((now.hour() as f32 + now.minute() as f32 / 60.0) / 24.0)
            - std::f32::consts::FRAC_PI_2;
    let p = polar(cx, cy, max_radius + 13.0 * scale, now_angle);
    root = root.child(
        text("Now")
            .font(rune::tok::TextStyle::new(16.0 * font_scale, 400.0))
            .color(rgb(136, 136, 136))
            .absolute(p[0] - 18.0 * scale, p[1] - 8.0 * scale),
    );

    // Date labels along the midnight quadrant. Rotation approximates the SVG textPath labels.
    for day in 0..MAX_DAYS {
        let date = domain_start + Duration::days(day);
        let radius = y_scale(date + Duration::hours(8));
        let angle = x_scale(date + Duration::hours(2)) - std::f32::consts::FRAC_PI_2;
        let p = polar(cx, cy, radius + 12.0 * scale, angle);
        root = root.child(
            text(date.with_timezone(&Local).format("%Y-%m-%d").to_string())
                .font(rune::tok::TextStyle::new(
                    16.0 * font_scale * (thick_scale(date) / thickness).max(0.5),
                    400.0,
                ))
                .color(rgb(85, 85, 85))
                .absolute(p[0] - 28.0 * scale, p[1] - 5.0 * scale)
                .rotate(angle + std::f32::consts::FRAC_PI_2),
        );
    }

    root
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
        core.hostnames().first().and_then(|host| {
            let mut matches = core
                .buckets
                .values()
                .filter(|bucket| bucket._type == "afkstatus" && bucket.hostname == *host)
                .collect::<Vec<_>>();
            matches.sort_by_key(|bucket| bucket.id.clone());
            matches.first().map(|bucket| bucket.id.clone())
        })
    };
    let Some(bucket_id) = bucket_id else {
        s.pages.timespiral.loader.cancel();
        s.pages.timespiral.events_bucket = None;
        s.pages.timespiral.events.clear();
        return;
    };
    s.pages.timespiral.events_bucket = None;
    s.pages.timespiral.events.clear();
    s.pages.timespiral.error = None;
    let start = Utc::now() - Duration::days(7);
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
    let Some(core) = (match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }) else {
        return page_card("page-timespiral", t)
            .child(page_title("Timespiral", t))
            .child(
                text("Loading...")
                    .font(type_::SECTION)
                    .color(t.text_muted)
                    .mt(20.0),
            );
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
        .child(page_title("Timespiral", t))
        .child(warning_alert("This is a work-in-progress experiment.", t).mt(8.0));

    if let Some(bucket) = bucket {
        let loaded = s.pages.timespiral.events_bucket.as_deref() == Some(bucket.id.as_str());
        let events = if loaded {
            s.pages.timespiral.events.as_slice()
        } else {
            &[]
        };
        root = root.child(
            row()
                .mt(15.0)
                .gap(4.0)
                .child(text("Bucket:").font(type_::SMALL).color(t.text_muted))
                .child(
                    text(bucket.id.clone())
                        .font(type_::SMALL)
                        .color(rgb(255, 45, 146)),
                )
                .child(text("· Events:").font(type_::SMALL).color(t.text_muted))
                .child(
                    text(events.len().to_string())
                        .font(type_::SMALL)
                        .color(t.text_muted),
                ),
        );
        if let Some(error) = &s.pages.timespiral.error {
            root = root.child(
                warning_alert(format!("Could not load timespiral events: {error}"), t).mt(8.0),
            );
        }
        if s.pages.timespiral.loader.is_pending() {
            root = root.child(
                row()
                    .center_y()
                    .gap(8.0)
                    .mt(8.0)
                    .child(text("◌").font(type_::BODY).color(t.text_muted))
                    .child(
                        text("Loading timespiral events…")
                            .font(type_::LABEL)
                            .color(t.text_muted),
                    ),
            );
        }
        // Timespiral.vue's svg is max-width:600px but otherwise left-aligned in
        // the card; it is not centered in the available content width.
        if loaded {
            let width = if s.pages.timespiral.width > 10.0 {
                s.pages.timespiral.width.min(600.0)
            } else {
                600.0
            };
            let frame = el()
                .key("timespiral-width-frame")
                .w_full()
                .child(timespiral_shape(events, width, t).mt(8.0))
                .on_layout(|s: &mut AppState, [_x, _y, width, _height]| {
                    if (s.pages.timespiral.width - width).abs() > 0.5 {
                        s.pages.timespiral.width = width;
                    }
                });
            root = root.child(frame);
        }
    } else {
        root = root.child(
            text("No AFK bucket found on this host. Install aw-watcher-afk to use the Timespiral.")
                .font(type_::BODY)
                .color(t.text_muted)
                .mt(16.0),
        );
    }
    root.on_mount(|s: &mut AppState, _tx: &mut rune::Tx| {
        refresh_timespiral(s);
    })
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
}
