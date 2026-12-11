use aw_models::Event;
use chrono::{Local, Timelike};
use rune::tok::type_;
use rune::{
    Color, Cursor, Cx, El, LineCap, Shape, Tx, canvas, col, el, hairline, row, spacer, text,
};

use crate::AppState;
use crate::model::{CoreData, Load, event_seconds, format_duration, sum_durations_by_key};
use crate::routes::Route;
use crate::shell::{page_card, page_title, section_title};
use crate::theme::AwTheme;
use crate::visualizations::top_usage;

#[derive(Default)]
pub struct State {
    pub tab: ActivityTab,
    pub show_more_apps: bool,
    pub show_more_titles: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ActivityTab {
    #[default]
    Summary,
    Window,
    Browser,
    Editor,
}

fn control_button(
    key: &'static str,
    label: impl Into<String>,
    selected: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(31.0)
        .px(12.0)
        .center()
        .fill(if selected {
            rgb_button_dark()
        } else {
            t.surface
        })
        .hover_fill(if selected {
            rgb_button_dark()
        } else {
            t.surface_muted
        })
        .border(1.0, t.border)
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if selected { Color::WHITE } else { t.text }),
        )
        .on_press(on_press)
}

fn rgb_button_dark() -> Color {
    Color {
        r: 0.13,
        g: 0.15,
        b: 0.18,
        a: 1.0,
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn hourly_barchart(events: &[Event], _core: &CoreData, t: AwTheme) -> El {
    const LEFT: f32 = 24.0;
    const TOP: f32 = 8.0;
    const PLOT_H: f32 = 190.0;
    const PLOT_W: f32 = 238.0;
    let mut totals = [0.0f64; 24];
    for event in events {
        let local = event.timestamp.with_timezone(&Local);
        totals[local.hour() as usize] += event_seconds(event);
    }
    let mut shape = Shape::new();
    for hour in 0..=24 {
        let x = LEFT + hour as f32 * PLOT_W / 24.0;
        shape = shape.line(
            [x, TOP],
            [x, TOP + PLOT_H],
            0.55,
            LineCap::Butt,
            t.border_light,
        );
    }
    for minutes in [0, 15, 30, 45, 60] {
        let y = TOP + PLOT_H - minutes as f32 / 60.0 * PLOT_H;
        shape = shape.line(
            [LEFT, y],
            [LEFT + PLOT_W, y],
            0.55,
            LineCap::Butt,
            t.border_light,
        );
    }
    for (hour, seconds) in totals.iter().enumerate() {
        if *seconds <= 0.0 {
            continue;
        }
        let slot = PLOT_W / 24.0;
        let x = LEFT + hour as f32 * slot + slot * 0.24;
        let h = ((*seconds / 3600.0).min(1.0) * PLOT_H as f64) as f32;
        shape = shape.fill(rect(x, TOP + PLOT_H - h, slot * 0.52, h), t.category_green);
    }
    col()
        .key("activity-timeline-barchart")
        .w(290.0)
        .gap(2.0)
        .child(canvas(shape.view_box(286.0, 220.0)).size(286.0, 220.0))
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text("0").font(type_::LABEL).color(t.text_muted))
                .child(text("6").font(type_::LABEL).color(t.text_muted))
                .child(text("12").font(type_::LABEL).color(t.text_muted))
                .child(text("18").font(type_::LABEL).color(t.text_muted))
                .child(text("24").font(type_::LABEL).color(t.text_muted)),
        )
}

fn tab_button(tab: ActivityTab, label: &'static str, current: ActivityTab, t: AwTheme) -> El {
    let selected = tab == current;
    text(label)
        .font(type_::BODY)
        .color(if selected { t.primary } else { t.text })
        .key(format!("activity-tab-{label}"))
        .role("tab")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(12.0)
        .py(8.0)
        .border_sides(
            [0.0, 0.0, 2.0, 0.0],
            if selected {
                t.primary
            } else {
                Color::TRANSPARENT
            },
        )
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.pages.activity.tab = tab;
        })
}

fn core_or_empty(s: &AppState) -> Option<&CoreData> {
    match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let (host, date) = match &s.route {
        Route::Activity { host, date, .. } => (host.clone(), date.clone()),
        _ => ("unknown".into(), None),
    };
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let date = date.unwrap_or(today);
    let Some(core) = core_or_empty(s) else {
        return page_card("page-activity", t)
            .child(page_title(format!("Activity for {date}"), t))
            .child(
                text("Loading activity data…")
                    .font(type_::BODY)
                    .color(t.text_muted)
                    .mt(14.0),
            );
    };

    let window_events = core.window_events();
    let app_usage = sum_durations_by_key(&window_events, "app");
    let title_usage = sum_durations_by_key(&window_events, "title");
    let active_seconds = window_events.iter().map(event_seconds).sum::<f64>();
    let state = &s.pages.activity;
    let now = Local::now();
    let now_ratio = (now.hour() as f32 + now.minute() as f32 / 60.0) / 24.0;
    let marker_x = 20.0 + now_ratio * 820.0;

    page_card("page-activity", t)
        .gap(0.0)
        .child(
            row()
                .w_full()
                .items_baseline()
                .gap(12.0)
                .child(page_title(format!("Activity for {date}"), t)),
        )
        .child(
            row()
                .gap(9.0)
                .mt(2.0)
                .child(text("Host:").font(type_::LABEL).color(t.text_muted))
                .child(text(host).font(type_::LABEL).color(t.text_muted))
                .child(text("Time active:").font(type_::LABEL).color(t.text_muted))
                .child(
                    text(format_duration(active_seconds))
                        .font(type_::LABEL)
                        .color(t.text_muted),
                ),
        )
        .child(
            row()
                .w_full()
                .mt(14.0)
                .center_y()
                .gap(4.0)
                .child(control_button("period-day", "day", true, t, |_s, _tx| {}))
                .child(control_button(
                    "period-week",
                    "7 days",
                    false,
                    t,
                    |_s, _tx| {},
                ))
                .child(control_button(
                    "period-month",
                    "30 days",
                    false,
                    t,
                    |_s, _tx| {},
                ))
                .child(text("⋮").font(type_::BODY).px(6.0))
                .child(control_button("period-prev", "←", false, t, |_s, _tx| {}))
                .child(control_button(
                    "period-date",
                    Local::now().format("%m/%d/%Y").to_string(),
                    false,
                    t,
                    |_s, _tx| {},
                ))
                .child(control_button("period-next", "→", false, t, |_s, _tx| {}))
                .child(spacer())
                .child(control_button(
                    "activity-filters",
                    "▾ Filters",
                    false,
                    t,
                    |_s, _tx| {},
                ))
                .child(control_button(
                    "activity-refresh",
                    "⟳ Refresh",
                    false,
                    t,
                    |s, _tx| {
                        s.force_refresh = true;
                    },
                )),
        )
        .child(
            el().w_full()
                .h(39.0)
                .mt(15.0)
                .radius(4.0)
                .border(1.0, t.border)
                .child(
                    el().w(17.0)
                        .h(31.0)
                        .absolute(marker_x, 3.0)
                        .radius(3.0)
                        .fill(rgb(255, 201, 80))
                        .border(1.0, rgb(220, 154, 35)),
                ),
        )
        .child(
            row()
                .justify_end()
                .child(text("Today").font(type_::LABEL).color(t.text))
                .w_full()
                .pr(28.0)
                .mt(-31.0),
        )
        .child(hairline(t.border).w_full().mt(12.0))
        .child(
            row()
                .w_full()
                .mt(0.0)
                .child(tab_button(ActivityTab::Summary, "Summary", state.tab, t))
                .child(tab_button(ActivityTab::Window, "Window", state.tab, t))
                .child(tab_button(ActivityTab::Browser, "Browser", state.tab, t))
                .child(tab_button(ActivityTab::Editor, "Editor", state.tab, t))
                .child(spacer())
                .child(
                    text("+ New view")
                        .font(type_::LABEL)
                        .color(t.text)
                        .cursor(Cursor::Pointer)
                        .px(10.0)
                        .py(8.0),
                ),
        )
        .child(hairline(t.border_light).w_full().mt(-1.0).mb(16.0))
        .child(
            row()
                .w_full()
                .items_start()
                .gap(22.0)
                .child(
                    col()
                        .w(330.0)
                        .gap(8.0)
                        .child(section_title("Top Applications", t))
                        .child(top_usage(
                            "top-applications",
                            &app_usage,
                            &core.settings,
                            if state.show_more_apps { 20 } else { 4 },
                            t,
                        )),
                )
                .child(
                    col()
                        .w(330.0)
                        .gap(8.0)
                        .child(section_title("Top Window Titles", t))
                        .child(top_usage(
                            "top-titles",
                            &title_usage,
                            &core.settings,
                            if state.show_more_titles { 20 } else { 4 },
                            t,
                        )),
                )
                .child(
                    col()
                        .w(285.0)
                        .gap(8.0)
                        .child(section_title("Timeline (barchart)", t))
                        .child(hourly_barchart(&window_events, core, t)),
                ),
        )
        .child(
            row()
                .w_full()
                .items_start()
                .gap(22.0)
                .mt(24.0)
                .child(
                    col()
                        .w(330.0)
                        .gap(8.0)
                        .child(section_title("Top Categories", t))
                        .child(top_usage(
                            "top-categories",
                            &category_usage(&app_usage),
                            &core.settings,
                            4,
                            t,
                        )),
                )
                .child(
                    col()
                        .w(300.0)
                        .gap(8.0)
                        .child(section_title("Category Tree", t))
                        .child(category_tree(&app_usage, core, t)),
                )
                .child(
                    col()
                        .w(285.0)
                        .gap(8.0)
                        .child(section_title("Category Sunburst", t))
                        .child(sunburst_placeholder(t)),
                ),
        )
}

fn category_usage(app_usage: &[crate::model::Usage]) -> Vec<crate::model::Usage> {
    let mut rows = Vec::new();
    let mut work = 0.0;
    let mut comms = 0.0;
    let mut media = 0.0;
    let mut other = 0.0;
    for usage in app_usage {
        match usage.key.as_str() {
            "Code" | "Terminal" => work += usage.seconds,
            "Slack" => comms += usage.seconds,
            "Spotify" => media += usage.seconds,
            _ => other += usage.seconds,
        }
    }
    for (key, seconds) in [
        ("Work > Programming > ActivityWatch", work),
        ("Uncategorized", other),
        ("Comms > IM", comms),
        ("Media", media),
    ] {
        if seconds > 0.0 {
            rows.push(crate::model::Usage {
                key: key.into(),
                seconds,
                events: 0,
            });
        }
    }
    rows.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    rows
}

fn category_tree(app_usage: &[crate::model::Usage], _core: &CoreData, t: AwTheme) -> El {
    let categories = category_usage(app_usage);
    let mut list = col().w_full().gap(5.0);
    for usage in categories.iter().take(5) {
        let root = usage
            .key
            .split('>')
            .next()
            .unwrap_or("Uncategorized")
            .trim();
        list = list.child(
            row()
                .w_full()
                .justify_between()
                .child(text(format!("⊞ {root}")).font(type_::BODY).color(t.text))
                .child(
                    text(format_duration(usage.seconds))
                        .font(type_::BODY)
                        .color(t.text),
                ),
        );
    }
    list.child(
        row()
            .gap(5.0)
            .mt(8.0)
            .child(el().size(11.0, 11.0).border(1.0, t.border))
            .child(text("Show percent").font(type_::LABEL).color(t.text)),
    )
}

fn sunburst_placeholder(t: AwTheme) -> El {
    let mut shape = Shape::new();
    let colors = [
        t.category_green,
        t.category_cyan,
        t.warning,
        t.uncategorized,
    ];
    let mut start = -90.0f32;
    for (i, color) in colors.iter().enumerate() {
        let sweep = [210.0, 55.0, 35.0, 60.0][i];
        shape = shape.fill_path(
            &ring_segment(70.0, 70.0, 52.0, 36.0, start, start + sweep),
            *color,
        );
        start += sweep;
    }
    canvas(shape.view_box(140.0, 140.0)).size(180.0, 140.0)
}

fn ring_segment(
    cx: f32,
    cy: f32,
    outer: f32,
    inner: f32,
    start_deg: f32,
    end_deg: f32,
) -> rune::Path {
    let mut path = rune::Path::new();
    let steps = 32;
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

fn rgb(r: u8, g: u8, b: u8) -> Color {
    crate::theme::rgb(r, g, b)
}
