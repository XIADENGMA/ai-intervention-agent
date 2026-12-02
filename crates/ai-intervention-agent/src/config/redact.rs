//! Hiding secrets. Two rules exist, as in Python: one for the `--print-config` output and one
//! for log lines about a changed setting.

use serde_json::{Map, Value};

use super::pyrepr::py_str;

/// A key that holds one of these, with `_` and `-` removed and in lower case, is a secret.
pub const SENSITIVE_KEY_SUBSTRINGS: [&str; 22] = [
    "device_key",
    "device-key",
    "api_key",
    "api-key",
    "apikey",
    "auth_token",
    "auth-token",
    "token",
    "password",
    "passwd",
    "secret",
    "private_key",
    "private-key",
    "client_secret",
    "client-secret",
    "webhook_url",
    "webhook-url",
    "bot_token",
    "bot-token",
    "session_key",
    "session-key",
    "credential",
];

pub const REDACTED_VALUE: &str = "***REDACTED***";

fn normalized(text: &str) -> String {
    text.to_lowercase().replace(['_', '-'], "")
}

/// Whether a key names a secret.
pub fn is_sensitive_key(key: &str) -> bool {
    let key = normalized(key);
    SENSITIVE_KEY_SUBSTRINGS
        .iter()
        .any(|needle| key.contains(&normalized(needle)))
}

/// `value` with the value of every secret key, at any depth, replaced by [`REDACTED_VALUE`].
pub fn redact_sensitive(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| {
                    let shown = if is_sensitive_key(key) {
                        Value::from(REDACTED_VALUE)
                    } else {
                        redact_sensitive(item)
                    };
                    (key.clone(), shown)
                })
                .collect::<Map<String, Value>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_sensitive).collect()),
        other => other.clone(),
    }
}

/// The narrower rule of the config manager for log lines.
pub fn is_sensitive_config_key(key: &str) -> bool {
    let lowered = key.to_lowercase();
    [
        "device_key",
        "devicekey",
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "private_key",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
}

/// A value as a log line may show it: a secret hidden, a long text cut to 200 characters.
pub fn sanitize_config_value_for_log(key: &str, value: &Value) -> String {
    if is_sensitive_config_key(key) {
        return "<redacted>".to_owned();
    }
    let text = py_str(value);
    if text.chars().count() <= 200 {
        text
    } else {
        let head: String = text.chars().take(200).collect();
        format!("{head}...")
    }
}
