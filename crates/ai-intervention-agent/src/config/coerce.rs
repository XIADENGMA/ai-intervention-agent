//! The coercions of `shared_types.py`: how a loosely typed setting becomes a bool, a clamped
//! number or a string.
//!
//! A value in `config.toml` or in a REST body can have any JSON type. The Python models run a
//! "before" validator on each field, then let Pydantic check the type. The functions here are
//! the validators and the parts of Pydantic's lax mode that follow them.

use serde_json::Value;

use super::pyrepr::py_str;
use crate::pycompat::{float_from_str, strip};

const TRUE_WORDS: [&str; 5] = ["true", "1", "yes", "y", "on"];
const FALSE_WORDS: [&str; 5] = ["false", "0", "no", "n", "off"];

/// `float(value)`. `None` is `TypeError` or `ValueError`. The result can be infinite or NaN.
pub fn py_float(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(on) => Some(if *on { 1.0 } else { 0.0 }),
        Value::Number(number) => number.as_f64(),
        Value::String(text) => float_from_str(text),
        _ => None,
    }
}

/// `int(float(value))` for a number or numeric text, `int(value)` for a bool. The result is
/// held as a float that has no fraction. `None` is `TypeError`, `ValueError` or `OverflowError`.
fn py_int_of_float(value: &Value) -> Option<f64> {
    if let Value::Bool(on) = value {
        return Some(if *on { 1.0 } else { 0.0 });
    }
    let parsed = py_float(value)?;
    parsed.is_finite().then(|| parsed.trunc())
}

/// `_coerce_bool`: a bool stays, a number is true unless zero, a string is read as a word
/// after it is stripped and lower-cased. Anything else, also a word that is not known, stays.
pub fn coerce_bool(value: &Value) -> Value {
    match value {
        Value::Number(number) => Value::Bool(number.as_f64().is_some_and(|n| n != 0.0)),
        Value::String(text) => {
            let word = strip(text).to_lowercase();
            if TRUE_WORDS.contains(&word.as_str()) {
                Value::Bool(true)
            } else if FALSE_WORDS.contains(&word.as_str()) {
                Value::Bool(false)
            } else {
                value.clone()
            }
        }
        _ => value.clone(),
    }
}

/// What Pydantic's lax `bool` accepts after `_coerce_bool` ran: a bool, or one of its words in
/// any ASCII case with no white space. Only `t` and `f` get here as words, because
/// `_coerce_bool` already turned every other word into a bool.
pub fn lax_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(on) => Some(*on),
        Value::String(text) => {
            let word = text.to_ascii_lowercase();
            match word.as_str() {
                "0" | "f" | "n" | "no" | "off" | "false" => Some(false),
                "1" | "t" | "y" | "on" | "yes" | "true" => Some(true),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `SafeBool`: `_coerce_bool`, then the lax bool check. `None` is a validation error.
pub fn safe_bool(value: &Value) -> Option<bool> {
    lax_bool(&coerce_bool(value))
}

/// `_coerce_str`: `null` stays and everything else becomes `str(v)`.
pub fn coerce_str(value: &Value) -> Value {
    if value.is_null() {
        Value::Null
    } else {
        Value::String(py_str(value))
    }
}

/// `SafeStr`: `_coerce_str`, then the `str` check, which `null` fails.
pub fn safe_str(value: &Value) -> Option<String> {
    match coerce_str(value) {
        Value::String(text) => Some(text),
        _ => None,
    }
}

/// `_clamp_int(min, max, default)`. An unreadable value gives `default`.
pub fn clamp_int(value: &Value, min: i64, max: i64, default: i64) -> i64 {
    match py_int_of_float(value) {
        Some(whole) => whole.clamp(min as f64, max as f64) as i64,
        None => default,
    }
}

/// `_clamp_int_allow_zero(min, max, default)`: zero and below mean off, so they give 0.
pub fn clamp_int_allow_zero(value: &Value, min: i64, max: i64, default: i64) -> i64 {
    match py_int_of_float(value) {
        Some(whole) if whole <= 0.0 => 0,
        Some(whole) => whole.clamp(min as f64, max as f64) as i64,
        None => default,
    }
}

/// `_clamp_float(min, max, default)`, which is `max(min, min(max, v))`. Python's `min` and
/// `max` keep their first argument unless the second beats it. That sends a NaN to `max`, and a
/// `-0.0` to a `min` of zero, which is `0.0`.
pub fn clamp_float(value: &Value, min: f64, max: f64, default: f64) -> f64 {
    let Some(number) = py_float(value) else {
        return default;
    };
    let capped = if number < max { number } else { max };
    if capped > min { capped } else { min }
}
