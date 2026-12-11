use rune::tok::{TextStyle, radius, type_};
use rune::{Color, Cursor, Cx, El, ScrollSpec, Tx, col, el, hairline, row, spacer, text};

use crate::routes::{Route, SettingsGroup};
use crate::theme::AwTheme;
use crate::{AppState, activity_route};

fn nav_item(
    key: &'static str,
    label: &'static str,
    route: Route,
    current: &Route,
    t: AwTheme,
) -> El {
    let active = std::mem::discriminant(&route) == std::mem::discriminant(current)
        || matches!((&route, current), (Route::Buckets, Route::Bucket { .. }));
    text(label)
        .font(type_::BODY)
        .color(if active { t.primary } else { t.text })
        .key(key)
        .role("link")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(9.0)
        .py(6.0)
        .radius(radius::SM)
        .hover_fill(if active {
            t.nav_active_bg
        } else {
            t.surface_muted
        })
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.route = route.clone();
        })
}

fn brand(t: AwTheme) -> El {
    row()
        .center_y()
        .gap(7.0)
        .child(
            el().size(19.0, 19.0)
                .radius(4.0)
                .fill(t.primary)
                .center()
                .child(text("A").font(type_::LABEL).color(Color::WHITE)),
        )
        .child(text("ActivityWatch").font(type_::SECTION).color(t.text))
}

pub fn header(s: &AppState, t: AwTheme) -> El {
    let host = s
        .core_ready()
        .map(|core| core.hostname.clone())
        .unwrap_or_else(|| "unknown".into());
    row()
        .key("top-nav")
        .w_full()
        .h(46.0)
        .px(18.0)
        .center_y()
        .fill(t.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
        .child(
            row()
                .w(330.0)
                .center_y()
                .gap(2.0)
                .child(nav_item(
                    "nav-activity",
                    "▦ Activity",
                    activity_route(&host),
                    &s.route,
                    t,
                ))
                .child(nav_item(
                    "nav-timeline",
                    "☰ Timeline",
                    Route::Timeline,
                    &s.route,
                    t,
                ))
                .child(nav_item(
                    "nav-stopwatch",
                    "◷ Stopwatch",
                    Route::Stopwatch,
                    &s.route,
                    t,
                )),
        )
        .child(spacer())
        .child(brand(t))
        .child(spacer())
        .child(
            row()
                .w(330.0)
                .center_y()
                .justify_end()
                .gap(2.0)
                .child(nav_item(
                    "nav-tools",
                    "⚒ Tools ⌄",
                    Route::Trends { host: None },
                    &s.route,
                    t,
                ))
                .child(nav_item(
                    "nav-raw-data",
                    "☰ Raw Data",
                    Route::Buckets,
                    &s.route,
                    t,
                ))
                .child(nav_item(
                    "nav-settings",
                    "⚙ Settings",
                    Route::Settings {
                        group: SettingsGroup::General,
                    },
                    &s.route,
                    t,
                )),
        )
}

pub fn footer(s: &AppState, t: AwTheme) -> El {
    let (host, version) = s
        .core_ready()
        .map(|core| (core.hostname.clone(), core.server_version.clone()))
        .unwrap_or_else(|| ("unknown".into(), "unknown".into()));
    col()
        .key("footer")
        .w_full()
        .max_w(1140.0)
        .pt(16.0)
        .pb(26.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(4.0)
                .child(text("Made with").font(type_::LABEL).color(t.text_muted))
                .child(text("♥").font(type_::LABEL).color(t.danger))
                .child(
                    text(" by the ActivityWatch developers")
                        .font(type_::LABEL)
                        .color(t.text_muted),
                ),
        )
        .child(
            text(format!("Host: {host}   Version: {version}"))
                .font(type_::MONO_CAPTION)
                .color(t.text_muted),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .child(
                    row()
                        .gap(16.0)
                        .child(linkish("Twitter", t))
                        .child(linkish("GitHub", t))
                        .child(linkish("Reddit", t))
                        .child(linkish("Donate", t)),
                )
                .child(
                    row()
                        .gap(16.0)
                        .child(linkish("Report a bug", t))
                        .child(linkish("Ask for help", t))
                        .child(linkish("Vote on features", t)),
                ),
        )
}

fn linkish(label: &'static str, t: AwTheme) -> El {
    text(label)
        .font(type_::LABEL)
        .color(t.primary)
        .cursor(Cursor::Pointer)
}

pub fn shell(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let content = crate::pages::view(s, cx, t);
    col()
        .key("app-shell")
        .w_full()
        .h_full()
        .fill(t.background)
        .child(header(s, t))
        .child(
            col()
                .key("main-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .items_center()
                .child(
                    col()
                        .key("main-container")
                        .w_full()
                        .max_w(1140.0)
                        .px(15.0)
                        .pt(14.0)
                        .child(content)
                        .child(footer(s, t)),
                ),
        )
}

pub fn page_card(key: &'static str, t: AwTheme) -> El {
    col()
        .key(key)
        .w_full()
        .padding(24.0)
        .radius(6.0)
        .fill(t.surface)
        .border(1.0, t.border_light)
}

pub fn page_title(title: impl Into<String>, t: AwTheme) -> El {
    text(title.into())
        .font(TextStyle::new(24.0, 400.0).lh(30.0))
        .color(t.text)
}

pub fn section_title(title: impl Into<String>, t: AwTheme) -> El {
    text(title.into())
        .font(TextStyle::new(19.0, 500.0).lh(25.0))
        .color(t.text)
}

pub fn divider(t: AwTheme) -> El {
    hairline(t.border_light).w_full()
}
