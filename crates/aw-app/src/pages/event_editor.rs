//! Shared scalar-edit semantics of upstream `EventEditor.vue`.

use rune::{Color, El, TextEdit, el, text, text_input};

use crate::AppState;
use crate::theme::{AwTheme, awtype as type_, rgb};

fn disabled_fill() -> Color {
    rgb(233, 236, 239)
}

fn input_border() -> Color {
    rgb(206, 212, 218)
}

fn input_shell(width: f32, disabled: bool, t: AwTheme) -> El {
    el().w(width)
        .h(31.0)
        .center_y()
        .radius(3.2)
        .fill(if disabled { disabled_fill() } else { t.surface })
        .border(1.0, input_border())
        .px(8.0)
        .disabled(disabled)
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
    on_edit: impl Fn(&mut AppState) -> &mut TextEdit + 'static,
) -> El {
    let mut input = text_input(value_edit, type_::label())
        .key(format!("{prefix}-data-{key}"))
        .label(format!("{key} value"))
        .single_line()
        .color(t.text)
        .on_edit(on_edit);
    if numeric {
        input = input.input_mode(rune::InputMode::Decimal);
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
