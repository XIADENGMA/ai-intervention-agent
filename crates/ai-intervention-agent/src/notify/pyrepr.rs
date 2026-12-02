//! `repr()`, `ascii()` and `str()` as CPython prints them.
//!
//! Some stored texts hold Python's own output: the error detail of a Bark answer is
//! `str(response.json())`, and the last error of a channel is `str(event.metadata["bark_error"])`.
//! Those are the dict and list forms with single quotes, `True`, `None` and the escapes of
//! `repr(str)`. The settings page shows the text, so it must read the same.

use serde_json::Value;
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::pycompat::float_repr;

/// `str.isprintable()` for one character. Space is printable. Control, format, surrogate,
/// private use, unassigned and every separator except space are not.
fn is_printable(c: char) -> bool {
    if c == ' ' {
        return true;
    }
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

/// `\xNN`, `\uNNNN` or `\UNNNNNNNN`, whichever is the shortest that holds the code point.
fn escape_code_point(out: &mut String, c: char) {
    let code = u32::from(c);
    if code <= 0xff {
        out.push_str(&format!("\\x{code:02x}"));
    } else if code <= 0xffff {
        out.push_str(&format!("\\u{code:04x}"));
    } else {
        out.push_str(&format!("\\U{code:08x}"));
    }
}

fn quoted(text: &str, ascii_only: bool) -> String {
    // A single quote in the text, and no double quote, switches the delimiter.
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
            ' '..='~' => out.push(c),
            _ if c.is_ascii() => escape_code_point(&mut out, c),
            _ if !ascii_only && is_printable(c) => out.push(c),
            _ => escape_code_point(&mut out, c),
        }
    }
    out.push(quote);
    out
}

/// `repr(text)`.
pub fn repr_str(text: &str) -> String {
    quoted(text, false)
}

/// `ascii(text)`: like `repr`, with every character above U+007F escaped.
pub fn ascii_str(text: &str) -> String {
    quoted(text, true)
}

/// `repr(value)` for a value that `json.loads` made.
pub fn repr_value(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                int.to_string()
            } else if let Some(int) = number.as_u64() {
                int.to_string()
            } else {
                float_repr(number.as_f64().unwrap_or_default())
            }
        }
        Value::String(text) => repr_str(text),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(repr_value).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Object(map) => {
            let parts: Vec<String> = map
                .iter()
                .map(|(key, item)| format!("{}: {}", repr_str(key), repr_value(item)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}

/// `str(value)`: a string as it is, anything else as `repr`.
pub fn str_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => repr_value(other),
    }
}
