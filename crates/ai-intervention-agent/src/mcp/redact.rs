//! Hiding secrets in the output of `--print-config`.
//!
//! A key is secret when its name, in lower case and without `_` and `-`, holds one of the
//! words below. The value of such a key is replaced by a marker, whatever its type.

use serde_json::{Map, Value};

pub const REDACTED_VALUE: &str = "***REDACTED***";

const SENSITIVE_KEY_SUBSTRINGS: [&str; 22] = [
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

fn normalize(text: &str) -> String {
    text.to_lowercase().replace(['_', '-'], "")
}

/// Whether a key of the configuration holds a secret.
pub fn is_sensitive_key(key: &str) -> bool {
    let normalized = normalize(key);
    SENSITIVE_KEY_SUBSTRINGS
        .iter()
        .any(|needle| normalized.contains(&normalize(needle)))
}

/// A copy of `value` in which the value of every secret key, at any depth, is the marker.
pub fn redact_sensitive(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                if is_sensitive_key(key) {
                    out.insert(key.clone(), Value::String(REDACTED_VALUE.to_owned()));
                } else {
                    out.insert(key.clone(), redact_sensitive(item));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(redact_sensitive).collect()),
        other => other.clone(),
    }
}
