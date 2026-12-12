/// Shape text like the characters a browser accepts in `<input type="number">`.
/// Incomplete editing states (`-`, `1.`, `1e-`) stay visible, while characters
/// that cannot belong to a floating-point number are dropped.
pub(crate) fn shape_number_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut mantissa_digits = 0usize;
    let mut exponent_digits = 0usize;
    let mut seen_decimal = false;
    let mut seen_exponent = false;
    let mut exponent_sign_open = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            out.push(ch);
            if seen_exponent {
                exponent_digits += 1;
                exponent_sign_open = false;
            } else {
                mantissa_digits += 1;
            }
            continue;
        }
        match ch {
            '-' | '+' => {
                if out.is_empty() {
                    out.push(ch);
                } else if seen_exponent && exponent_digits == 0 && exponent_sign_open {
                    out.push(ch);
                    exponent_sign_open = false;
                }
            }
            '.' if !seen_decimal && !seen_exponent => {
                out.push(ch);
                seen_decimal = true;
            }
            'e' | 'E' if !seen_exponent && mantissa_digits > 0 => {
                out.push(ch);
                seen_exponent = true;
                exponent_sign_open = true;
            }
            _ => {}
        }
    }
    out
}
