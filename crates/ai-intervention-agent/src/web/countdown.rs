//! The auto-resubmit countdown that a request names.
//!
//! `POST /api/tasks` and `POST /api/update` take the countdown as loosely typed JSON, run
//! `int()` on it and clamp the result with `validate_auto_resubmit_timeout`. A request that names
//! none gets the default of the configuration.

use serde_json::Value;

use crate::config::Config;
use crate::config::network::validate_auto_resubmit_timeout;
use crate::config::pyint::parse_int;
use crate::pycompat::decimal_digit;

/// CPython refuses to read a string of more digits than this (`sys.int_info.default_max_str_digits`).
const MAX_STR_DIGITS: usize = 4300;

/// `int(value)` for a value that came out of JSON. `None` is the `TypeError` or `ValueError` of
/// Python: `null`, a list, an object, a string that is no integer, or a string of too many
/// digits. A number beyond the `i64` range saturates. Both callers clamp to a few thousand, so a
/// larger integer would give the same answer.
pub fn int_from_value(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(on) => Some(i64::from(*on)),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|_| i64::MAX))
            .or_else(|| {
                number
                    .as_f64()
                    .filter(|float| float.is_finite())
                    .map(|float| float.trunc() as i64)
            }),
        Value::String(text) => int_from_text(text),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// `int(text)`. The digit limit counts every digit of the text, leading zeros and digits of other
/// scripts included, and no underscore or sign.
fn int_from_text(text: &str) -> Option<i64> {
    let parsed = parse_int(text)?;
    let digits = text
        .chars()
        .filter(|&c| decimal_digit(c).is_some())
        .take(MAX_STR_DIGITS + 1)
        .count();
    if digits > MAX_STR_DIGITS {
        return None;
    }
    Some(i64::try_from(parsed).unwrap_or(if parsed < 0 { i64::MIN } else { i64::MAX }))
}

/// `_get_default_auto_resubmit_timeout_from_config` over a typed snapshot: the countdown of a task
/// that names none. A handle with a manager reads its own table first, through
/// `config_sync::default_auto_resubmit_timeout`, and gets the same number from a validated one.
pub fn default_auto_resubmit_timeout(config: &Config) -> i64 {
    validate_auto_resubmit_timeout(config.feedback.frontend_countdown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with_countdown(value: i64) -> Config {
        let mut config = Config::default();
        config.feedback.frontend_countdown = value;
        config
    }

    #[test]
    fn the_default_countdown_is_off_or_held_between_the_limits() {
        let cases = [
            (i64::MIN, 0),
            (-5, 0),
            (0, 0),
            (1, 10),
            (9, 10),
            (10, 10),
            (240, 240),
            (3600, 3600),
            (3601, 3600),
            (i64::MAX, 3600),
        ];
        for (setting, want) in cases {
            assert_eq!(
                default_auto_resubmit_timeout(&config_with_countdown(setting)),
                want,
                "{setting}"
            );
        }
    }
}
