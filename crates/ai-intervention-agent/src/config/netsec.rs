//! The `network_security` section as the config manager reads and writes it. A port of the
//! validation in `config_modules/network_security.py`.
//!
//! The section does not go through the section model. It has its own rules, because a wrong
//! value here can open the server to the network. Whatever cannot be read leaves the server
//! closed, never open.

use serde_json::{Map, Value};

use super::ip::parse_address;
use super::isofmt::fromisoformat_is_valid;
use super::network::{
    LOOPBACK_ALLOWED_NETWORKS, VALID_BIND_INTERFACES, parse_bind_interface,
    validate_allowed_networks, validate_blocked_ips, validate_trusted_hosts,
    validate_trusted_proxy_hops,
};
use super::pyrepr::{py_str, py_truthy, py_type_name};
use super::sections::section_defaults;
use crate::pycompat::{is_space, strip};

const TOKEN_MIN_LENGTH: usize = 16;
const TOKEN_MAX_LENGTH: usize = 256;

fn removable(c: char) -> bool {
    is_space(c) || u32::from(c) < 0x20
}

/// `api_token`: white space and control characters are removed. A token under 16 characters is
/// no token, and one over 256 characters is cut. A value that is no string is no token.
pub fn clean_api_token(raw: &Value) -> String {
    let Value::String(text) = raw else {
        if !raw.is_null() {
            tracing::warn!(
                "network_security.api_token is not a string ({}), treated as not set",
                py_type_name(raw)
            );
        }
        return String::new();
    };
    let stripped = strip(text);
    if stripped.chars().any(removable) {
        tracing::warn!(
            "network_security.api_token has white space or control characters and was cleaned; \
             generate a new base64url or hex token"
        );
    }
    let mut cleaned: String = stripped.chars().filter(|c| !removable(*c)).collect();
    let length = cleaned.chars().count();
    if length > 0 && length < TOKEN_MIN_LENGTH {
        tracing::warn!(
            "network_security.api_token is shorter than 16 characters, which is not safe; \
             treated as not set"
        );
        cleaned.clear();
    }
    if cleaned.chars().count() > TOKEN_MAX_LENGTH {
        tracing::warn!("network_security.api_token is longer than 256 characters, cut to 256");
        cleaned = cleaned.chars().take(TOKEN_MAX_LENGTH).collect();
    }
    cleaned
}

/// `api_token_rotated_at`: a UTC time in ISO 8601 that ends with `Z` or `+00:00`. Any other
/// value is no value.
pub fn clean_token_rotated_at(raw: &Value) -> String {
    let Value::String(text) = raw else {
        if !raw.is_null() {
            tracing::warn!(
                "network_security.api_token_rotated_at is not a string ({}), treated as not set",
                py_type_name(raw)
            );
        }
        return String::new();
    };
    let stamp = strip(text);
    if stamp.is_empty() {
        return String::new();
    }
    if !(stamp.ends_with('Z') || stamp.ends_with("+00:00")) {
        tracing::warn!(
            "network_security.api_token_rotated_at is not a UTC time (it must end with 'Z' or \
             '+00:00'), treated as not set"
        );
        return String::new();
    }
    if !fromisoformat_is_valid(&stamp.replace('Z', "+00:00")) {
        tracing::warn!(
            "network_security.api_token_rotated_at is not a valid ISO 8601 time, treated as not set"
        );
        return String::new();
    }
    stamp.to_owned()
}

/// `ConfigManager._coerce_bool(value, default)`. Unlike the model rule, an unknown word and a
/// missing value give `default`, and a list or a table is true when it is not empty.
pub fn manager_coerce_bool(value: &Value, default: bool) -> bool {
    match value {
        Value::Bool(on) => *on,
        Value::Null => default,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => {
            let word = strip(text).to_lowercase();
            match word.as_str() {
                "true" | "1" | "yes" | "y" | "on" => true,
                "false" | "0" | "no" | "n" | "off" => false,
                _ => default,
            }
        }
        other => py_truthy(other),
    }
}

/// The section validated, with the old name `enable_access_control` read, the listen address
/// in its canonical spelling, and the token cleaned.
///
/// Unknown keys are not kept. A key the file does not have takes the default. A list that is
/// no list gives loopback only, not the private networks: a typo must not open the network.
pub fn validate_network_security(raw: &Value) -> Map<String, Value> {
    let defaults = section_defaults("network_security").unwrap_or_default();
    let empty = Map::new();
    let raw = raw.as_object().unwrap_or(&empty);
    let null = Value::Null;
    let given_or_default = |key: &str| raw.get(key).or_else(|| defaults.get(key)).unwrap_or(&null);

    let default_bind = Value::from("127.0.0.1");
    let bind_raw = raw
        .get("bind_interface")
        .or_else(|| defaults.get("bind_interface"))
        .unwrap_or(&default_bind);
    let bind_text = Value::String(match bind_raw {
        Value::String(text) => text.clone(),
        other => py_str(other),
    });
    let bind = match parse_bind_interface(&bind_text) {
        None => {
            tracing::warn!(
                "network_security.bind_interface is not valid, 127.0.0.1 is used: {}",
                py_str(bind_raw)
            );
            "127.0.0.1".to_owned()
        }
        Some(parsed) if VALID_BIND_INTERFACES.contains(&parsed.as_str()) => parsed,
        Some(parsed) => parse_address(&parsed).map_or(parsed, |address| address.to_string()),
    };

    let access_default = defaults
        .get("access_control_enabled")
        .unwrap_or(&Value::Bool(true));
    let access_given = raw
        .get("access_control_enabled")
        .or_else(|| raw.get("enable_access_control"))
        .unwrap_or(access_default);
    let access_enabled = manager_coerce_bool(access_given, true);

    let api_token = clean_api_token(given_or_default("api_token"));
    let mut rotated_at = clean_token_rotated_at(given_or_default("api_token_rotated_at"));
    if api_token.is_empty() && !rotated_at.is_empty() {
        tracing::warn!(
            "network_security.api_token is revoked (empty) but api_token_rotated_at has a value; \
             the time is cleared so that no stale state stays"
        );
        rotated_at = String::new();
    }

    let list = |items: Vec<String>| Value::Array(items.into_iter().map(Value::String).collect());
    let mut validated = Map::new();
    validated.insert("bind_interface".into(), Value::String(bind));
    validated.insert(
        "allowed_networks".into(),
        list(validate_allowed_networks(
            given_or_default("allowed_networks"),
            Some(&LOOPBACK_ALLOWED_NETWORKS),
        )),
    );
    validated.insert(
        "blocked_ips".into(),
        list(validate_blocked_ips(given_or_default("blocked_ips"))),
    );
    validated.insert(
        "trusted_hosts".into(),
        list(validate_trusted_hosts(given_or_default("trusted_hosts"))),
    );
    validated.insert(
        "trusted_proxy_hops".into(),
        Value::from(validate_trusted_proxy_hops(given_or_default(
            "trusted_proxy_hops",
        ))),
    );
    validated.insert("access_control_enabled".into(), Value::Bool(access_enabled));
    validated.insert("api_token".into(), Value::String(api_token));
    validated.insert("api_token_rotated_at".into(), Value::String(rotated_at));
    validated
}

/// What holds when the section cannot be read. The last good section if there is one, else
/// the most closed one: listen on this machine only and let this machine in only.
///
/// The server does not know what the user wants, so it opens nothing. A half-saved file in an
/// editor must not empty the block list and let the whole private network in within two
/// seconds.
pub fn network_security_when_unreadable(
    last_good: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    if let Some(good) = last_good {
        return good.clone();
    }
    let mut closed = Map::new();
    closed.insert("bind_interface".into(), Value::from("127.0.0.1"));
    closed.insert(
        "allowed_networks".into(),
        Value::Array(
            LOOPBACK_ALLOWED_NETWORKS
                .iter()
                .map(|network| Value::from(*network))
                .collect(),
        ),
    );
    validate_network_security(&Value::Object(closed))
}
