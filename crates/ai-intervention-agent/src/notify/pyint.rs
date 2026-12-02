//! `int(value)` for a loosely typed JSON value, as CPython does it.
//!
//! Settings and event fields come from a config file, a REST call or a hand-edited TOML file.
//! The Python code runs `int()` on them and falls back to a default when that fails. The result
//! is saturated to the `i64` range. Every caller clamps to a small range, so a larger integer
//! would give the same answer.

use serde_json::Value;

use crate::pycompat::{decimal_digit, is_space};

/// CPython refuses to read a string of more digits than this (`sys.int_info.default_max_str_digits`).
const MAX_STR_DIGITS: usize = 4300;

/// The white space that CPython's number parser skips. It is the ASCII set only: the text was
/// mapped before, so other Unicode white space is a plain space by now.
const ASCII_SPACE: [char; 6] = [' ', '\t', '\n', '\u{0b}', '\u{0c}', '\r'];

/// `int(value)`. `None` is Python's `TypeError` or `ValueError`: `null`, a list, an object, a
/// string that is not an integer, or a string with too many digits.
pub(crate) fn int_from_value(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(on) => Some(i64::from(*on)),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                Some(int)
            } else if number.as_u64().is_some() {
                Some(i64::MAX)
            } else {
                let float = number.as_f64()?;
                float.is_finite().then(|| float.trunc() as i64)
            }
        }
        Value::String(text) => int_from_str(text),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// `int(text)` for a `str`.
fn int_from_str(text: &str) -> Option<i64> {
    // CPython copies the characters below U+007F. From there up it turns white space into
    // spaces and decimal digits into ASCII digits, and any other character ends the number.
    let mut mapped = String::with_capacity(text.len());
    for c in text.chars() {
        if u32::from(c) < 127 {
            mapped.push(c);
        } else if is_space(c) {
            mapped.push(' ');
        } else {
            mapped.push(char::from(b'0' + decimal_digit(c)?));
        }
    }
    let trimmed = mapped.trim_matches(ASCII_SPACE);
    let (negative, digits) = match trimmed.as_bytes().first() {
        Some(b'-') => (true, &trimmed[1..]),
        Some(b'+') => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let mut magnitude: u64 = 0;
    let mut count = 0usize;
    let mut previous = '_';
    for c in digits.chars() {
        if c == '_' {
            // An underscore sits between two digits, never first and never twice in a row.
            if previous == '_' {
                return None;
            }
        } else {
            let digit = c.to_digit(10)?;
            count += 1;
            magnitude = magnitude
                .saturating_mul(10)
                .saturating_add(u64::from(digit));
        }
        previous = c;
    }
    if count == 0 || previous == '_' || count > MAX_STR_DIGITS {
        return None;
    }
    Some(if negative {
        i64::try_from(magnitude).map_or(i64::MIN, |n| -n)
    } else {
        i64::try_from(magnitude).unwrap_or(i64::MAX)
    })
}
