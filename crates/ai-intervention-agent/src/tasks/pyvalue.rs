//! The rules by which Python treats the JSON values that reach the queue.
//!
//! A snapshot file can hold any JSON, and a task result is a free-form dict. Python turns such
//! values into text with `str()`, into flags with `bool()`, and into task fields through
//! pydantic. The port keeps the values as `serde_json::Value` and applies the same rules here.

use std::fmt::Write as _;

use serde_json::{Number, Value};
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::pycompat::float_repr;

/// `bool(value)`.
pub(super) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => match (number.as_i64(), number.as_u64()) {
            (Some(int), _) => int != 0,
            (None, Some(int)) => int != 0,
            (None, None) => number.as_f64().is_some_and(|float| float != 0.0),
        },
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// `str(value)`.
pub(super) fn py_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => py_repr(other),
    }
}

/// `repr(value)` of the Python object that `json.loads` makes from `value`.
pub(super) fn py_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(number) => number_repr(number),
        Value::String(text) => repr_str(text),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(py_repr).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Object(map) => {
            let parts: Vec<String> = map
                .iter()
                .map(|(key, item)| format!("{}: {}", repr_str(key), py_repr(item)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}

fn number_repr(number: &Number) -> String {
    if let Some(int) = number.as_i64() {
        int.to_string()
    } else if let Some(int) = number.as_u64() {
        int.to_string()
    } else {
        number.as_f64().map_or_else(String::new, float_repr)
    }
}

/// `repr(text)`: the quote choice, the escapes, and which characters count as printable.
pub(super) fn repr_str(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            _ if c == quote || c == '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ if c < ' ' || c == '\u{7f}' => push_escape(&mut out, c),
            _ if c.is_ascii() || is_printable(c) => out.push(c),
            _ => push_escape(&mut out, c),
        }
    }
    out.push(quote);
    out
}

fn push_escape(out: &mut String, c: char) {
    let code = u32::from(c);
    // Writing to a `String` cannot fail.
    let _ = if code <= 0xff {
        write!(out, "\\x{code:02x}")
    } else if code <= 0xffff {
        write!(out, "\\u{code:04x}")
    } else {
        write!(out, "\\U{code:08x}")
    };
}

/// `str.isprintable()` for a character above ASCII: not a control, format, surrogate, private
/// use or unassigned character, and not a separator.
fn is_printable(c: char) -> bool {
    !matches!(
        get_general_category(c),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::Surrogate
            | GeneralCategory::PrivateUse
            | GeneralCategory::Unassigned
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator
            | GeneralCategory::SpaceSeparator
    )
}

/// `json.dumps(value, ensure_ascii=False, separators=(",", ":"))`.
///
/// `serde_json` writes floats with its own exponent form (`1e16`) where Python writes `1e+16`,
/// so the snapshot file goes through this writer.
pub(super) fn dumps(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&number_repr(number)),
        Value::String(text) => write_string(out, text),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, item);
            }
            out.push('}');
        }
    }
}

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
            _ if c < ' ' => {
                // Writing to a `String` cannot fail.
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

/// A pydantic `str` field: only a JSON string passes.
pub(super) fn coerce_str(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// A pydantic `int` field in lax mode, limited to what an `i64` holds.
///
/// Python accepts integers of any size here. The port refuses what does not fit.
pub(super) fn coerce_int(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                return Some(int);
            }
            if number.is_u64() {
                return None;
            }
            let float = number.as_f64()?;
            // pydantic refuses both ends of the `i64` range as floats, `-2**63` too.
            let limit = 9_223_372_036_854_775_808.0_f64;
            (float.is_finite() && float.fract() == 0.0 && float > -limit && float < limit)
                .then_some(float as i64)
        }
        Value::String(text) => int_from_text(text),
        _ => None,
    }
}

/// pydantic's `str` to `int`: Rust white space is trimmed, digits may have single underscores
/// between them, and a fraction that is only zeros (`"5.0"`) is accepted.
fn int_from_text(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let whole = match trimmed.split_once('.') {
        Some((whole, fraction)) => {
            if fraction.is_empty() || fraction.bytes().any(|b| b != b'0') {
                return None;
            }
            whole
        }
        None => trimmed,
    };
    let (negative, digits) = match whole.as_bytes().first() {
        Some(b'+') => (false, &whole[1..]),
        Some(b'-') => (true, &whole[1..]),
        _ => (false, whole),
    };
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') {
        return None;
    }
    let mut plain = String::with_capacity(digits.len() + 1);
    if negative {
        plain.push('-');
    }
    let mut previous = '\0';
    for c in digits.chars() {
        if c == '_' {
            if previous == '_' {
                return None;
            }
        } else if c.is_ascii_digit() {
            plain.push(c);
        } else {
            return None;
        }
        previous = c;
    }
    plain.parse().ok()
}

/// A pydantic `bool` field in lax mode.
pub(super) fn coerce_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => {
            let float = number.as_f64()?;
            if float == 0.0 {
                Some(false)
            } else if float == 1.0 {
                Some(true)
            } else {
                None
            }
        }
        Value::String(text) => {
            const FALSE: [&str; 6] = ["0", "f", "n", "no", "off", "false"];
            const TRUE: [&str; 6] = ["1", "t", "y", "yes", "on", "true"];
            if FALSE.iter().any(|word| text.eq_ignore_ascii_case(word)) {
                Some(false)
            } else if TRUE.iter().any(|word| text.eq_ignore_ascii_case(word)) {
                Some(true)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// A pydantic `list[str] | None` field. The outer `None` is a validation error.
pub(super) fn coerce_str_list(value: &Value) -> Option<Option<Vec<String>>> {
    match value {
        Value::Null => Some(None),
        Value::Array(items) => items
            .iter()
            .map(coerce_str)
            .collect::<Option<Vec<_>>>()
            .map(Some),
        _ => None,
    }
}

/// A pydantic `list[bool] | None` field. The outer `None` is a validation error.
pub(super) fn coerce_bool_list(value: &Value) -> Option<Option<Vec<bool>>> {
    match value {
        Value::Null => Some(None),
        Value::Array(items) => items
            .iter()
            .map(coerce_bool)
            .collect::<Option<Vec<_>>>()
            .map(Some),
        _ => None,
    }
}
