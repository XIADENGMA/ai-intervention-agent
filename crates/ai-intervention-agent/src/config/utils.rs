//! Small helpers for settings. A port of `config_utils.py` without the file writers, which are
//! in `files.rs`.

use std::fmt::Display;

use serde_json::{Map, Value};

use crate::pycompat::strip;

/// `value` held to `min..=max`, with a warning when it had to move. A NaN passes through,
/// because it is neither below nor above a bound.
pub fn clamp_value<T: PartialOrd + Display + Copy>(
    value: T,
    min: T,
    max: T,
    field_name: &str,
    log_warning: bool,
) -> T {
    if value < min {
        if log_warning {
            tracing::warn!("{field_name} ({value}) is below the minimum {min}, adjusted");
        }
        return min;
    }
    if value > max {
        if log_warning {
            tracing::warn!("{field_name} ({value}) is above the maximum {max}, adjusted");
        }
        return max;
    }
    value
}

/// The value of `new_key`, else of `old_key`, else `default`. An empty `old_key` is no key.
pub fn get_compat_config(
    config: &Map<String, Value>,
    new_key: &str,
    old_key: Option<&str>,
    default: Value,
) -> Value {
    if let Some(value) = config.get(new_key) {
        return value.clone();
    }
    if let Some(old) = old_key
        && !old.is_empty()
        && let Some(value) = config.get(old)
    {
        return value.clone();
    }
    default
}

/// Old key names and the names that replace them: section, old name, new name.
pub const LEGACY_KEY_ALIASES: [(&str, &str, &str); 5] = [
    ("feedback", "timeout", "backend_max_wait"),
    ("feedback", "auto_resubmit_timeout", "frontend_countdown"),
    ("web_ui", "max_retries", "http_max_retries"),
    ("web_ui", "retry_delay", "http_retry_delay"),
    ("web_ui", "timeout", "http_request_timeout"),
];

/// Copy the value of an old key to the new key when the file has only the old one.
///
/// `config` is the sections as read from the file, before the defaults are merged. After the
/// merge every new key is present with its default and "the new key was not written" can no
/// longer be told. A new key that is in the file, even with its default, stays. The old key
/// stays too, so the file is not rewritten. A section that is not a table is skipped. Returns
/// the aliases applied.
pub fn apply_legacy_key_aliases(
    config: &mut Map<String, Value>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let mut applied = Vec::new();
    for (section_name, old_key, new_key) in LEGACY_KEY_ALIASES {
        let Some(Value::Object(section)) = config.get_mut(section_name) else {
            continue;
        };
        if section.contains_key(old_key) && !section.contains_key(new_key) {
            let value = section[old_key].clone();
            section.insert(new_key.to_owned(), value);
            applied.push((section_name, old_key, new_key));
            tracing::info!(
                "{section_name}.{old_key} is an old name and is read as {section_name}.{new_key} \
                 because the file has no {new_key}; use the new name"
            );
        }
    }
    applied
}

/// `value` when it is one of `valid_values`, else `default`.
pub fn validate_enum_value(
    value: &str,
    valid_values: &[&str],
    field_name: &str,
    default: &str,
) -> String {
    if valid_values.contains(&value) {
        return value.to_owned();
    }
    tracing::warn!(
        "{field_name} '{value}' is not valid, valid values are {valid_values:?}, \
         '{default}' is used"
    );
    default.to_owned()
}

/// `value` cut to `max_length` characters. An empty or blank value gives `default` when there
/// is one, else the value itself, or `""` for `None`.
pub fn truncate_string(
    value: Option<&str>,
    max_length: usize,
    field_name: &str,
    default: Option<&str>,
    log_warning: bool,
) -> String {
    let blank = value.is_none_or(|text| strip(text).is_empty());
    if blank {
        if let Some(default) = default {
            if log_warning {
                tracing::warn!("{field_name} is empty, the default is used");
            }
            return default.to_owned();
        }
        return value.unwrap_or("").to_owned();
    }
    let text = value.unwrap_or("");
    let length = text.chars().count();
    if length > max_length {
        if log_warning {
            tracing::warn!("{field_name} is too long ({length}>{max_length}), truncated");
        }
        return text.chars().take(max_length).collect();
    }
    text.to_owned()
}
