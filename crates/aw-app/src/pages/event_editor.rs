//! Shared scalar-edit semantics of upstream `EventEditor.vue`.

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
