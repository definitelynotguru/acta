use std::cmp::Ordering;

use serde_json::{Map, Value};

/// JavaScript object enumeration puts canonical array-index property names in
/// numeric order before all string keys. JSON objects arriving from aw-server
/// otherwise retain their serialized order, which serde_json stores here in
/// lexicographic order; a stable partition therefore preserves that order for
/// ordinary string keys while reproducing the browser's integer-index rule.
fn array_index(key: &str) -> Option<u64> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) || key.len() > 10 {
        return None;
    }
    let value = key.parse::<u64>().ok()?;
    (value < u32::MAX as u64).then_some(value)
}

pub(crate) fn upstream_json_entries<'a>(
    object: &'a Map<String, Value>,
) -> Vec<(&'a String, &'a Value)> {
    let mut entries = object.iter().collect::<Vec<_>>();
    entries.sort_by(|(a, _), (b, _)| match (array_index(a), array_index(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    });
    entries
}

fn indent(out: &mut String, depth: usize) {
    out.extend(std::iter::repeat_n(' ', depth));
}

fn write_pretty(value: &Value, out: &mut String, depth: usize) {
    match value {
        Value::Array(values) if !values.is_empty() => {
            out.push('[');
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push('\n');
                indent(out, depth + 2);
                write_pretty(item, out, depth + 2);
            }
            out.push('\n');
            indent(out, depth);
            out.push(']');
        }
        Value::Object(object) if !object.is_empty() => {
            out.push('{');
            for (index, (key, item)) in upstream_json_entries(object).into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push('\n');
                indent(out, depth + 2);
                out.push_str(&serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into()));
                out.push_str(": ");
                write_pretty(item, out, depth + 2);
            }
            out.push('\n');
            indent(out, depth);
            out.push('}');
        }
        scalar => out.push_str(&serde_json::to_string(scalar).unwrap_or_default()),
    }
}

fn write_compact(value: &Value, out: &mut String) {
    match value {
        Value::Array(values) if !values.is_empty() => {
            out.push('[');
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_compact(item, out);
            }
            out.push(']');
        }
        Value::Object(object) if !object.is_empty() => {
            out.push('{');
            for (index, (key, item)) in upstream_json_entries(object).into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into()));
                out.push(':');
                write_compact(item, out);
            }
            out.push('}');
        }
        scalar => out.push_str(&serde_json::to_string(scalar).unwrap_or_default()),
    }
}

/// Serialize like JavaScript's `JSON.stringify(value)`, including the
/// browser's integer-index object-key ordering at every object depth.
pub(crate) fn upstream_json_value_compact(value: &Value) -> String {
    let mut out = String::new();
    write_compact(value, &mut out);
    out
}

/// Pretty-print like JavaScript's `JSON.stringify(value, null, 2)`, including
/// the browser's integer-index object-key ordering at every object depth.
pub(crate) fn upstream_json_value_pretty(value: &Value) -> String {
    let mut out = String::new();
    write_pretty(value, &mut out, 0);
    out
}
#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn integer_like_keys_enumerate_numerically_before_string_keys() {
        let object = json!({"10": 10, "2": 2, "z": 26, "1": 1, "a": 97});
        let keys = super::upstream_json_entries(object.as_object().unwrap())
            .into_iter()
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();

        assert_eq!(keys, vec!["1", "2", "10", "a", "z"]);
    }

    #[test]
    fn pretty_json_uses_javascript_key_order_recursively() {
        let object = json!({"10": {"2": 1, "1": 2}, "2": true, "z": []});

        assert_eq!(
            super::upstream_json_value_pretty(&object),
            concat!(
                "{\n",
                "  \"2\": true,\n",
                "  \"10\": {\n",
                "    \"1\": 2,\n",
                "    \"2\": 1\n",
                "  },\n",
                "  \"z\": []\n",
                "}"
            )
        );
    }

    #[test]
    fn noncanonical_integer_spellings_stay_string_keys() {
        let object = json!({"01": 1, "-1": 2, "4294967295": 3, "0": 0, "b": 4});
        let keys = super::upstream_json_entries(object.as_object().unwrap())
            .into_iter()
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();

        assert_eq!(keys, vec!["0", "-1", "01", "4294967295", "b"]);
    }
}
