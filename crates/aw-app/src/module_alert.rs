//! Native replacement for aw-tauri's shared module-crash alert window.

use rune::tok::TextStyle;
use rune::{Color, Cursor, Cx, El, SharedWindowSpec, Tx, WindowHandle, col, el, row, spacer, text};

use crate::AppState;
use crate::theme::{self, AwTheme, awtype};

pub const WINDOW_KEY: &str = "module-alert";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleAlertStatus {
    pub message: String,
    pub recovered: bool,
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    let mut color = theme::rgb(r, g, b);
    color.a = a;
    color
}

fn badge(label: &'static str, color: Color, bg: Color) -> El {
    text(label)
        .font(TextStyle::new(11.0, 600.0).lh(14.0))
        .color(color)
        .px(8.0)
        .py(2.0)
        .radius(999.0)
        .fill(bg)
}

fn status_row(name: &str, status: &ModuleAlertStatus, t: AwTheme) -> El {
    let warn = theme::rgb(178, 80, 0);
    let ok = theme::rgb(27, 127, 58);
    let (accent, badge_label, badge_bg) = if status.recovered {
        (ok, "Running", rgba(27, 127, 58, 0.12))
    } else if status.message.starts_with("Couldn’t restart") {
        (warn, "Stopped", rgba(178, 80, 0, 0.12))
    } else {
        (warn, "Restarting", rgba(178, 80, 0, 0.12))
    };
    col()
        .key(format!("module-alert-row-{name}"))
        .w_full()
        .radius(10.0)
        .fill(t.surface)
        .border(1.0, t.border_light)
        .border_sides([0.0, 0.0, 0.0, 3.0], accent)
        .px(12.0)
        .py(11.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(name.to_string())
                        .font(TextStyle::new(12.0, 600.0).lh(17.0))
                        .color(t.text),
                )
                .child(spacer())
                .child(badge(badge_label, accent, badge_bg)),
        )
        .child(
            text(status.message.clone())
                .font(TextStyle::new(12.5, 400.0).lh(18.0))
                .color(t.text_muted)
                .w_full()
                .wrap(),
        )
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = theme::theme(false);
    let rows = &s.module_alerts;
    let any_warning = rows.values().any(|status| !status.recovered);
    let accent = if any_warning {
        theme::rgb(178, 80, 0)
    } else {
        theme::rgb(27, 127, 58)
    };
    let heading = if any_warning {
        if rows.len() == 1 {
            "A module stopped"
        } else {
            "Some modules stopped"
        }
    } else {
        "Modules are running again"
    };
    let subtitle = if any_warning {
        "ActivityWatch is trying to restart them automatically. This list updates as things change."
    } else {
        "Everything recovered. You can close this window."
    };

    let mut list = col().w_full().h_full().gap(8.0);
    if rows.is_empty() {
        list = list.child(
            text("No status updates yet.")
                .font(awtype::small())
                .color(t.text_muted),
        );
    } else {
        for (name, status) in rows {
            list = list.child(status_row(name, status, t));
        }
    }

    col()
        .key("module-alert-window")
        .w_full()
        .h_full()
        .fill(theme::rgb(245, 245, 247))
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(
                    text(if any_warning { "!" } else { "✓" })
                        .font(TextStyle::new(15.0, 700.0).lh(20.0))
                        .color(accent)
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .fill(if any_warning {
                            rgba(178, 80, 0, 0.12)
                        } else {
                            rgba(27, 127, 58, 0.12)
                        })
                        .center(),
                )
                .child(
                    col()
                        .gap(3.0)
                        .child(
                            text(heading)
                                .font(TextStyle::new(15.0, 600.0).lh(20.0))
                                .color(t.text),
                        )
                        .child(
                            text(subtitle)
                                .font(TextStyle::new(12.0, 400.0).lh(17.0))
                                .color(t.text_muted)
                                .wrap()
                                .w_full(),
                        ),
                ),
        )
        .child(list)
        .child(
            text("If this keeps happening, check the logs for details: open the ActivityWatch tray menu and choose Open log folder.")
                .font(TextStyle::new(11.0, 400.0).lh(15.0))
                .color(t.text_muted)
                .w_full()
                .wrap(),
        )
}

pub fn open_or_focus(s: &mut AppState, tx: &mut Tx) {
    if let Some(handle) = &s.module_alert_window {
        handle.open();
        return;
    }
    let spec = SharedWindowSpec::new(WINDOW_KEY, "Acta", (440.0, 320.0), view)
        .min_size((360.0, 240.0))
        .options(rune::WindowOptions::default().always_on_top(true))
        .on_close(|s: &mut AppState, _tx| {
            s.module_alert_window = None;
        });
    let handle: WindowHandle = tx.open_shared_window(spec);
    s.module_alert_window = Some(handle);
}

pub fn record_warning(s: &mut AppState, tx: &mut Tx, name: String, message: String) {
    s.module_alerts.insert(
        name,
        ModuleAlertStatus {
            message,
            recovered: false,
        },
    );
    open_or_focus(s, tx);
}

pub fn record_recovered(s: &mut AppState, name: String) {
    if s.module_alerts.contains_key(&name) {
        s.module_alerts.insert(
            name,
            ModuleAlertStatus {
                message: "Back up and running again.".to_string(),
                recovered: true,
            },
        );
    }
}

#[allow(dead_code)]
fn close_button(_t: AwTheme) -> El {
    el().cursor(Cursor::Pointer)
}
