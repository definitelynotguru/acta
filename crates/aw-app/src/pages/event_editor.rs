//! Shared scalar-edit semantics of upstream `EventEditor.vue`.

use rune::{Cursor, El, Icon, TextEdit, Tx, el, icon, row, spacer, text, text_input};

use crate::AppState;
use crate::theme::{AwTheme, awtype as type_};

fn input_shell(width: f32, disabled: bool, t: AwTheme) -> El {
    el().w(width)
        .h(32.0)
        .center_y()
        .radius(2.0)
        .fill(if disabled { t.surface_muted } else { t.surface })
        .border(1.0, t.border)
        .px(8.0)
        .focus_within_ring(2.0, 2.0, t.primary)
        .disabled(disabled)
}

pub(crate) static TRASH_ICON: Icon = Icon::svg(
    "trash",
    r#"<svg viewBox="0 0 448 512"><path d="M432 32c8.8 0 16 7.2 16 16v32c0 8.8-7.2 16-16 16h-416c-8.8 0-16-7.2-16-16v-32c0-8.8 7.2-16 16-16h120l9.4-18.7c3.6-7.3 13.1-13.3 21.3-13.3h0.1 114.3 0c8.2 0 17.8 6 21.5 13.3l9.4 18.7h120zM53.2 467l-21.2-339h384l-21.2 339c-1.6 24.8-23 45-47.9 45h-245.8c-24.9 0-46.3-20.2-47.9-45z" fill="currentColor"/></svg>"#,
);
pub(crate) static TIMES_ICON: Icon = Icon::svg(
    "times",
    r#"<svg viewBox="0 0 352 512"><path d="M242.7 256l100.1 100.1c12.3 12.3 12.3 32.2 0 44.5l-22.2 22.2c-12.3 12.3-32.2 12.3-44.5 0l-100.1-100.1-100.1 100.1c-12.3 12.3-32.2 12.3-44.5 0l-22.2-22.2c-12.3-12.3-12.3-32.2 0-44.5l100.1-100.1-100.1-100.1c-12.3-12.3-12.3-32.2 0-44.5l22.2-22.2c12.3-12.3 32.2-12.3 44.5 0l100.1 100.1 100.1-100.1c12.3-12.3 32.2-12.3 44.5 0l22.2 22.2c12.3 12.3 12.3 32.2 0 44.5z" fill="currentColor"/></svg>"#,
);
pub(crate) static SAVE_ICON: Icon = Icon::svg(
    "save",
    r#"<svg viewBox="0 0 448 512"><path d="M433.9 129.9c7.8 7.8 14.1 23 14.1 33.9v268.1c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h268.1c11 0 26.2 6.3 33.9 14.1zM224 416c35.3 0 64-28.7 64-64s-28.7-64-64-64-64 28.7-64 64 28.7 64 64 64zM320 111.5c0-2.7-1.6-6.5-3.5-8.5l-3.5-3.5c-2.3-2.3-5.3-3.5-8.5-3.5h-228.5c-6.6 0-12 5.4-12 12v104c0 6.6 5.4 12 12 12h232c6.6 0 12-5.4 12-12v-100.5z" fill="currentColor"/></svg>"#,
);

pub(crate) fn editor_button(
    key: &'static str,
    label: impl Into<String>,
    glyph: &'static Icon,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let danger = key.contains("delete");
    let secondary = key.contains("cancel");
    let (fill, ink, border) = if danger {
        (t.danger, t.on_selection, t.danger)
    } else if secondary {
        (t.surface, t.text_muted, t.border)
    } else {
        (t.primary, t.on_selection, t.primary)
    };
    let mut button = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .disabled(!enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .h(32.0)
        .px(11.0)
        .center()
        .radius(2.0)
        .fill(fill)
        .border(1.0, border)
        .opacity(if enabled { 1.0 } else { 0.45 })
        .focus_ring(2.0, 2.0, t.primary)
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(icon(glyph, 13.0).color(ink))
                .child(text(label).font(type_::tab()).color(ink)),
        );
    if enabled {
        button = button
            .focus_on_press()
            .press_on_return()
            .hover_fill(if danger {
                t.danger.alpha(0.88)
            } else if secondary {
                t.surface_muted
            } else {
                t.primary.alpha(0.9)
            })
            .press_fill(if secondary {
                t.recess
            } else {
                fill.alpha(0.82)
            })
            .on_press(on_press);
    }
    button
}

pub(crate) fn small_secondary_button(
    key: &'static str,
    label: impl Into<String>,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut crate::AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let mut button = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .disabled(!enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .h(28.0)
        .px(9.0)
        .center()
        .radius(2.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .focus_ring(2.0, 2.0, t.primary)
        .opacity(if enabled { 1.0 } else { 0.45 })
        .child(text(label).font(type_::tab()).color(t.text_muted));
    if enabled {
        button = button
            .focus_on_press()
            .press_on_return()
            .hover_fill(t.surface_muted)
            .press_fill(t.recess)
            .on_press(on_press);
    }
    button
}

/// EventEditor's loading state is the same centered 500px Bootstrap modal as
/// the loaded editor: title, native header close, and only the loading message
/// in the body. `dismiss` is invoked for backdrop/Escape; `close` is the header
/// button callback.
pub(crate) fn loading_modal(
    scrim_key: &'static str,
    dialog_key: &'static str,
    close_key: &'static str,
    locale: &str,
    t: AwTheme,
    dismiss: fn(&mut crate::AppState),
    close: fn(&mut crate::AppState, &mut Tx),
) -> El {
    let dialog = crate::ui::modal_motion(el().key(dialog_key))
        .modal(true, dismiss)
        .role("dialog")
        .label(crate::i18n::tr(locale, "ui.eventEditor.editTitle"))
        .focusable(true)
        .tab_index(-1)
        .w_full()
        .max_w(500.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .child(
            row()
                .w_full()
                .center_y()
                .px(16.0)
                .py(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(
                    text(crate::i18n::tr(locale, "ui.eventEditor.editTitle"))
                        .font(type_::h5())
                        .color(t.text),
                )
                .child(spacer())
                .child(crate::pages::event_editor_datetime::modal_close_button(
                    close_key, t, close,
                )),
        )
        .child(
            row().w_full().px(16.0).py(16.0).child(
                text(crate::i18n::tr(locale, "ui.eventEditor.loading"))
                    .font(type_::body())
                    .color(t.text),
            ),
        );
    crate::ui::modal_scrim_motion(
        el().key(scrim_key)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(t.scrim),
    )
    .child(
        row()
            .w_full()
            .h_full()
            .px(8.0)
            .justify_center()
            .items_center()
            .child(dialog),
    )
}

/// One equal-width cell of EventEditor's unclassed data table. Bootstrap
/// inputs are width:100%; Chrome's native input box leaves one layout pixel at
/// each side of the 233px cell in the default 500px modal.
pub(crate) fn data_input_cell(child: El) -> El {
    el().w(233.0).center_y().px(1.0).child(child)
}

/// BootstrapVue's b-checkbox root has `margin: 0.25em` in EventEditor.
pub(crate) fn data_checkbox_cell(child: El) -> El {
    el().w(233.0).center_y().px(4.0).child(child)
}

/// The permanently disabled key input upstream renders in every data row.
pub(crate) fn key_input(prefix: &str, key: &str, width: f32, t: AwTheme) -> El {
    input_shell(width, true, t)
        .key(format!("{prefix}-key-{key}"))
        .child(
            text(key.to_string())
                .font(type_::label())
                .color(t.text_muted)
                .truncate(),
        )
}

/// Non-scalar values have no upstream editor control: EventEditor renders a
/// disabled blank input and preserves the original JSON byte-for-byte.
pub(crate) fn unsupported_value_input(prefix: &str, key: &str, width: f32, t: AwTheme) -> El {
    input_shell(width, true, t).key(format!("{prefix}-unsupported-{key}"))
}

/// Small string/number input used by upstream EventEditor data rows.
pub(crate) fn scalar_value_input(
    prefix: &str,
    key: &str,
    value_edit: &TextEdit,
    width: f32,
    numeric: bool,
    busy: bool,
    t: AwTheme,
    on_edit: impl Fn(&mut AppState) -> &mut TextEdit + Clone + 'static,
) -> El {
    let change_access = on_edit.clone();
    let mut input = text_input(value_edit, type_::label())
        .key(format!("{prefix}-data-{key}"))
        .label(format!("{key} value"))
        .single_line()
        .color(t.text)
        .on_edit(on_edit);
    if numeric {
        input = input.input_mode(rune::InputMode::Decimal).on_input_change(
            move |s: &mut AppState, _| {
                let edit = change_access(s);
                let shaped = crate::number_input::shape_number_text(&edit.text);
                edit.amend_text(shaped);
            },
        );
    }
    input_shell(width, busy, t).child(input)
}

/// `moment(end).diff(start, "seconds")`: exact millisecond difference truncated
/// toward zero to a whole second, as Moment's unit diff does.
pub(crate) fn moment_diff_seconds(
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> chrono::Duration {
    let milliseconds = (end - start).num_milliseconds();
    chrono::Duration::seconds(milliseconds / 1000)
}

/// JavaScript `parseFloat`, as used by Vue's `.number` input modifier: it
/// consumes the longest valid numeric prefix rather than requiring the whole
/// input to parse.
pub(crate) fn js_parse_float_prefix(text: &str) -> Option<f64> {
    let input = text.trim_start();
    let bytes = input.as_bytes();
    let mut index = 0;
    if matches!(bytes.get(index), Some(b'+') | Some(b'-')) {
        index += 1;
    }
    if input[index..].starts_with("Infinity") {
        let sign = if input.starts_with('-') { -1.0 } else { 1.0 };
        return Some(sign * f64::INFINITY);
    }

    let digits_start = index;
    while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
        index += 1;
    }
    let before_digits = index - digits_start;
    let mut after_digits = 0;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let fraction_start = index;
        while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
            index += 1;
        }
        after_digits = index - fraction_start;
    }
    if before_digits + after_digits == 0 {
        return None;
    }

    let mut end = index;
    if matches!(bytes.get(index), Some(b'e') | Some(b'E')) {
        let exponent_marker = index;
        index += 1;
        if matches!(bytes.get(index), Some(b'+') | Some(b'-')) {
            index += 1;
        }
        let exponent_start = index;
        while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
            index += 1;
        }
        if index > exponent_start {
            end = index;
        } else {
            // parseFloat('1e') is 1: an incomplete exponent is not consumed.
            end = exponent_marker;
        }
    }
    input[..end].parse::<f64>().ok()
}

/// Vue `.number` on an upstream EventEditor data input. JavaScript has one
/// numeric type, fractional input can replace an originally integral value,
/// and unparsable input remains a string.
pub(crate) fn vue_number_input_value(text: &str) -> serde_json::Value {
    match js_parse_float_prefix(text) {
        Some(value) if value.is_finite() => serde_json::json!(value),
        // Browser JSON serialization turns Infinity into null. NaN cannot be
        // produced by parseFloat text that passes its numeric-prefix grammar.
        Some(_) => serde_json::Value::Null,
        None => serde_json::Value::String(text.to_string()),
    }
}
