//! What Python does with parsed JSON, where `serde_json` does it differently.
//!
//! [`dumps`] and [`dumps_indented`] are `json.dumps` with the two options that change the text,
//! `ensure_ascii` and `indent`. [`dumps_indent2`] is the form of the config file and its backup,
//! and a person reads both, so the text has to match: `serde_json` prints a float such as `1e16`
//! as `1e16` where Python prints `1e+16`. The info resource and `--print-config` print with the
//! other forms. [`py_equal`] is Python's `==`, which the manager uses to decide whether a value
//! changed.

use std::fmt::Write as _;

use serde_json::{Number, Value};

use super::pyrepr::number_repr;

/// The options of `json.dumps` that change the text.
#[derive(Clone, Copy)]
struct Layout {
    ensure_ascii: bool,
    indent: Option<usize>,
}

/// `json.dumps(value, ensure_ascii=ensure_ascii)`. Items are separated by `, ` and a key from
/// its value by `: `.
pub fn dumps(value: &Value, ensure_ascii: bool) -> String {
    render(
        value,
        Layout {
            ensure_ascii,
            indent: None,
        },
    )
}

/// `json.dumps(value, ensure_ascii=ensure_ascii, indent=indent)`. Each item has its own line and
/// the comma ends the line.
pub fn dumps_indented(value: &Value, ensure_ascii: bool, indent: usize) -> String {
    render(
        value,
        Layout {
            ensure_ascii,
            indent: Some(indent),
        },
    )
}

/// `json.dumps(value, indent=2, ensure_ascii=False)`.
pub fn dumps_indent2(value: &Value) -> String {
    dumps_indented(value, false, 2)
}

fn render(value: &Value, layout: Layout) -> String {
    let mut out = String::new();
    write_value(&mut out, value, layout, 0);
    out
}

fn write_value(out: &mut String, value: &Value, layout: Layout, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&number_repr(number)),
        Value::String(text) => write_string(out, text, layout.ensure_ascii),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                open_item(out, layout, depth + 1, index == 0);
                write_value(out, item, layout, depth + 1);
            }
            close_container(out, layout, depth);
            out.push(']');
        }
        Value::Object(map) if map.is_empty() => out.push_str("{}"),
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                open_item(out, layout, depth + 1, index == 0);
                write_string(out, key, layout.ensure_ascii);
                out.push_str(": ");
                write_value(out, item, layout, depth + 1);
            }
            close_container(out, layout, depth);
            out.push('}');
        }
    }
}

/// What stands in front of an item: the comma of the one before it, then a space or a new line.
fn open_item(out: &mut String, layout: Layout, depth: usize, first: bool) {
    match layout.indent {
        None if first => {}
        None => out.push_str(", "),
        Some(width) => {
            out.push_str(if first { "\n" } else { ",\n" });
            push_spaces(out, width * depth);
        }
    }
}

fn close_container(out: &mut String, layout: Layout, depth: usize) {
    if let Some(width) = layout.indent {
        out.push('\n');
        push_spaces(out, width * depth);
    }
}

fn push_spaces(out: &mut String, count: usize) {
    out.extend(std::iter::repeat_n(' ', count));
}

/// The escapes of `json.encoder`: the quote, the backslash and the control characters. Every
/// other character is written as it is, unless `ensure_ascii` is on. Then everything outside
/// space to tilde becomes `\uXXXX`, one escape per UTF-16 unit.
fn write_string(out: &mut String, text: &str, ensure_ascii: bool) {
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
            ' '..='~' => out.push(c),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c if !ensure_ascii => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut [0_u16; 2]) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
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
