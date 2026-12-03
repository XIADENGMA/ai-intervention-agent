//! What the sending routes share: the number reader of `notification.py`, the language of an
//! answer and the settings refresh that each sender does first.

use serde_json::Value;

use crate::i18n;
use crate::pycompat;
use crate::web::environ::RequestFacts;
use crate::web::state::AppState;

/// The exception that Python's `float(value)` raises for a value it cannot read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatError {
    /// `TypeError`: `null`, a list or an object.
    Type,
    /// `ValueError`: a string that is no number.
    Value,
}

/// `_float_even_when_too_big`: `float(value)`.
///
/// Python also turns an integer too large for a float into infinity. A JSON integer wider than
/// 64 bits never gets here, because the body parser refuses it, so a number is always in range.
pub fn float_even_when_too_big(value: &Value) -> Result<f64, FloatError> {
    match value {
        Value::Bool(flag) => Ok(f64::from(u8::from(*flag))),
        Value::Number(number) => Ok(number.as_f64().unwrap_or(f64::NAN)),
        Value::String(text) => pycompat::float_from_str(text).ok_or(FloatError::Value),
        Value::Null | Value::Array(_) | Value::Object(_) => Err(FloatError::Type),
    }
}

/// The language of the answer, as `msg()` picks it inside a request: the `Accept-Language`
/// header, then `web_ui.language`, then English.
pub fn request_language(state: &AppState, facts: &RequestFacts) -> &'static str {
    let configured = state.config.snapshot().web_ui.language.clone();
    i18n::detect_request_lang(facts.view.header("accept-language"), &configured)
}

/// `notification_manager.refresh_config_from_file()`.
///
/// The senders judge by the settings in force, so each starts by loading the `[notification]`
/// section again. Here the configuration handle is that file.
pub fn refresh_settings(state: &AppState) {
    state
        .notifier
        .apply_config(state.config.snapshot().notification.clone());
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_boolean_is_one_or_zero() {
        assert_eq!(float_even_when_too_big(&json!(true)), Ok(1.0));
        assert_eq!(float_even_when_too_big(&json!(false)), Ok(0.0));
    }

    #[test]
    fn a_numeric_string_is_read_and_another_is_a_value_error() {
        assert_eq!(float_even_when_too_big(&json!(" 2.5 ")), Ok(2.5));
        assert_eq!(float_even_when_too_big(&json!("1e999")), Ok(f64::INFINITY));
        assert_eq!(
            float_even_when_too_big(&json!("loud")),
            Err(FloatError::Value)
        );
    }

    #[test]
    fn a_value_with_no_number_in_it_is_a_type_error() {
        for value in [json!(null), json!([1]), json!({"a": 1})] {
            assert_eq!(float_even_when_too_big(&value), Err(FloatError::Type));
        }
    }

    #[test]
    fn the_refresh_loads_the_saved_settings_into_the_manager() {
        let mut config = crate::config::Config::default();
        config.notification.retry_count = 7;
        let state = AppState::for_tests_on("127.0.0.1", 8081, config);
        assert_eq!(state.notifier.config().retry_count, 3);
        refresh_settings(&state);
        assert_eq!(state.notifier.config().retry_count, 7);
    }
}
