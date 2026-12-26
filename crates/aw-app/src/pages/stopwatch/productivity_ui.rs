use crate::number_input::shape_number_text;
use crate::theme::awtype as type_;
use std::rc::Rc;

use rune::{
    Color, Cursor, El, FileDialogOptions, Icon, PopupMenu, TextEdit, Tx, col, el, hairline, icon,
    row, spacer, text, text_input,
};

use crate::AppState;
use crate::theme::AwTheme;
use crate::ui;

/// Font Awesome's sync glyph used by upstream report-generation buttons.
pub static SYNC_ICON: Icon = Icon::svg(
    "productivity-sync",
    r#"<svg viewBox="0 0 512 512"><path fill="currentColor" d="M440.6 12.6c0-0.2 0-0.4 0-0.6 0-6.6 5.4-12 12-12h47.4c6.6 0 12 5.4 12 12v200.3c0 6.6-5.4 12-12 12h-200.2c-6.6 0-12-5.4-12-12v-47.4 0c0-6.6 5.4-12 12-12 0.2 0 0.4 0 0.6 0l101.5 4.9c-28.9-42.9-94.3-77.8-146-77.8-76.5 0-153.1 60.3-171 134.7-1.2 5.1-6.4 9.3-11.7 9.3h-49c-6.6 0-12-5.4-12-12 0-0.6 0.1-1.6 0.2-2.2 21.6-114.9 122.4-201.8 243.5-201.8h0.3c63.2 0 147.7 39.1 188.5 87.3zM255.8 432c76.5 0 153.1-60.4 171-134.7 1.2-5.1 6.4-9.3 11.7-9.3h49c6.6 0 12 5.4 12 12 0 0.6-0.1 1.6-0.2 2.2-21.6 114.9-122.4 201.8-243.6 201.8h-0.2c-63.1 0-147.5-39.1-188.4-87.2l4.1 82.6c0 0.2 0 0.4 0 0.6 0 6.6-5.4 12-12 12h0-47.3c-6.6 0-12-5.4-12-12v-200.3c0-6.6 5.4-12 12-12h200.2c6.6 0 12 5.4 12 12v47.4 0c0 6.6-5.4 12-12 12-0.2 0-0.4 0-0.6 0l-101.8-4.9c28.8 42.9 94.1 77.8 145.8 77.8h0.2z"/></svg>"#,
);

/// Font Awesome's download glyph used by upstream export buttons.
pub static DOWNLOAD_ICON: Icon = Icon::svg(
    "productivity-download",
    r#"<svg viewBox="0 0 512 512"><path fill="currentColor" d="M216 0h80c13.3 0 24 10.7 24 24v168h87.7c17.8 0 26.7 21.5 14.1 34.1l-152.1 152.2c-7.5 7.5-19.8 7.5-27.3 0l-152.3-152.2c-12.6-12.6-3.7-34.1 14.1-34.1h87.8v-168c0-13.3 10.7-24 24-24zM512 376v112c0 13.3-10.7 24-24 24h-464c-13.3 0-24-10.7-24-24v-112c0-13.3 10.7-24 24-24h146.7l49 49c20.1 20.1 52.5 20.1 72.6 0l49-49h146.7c13.3 0 24 10.7 24 24zM388 464c0-11-9-20-20-20s-20 9-20 20 9 20 20 20 20-9 20-20zM452 464c0-11-9-20-20-20s-20 9-20 20 9 20 20 20 20-9 20-20z"/></svg>"#,
);

fn opacity(color: Color, alpha: f32) -> Color {
    Color {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a * alpha,
    }
}

pub fn sync_button(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let fg = if enabled {
        t.on_selection
    } else {
        t.on_selection.alpha(0.7)
    };
    let mut e = ui::pressable(key, label.clone())
        .h(ui::CONTROL_HEIGHT)
        .px(12.0)
        .center_y()
        .justify_center()
        .radius(ui::RADIUS_CONTROL)
        .fill(if enabled {
            t.primary
        } else {
            t.primary.alpha(0.38)
        })
        .border(1.0, Color::TRANSPARENT)
        .focus_ring(2.0, 2.0, t.primary)
        .border_layout()
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(icon(&SYNC_ICON, 13.0).color(fg))
                .child(text(label).font(type_::control()).color(fg)),
        );
    if enabled {
        e = e
            .hover_fill(t.primary.alpha(0.9))
            .press_fill(t.primary.alpha(0.82))
            .cursor(Cursor::Pointer)
            .focus_on_press()
            .press_on_return()
            .on_press(on_press);
    }
    e
}

/// Outline-secondary export button containing vue-awesome's download icon.
pub fn download_button(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let fg = if enabled { t.text_muted } else { t.quiet };
    let mut e = ui::pressable(key, label.clone())
        .h(ui::CONTROL_HEIGHT)
        .px(10.0)
        .center_y()
        .justify_center()
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, if enabled { t.border } else { t.border_light })
        .focus_ring(2.0, 2.0, t.primary)
        .border_layout()
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(icon(&DOWNLOAD_ICON, 12.0).color(fg))
                .child(text(label).font(type_::tab()).color(fg)),
        );
    if enabled {
        e = e
            .hover_fill(t.surface_muted)
            .press_fill(t.recess)
            .cursor(Cursor::Pointer)
            .focus_on_press()
            .press_on_return()
            .on_press(on_press);
    }
    e
}

pub fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    _fill: Color,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let fg = if enabled {
        t.on_selection
    } else {
        t.on_selection.alpha(0.7)
    };
    let mut e = ui::pressable(key, label.clone())
        .h(ui::CONTROL_HEIGHT)
        .px(12.0)
        .center()
        .radius(ui::RADIUS_CONTROL)
        .fill(if enabled {
            t.primary
        } else {
            t.primary.alpha(0.38)
        })
        .border(1.0, Color::TRANSPARENT)
        .focus_ring(2.0, 2.0, t.primary)
        .border_layout()
        .child(text(label).font(type_::control()).color(fg));
    if enabled {
        e = e
            .hover_fill(t.primary.alpha(0.9))
            .press_fill(t.primary.alpha(0.82))
            .cursor(Cursor::Pointer)
            .focus_on_press()
            .press_on_return()
            .on_press(on_press);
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
        .h(32.0)
        .px(10.0)
        .center()
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .border(1.0, if enabled { t.border } else { t.border_light })
        .focus_ring(2.0, 2.0, t.primary)
        .border_layout()
        .child(
            text(label)
                .font(type_::tab())
                .color(if enabled { t.text_muted } else { t.quiet }),
        );
    if enabled {
        e = e.focus_on_press().press_on_return().on_press(on_press);
    }
    e
}

pub fn input(
    key: impl Into<String>,
    edit: &TextEdit,
    placeholder: impl Into<String>,
    width: f32,
    t: AwTheme,
    access: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
) -> El {
    let key = key.into();
    let placeholder = placeholder.into();
    let accessible_label = if placeholder.is_empty() {
        key.replace('-', " ")
    } else {
        placeholder.clone()
    };
    text_input(edit, type_::control())
        .color(t.text)
        .key(key)
        .role("textbox")
        .label(accessible_label)
        .placeholder(placeholder, t.text_muted)
        .single_line()
        .w(width)
        .h(ui::CONTROL_HEIGHT)
        .px(8.0)
        .py(6.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .radius(ui::RADIUS_CONTROL)
        .focus_ring(2.0, 2.0, t.primary)
        .on_edit(access)
}

pub fn number_input<F>(
    key: impl Into<String>,
    edit: &TextEdit,
    placeholder: impl Into<String>,
    width: f32,
    t: AwTheme,
    access: F,
) -> El
where
    F: for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + Clone + 'static,
{
    let change_access = access.clone();
    input(key, edit, placeholder, width, t, access).on_input_change(move |s: &mut AppState, _| {
        let edit = change_access(s);
        let shaped = shape_number_text(&edit.text);
        edit.amend_text(shaped);
    })
}

pub fn input_fill(
    key: impl Into<String>,
    edit: &TextEdit,
    placeholder: impl Into<String>,
    t: AwTheme,
    access: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
) -> El {
    let key = key.into();
    let placeholder = placeholder.into();
    let accessible_label = if placeholder.is_empty() {
        key.replace('-', " ")
    } else {
        placeholder.clone()
    };
    text_input(edit, type_::control())
        .color(t.text)
        .key(key)
        .role("textbox")
        .label(accessible_label)
        .placeholder(placeholder, t.text_muted)
        .single_line()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(ui::CONTROL_HEIGHT)
        .px(8.0)
        .py(6.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .radius(ui::RADIUS_CONTROL)
        .focus_ring(2.0, 2.0, t.primary)
        .on_edit(access)
}

pub fn number_input_fill<F>(
    key: impl Into<String>,
    edit: &TextEdit,
    placeholder: impl Into<String>,
    t: AwTheme,
    access: F,
) -> El
where
    F: for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + Clone + 'static,
{
    let change_access = access.clone();
    input_fill(key, edit, placeholder, t, access).on_input_change(move |s: &mut AppState, _| {
        let edit = change_access(s);
        let shaped = shape_number_text(&edit.text);
        edit.amend_text(shaped);
    })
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

pub fn alert(kind: &str, message: impl Into<String>, t: AwTheme) -> El {
    let (fg, glyph) = match kind {
        "danger" => (t.danger, &ui::icons::ERROR),
        "info" => (t.primary, &ui::icons::INFO),
        _ => (t.warning, &ui::icons::WARNING),
    };
    let message = message.into();
    row()
        .key(format!("alert-{message}"))
        .w_full()
        .items_start()
        .gap(8.0)
        .px(12.0)
        .py(9.0)
        .radius(ui::RADIUS_OVERLAY)
        .fill(fg.alpha(0.10))
        .border(1.0, fg.alpha(0.35))
        .border_sides([0.0, 0.0, 0.0, 3.0], fg)
        .child(icon(glyph, 15.0).color(fg).mt(1.0))
        .child(text(message).font(type_::body()).color(fg).wrap().grow(1.0))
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
            ui::pressable(format!("{key}-{index}"), *option)
                .px(10.0)
                .h(28.0)
                .center_y()
                .radius(ui::RADIUS_CONTROL)
                .fill(if active { t.primary } else { t.surface })
                .border(1.0, if active { t.primary } else { t.border })
                .focus_ring(2.0, 2.0, t.primary)
                .child(text(*option).font(type_::tab()).color(if active {
                    t.on_selection
                } else {
                    t.text_muted
                }))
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
        .h(ui::CONTROL_HEIGHT)
        .px(8.0)
        .radius(ui::RADIUS_CONTROL)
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
                .child(icon(&ui::icons::CHEVRON_DOWN, 12.0).color(t.quiet)),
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
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let menu = PopupMenu::picker(options.clone(), selected.as_str());
            let on_pick = on_pick.clone();
            tx.popup_menu(menu, key, move |s: &mut AppState, picked, tx: &mut Tx| {
                (*on_pick)(s, picked, tx);
            });
        })
}

fn select_menu_fill_sized(
    key: &'static str,
    value: impl Into<String>,
    height: f32,
    options: Vec<(String, String)>,
    selected: impl Into<String>,
    t: AwTheme,
    on_pick: impl Fn(&mut AppState, Option<&str>, &mut Tx) + 'static,
) -> El {
    let value = value.into();
    let selected = selected.into();
    let on_pick = Rc::new(on_pick);
    el().key(key)
        .w_full()
        .h(height.min(ui::CONTROL_HEIGHT))
        .px(8.0)
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, t.border)
        .center_y()
        .role("button")
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(value)
                        .font(type_::control())
                        .color(t.text)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(icon(&ui::icons::CHEVRON_DOWN, 12.0).color(t.quiet)),
        )
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let menu = PopupMenu::picker(options.clone(), selected.as_str());
            let on_pick = on_pick.clone();
            tx.popup_menu(menu, key, move |s: &mut AppState, picked, tx: &mut Tx| {
                (*on_pick)(s, picked, tx);
            });
        })
}

/// Full-width small (`size="sm"`) select for Bootstrap grid columns.
pub fn select_menu_fill(
    key: &'static str,
    value: impl Into<String>,
    options: Vec<(String, String)>,
    selected: impl Into<String>,
    t: AwTheme,
    on_pick: impl Fn(&mut AppState, Option<&str>, &mut Tx) + 'static,
) -> El {
    select_menu_fill_sized(key, value, 31.0, options, selected, t, on_pick)
}

/// Full-width default-height select for Bootstrap grid columns.
pub fn select_menu_fill_md(
    key: &'static str,
    value: impl Into<String>,
    options: Vec<(String, String)>,
    selected: impl Into<String>,
    t: AwTheme,
    on_pick: impl Fn(&mut AppState, Option<&str>, &mut Tx) + 'static,
) -> El {
    select_menu_fill_sized(key, value, 38.0, options, selected, t, on_pick)
}

pub(crate) fn start_of_day_setting(settings: &serde_json::Value) -> String {
    settings
        .get("startOfDay")
        .and_then(|value| value.as_str())
        .unwrap_or("04:00")
        .to_string()
}

pub(crate) fn start_of_week_setting(settings: &serde_json::Value) -> String {
    settings
        .get("startOfWeek")
        .and_then(|value| value.as_str())
        .unwrap_or("Monday")
        .to_string()
}

/// Testable form of upstream `get_today_with_offset`: before the configured
/// wall-clock boundary, the logical date is still yesterday.
pub(crate) fn today_with_offset(
    now: chrono::DateTime<chrono::Local>,
    start_of_day: &str,
) -> chrono::NaiveDate {
    let (hour, minute) = crate::model::parse_start_of_day(start_of_day);
    let boundary = now
        .date_naive()
        .and_hms_opt(hour, minute, 0)
        .expect("valid startOfDay time");
    if now.naive_local() < boundary {
        now.date_naive() - chrono::Duration::days(1)
    } else {
        now.date_naive()
    }
}

/// Start/end for one logical report day. Both endpoints are wall-clock times,
/// so a DST transition changes their UTC length exactly like moment's
/// calendar `add(1, 'days')` upstream.
pub(crate) fn day_start_end(
    date: chrono::NaiveDate,
    start_of_day: &str,
) -> Option<(chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)> {
    let (hour, minute) = crate::model::parse_start_of_day(start_of_day);
    let start = crate::model::local_wall_datetime(date, hour, minute)?;
    let end = crate::model::local_wall_datetime(date + chrono::Duration::days(1), hour, minute)?;
    Some((start, end))
}

/// Apply a browser-native `<select multiple>` click. `additive` is the
/// platform primary modifier (Cmd on macOS, Ctrl elsewhere); `range` is Shift.
/// The anchor follows plain and additive clicks, including additive deselection,
/// but a range click with no explicit anchor starts at the first selected option when one exists.
pub fn multiselect_click(
    options: &[String],
    selected: &mut Vec<String>,
    anchor: &mut Option<String>,
    value: &str,
    additive: bool,
    range: bool,
) {
    let enabled = vec![true; options.len()];
    multiselect_click_with_enabled(options, &enabled, selected, anchor, value, additive, range);
}

fn extend_multiselect_range(
    options: &[String],
    enabled: &[bool],
    selected: &mut Vec<String>,
    start: usize,
    end: usize,
) {
    selected.clear();
    selected.extend((start..=end).filter_map(|index| {
        enabled
            .get(index)
            .copied()
            .unwrap_or(false)
            .then(|| options[index].clone())
    }));
}

/// [`multiselect_click`] with the native option enabledness. Disabled options
/// are skipped inside Shift ranges exactly as Chrome's `<select multiple>` does.
pub fn multiselect_click_with_enabled(
    options: &[String],
    enabled: &[bool],
    selected: &mut Vec<String>,
    anchor: &mut Option<String>,
    value: &str,
    additive: bool,
    range: bool,
) {
    let Some(index) = options.iter().position(|option| option == value) else {
        return;
    };
    if range {
        if anchor.is_none() {
            let initial_anchor = options
                .iter()
                .find(|option| selected.iter().any(|item| item == *option))
                .map(String::as_str)
                .unwrap_or(value);
            *anchor = Some(initial_anchor.to_string());
        }
        let anchor_index = anchor
            .as_ref()
            .and_then(|anchor| options.iter().position(|option| option == anchor))
            .unwrap_or(index);
        let (start, end) = if anchor_index <= index {
            (anchor_index, index)
        } else {
            (index, anchor_index)
        };
        extend_multiselect_range(options, enabled, selected, start, end);
    } else if additive {
        if let Some(position) = selected.iter().position(|item| item == value) {
            selected.remove(position);
        } else {
            selected.push(value.to_string());
        }
        *anchor = Some(value.to_string());
    } else {
        selected.clear();
        selected.push(value.to_string());
        *anchor = Some(value.to_string());
    }
}

/// Extend a browser-native `<select multiple>` mouse drag. `pointer_y` is the
/// pointer position relative to the row where the gesture started. Native
/// selection changes on mousedown, then continuously replaces the selection
/// with the contiguous anchor-to-pointer row range. Moving outside the option
/// list keeps the last valid range rather than clamping to the edge.
pub fn multiselect_drag(
    options: &[String],
    selected: &mut Vec<String>,
    anchor: &mut Option<String>,
    start_value: &str,
    pointer_y: f32,
    row_height: f32,
) {
    let enabled = vec![true; options.len()];
    multiselect_drag_with_enabled(
        options,
        enabled.as_slice(),
        selected,
        anchor,
        start_value,
        pointer_y,
        row_height,
    );
}

/// [`multiselect_drag`] with native option enabledness. Disabled rows inside
/// the dragged range are left unselected rather than being included.
pub fn multiselect_drag_with_enabled(
    options: &[String],
    enabled: &[bool],
    selected: &mut Vec<String>,
    anchor: &mut Option<String>,
    start_value: &str,
    pointer_y: f32,
    row_height: f32,
) {
    let Some(start) = options.iter().position(|option| option == start_value) else {
        return;
    };
    let row_offset = (pointer_y / row_height).floor() as isize;
    let target = start as isize + row_offset;
    if target < 0 || target >= options.len() as isize {
        return;
    }
    let target = target as usize;
    let (first, last) = if start <= target {
        (start, target)
    } else {
        (target, start)
    };
    extend_multiselect_range(options, enabled, selected, first, last);
    *anchor = Some(start_value.to_string());
}

pub fn small_heading(label: &'static str, t: AwTheme) -> El {
    text(label).font(type_::label()).color(t.text_muted).pb(6.0)
}

pub fn help_text(message: &'static str, t: AwTheme) -> El {
    // Upstream's `<small class="text-muted">` computes at 14px/21px in these
    // report forms (87.5% of the 16px root), unlike Bootstrap's bare `.small`.
    text(message)
        .font(type_::micro())
        .color(t.quiet)
        .w_full()
        .wrap()
}

pub fn table_header(columns: &[(&str, f32, bool)], t: AwTheme) -> El {
    let mut r = row()
        .w_full()
        .h(30.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border);
    for (name, width, right) in columns {
        let align = if *right {
            rune::Align::End
        } else {
            rune::Align::Start
        };
        let cell = text(*name)
            .font(type_::label())
            .color(t.text_muted)
            .align(align)
            .w(*width);
        r = r.child(cell);
    }
    r
}

pub fn table_row(key: String, cells: &[(&str, f32, bool)], t: AwTheme) -> El {
    let mut r = row()
        .key(key)
        .w_full()
        .min_h(32.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light);
    for (value, width, right) in cells {
        let align = if *right {
            rune::Align::End
        } else {
            rune::Align::Start
        };
        let cell = text(*value)
            .font(type_::body())
            .color(t.text)
            .align(align)
            .w(*width);
        r = r.child(cell);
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

pub fn work_report_duration(locale: &str, seconds: f64) -> String {
    if seconds == 0.0 || seconds.is_nan() {
        return "0:00".into();
    }
    let hours = (seconds / 3600.0).floor() as i64;
    let minutes = ((seconds % 3600.0) / 60.0).floor() as i64;
    format!(
        "{hours}{} {minutes}{}",
        crate::i18n::tr(locale, "common.durationHours"),
        crate::i18n::tr(locale, "common.durationMinutes")
    )
}

pub fn billing_duration(locale: &str, seconds: f64) -> String {
    let hours = (seconds / 3600.0).floor() as i64;
    let minutes = ((seconds % 3600.0) / 60.0).floor() as i64;
    format!(
        "{hours}{} {minutes}{}",
        crate::i18n::tr(locale, "common.durationHours"),
        crate::i18n::tr(locale, "common.durationMinutes")
    )
}

pub fn hairline_el(t: AwTheme) -> El {
    hairline(t.border_light).w_full().mt(10.0).mb(10.0)
}

pub fn spacer_el() -> El {
    spacer()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostOption {
    pub value: String,
    pub label: String,
    pub disabled: bool,
}

pub(crate) fn bucket_host(bucket: &aw_models::Bucket) -> String {
    if !bucket.hostname.is_empty() {
        return bucket.hostname.clone();
    }
    bucket
        .data
        .get("hostname")
        .and_then(|hostname| hostname.as_str())
        .filter(|hostname| !hostname.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

/// Exact `getWorkReportHostOptions` behavior: options are hosts with any
/// `currentwindow` bucket in the store's ascending bucket-id order. Hosts
/// without both a desktop window bucket and an AFK bucket stay visible but
/// disabled with upstream's explanatory suffix.
pub fn work_report_host_options(core: &crate::model::CoreData) -> Vec<HostOption> {
    let mut ids = core.buckets.keys().collect::<Vec<_>>();
    ids.sort();
    let mut window_hosts = Vec::new();
    for id in &ids {
        let bucket = &core.buckets[*id];
        if bucket._type != "currentwindow" {
            continue;
        }
        let host = bucket_host(bucket);
        if !window_hosts.contains(&host) {
            window_hosts.push(host);
        }
    }

    window_hosts
        .into_iter()
        .map(|host| {
            let mut window = false;
            let mut afk = false;
            for id in &ids {
                let bucket = &core.buckets[*id];
                if bucket_host(bucket) != host {
                    continue;
                }
                if bucket._type == "currentwindow" && !bucket.id.starts_with("aw-watcher-android") {
                    window = true;
                }
                if bucket._type == "afkstatus" {
                    afk = true;
                }
            }
            let disabled = !(window && afk);
            HostOption {
                label: if disabled {
                    format!("{host} (requires aw-watcher-afk)")
                } else {
                    host.clone()
                },
                value: host,
                disabled,
            }
        })
        .collect()
}
