use std::collections::HashMap;

use aw_models::Event;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Timelike, Utc};
use rune::{Color, Cursor, El, LineCap, ScrollSpec, Shape, Tx, canvas, col, el, row, text};

use crate::AppState;
use crate::model::{CoreData, data_string, event_seconds};
use crate::theme::awtype as type_;
use crate::theme::{AwTheme, rgb};

use super::viz::{button, checkbox_row, color_from_string, select_menu};
use super::{RowEvent, TimelineRow};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum CalendarGridView {
    #[default]
    Day,
    Week,
}

/// UI state for the dev-only experimental calendar. Upstream's selectedBucket
/// starts as null; the empty string preserves that no-selection state here.
pub struct CalendarState {
    pub selected_bucket: String,
    pub view: CalendarGridView,
    pub fit_to_active: bool,
    pub hidden: bool,
    pub selected_event: Option<String>,
    pub date: Option<NaiveDate>,
}

impl Default for CalendarState {
    fn default() -> Self {
        Self {
            selected_bucket: String::new(),
            view: CalendarGridView::Day,
            fit_to_active: false,
            hidden: false,
            selected_event: None,
            date: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CalendarEvent {
    pub bucket_id: String,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub color: Color,
}

/// Port of `getTitleAttr` in aw-webui's util/color.ts. This deliberately does
/// not use category titles/colors: Calendar.vue passes raw bucket events to
/// `getColorFromString(getTitleAttr(bucket, event))`.
pub fn calendar_title(bucket_type: &str, event: &Event) -> String {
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
                // JavaScript's `slice(0, 50)` counts UTF-16 code units, not
                // Unicode scalar values. Mirror that boundary for astral text.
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

/// Convert raw ActivityWatch events to FullCalendar-shaped events, including
/// the strict `duration > 10` seconds filter from Calendar.vue.
pub fn convert_bucket_events(
    bucket_id: &str,
    bucket_type: &str,
    events: &[Event],
) -> Vec<CalendarEvent> {
    events
        .iter()
        .filter(|event| event_seconds(event) > 10.0)
        .map(|event| {
            let title = calendar_title(bucket_type, event);
            CalendarEvent {
                bucket_id: bucket_id.to_string(),
                color: color_from_string(&title),
                title,
                start: event.timestamp,
                end: event.timestamp + event.duration,
            }
        })
        .collect()
}

fn local_midnight(date: NaiveDate) -> Option<DateTime<Local>> {
    let naive = date.and_hms_opt(0, 0, 0)?;
    Local.from_local_datetime(&naive).single()
}

/// Port of `calendarTimeBounds` in util/calendar.ts. The returned hour pair is
/// the exclusive hour range used for FullCalendar's slotMinTime/slotMaxTime.
pub fn calendar_time_bounds(events: &[CalendarEvent], fit_to_active: bool) -> (u32, u32) {
    const FULL_DAY: (u32, u32) = (0, 24);
    if !fit_to_active || events.is_empty() {
        return FULL_DAY;
    }

    let mut first_hour = 24u32;
    let mut last_hour = 0u32;
    for event in events {
        let start = event.start.with_timezone(&Local);
        let end = event.end.with_timezone(&Local);
        if end <= start {
            return FULL_DAY;
        }

        let Some(next_midnight) = local_midnight(start.date_naive() + Duration::days(1)) else {
            return FULL_DAY;
        };
        if end > next_midnight {
            return FULL_DAY;
        }
        let end_hour = if end == next_midnight {
            24
        } else {
            end.hour() + u32::from(end.minute() != 0 || end.second() != 0 || end.nanosecond() != 0)
        };
        first_hour = first_hour.min(start.hour());
        last_hour = last_hour.max(end_hour).max(start.hour() + 1);
    }
    (first_hour, last_hour)
}

fn format_slot_hour(hour: u32) -> String {
    format!("{hour:02}:00")
}

fn day_bounds(date: NaiveDate) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let start = local_midnight(date)?.with_timezone(&Utc);
    let end = local_midnight(date + Duration::days(1))?.with_timezone(&Utc);
    Some((start, end))
}

#[derive(Clone)]
struct Segment {
    event: CalendarEvent,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

#[derive(Clone)]
struct PositionedSegment {
    segment: Segment,
    lane: usize,
    lanes: usize,
}

fn format_event_time(ts: DateTime<Utc>) -> String {
    let local = ts.with_timezone(&Local);
    // FullCalendar timeGrid's default eventTimeFormat is hour:'numeric',
    // minute:'2-digit', meridiem:false: 16:15 renders as "4:15".
    let hour = (local.hour() + 11) % 12 + 1;
    format!("{}:{:02}", hour, local.minute())
}

fn segment_time_text(segment: &Segment) -> String {
    let event = &segment.event;
    let local = |ts: DateTime<Utc>| ts.with_timezone(&Local).date_naive();
    let whole_start_day = local(event.start);
    let whole_end_day = local(event.end - Duration::milliseconds(1));
    let segment_start_day = local(segment.start);
    let segment_end_day = local(segment.end - Duration::milliseconds(1));
    let start = if whole_start_day == segment_start_day {
        event.start
    } else {
        segment.start
    };
    let end = if whole_end_day == segment_end_day {
        event.end
    } else {
        segment.end
    };
    format!("{} - {}", format_event_time(start), format_event_time(end))
}

/// Lane placement approximating FullCalendar timeGrid's collision handling.
/// Events form maximal overlap clusters; lanes are reused inside a cluster and
/// the cluster width is divided evenly among the lanes it needs.
fn position_segments(mut segments: Vec<Segment>) -> Vec<PositionedSegment> {
    // FullCalendar's default eventOrder is start,-duration,allDay,title.
    // These are all timed events, so allDay does not participate.
    segments.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| (b.end - b.start).cmp(&(a.end - a.start)))
            .then_with(|| a.event.title.cmp(&b.event.title))
    });
    let mut output = Vec::new();
    let mut index = 0usize;
    while index < segments.len() {
        let mut cluster_end = segments[index].end;
        let mut end = index + 1;
        while end < segments.len() && segments[end].start < cluster_end {
            cluster_end = cluster_end.max(segments[end].end);
            end += 1;
        }
        let cluster = &segments[index..end];
        let mut lane_ends: Vec<DateTime<Utc>> = Vec::new();
        let mut placed = Vec::new();
        let mut lane_count = 0usize;
        for segment in cluster {
            let lane = lane_ends
                .iter()
                .position(|lane_end| *lane_end <= segment.start)
                .unwrap_or_else(|| {
                    lane_ends.push(segment.start);
                    lane_ends.len() - 1
                });
            lane_ends[lane] = segment.end;
            lane_count = lane_count.max(lane + 1);
            placed.push((segment.clone(), lane));
        }
        for (segment, lane) in placed {
            output.push(PositionedSegment {
                segment,
                lane,
                lanes: lane_count,
            });
        }
        index = end;
    }
    output
}

fn event_detail(event: &CalendarEvent) -> String {
    format!(
        "{}\n{} → {}\nBucket: {}",
        event.title,
        event
            .start
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S"),
        event.end.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S"),
        event.bucket_id
    )
}

fn visible_dates(view: CalendarGridView, date: NaiveDate) -> Vec<NaiveDate> {
    match view {
        CalendarGridView::Day => vec![date],
        CalendarGridView::Week => {
            let start = date - Duration::days(date.weekday().num_days_from_sunday() as i64);
            (0..7).map(|day| start + Duration::days(day)).collect()
        }
    }
}

fn fc_button(
    key: &'static str,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let mut button = el()
        .key(key)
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
        .h(38.8)
        .px(10.4)
        .center()
        .radius(4.0)
        .fill(rgb(44, 62, 80))
        .hover_fill(if enabled {
            rgb(30, 43, 55)
        } else {
            rgb(44, 62, 80)
        })
        .border(1.0, rgb(44, 62, 80))
        .opacity(if enabled { 1.0 } else { 0.65 })
        .child(text(label).font(type_::BODY).color(Color::WHITE));
    if enabled {
        button = button.on_press(on_press);
    }
    button
}

fn period_title(view: CalendarGridView, dates: &[NaiveDate]) -> String {
    match view {
        CalendarGridView::Day => dates
            .first()
            .map(|date| date.format("%B %-d, %Y").to_string())
            .unwrap_or_default(),
        CalendarGridView::Week => {
            if let (Some(first), Some(last)) = (dates.first(), dates.last()) {
                if first.year() == last.year() && first.month() == last.month() {
                    format!("{} – {}", first.format("%b %-d"), last.format("%-d, %Y"))
                } else if first.year() == last.year() {
                    format!("{} – {}", first.format("%b %-d"), last.format("%b %-d, %Y"))
                } else {
                    format!(
                        "{} – {}",
                        first.format("%b %-d, %Y"),
                        last.format("%b %-d, %Y")
                    )
                }
            } else {
                String::new()
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn calendar_grid(
    events: &[CalendarEvent],
    view: CalendarGridView,
    fit_to_active: bool,
    date: NaiveDate,
    width: f32,
    t: AwTheme,
) -> El {
    const HEADER_H: f32 = 27.0;
    const AXIS_W: f32 = 54.0;
    const NATURAL_HOUR_H: f32 = 48.0; // two 1.5em half-hour slots at 16px

    let width = width.max(360.0);
    let dates = visible_dates(view, date);
    let columns = dates.len().max(1) as f32;
    let (first_hour, last_hour) = calendar_time_bounds(events, fit_to_active);
    let hours = (last_hour.saturating_sub(first_hour)).max(1) as f32;
    // FullCalendar's default aspectRatio is 1.35. Its toolbar and day header
    // consume roughly 80px. Half-hour slots have a 1.5em minimum height;
    // expandRows can stretch them to fill the viewport but cannot shrink them.
    let viewport_h = (width / 1.35 - 80.0).max(180.0);
    let hour_h = (viewport_h / hours).max(NATURAL_HOUR_H);
    let grid_h = hours * hour_h;
    let content_h = grid_h + 1.0;
    let height = HEADER_H + viewport_h + 1.0;
    let grid_w = width - AXIS_W - 1.0;
    let column_w = grid_w / columns;
    let border = rgb(221, 221, 221);
    let minor = rgb(238, 238, 238);
    let now = Local::now();
    let today = now.date_naive();

    // Fixed chrome: the day header and the frame stay in place while the
    // timegrid body scrolls inside them, as in FullCalendar's scrollgrid.
    let mut chrome = Shape::new().rect([0.0, 0.0, width, height], Color::WHITE);
    chrome = chrome.rect([0.0, 0.0, width, HEADER_H], rgb(247, 247, 247));
    chrome = chrome.line([0.0, 0.0], [width, 0.0], 1.0, LineCap::Butt, border);
    chrome = chrome.line(
        [0.0, height - 1.0],
        [width, height - 1.0],
        1.0,
        LineCap::Butt,
        border,
    );
    chrome = chrome.line([0.0, 0.0], [0.0, height], 1.0, LineCap::Butt, border);
    chrome = chrome.line(
        [width - 1.0, 0.0],
        [width - 1.0, height],
        1.0,
        LineCap::Butt,
        border,
    );
    chrome = chrome.line(
        [0.0, HEADER_H],
        [width, HEADER_H],
        1.0,
        LineCap::Butt,
        border,
    );
    chrome = chrome.line(
        [AXIS_W, 0.0],
        [AXIS_W, HEADER_H],
        1.0,
        LineCap::Butt,
        border,
    );
    for column in 1..dates.len() {
        let x = AXIS_W + column as f32 * column_w;
        chrome = chrome.line([x, 0.0], [x, HEADER_H], 1.0, LineCap::Butt, border);
    }

    // Scrolling body coordinates start at slotMinTime rather than at the day header.
    let mut body_shape = Shape::new().rect([0.0, 0.0, width, content_h], Color::WHITE);
    if let Some(column) = dates.iter().position(|day| *day == today) {
        // FullCalendar marks today's timegrid column with rgba(255,220,40,.15).
        body_shape = body_shape.rect(
            [AXIS_W + column as f32 * column_w, 0.0, column_w, grid_h],
            Color {
                r: 1.0,
                g: 220.0 / 255.0,
                b: 40.0 / 255.0,
                a: 0.15,
            },
        );
    }
    body_shape = body_shape.line(
        [AXIS_W, 0.0],
        [AXIS_W, content_h],
        1.0,
        LineCap::Butt,
        border,
    );
    for column in 1..dates.len() {
        let x = AXIS_W + column as f32 * column_w;
        body_shape = body_shape.line([x, 0.0], [x, content_h], 1.0, LineCap::Butt, border);
    }
    let slot_count = (hours * 2.0).round() as u32;
    for slot in 0..=slot_count {
        let y = slot as f32 * hour_h / 2.0;
        let major = slot % 2 == 0;
        body_shape = body_shape.line(
            [0.0, y],
            [width, y],
            if major { 1.0 } else { 0.5 },
            LineCap::Butt,
            if major { border } else { minor },
        );
    }

    let now_seconds = now.hour() as f32 * 3600.0 + now.minute() as f32 * 60.0 + now.second() as f32;
    let visible_now = now_seconds >= first_hour as f32 * 3600.0
        && now_seconds <= last_hour as f32 * 3600.0
        && dates.contains(&today);
    if visible_now {
        let y = (now_seconds / 3600.0 - first_hour as f32) * hour_h;
        if let Some(column) = dates.iter().position(|day| *day == today) {
            let x = AXIS_W + column as f32 * column_w;
            body_shape = body_shape.line(
                [x, y],
                [x + column_w, y],
                1.0,
                LineCap::Butt,
                rgb(255, 0, 0),
            );
            body_shape = body_shape.fill(
                vec![[x, y - 5.0], [x + 6.0, y], [x, y + 5.0]],
                rgb(255, 0, 0),
            );
        }
    }

    let mut body = el()
        .key("timeline-calendar-grid-body")
        .size(width, content_h)
        .child(
            canvas(body_shape.view_box(width, content_h))
                .size(width, content_h)
                .absolute(0.0, 0.0),
        );

    for hour in first_hour..=last_hour {
        let y = (hour - first_hour) as f32 * hour_h;
        if hour < last_hour {
            body = body.child(
                text(format_slot_hour(hour))
                    .font(type_::SMALL)
                    .color(t.text_muted)
                    .absolute(5.0, y + hour_h / 2.0 - 7.0)
                    .w(AXIS_W - 9.0)
                    .align(rune::Align::End),
            );
        }
    }

    for (column, day) in dates.iter().enumerate() {
        let Some((day_start, day_end)) = day_bounds(*day) else {
            continue;
        };
        let segments = events
            .iter()
            .filter_map(|event| {
                let start = event.start.max(day_start);
                let end = event.end.min(day_end);
                (end > start).then(|| Segment {
                    event: event.clone(),
                    start,
                    end,
                })
            })
            .collect::<Vec<_>>();
        for positioned in position_segments(segments) {
            let segment = &positioned.segment;
            let start_seconds = (segment.start - day_start).num_milliseconds() as f32 / 1000.0;
            let end_seconds = (segment.end - day_start).num_milliseconds() as f32 / 1000.0;
            let y = (start_seconds / 3600.0 - first_hour as f32) * hour_h;
            let y2 = (end_seconds / 3600.0 - first_hour as f32) * hour_h;
            if y2 <= 0.0 || y >= grid_h {
                continue;
            }
            // LTR timegrid event containers use a 2px left margin and a 2.5%
            // right margin. Lanes divide the remaining column width.
            let usable_w = (column_w * 0.975 - 2.0).max(3.0);
            let lane_w = usable_w / positioned.lanes as f32;
            let x = AXIS_W + column as f32 * column_w + 2.0 + positioned.lane as f32 * lane_w;
            let w = (lane_w - 1.0).max(3.0);
            let clipped_y = y.max(0.0);
            let clipped_y2 = y2.min(grid_h);
            // FullCalendar applies eventMinHeight:15 and a 1px bottom margin.
            let h = (clipped_y2 - clipped_y).max(15.0) - 1.0;
            let detail = event_detail(&segment.event);
            let title = segment.event.title.clone();
            let time_text = segment_time_text(segment);
            let color = segment.event.color;
            let mut event_el = el()
                .key(format!(
                    "timeline-calendar-event-{}-{}-{}",
                    column,
                    segment.start.timestamp_millis(),
                    positioned.lane
                ))
                .role("button")
                .label(if title.is_empty() {
                    "Calendar event".into()
                } else {
                    title.clone()
                })
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .absolute(x, clipped_y)
                .size(w, h)
                .radius(3.0)
                .fill(color)
                // Calendar.vue sets only backgroundColor. FullCalendar therefore
                // keeps its default #3788d8 event border instead of deriving one.
                .border(1.0, rgb(55, 136, 216))
                .px(2.0)
                .py(1.0)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.timeline.calendar.selected_event = Some(detail.clone());
                });
            if w > 36.0 && h > 13.0 {
                let content = if h >= 30.0 {
                    format!("{time_text}\n{title}")
                } else {
                    format!("{time_text} - {title}")
                };
                event_el = event_el.child(
                    text(content)
                        .font(type_::SMALL)
                        .color(Color::WHITE)
                        .truncate(),
                );
            }
            body = body.child(event_el);
        }
    }

    let view_key = match view {
        CalendarGridView::Day => "day",
        CalendarGridView::Week => "week",
    };
    let scroll_key = format!("timeline-calendar-scroll-{view_key}-{date}-{first_hour}-{last_hour}");
    let scroll_offset =
        ((6.0 - first_hour as f32).max(0.0) * hour_h).min((content_h - viewport_h).max(0.0));
    let scroll_key_for_mount = scroll_key.clone();
    let viewport = el()
        .key(scroll_key)
        .absolute(0.0, HEADER_H)
        .size(width, viewport_h)
        .scroll(ScrollSpec::default())
        .child(body)
        .on_mount(move |_s: &mut AppState, tx: &mut Tx| {
            tx.scroll_to_y(scroll_key_for_mount.clone(), scroll_offset);
        });

    let mut overlay = el()
        .key("timeline-calendar-grid")
        .size(width, height)
        .label("Calendar time grid")
        .child(
            canvas(chrome.view_box(width, height))
                .size(width, height)
                .absolute(0.0, 0.0),
        )
        .child(viewport);

    for (column, day) in dates.iter().enumerate() {
        let label = match view {
            CalendarGridView::Day => day.format("%A").to_string(),
            CalendarGridView::Week => day.format("%a %-m/%-d").to_string(),
        };
        overlay = overlay.child(
            text(label)
                .font(type_::LABEL)
                .color(t.text)
                .absolute(AXIS_W + column as f32 * column_w, 6.0)
                .w(column_w)
                .align(rune::Align::Center),
        );
    }
    overlay
}

/// Render the dev-only calendar experiment and its controls. `rows` supplies
/// the same already-filtered bucket events that upstream Timeline passes to
/// `<aw-calendar>`; bucket metadata still comes from `core` so empty buckets
/// remain selectable as they are upstream.
pub(super) fn calendar_view(
    core: &CoreData,
    rows: &[TimelineRow],
    hosts: &[String],
    clients: &[String],
    state: &super::State,
    width: f32,
    t: AwTheme,
    locale: &str,
) -> El {
    let cal = &state.calendar;
    if cal.hidden {
        return col().key("timeline-calendar-hidden").h(0.0);
    }

    let host_filter = if state.host_index > 0 {
        hosts.get(state.host_index - 1).cloned()
    } else {
        None
    };
    let client_filter = if state.client_index > 0 {
        clients.get(state.client_index - 1).cloned()
    } else {
        None
    };
    let row_by_bucket = rows
        .iter()
        .filter(|row| row.bucket_type != "categorized")
        .map(|row| (row.id.as_str(), row))
        .collect::<HashMap<_, _>>();
    let mut bucket_ids = core.buckets.keys().cloned().collect::<Vec<_>>();
    bucket_ids.sort();
    let buckets = bucket_ids
        .into_iter()
        .filter_map(|bucket_id| {
            let bucket = core.buckets.get(&bucket_id)?;
            if host_filter
                .as_ref()
                .is_some_and(|host| bucket.hostname != *host)
                || client_filter
                    .as_ref()
                    .is_some_and(|client| bucket.client != *client)
                || (state.filter_afk && bucket._type == "afkstatus")
            {
                return None;
            }
            Some((bucket_id, bucket._type.clone()))
        })
        .collect::<Vec<_>>();

    // Upstream's select has no null placeholder option: v-model starts null,
    // so the control is blank until a real bucket is picked and cannot be
    // cleared back to null afterwards.
    let options = buckets
        .iter()
        .map(|(id, _)| (id.clone(), id.clone()))
        .collect::<Vec<_>>();
    let selected_id = cal.selected_bucket.clone();
    let selected_label = buckets
        .iter()
        .find(|(id, _)| *id == cal.selected_bucket)
        .map(|(id, _)| id.clone())
        .unwrap_or_default();

    let selected_type = buckets
        .iter()
        .find(|(id, _)| *id == cal.selected_bucket)
        .map(|(_, kind)| kind.clone());
    let raw_events = row_by_bucket
        .get(cal.selected_bucket.as_str())
        .map(|row| {
            row.events
                .iter()
                .map(|row_event: &RowEvent| row_event.event.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let events = selected_type
        .as_deref()
        .map(|bucket_type| convert_bucket_events(&cal.selected_bucket, bucket_type, &raw_events))
        .unwrap_or_default();

    let selected_date = cal.date.unwrap_or_else(|| Local::now().date_naive());
    let dates = visible_dates(cal.view, selected_date);
    let title = period_title(cal.view, &dates);

    let mut controls = col().w_full().px(12.0).gap(7.0);
    controls = controls.child(
        col()
            .w_full()
            .gap(3.0)
            .child(
                text(crate::i18n::tr(locale, "ui.calendar.bucket"))
                    .font(type_::LABEL)
                    .color(t.text),
            )
            .child(select_menu(
                "timeline-calendar-bucket",
                selected_label,
                320.0,
                options,
                selected_id,
                t,
                |s, picked, _tx| {
                    if let Some(id) = picked {
                        s.pages.timeline.calendar.selected_bucket = id.to_string();
                    }
                    s.pages.timeline.calendar.selected_event = None;
                },
            )),
    );
    controls = controls.child(
        col()
            .w_full()
            .gap(3.0)
            .child(
                text(crate::i18n::tr(locale, "ui.calendar.show"))
                    .font(type_::LABEL)
                    .color(t.text),
            )
            .child(select_menu(
                "timeline-calendar-view",
                match cal.view {
                    CalendarGridView::Day => crate::i18n::tr(locale, "ui.calendar.day"),
                    CalendarGridView::Week => crate::i18n::tr(locale, "ui.calendar.week"),
                },
                150.0,
                vec![
                    (
                        "day".to_string(),
                        crate::i18n::tr(locale, "ui.calendar.day").to_string(),
                    ),
                    (
                        "week".to_string(),
                        crate::i18n::tr(locale, "ui.calendar.week").to_string(),
                    ),
                ],
                match cal.view {
                    CalendarGridView::Day => "day",
                    CalendarGridView::Week => "week",
                },
                t,
                |s, picked, _tx| {
                    s.pages.timeline.calendar.view = match picked {
                        Some("week") => CalendarGridView::Week,
                        _ => CalendarGridView::Day,
                    };
                },
            )),
    );
    controls = controls.child(checkbox_row(
        "timeline-calendar-fit-active",
        crate::i18n::tr(locale, "ui.calendar.fitActive"),
        cal.fit_to_active,
        t,
        |s, _| {
            s.pages.timeline.calendar.fit_to_active = !s.pages.timeline.calendar.fit_to_active;
        },
    ));

    let nav = row()
        .w_full()
        .center_y()
        .px(8.0)
        .mt(8.0)
        .mb(24.0)
        .gap(4.0)
        .child(
            text(title)
                .font(rune::tok::TextStyle::new(28.0, 400.0).lh(34.0))
                .color(t.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(fc_button(
            "timeline-calendar-today",
            "today",
            !dates.contains(&Local::now().date_naive()),
            |s, _| {
                s.pages.timeline.calendar.date = None;
            },
        ))
        .child(fc_button(
            "timeline-calendar-prev",
            "‹",
            true,
            move |s, _| {
                let cal = &mut s.pages.timeline.calendar;
                let current = cal.date.unwrap_or_else(|| Local::now().date_naive());
                let days = if cal.view == CalendarGridView::Week {
                    7
                } else {
                    1
                };
                cal.date = Some(current - Duration::days(days));
            },
        ))
        .child(fc_button(
            "timeline-calendar-next",
            "›",
            true,
            move |s, _| {
                let cal = &mut s.pages.timeline.calendar;
                let current = cal.date.unwrap_or_else(|| Local::now().date_naive());
                let days = if cal.view == CalendarGridView::Week {
                    7
                } else {
                    1
                };
                cal.date = Some(current + Duration::days(days));
            },
        ));

    let mut body = col()
        .key("timeline-dev-calendar")
        .w_full()
        .pt(0.0)
        .pb(8.0)
        .radius(5.0)
        .border(1.0, rgb(170, 170, 170));
    body = body.child(
        row()
            .w_full()
            .center_y()
            .px(12.0)
            .py(8.0)
            .fill(rgb(255, 243, 205))
            .border_sides([0.0, 0.0, 1.0, 0.0], rgb(255, 238, 186))
            .child(
                text(format!(
                    "{} ({}).",
                    crate::i18n::tr(locale, "ui.devOnly.notProduction"),
                    crate::i18n::tr(locale, "ui.devOnly.timelineExperiment")
                ))
                .font(type_::BODY)
                .color(rgb(133, 100, 4))
                .grow(1.0)
                .shrink()
                .min_w(0.0),
            )
            .child(button(
                "timeline-calendar-hide-devonly",
                crate::i18n::tr(locale, "ui.devOnly.hide"),
                false,
                t,
                |s, _| {
                    s.pages.timeline.calendar.hidden = true;
                },
            )),
    );
    body = body.child(controls.mt(8.0));
    body = body.child(nav);
    body = body.child(el().w_full().px(8.0).child(calendar_grid(
        &events,
        cal.view,
        cal.fit_to_active,
        selected_date,
        width - 16.0,
        t,
    )));
    if events.is_empty() && !cal.selected_bucket.is_empty() {
        body = body.child(
            text("No events longer than 10 seconds in this bucket and query range.")
                .font(type_::SMALL.italic())
                .color(t.text_muted)
                .px(12.0)
                .mt(5.0),
        );
    }
    if let Some(selected) = &cal.selected_event {
        body = body.child(
            el().w_full()
                .mx(12.0)
                .mt(6.0)
                .padding(8.0)
                .radius(4.0)
                .fill(t.surface)
                .border(1.0, t.border_light)
                .child(
                    text(selected.clone())
                        .font(type_::MONO_CAPTION)
                        .color(t.text),
                ),
        );
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event_at(start: DateTime<Utc>, seconds: i64, data: serde_json::Value) -> Event {
        Event::new(
            start,
            Duration::seconds(seconds),
            data.as_object().unwrap().clone(),
        )
    }

    fn local_utc(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
        Local
            .from_local_datetime(&date.and_hms_opt(hour, minute, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn conversion_filters_ten_seconds_and_uses_raw_title_and_hash_color() {
        let start = DateTime::from_timestamp(1_704_000_000, 0).unwrap();
        let events = vec![
            event_at(start, 10, serde_json::json!({"app": "short-app"})),
            event_at(
                start + Duration::seconds(10),
                11,
                serde_json::json!({"app": "Firefox"}),
            ),
        ];
        let converted = convert_bucket_events("bucket", "currentwindow", &events);
        assert_eq!(converted.len(), 1);
        assert_eq!(converted[0].title, "Firefox");
        assert_eq!(converted[0].start, start + Duration::seconds(10));
        assert_eq!(converted[0].end, start + Duration::seconds(21));
        assert_eq!(converted[0].color, rgb(255, 153, 68));
    }

    #[test]
    fn conversion_uses_web_host_and_hash_colors() {
        let start = DateTime::from_timestamp(1_704_000_000, 0).unwrap();
        let web = event_at(
            start,
            20,
            serde_json::json!({"url": "https://www.google.com/search?q=test"}),
        );
        let converted = convert_bucket_events("bucket", "web.tab.current", &[web]);
        assert_eq!(converted[0].title, "google.com");
        assert_eq!(converted[0].color, rgb(0, 170, 255));

        let window = event_at(start, 20, serde_json::json!({"app": "UnknownApp"}));
        let converted = convert_bucket_events("bucket", "currentwindow", &[window]);
        assert_eq!(converted[0].color, rgb(165, 214, 167));
    }

    #[test]
    fn conversion_uses_single_scalar_fallback_truncated_to_fifty_chars() {
        let start = DateTime::from_timestamp(1_704_000_000, 0).unwrap();
        let event = event_at(
            start,
            20,
            serde_json::json!({"only": "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz"}),
        );
        let converted = convert_bucket_events("bucket", "unknown.type", &[event]);
        assert_eq!(converted[0].title.chars().count(), 50);
    }

    #[test]
    fn time_bounds_fit_active_rounds_end_up_to_next_hour() {
        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let start = local_utc(date, 8, 30);
        let end = local_utc(date, 10, 1);
        let events = vec![CalendarEvent {
            bucket_id: "bucket".into(),
            title: "app".into(),
            start,
            end,
            color: Color::WHITE,
        }];
        assert_eq!(calendar_time_bounds(&events, true), (8, 11));
        assert_eq!(calendar_time_bounds(&events, false), (0, 24));
    }

    #[test]
    fn time_bounds_events_crossing_midnight_force_full_day() {
        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let start = local_utc(date, 22, 0);
        let end = local_utc(date + Duration::days(1), 1, 0);
        let events = vec![CalendarEvent {
            bucket_id: "bucket".into(),
            title: "app".into(),
            start,
            end,
            color: Color::WHITE,
        }];
        assert_eq!(calendar_time_bounds(&events, true), (0, 24));
    }

    #[test]
    fn time_bounds_milliseconds_round_to_next_hour_and_dates_combine_clock_extents() {
        let date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        let millisecond_end = CalendarEvent {
            bucket_id: "bucket".into(),
            title: "app".into(),
            start: local_utc(date, 10, 15),
            end: local_utc(date, 11, 0) + Duration::milliseconds(1),
            color: Color::WHITE,
        };
        assert_eq!(calendar_time_bounds(&[millisecond_end], true), (10, 12));

        let next_day = date + Duration::days(1);
        let events = vec![
            CalendarEvent {
                bucket_id: "bucket".into(),
                title: "late".into(),
                start: local_utc(date, 16, 0),
                end: local_utc(date, 18, 0),
                color: Color::WHITE,
            },
            CalendarEvent {
                bucket_id: "bucket".into(),
                title: "early".into(),
                start: local_utc(next_day, 8, 15),
                end: local_utc(next_day, 9, 0),
                color: Color::WHITE,
            },
        ];
        assert_eq!(calendar_time_bounds(&events, true), (8, 18));
    }

    #[test]
    fn time_bounds_exact_midnight_end_is_valid_twenty_four() {
        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let start = local_utc(date, 20, 0);
        let end = local_utc(date + Duration::days(1), 0, 0);
        let events = vec![CalendarEvent {
            bucket_id: "bucket".into(),
            title: "app".into(),
            start,
            end,
            color: Color::WHITE,
        }];
        assert_eq!(calendar_time_bounds(&events, true), (20, 24));
    }
}
