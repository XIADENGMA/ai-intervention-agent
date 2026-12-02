//! What Python does with parsed JSON, where `serde_json` does it differently.
//!
//! [`dumps_indent2`] is `json.dumps(value, indent=2, ensure_ascii=False)`. The file and the
//! backup are written with it, and a person reads them, so the text has to match: `serde_json`
//! prints a float such as `1e16` as `1e16` where Python prints `1e+16`. [`py_equal`] is Python's
//! `==`, which the manager uses to decide whether a value changed.

use std::fmt::Write as _;

use serde_json::{Number, Value};

use super::pyrepr::number_repr;

/// `json.dumps(value, indent=2, ensure_ascii=False)`.
pub fn dumps_indent2(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, 0);
    out
}

fn write_value(out: &mut String, value: &Value, level: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&number_repr(number)),
        Value::String(text) => write_string(out, text),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                out.push_str(if index == 0 { "\n" } else { ",\n" });
                indent(out, level + 1);
                write_value(out, item, level + 1);
            }
            out.push('\n');
            indent(out, level);
            out.push(']');
        }
        Value::Object(map) if map.is_empty() => out.push_str("{}"),
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                out.push_str(if index == 0 { "\n" } else { ",\n" });
                indent(out, level + 1);
                write_string(out, key);
                out.push_str(": ");
                write_value(out, item, level + 1);
            }
            out.push('\n');
            indent(out, level);
            out.push('}');
        }
    }
}

fn indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

/// The escapes of `json.encoder`: the quote, the backslash and the control characters. With
/// `ensure_ascii` off every other character is written as it is.
fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `left == right` as Python decides it. A bool is the integer 0 or 1, `1` equals `1.0`, tables
/// ignore the order of their keys, and values of other kinds are never equal.
pub fn py_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| py_equal(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, x)| b.get(key).is_some_and(|y| py_equal(x, y)))
        }
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Bool(flag), Value::Number(number)) | (Value::Number(number), Value::Bool(flag)) => {
            numbers_equal(&Number::from(u8::from(*flag)), number)
        }
        (Value::Number(a), Value::Number(b)) => numbers_equal(a, b),
        _ => false,
    }
}

fn numbers_equal(left: &Number, right: &Number) -> bool {
    match (whole(left), whole(right)) {
        (Some(a), Some(b)) => a == b,
        (Some(whole), None) | (None, Some(whole)) => {
            let float = if left.is_f64() { left } else { right };
            float_equals_int(float.as_f64(), whole)
        }
        (None, None) => left.as_f64() == right.as_f64(),
    }
}

fn whole(number: &Number) -> Option<i128> {
    number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from))
}

/// `float == int` exactly, with no rounding of the integer.
fn float_equals_int(float: Option<f64>, int: i128) -> bool {
    float.is_some_and(|f| f.is_finite() && f.fract() == 0.0 && f.abs() < 1.7e38 && f as i128 == int)
}
