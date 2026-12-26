use rune::{Cx, El, Icon, ScrollSpec, Tx, col, el, hairline, icon, row, text};
use rune_kit::{Kit, Menu, MenuItem, Placement};

use crate::routes::{Route, SettingsGroup};
use crate::theme::AwTheme;
use crate::theme::awtype as type_;
use crate::ui;
use crate::ui::icons;
use crate::{AppState, activity_route};

pub const SIDEBAR_WIDTH: f32 = 212.0;
pub const NARROW_BREAKPOINT: f32 = 960.0;
const MOBILE_BAR_HEIGHT: f32 = 52.0;

fn shell_locale(s: &AppState) -> String {
    let configured = crate::pages::settings::categories::effective_str(s, "locale", "");
    crate::resolve_locale(&configured, crate::i18n::detect_system_locale())
}

fn localized_shell_label(locale: &str, key: &'static str) -> &'static str {
    crate::i18n::tr(locale, key)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActivityNavView {
    name: String,
    host: String,
    android: bool,
}

/// Sidebar device entries from upstream `Header.vue`: any bucket establishes
/// its host, Android wins when a currentwindow bucket id contains `android`,
/// and non-Android `unknown` is hidden. BTree ordering keeps the native menu
/// stable even though the server map itself is unordered.
fn activity_nav_views(
    buckets: &std::collections::HashMap<String, aw_models::Bucket>,
) -> Vec<ActivityNavView> {
    let mut types_by_host = std::collections::BTreeMap::<String, (bool, bool)>::new();
    for bucket in buckets.values() {
        let entry = types_by_host.entry(bucket.hostname.clone()).or_default();
        if bucket._type == "afkstatus" {
            entry.0 = true;
        }
        if bucket._type == "currentwindow" {
            entry.1 = true;
        }
    }
    types_by_host
        .into_iter()
        .filter_map(|(host, (_afk, window))| {
            let android = window
                && buckets.values().any(|bucket| {
                    bucket.hostname == host
                        && bucket._type == "currentwindow"
                        && bucket.id.contains("android")
                });
            if android {
                Some(ActivityNavView {
                    name: format!("{host} (Android)"),
                    host,
                    android: true,
                })
            } else if host != "unknown" {
                Some(ActivityNavView {
                    name: host.clone(),
                    host,
                    android: false,
                })
            } else {
                None
            }
        })
        .collect()
}

fn dev_tools_visible(devmode: bool) -> Vec<&'static str> {
    if devmode {
        vec![
            "nav.aiSummary",
            "nav.trends",
            "nav.report",
            "nav.alerts",
            "nav.timespiral",
            "nav.graph",
        ]
    } else {
        Vec::new()
    }
}

fn route_active(route: &Route, current: &Route) -> bool {
    match (route, current) {
        (Route::Home, Route::Home) => true,
        (Route::Activity { .. }, Route::Activity { .. }) => true,
        (Route::Timeline, Route::Timeline) => true,
        (Route::Stopwatch, Route::Stopwatch) => true,
        (Route::Search, Route::Search) => true,
        (Route::Trends { .. }, Route::Trends { .. }) => true,
        (Route::Report, Route::Report) => true,
        (Route::AISummary, Route::AISummary) => true,
        (Route::Alerts, Route::Alerts) => true,
        (Route::Timespiral, Route::Timespiral) => true,
        (Route::Graph, Route::Graph) => true,
        (Route::WorkReport, Route::WorkReport) => true,
        (Route::Billing, Route::Billing) => true,
        (Route::Buckets, Route::Buckets | Route::Bucket { .. }) => true,
        (Route::CategoryBuilder, Route::CategoryBuilder) => true,
        (Route::Query { .. }, Route::Query { .. }) => true,
        (Route::Settings { .. }, Route::Settings { .. }) => true,
        _ => false,
    }
}

fn nav_row(
    key: &'static str,
    glyph: &'static Icon,
    label: impl Into<String>,
    route: Route,
    current: &Route,
    t: AwTheme,
) -> El {
    let label = label.into();
    let active = route_active(&route, current);
    ui::pressable(key, label.clone())
        .w_full()
        .min_h(30.0)
        .px(8.0)
        .py(5.0)
        .center_y()
        .gap(9.0)
        .radius(ui::RADIUS_CONTROL)
        .fill(if active {
            t.primary
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(if active {
            t.primary.alpha(0.9)
        } else {
            t.recess
        })
        .press_fill(if active {
            t.primary.alpha(0.82)
        } else {
            t.recess
        })
        .focus_ring(2.0, 2.0, t.primary)
        .child(icon(glyph, 16.0).color(if active { t.on_selection } else { t.text_muted }))
        .child(
            text(label)
                .font(type_::nav())
                .color(if active { t.on_selection } else { t.text_muted })
                .grow(1.0),
        )
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.set_route(route.clone());
        })
}

fn group_label(label: &'static str, t: AwTheme) -> El {
    text(label)
        .font(rune::tok::TextStyle::new(11.5, 500.0).lh(15.0))
        .color(t.quiet)
        .px(8.0)
        .pb(4.0)
}

fn nav_group(title: &'static str, children: Vec<El>, t: AwTheme) -> El {
    let mut group = col().w_full().gap(1.0).child(group_label(title, t));
    for child in children {
        group = group.child(child);
    }
    group
}

fn menu_route(label: impl Into<String>, route: Route) -> MenuItem {
    MenuItem::new(label).on_select(move |s: &mut AppState| {
        s.set_route(route.clone());
        s.open_nav_menu = None;
        s.nav_drawer_open = false;
    })
}

fn activity_menu(s: &AppState, locale: &str, t: AwTheme, k: &Kit, layer: &mut Vec<El>) -> El {
    const KEY: &str = "nav-activity-menu";
    let label = localized_shell_label(locale, "nav.activity").to_string();
    let views = s
        .core_ready()
        .map(|core| activity_nav_views(&core.buckets))
        .unwrap_or_default();
    if views.len() == 1 {
        return nav_row(
            "nav-activity",
            &icons::ACTIVITY,
            label,
            activity_route(&views[0].host),
            &s.route,
            t,
        );
    }

    let open = s.open_nav_menu.as_deref() == Some(KEY);
    let active = matches!(s.route, Route::Activity { .. });
    let trigger = ui::pressable(KEY, label.clone())
        .w_full()
        .min_h(30.0)
        .px(8.0)
        .py(5.0)
        .center_y()
        .gap(9.0)
        .radius(ui::RADIUS_CONTROL)
        .fill(if active {
            t.primary
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(if active {
            t.primary.alpha(0.9)
        } else {
            t.recess
        })
        .focus_ring(2.0, 2.0, t.primary)
        .child(icon(&icons::ACTIVITY, 16.0).color(if active {
            t.on_selection
        } else {
            t.text_muted
        }))
        .child(
            text(label.clone())
                .font(type_::nav())
                .color(if active { t.on_selection } else { t.text_muted })
                .grow(1.0),
        )
        .child(icon(&icons::CHEVRON_DOWN, 12.0).color(if active {
            t.on_selection
        } else {
            t.quiet
        }))
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.open_nav_menu = if open { None } else { Some(KEY.to_string()) };
        });

    let mut menu = Menu::new(KEY)
        .trigger(trigger)
        .min_width(220.0)
        .placement(Placement::RightStart);
    if views.is_empty() {
        let key = if s.core_ready().is_some() {
            "nav.noActivityReports"
        } else {
            "nav.loading"
        };
        menu = menu.item(MenuItem::new(localized_shell_label(locale, key)));
    } else {
        for view in &views {
            menu = menu.item(menu_route(view.name.clone(), activity_route(&view.host)));
        }
        if views.len() > 1 {
            menu = menu
                .separator_keyed("nav-activity-all-separator")
                .item(menu_route(
                    localized_shell_label(locale, "activity.allDevices"),
                    activity_route(crate::model::ALL_DEVICES),
                ));
        }
    }
    menu.open(open)
        .on_close(|s: &mut AppState| {
            s.open_nav_menu = None;
        })
        .build(k, layer)
}

fn sidebar_groups(
    s: &AppState,
    locale: &str,
    t: AwTheme,
    k: &Kit,
    layer: &mut Vec<El>,
    drawer: bool,
) -> Vec<El> {
    let devmode = crate::pages::settings::categories::effective_bool(s, "devmode", false);
    let gated = dev_tools_visible(devmode);
    let item_key = |base: &'static str, drawer_key: &'static str| {
        if drawer { drawer_key } else { base }
    };
    let route = &s.route;

    let track = vec![
        nav_row(
            item_key("nav-overview", "nav-drawer-overview"),
            &icons::OVERVIEW,
            "Overview",
            Route::Home,
            route,
            t,
        ),
        activity_menu(s, locale, t, k, layer),
        nav_row(
            item_key("nav-timeline", "nav-drawer-timeline"),
            &icons::TIMELINE,
            localized_shell_label(locale, "nav.timeline"),
            Route::Timeline,
            route,
            t,
        ),
        nav_row(
            item_key("nav-stopwatch", "nav-drawer-stopwatch"),
            &icons::STOPWATCH,
            localized_shell_label(locale, "nav.stopwatch"),
            Route::Stopwatch,
            route,
            t,
        ),
    ];

    let mut analyze = vec![nav_row(
        item_key("nav-search", "nav-drawer-search"),
        &icons::SEARCH,
        localized_shell_label(locale, "nav.search"),
        Route::Search,
        route,
        t,
    )];
    if gated.contains(&"nav.trends") {
        analyze.push(nav_row(
            item_key("nav-trends", "nav-drawer-trends"),
            &icons::TRENDS,
            localized_shell_label(locale, "nav.trends"),
            Route::Trends { host: None },
            route,
            t,
        ));
    }
    if gated.contains(&"nav.report") {
        analyze.push(nav_row(
            item_key("nav-report", "nav-drawer-report"),
            &icons::REPORT,
            localized_shell_label(locale, "nav.report"),
            Route::Report,
            route,
            t,
        ));
    }
    if gated.contains(&"nav.aiSummary") {
        analyze.push(nav_row(
            item_key("nav-ai-summary", "nav-drawer-ai-summary"),
            &icons::AI,
            localized_shell_label(locale, "nav.aiSummary"),
            Route::AISummary,
            route,
            t,
        ));
    }
    if gated.contains(&"nav.alerts") {
        analyze.push(nav_row(
            item_key("nav-alerts", "nav-drawer-alerts"),
            &icons::ALERTS,
            localized_shell_label(locale, "nav.alerts"),
            Route::Alerts,
            route,
            t,
        ));
    }
    if gated.contains(&"nav.timespiral") {
        analyze.push(nav_row(
            item_key("nav-timespiral", "nav-drawer-timespiral"),
            &icons::TIMESPIRAL,
            localized_shell_label(locale, "nav.timespiral"),
            Route::Timespiral,
            route,
            t,
        ));
    }
    if gated.contains(&"nav.graph") {
        analyze.push(nav_row(
            item_key("nav-graph", "nav-drawer-graph"),
            &icons::GRAPH,
            localized_shell_label(locale, "nav.graph"),
            Route::Graph,
            route,
            t,
        ));
    }

    let work = vec![
        nav_row(
            item_key("nav-work-report", "nav-drawer-work-report"),
            &icons::WORK,
            localized_shell_label(locale, "nav.workReport"),
            Route::WorkReport,
            route,
            t,
        ),
        nav_row(
            item_key("nav-billing", "nav-drawer-billing"),
            &icons::BILLING,
            localized_shell_label(locale, "ui.header.billableHours"),
            Route::Billing,
            route,
            t,
        ),
    ];

    let data = vec![
        nav_row(
            item_key("nav-raw-data", "nav-drawer-raw-data"),
            &icons::DATABASE,
            localized_shell_label(locale, "nav.rawData"),
            Route::Buckets,
            route,
            t,
        ),
        nav_row(
            item_key("nav-category-builder", "nav-drawer-category-builder"),
            &icons::TAG,
            localized_shell_label(locale, "nav.categoryBuilder"),
            Route::CategoryBuilder,
            route,
            t,
        ),
        nav_row(
            item_key("nav-query", "nav-drawer-query"),
            &icons::QUERY,
            localized_shell_label(locale, "nav.query"),
            Route::Query { query: None },
            route,
            t,
        ),
    ];

    vec![
        nav_group("Track", track, t),
        nav_group("Analyze", analyze, t),
        nav_group("Work", work, t),
        nav_group("Data", data, t),
    ]
}

fn brand_button(t: AwTheme) -> El {
    ui::pressable("brand-home", "Acta home")
        .center_y()
        .gap(9.0)
        .px(18.0)
        .pt(16.0)
        .pb(10.0)
        .focus_ring(2.0, -2.0, t.primary)
        .child(ui::acta_mark(t, 24.0))
        .child(text("Acta").font(type_::brand()).color(t.brand_text))
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            // Brand navigation re-reads the cached landing preference.
            s.set_route(crate::cached_landing_route());
        })
}

fn status_lines(s: &AppState, locale: &str, t: AwTheme) -> Vec<El> {
    match &s.core {
        crate::model::Load::Ready(core) => vec![
            row()
                .w_full()
                .items_start()
                .gap(7.0)
                .child(el().size(7.0, 7.0).radius(4.0).fill(t.success).mt(4.0))
                .child(
                    text(localized_shell_label(locale, "shell.connected"))
                        .font(type_::label())
                        .color(t.text_muted)
                        .wrap()
                        .grow(1.0),
                ),
            text(format!(
                "{} {}",
                localized_shell_label(locale, "footer.version"),
                core.server_version
            ))
            .font(type_::micro())
            .color(t.quiet)
            .pl(14.0)
            .wrap(),
        ],
        crate::model::Load::Loading => vec![
            row()
                .w_full()
                .items_start()
                .gap(6.0)
                .child(el().size(7.0, 7.0).radius(4.0).fill(t.quiet).mt(4.0))
                .child(
                    text(localized_shell_label(locale, "nav.loading"))
                        .font(type_::label())
                        .color(t.text_muted),
                ),
        ],
        crate::model::Load::Error(error) => vec![
            row()
                .w_full()
                .items_start()
                .gap(6.0)
                .child(el().size(7.0, 7.0).radius(4.0).fill(t.danger).mt(4.0))
                .child(
                    text(format!("Error: {error}"))
                        .font(type_::label())
                        .color(t.danger)
                        .wrap()
                        .grow(1.0),
                ),
        ],
    }
}

fn sidebar_foot(s: &AppState, locale: &str, t: AwTheme) -> El {
    let mut foot = col()
        .w_full()
        .gap(3.0)
        .pt(10.0)
        .px(18.0)
        .pb(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border);
    for line in status_lines(s, locale, t) {
        foot = foot.child(line);
    }
    foot
}

fn scope_text(s: &AppState, locale: &str) -> String {
    let host = s
        .core_ready()
        .map(|core| core.hostname.clone())
        .unwrap_or_else(|| "—".into());
    format!("{} · {host}", localized_shell_label(locale, "shell.server"))
}

fn scope_line(s: &AppState, locale: &str, t: AwTheme) -> El {
    row()
        .w_full()
        .center_y()
        .gap(6.0)
        .px(18.0)
        .pb(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(icon(&icons::HOST, 13.0).color(t.quiet))
        .child(
            text(scope_text(s, locale))
                .font(type_::label())
                .color(t.quiet),
        )
}

fn sidebar_nav(
    s: &AppState,
    locale: &str,
    t: AwTheme,
    k: &Kit,
    layer: &mut Vec<El>,
    drawer: bool,
) -> El {
    let mut nav = col()
        .key(if drawer {
            "nav-drawer-items"
        } else {
            "sidebar-nav"
        })
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(15.0)
        .px(10.0)
        .pt(13.0)
        .pb(8.0)
        .scroll(ScrollSpec::default());
    for group in sidebar_groups(s, locale, t, k, layer, drawer) {
        nav = nav.child(group);
    }
    nav = nav.child(
        col()
            .w_full()
            .pt(8.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
            .child(nav_row(
                if drawer {
                    "nav-drawer-settings"
                } else {
                    "nav-settings"
                },
                &icons::SETTINGS,
                localized_shell_label(locale, "nav.settings"),
                Route::Settings {
                    group: SettingsGroup::General,
                    builder_open: false,
                },
                &s.route,
                t,
            )),
    );
    nav
}

fn desktop_sidebar(s: &AppState, locale: &str, t: AwTheme, k: &Kit, layer: &mut Vec<El>) -> El {
    col()
        .key("sidebar")
        .w(SIDEBAR_WIDTH)
        .h_full()
        .fill(t.surface_muted)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .child(brand_button(t))
        .child(scope_line(s, locale, t))
        .child(sidebar_nav(s, locale, t, k, layer, false))
        .child(sidebar_foot(s, locale, t))
}

fn mobile_nav_toggle(t: AwTheme) -> El {
    icon_button_styled(
        t,
        "nav-drawer-toggle",
        &icons::MENU,
        "Toggle navigation",
        |s, _| {
            s.nav_drawer_open = !s.nav_drawer_open;
            s.open_nav_menu = None;
        },
    )
}

fn icon_button_styled(
    t: AwTheme,
    key: &'static str,
    glyph: &'static Icon,
    label: &'static str,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    ui::pressable(key, label)
        .size(36.0, 36.0)
        .center()
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, t.border)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(icon(glyph, 17.0).color(t.text_muted))
        .on_press(on_press)
}

fn mobile_top_bar(s: &AppState, locale: &str, t: AwTheme) -> El {
    row()
        .key("top-nav")
        .w_full()
        .h(MOBILE_BAR_HEIGHT)
        .px(14.0)
        .center_y()
        .gap(10.0)
        .fill(t.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(brand_button(t).px(0.0).pt(0.0).pb(0.0))
        .child(el().w(1.0).h(16.0).fill(t.border))
        .child(
            text(scope_text(s, locale))
                .font(type_::label())
                .color(t.quiet)
                .grow(1.0),
        )
        .child(mobile_nav_toggle(t))
        .on_layout(|s: &mut AppState, [_x, _y, width, _height]| {
            if width >= NARROW_BREAKPOINT {
                s.nav_drawer_open = false;
            }
        })
}

fn nav_drawer_width(window_width: f32) -> f32 {
    (window_width * 0.85).min(320.0)
}

fn nav_drawer_overlay(
    s: &AppState,
    locale: &str,
    t: AwTheme,
    k: &Kit,
    window_width: f32,
    menu_layer: &mut Vec<El>,
) -> Option<El> {
    if !s.nav_drawer_open {
        return None;
    }
    let width = nav_drawer_width(window_width);
    let title = localized_shell_label(locale, "app.name");
    let mut panel = col()
        .key("nav-drawer")
        .role("dialog")
        .label(title)
        .modal(true, |s: &mut AppState| {
            s.nav_drawer_open = false;
            s.open_nav_menu = None;
        })
        .w(width)
        .h_full()
        .fill(t.surface_muted)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border);
    panel = panel.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(brand_button(t))
            .child(
                icon_button_styled(
                    t,
                    "nav-drawer-close",
                    &icons::CLOSE,
                    "Close navigation",
                    |s, _| {
                        s.nav_drawer_open = false;
                        s.open_nav_menu = None;
                    },
                )
                .mr(12.0),
            ),
    );
    panel = panel.child(scope_line(s, locale, t));
    panel = panel.child(sidebar_nav(s, locale, t, k, menu_layer, true));
    panel = panel.child(sidebar_foot(s, locale, t));

    Some(
        ui::drawer_scrim_motion(
            row()
                .key("nav-drawer-backdrop")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .w_full()
                .h_full()
                .fill(t.scrim)
                .child(ui::drawer_motion(panel)),
        )
        // Keep presses inside the panel from falling through to the backdrop.
        .on_press(|_s: &mut AppState, _tx: &mut Tx| {}),
    )
}

fn nav_kit(t: AwTheme) -> Kit {
    crate::theme::control_kit_for_theme(t, type_::root_text_scale())
}

fn push_modal_overlays(s: &AppState, t: AwTheme, overlays: &mut Vec<El>) {
    if matches!(
        s.route,
        Route::Settings {
            group: SettingsGroup::Categorization,
            ..
        }
    ) {
        if let Some(modal) = crate::pages::settings::categories::settings_category_modal(s, t) {
            overlays.push(modal);
        }
        if let Some(modal) = crate::pages::settings::categories::settings_category_set_modal(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::CategoryBuilder) {
        if let Some(modal) = crate::pages::category_builder::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Stopwatch) {
        if let Some(modal) = crate::pages::stopwatch::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Bucket { .. }) {
        if let Some(modal) = crate::pages::bucket_detail::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Timeline) {
        if let Some(modal) = crate::pages::timeline::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Buckets) {
        if let Some(modal) = crate::pages::buckets::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Activity { .. }) {
        if let Some(modal) = crate::pages::activity::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Query { .. }) {
        if let Some(modal) = crate::pages::query::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
}

fn push_popup_menu_overlay(s: &AppState, k: &Kit, overlays: &mut Vec<El>) {
    let Some(request) = s.popup_menu_request.as_ref() else {
        return;
    };
    if !request.is_open() {
        return;
    }
    let _ = Menu::from_popup_menu(
        "app-popup-menu",
        request.clone(),
        |s: &mut AppState, picked, tx: &mut Tx| {
            s.popup_menu_request = None;
            tx.resolve_popup_menu(picked);
        },
    )
    .build(k, overlays);
}

pub fn shell(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    cx.help_look(crate::theme::help_look(t));
    let locale = shell_locale(s);
    let content = ui::instant_motion(crate::pages::view(s, cx, t));
    let mut overlays = Vec::new();
    let kit = nav_kit(t);
    let window_width = cx.window_size().0;
    let narrow = window_width < NARROW_BREAKPOINT;

    let mut main_scroll = col()
        .key("main-scroll")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .items_center();
    let full_container = crate::route_uses_full_container(&s.route);
    let setting = crate::pages::settings::categories::effective_f64(s, "contentWidth", 0.0);
    let max_width = crate::resolved_content_width(setting, full_container, window_width);
    let mut container = col().key("main-container").w_full();
    if let Some(max_width) = max_width {
        container = container.max_w(max_width);
    }
    container = container.child(
        col()
            .key("content-inset")
            .w_full()
            .child(
                col()
                    .key("notifications-inset")
                    .w_full()
                    .px(28.0)
                    .child(crate::pages::notifications::view(s, t)),
            )
            .child(content),
    );
    main_scroll = main_scroll.child(container);

    let mut main_col = col()
        .key("main-area")
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .h_full()
        .fill(t.surface);
    if narrow {
        main_col = main_col.child(mobile_top_bar(s, &locale, t));
    }
    main_col = main_col.child(main_scroll);

    let mut frame = row().key("app-shell").w_full().h_full();
    if narrow {
        if s.nav_drawer_open {
            let mut menu_layer = Vec::new();
            if let Some(drawer) =
                nav_drawer_overlay(s, &locale, t, &kit, window_width, &mut menu_layer)
            {
                overlays.push(drawer);
                overlays.extend(menu_layer);
            }
        }
    } else {
        frame = frame.child(desktop_sidebar(s, &locale, t, &kit, &mut overlays));
    }
    frame = frame.child(main_col);
    push_modal_overlays(s, t, &mut overlays);
    push_popup_menu_overlay(s, &kit, &mut overlays);
    let root = rune_kit::root(frame, overlays);
    if crate::theme::active_reduced_motion() {
        root.instant_changes().instant_entrances()
    } else {
        root
    }
}

pub fn page_card(key: &'static str, t: AwTheme) -> El {
    col().key(key).w_full().px(28.0).pt(14.0).pb(28.0)
}

pub fn page_title(title: impl Into<String>, t: AwTheme) -> El {
    text(title.into())
        .font(type_::display())
        .color(t.text)
        .wrap()
}

pub fn section_title(title: impl Into<String>, t: AwTheme) -> El {
    text(title.into()).font(type_::section()).color(t.text)
}

pub fn divider(t: AwTheme) -> El {
    hairline(t.border_light).w_full()
}

pub(crate) fn footer_links() -> [(&'static str, &'static str); 7] {
    [
        ("Twitter", "https://twitter.com/ActivityWatchIt"),
        ("GitHub", "https://github.com/ActivityWatch"),
        ("Reddit", "https://www.reddit.com/r/activitywatch/"),
        ("Donate", "https://activitywatch.net/donate/"),
        (
            "Report a bug",
            "https://github.com/ActivityWatch/activitywatch/issues/new/choose",
        ),
        ("Ask for help", "https://forum.activitywatch.net/c/support"),
        (
            "Vote on features",
            "https://forum.activitywatch.net/c/features",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{activity_nav_views, dev_tools_visible, footer_links, localized_shell_label};

    #[test]
    fn activity_nav_views_follow_upstream_host_type_rules() {
        let mut buckets = std::collections::HashMap::new();
        for (id, bucket_type, host) in [
            ("aw-watcher-window_laptop", "currentwindow", "laptop"),
            ("aw-watcher-afk_laptop", "afkstatus", "laptop"),
            ("aw-watcher-android_phone", "currentwindow", "phone"),
            ("aw-watcher-window_unknown", "currentwindow", "unknown"),
        ] {
            buckets.insert(
                id.to_string(),
                aw_models::Bucket {
                    bid: None,
                    id: id.into(),
                    created: None,
                    _type: bucket_type.into(),
                    client: "test".into(),
                    hostname: host.into(),
                    data: Default::default(),
                    metadata: Default::default(),
                    events: None,
                    last_updated: None,
                },
            );
        }
        let views = activity_nav_views(&buckets);
        assert_eq!(views.len(), 2);
        assert!(
            views
                .iter()
                .any(|view| view.name == "laptop" && view.host == "laptop" && !view.android)
        );
        assert!(
            views
                .iter()
                .any(|view| view.name == "phone (Android)" && view.host == "phone" && view.android)
        );
    }

    #[test]
    fn dev_only_tools_match_upstream_visibility() {
        assert!(dev_tools_visible(false).is_empty());
        assert_eq!(
            dev_tools_visible(true),
            [
                "nav.aiSummary",
                "nav.trends",
                "nav.report",
                "nav.alerts",
                "nav.timespiral",
                "nav.graph"
            ]
        );
    }

    #[test]
    fn shell_labels_come_from_upstream_locale_catalogs() {
        assert_eq!(localized_shell_label("de", "nav.activity"), "Aktivität");
        assert_eq!(localized_shell_label("fr", "nav.rawData"), "Données brutes");
        assert_eq!(
            localized_shell_label("en", "footer.reportBug"),
            "Report a bug"
        );
    }

    #[test]
    fn mobile_shell_opens_nav_drawer_and_closes_on_navigation() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut rune::Cx<crate::AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (500.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("nav-drawer-toggle").is_some());
        assert!(rt.find("nav-timeline").is_none());
        assert!(rt.find("nav-drawer").is_none());

        rt.click("nav-drawer-toggle");
        rt.frame(0.032);
        assert!(rt.find("nav-drawer").is_some());
        assert!(rt.find("nav-drawer-timeline").is_some());
        assert!(rt.find("nav-drawer-raw-data").is_some());

        rt.click("nav-drawer-timeline");
        rt.frame(0.048);
        assert!(matches!(rt.state.route, crate::routes::Route::Timeline));
        assert!(rt.find("nav-drawer").is_none());
    }

    #[test]
    fn nav_drawer_width_matches_bootstrap_sidebar_cap() {
        assert_eq!(super::nav_drawer_width(500.0), 320.0);
        assert_eq!(super::nav_drawer_width(300.0), 255.0);
    }

    #[test]
    fn route_navigation_closes_mobile_nav_drawer() {
        let mut state = crate::AppState::new("http://localhost:5600".into());
        state.nav_drawer_open = true;
        state.set_route(crate::routes::Route::Timeline);
        assert!(!state.nav_drawer_open);
    }

    #[test]
    fn footer_links_match_upstream_destinations() {
        let links = footer_links();
        assert_eq!(links.len(), 7);
        assert_eq!(links[0].1, "https://twitter.com/ActivityWatchIt");
        assert_eq!(links[1].1, "https://github.com/ActivityWatch");
        assert_eq!(links[2].1, "https://www.reddit.com/r/activitywatch/");
        assert_eq!(links[3].1, "https://activitywatch.net/donate/");
        assert_eq!(
            links[4].1,
            "https://github.com/ActivityWatch/activitywatch/issues/new/choose"
        );
        assert_eq!(links[5].1, "https://forum.activitywatch.net/c/support");
        assert_eq!(links[6].1, "https://forum.activitywatch.net/c/features");
    }
}
