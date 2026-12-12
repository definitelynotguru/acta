use crate::theme::awtype as type_;
use std::rc::Rc;

use rune::{
    Color, Cursor, El, FileDialogOptions, PopupMenu, TextEdit, Tx, col, el, hairline, row, spacer,
    text, text_input,
};

use crate::AppState;
use crate::theme::AwTheme;

pub fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    fill: Color,
    enabled: bool,
    _t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let mut e = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .h(34.0)
        .px(14.0)
        .center()
        .radius(4.0)
        .border(1.0, fill)
        .border_layout()
        .fill(if enabled {
            fill
        } else {
            // Bootstrap keeps a disabled primary button blue and lowers its opacity.
            Color {
                r: fill.r,
                g: fill.g,
                b: fill.b,
                a: fill.a * 0.65,
            }
        })
        .child(text(label).font(type_::body()).color(Color::WHITE));
    if enabled {
        e = e.focus_on_press().press_on_return().on_press(on_press);
    }
    e
}

pub fn outline_button(
    key: impl Into<String>,
    label: impl Into<String>,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let mut e = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .h(30.0)
        .px(10.0)
        .center()
        .radius(4.0)
        .fill(t.surface)
        .hover_fill(t.surface_muted)
        .border(1.0, if enabled { t.border } else { t.border_light })
        .border_layout()
        .child(
            text(label)
                .font(type_::label())
                .color(if enabled { t.text } else { t.text_muted }),
        );
    if enabled {
        e = e.focus_on_press().press_on_return().on_press(on_press);
    }
    e
}

pub fn input(
    key: &'static str,
    edit: &TextEdit,
    placeholder: &'static str,
    width: f32,
    t: AwTheme,
    access: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
) -> El {
    let fallback_label;
    let accessible_label = if placeholder.is_empty() {
        fallback_label = key.replace('-', " ");
        fallback_label.as_str()
    } else {
        placeholder
    };
    text_input(edit, type_::body())
        .color(t.text)
        .key(key)
        .role("textbox")
        .label(accessible_label)
        .placeholder(placeholder, t.text_muted)
        .single_line()
        .w(width)
        .h(38.0)
        .px(12.0)
        .py(7.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .radius(4.0)
        .on_edit(access)
}

pub fn save_text_file(tx: &mut Tx, filename: &str, extension: &str, contents: String) {
    let options = FileDialogOptions {
        title: format!("Export {extension}"),
        file_name: Some(filename.into()),
        ..FileDialogOptions::default()
    }
    .filter(extension.to_uppercase(), &[extension]);
    tx.save_file(options, move |_s: &mut AppState, result, _tx| {
        if let Ok(Some(path)) = result {
            let _ = std::fs::write(path, contents);
        }
    });
}

/// Locale-aware variant used by views whose upstream counterpart exposes the
/// export action through the i18n catalog. Keep `save_text_file` unchanged for
/// page modules outside this productivity scope that share this helper file.
pub fn save_text_file_localized(
    tx: &mut Tx,
    filename: &str,
    extension: &str,
    contents: String,
    locale: &str,
) {
    let options = FileDialogOptions {
        title: format!("{} {extension}", crate::i18n::tr(locale, "common.export")),
        file_name: Some(filename.into()),
        ..FileDialogOptions::default()
    }
    .filter(extension.to_uppercase(), &[extension]);
    tx.save_file(options, move |_s: &mut AppState, result, _tx| {
        if let Ok(Some(path)) = result {
            let _ = std::fs::write(path, contents);
        }
    });
}

pub fn alert(kind: &str, message: impl Into<String>, _t: AwTheme) -> El {
    let (bg, border, fg) = match kind {
        "danger" => (rgb(248, 215, 218), rgb(245, 198, 203), rgb(114, 28, 36)),
        "info" => (rgb(209, 236, 241), rgb(190, 229, 235), rgb(12, 84, 96)),
        _ => (rgb(255, 243, 205), rgb(255, 238, 186), rgb(133, 100, 4)),
    };
    let message = message.into();
    el().key(format!("alert-{message}"))
        .w_full()
        .px(20.0)
        .py(12.0)
        .radius(4.0)
        .fill(bg)
        .border(1.0, border)
        .border_layout()
        .child(text(message).font(type_::body()).color(fg).w_full().wrap())
        .mb(16.0)
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    crate::theme::rgb(r, g, b)
}

pub fn field_label(label: &'static str, help: Option<&'static str>, t: AwTheme) -> El {
    let mut c = col()
        .w_full()
        .shrink()
        .min_w(0.0)
        .gap(5.0)
        .child(text(label).font(type_::label()).color(t.text).w_full());
    if let Some(help) = help {
        c = c.child(text(help).font(type_::label()).color(t.text_muted).w_full());
    }
    c
}

pub fn choice_row(
    key: &'static str,
    options: &[&'static str],
    selected: usize,
    t: AwTheme,
    on_select: impl Fn(usize, &mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let mut r = row().gap(5.0).center_y();
    for (index, option) in options.iter().enumerate() {
        let active = index == selected;
        r = r.child(
            text(*option)
                .font(type_::label())
                .color(if active { Color::WHITE } else { t.text })
                .key(format!("{key}-{index}"))
                .role("button")
                .label(*option)
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .px(9.0)
                .py(5.0)
                .radius(4.0)
                .fill(if active { t.primary } else { t.surface_muted })
                .on_press(move |s: &mut AppState, tx: &mut Tx| on_select(index, s, tx)),
        );
    }
    r
}

pub fn select_box(key: impl Into<String>, value: impl Into<String>, width: f32, t: AwTheme) -> El {
    let key = key.into();
    let value = value.into();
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

/// A Bootstrap-select-shaped control backed by Rune's native popup menu.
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

pub fn small_heading(label: &'static str, t: AwTheme) -> El {
    text(label).font(type_::small()).color(t.text)
}

pub fn help_text(message: &'static str, t: AwTheme) -> El {
    text(message)
        .font(type_::small())
        .color(t.text_muted)
        .w_full()
        .wrap()
}

pub fn table_header(columns: &[(&str, f32, bool)], t: AwTheme) -> El {
    let mut r = row()
        .w_full()
        .h(30.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light);
    for (name, width, _right) in columns {
        let cell = text(*name).font(type_::label()).color(t.text);
        r = r.child(cell.w(*width));
    }
    r
}

pub fn table_row(key: String, cells: &[(&str, f32, bool)], t: AwTheme) -> El {
    let mut r = row()
        .key(key)
        .w_full()
        .h(30.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light);
    for (value, width, _right) in cells {
        let cell = text(*value).font(type_::body()).color(t.text);
        r = r.child(cell.w(*width));
    }
    r
}

/// Duration text for the productivity reports. Upstream formats these two
/// views with its translated `common.duration*` unit catalog entries rather
/// than the globally hardcoded friendly-duration filter.
pub fn localized_duration(locale: &str, seconds: f64) -> String {
    let seconds = seconds.round() as i64;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    let hour_unit = crate::i18n::tr(locale, "common.durationHours");
    let minute_unit = crate::i18n::tr(locale, "common.durationMinutes");
    let second_unit = crate::i18n::tr(locale, "common.durationSeconds");
    if hours > 0 {
        format!("{hours}{hour_unit} {minutes}{minute_unit} {secs}{second_unit}")
    } else if minutes > 0 {
        format!("{minutes}{minute_unit} {secs}{second_unit}")
    } else {
        format!("{secs}{second_unit}")
    }
}

pub fn hairline_el(t: AwTheme) -> El {
    hairline(t.border_light).w_full().mt(10.0).mb(10.0)
}

pub fn spacer_el() -> El {
    spacer()
}
