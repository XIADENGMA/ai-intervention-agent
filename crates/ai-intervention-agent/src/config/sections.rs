//! Validation of one `[section]` of the config. A port of the section models in
//! `shared_types.py` and of `ConfigManager._validate_section`.
//!
//! Each field has a rule that turns any JSON value into the value the field holds. Most rules
//! cannot fail: a bad number is clamped or becomes the default. A rule that can fail (a bool
//! that reads as no bool, a string list with a number in it) makes only that key take its default.
//! The other keys of the section stay as they are. Keys without a field are kept in the order
//! the file has them, after the fields.

use serde_json::{Map, Value};

use super::coerce::{clamp_float, clamp_int, clamp_int_allow_zero, safe_bool, safe_str};
use super::dirs::{normalize_image_dirs, normalize_skill_dirs};
use super::model::{
    Config, FeedbackConfig, MdnsConfig, NetworkSecurityConfig, NotificationConfig, WebUiConfig,
};
use super::network::validate_trusted_proxy_hops;
use super::prompt_switching::{
    normalize_resubmit_followups, normalize_resubmit_mode, normalize_suffix_presets,
};
use crate::notify::bark_options::{
    BARK_LINE_MAX, as_flag, normalize_bark_image, normalize_bark_is_archive, normalize_bark_level,
    normalize_bark_line, normalize_bark_sound, normalize_bark_ttl, normalize_bark_volume,
};

/// The sections that have a model, in the order of the file.
pub const SECTION_NAMES: [&str; 5] = [
    "notification",
    "web_ui",
    "mdns",
    "network_security",
    "feedback",
];

/// How a field turns a value into what it holds.
#[derive(Debug, Clone, Copy)]
enum Rule {
    /// `SafeBool`.
    Bool,
    /// `SafeStr`.
    Text,
    /// `_clamp_int(min, max, default)`.
    Int(i64, i64, i64),
    /// `_clamp_int_allow_zero(min, max, default)`.
    IntOrOff(i64, i64, i64),
    /// `_clamp_float(min, max, default)`.
    Float(f64, f64, f64),
    BarkLevel,
    BarkVolume,
    BarkSound,
    BarkFlag,
    BarkLine,
    BarkIsArchive,
    BarkTtl,
    BarkImage,
    /// `SafeBool | str`.
    BoolOrText,
    /// `list[str]` with no coercion.
    TextList,
    TrustedHops,
    ResubmitFollowups,
    ResubmitMode,
    SuffixPresets,
    SkillDirs,
    ImageDirs,
}

type Fields = &'static [(&'static str, Rule)];

const NOTIFICATION: Fields = &[
    ("enabled", Rule::Bool),
    ("debug", Rule::Bool),
    ("web_enabled", Rule::Bool),
    ("auto_request_permission", Rule::Bool),
    ("web_icon", Rule::Text),
    ("web_timeout", Rule::Int(1, 600_000, 5000)),
    ("system_enabled", Rule::Bool),
    ("macos_native_enabled", Rule::Bool),
    ("sound_enabled", Rule::Bool),
    ("sound_mute", Rule::Bool),
    ("sound_file", Rule::Text),
    ("sound_volume", Rule::Int(0, 100, 80)),
    ("mobile_optimized", Rule::Bool),
    ("mobile_vibrate", Rule::Bool),
    ("retry_count", Rule::Int(0, 10, 3)),
    ("retry_delay", Rule::Int(0, 60, 2)),
    ("bark_enabled", Rule::Bool),
    ("bark_url", Rule::Text),
    ("bark_device_key", Rule::Text),
    ("bark_icon", Rule::Text),
    ("bark_action", Rule::Text),
    ("bark_timeout", Rule::Int(1, 300, 10)),
    ("bark_url_template", Rule::Text),
    ("bark_level", Rule::BarkLevel),
    ("bark_volume", Rule::BarkVolume),
    ("bark_sound", Rule::BarkSound),
    ("bark_call", Rule::BarkFlag),
    ("bark_group", Rule::BarkLine),
    ("bark_is_archive", Rule::BarkIsArchive),
    ("bark_ttl", Rule::BarkTtl),
    ("bark_subtitle", Rule::BarkLine),
    ("bark_image", Rule::BarkImage),
    ("bark_markdown", Rule::BarkFlag),
    ("bark_retract", Rule::BarkFlag),
];

const WEB_UI: Fields = &[
    ("host", Rule::Text),
    ("port", Rule::Int(1, 65535, 8080)),
    ("language", Rule::Text),
    ("debug", Rule::Bool),
    ("http_request_timeout", Rule::Int(1, 600, 30)),
    ("http_max_retries", Rule::Int(0, 20, 3)),
    ("http_retry_delay", Rule::Float(0.0, 60.0, 1.0)),
    ("log_level", Rule::Text),
    ("external_base_url", Rule::Text),
    ("ios_a2hs_hint_dismissed", Rule::Bool),
    ("replace_older_web_ui", Rule::Bool),
];

const MDNS: Fields = &[
    ("enabled", Rule::BoolOrText),
    ("hostname", Rule::Text),
    ("service_name", Rule::Text),
    ("auto_refresh", Rule::Bool),
];

const NETWORK_SECURITY: Fields = &[
    ("bind_interface", Rule::Text),
    ("allowed_networks", Rule::TextList),
    ("blocked_ips", Rule::TextList),
    ("trusted_hosts", Rule::TextList),
    ("trusted_proxy_hops", Rule::TrustedHops),
    ("access_control_enabled", Rule::Bool),
    ("api_token", Rule::Text),
    ("api_token_rotated_at", Rule::Text),
];

const FEEDBACK: Fields = &[
    ("backend_max_wait", Rule::Int(10, 7200, 600)),
    ("frontend_countdown", Rule::IntOrOff(10, 3600, 240)),
    ("resubmit_prompt", Rule::Text),
    ("resubmit_followups", Rule::ResubmitFollowups),
    ("resubmit_mode", Rule::ResubmitMode),
    ("prompt_suffix", Rule::Text),
    ("prompt_suffix_presets", Rule::SuffixPresets),
    ("skill_dirs", Rule::SkillDirs),
    ("local_image_dirs", Rule::ImageDirs),
];

fn fields(section: &str) -> Option<Fields> {
    match section {
        "notification" => Some(NOTIFICATION),
        "web_ui" => Some(WEB_UI),
        "mdns" => Some(MDNS),
        "network_security" => Some(NETWORK_SECURITY),
        "feedback" => Some(FEEDBACK),
        _ => None,
    }
}

fn texts(items: Vec<String>) -> Value {
    Value::Array(items.into_iter().map(Value::String).collect())
}

/// The value a field holds after its rule ran on `value`. `None` is a value the field cannot
/// read.
fn apply(rule: Rule, value: &Value) -> Option<Value> {
    Some(match rule {
        Rule::Bool => Value::Bool(safe_bool(value)?),
        Rule::Text => Value::String(safe_str(value)?),
        Rule::Int(min, max, default) => Value::from(clamp_int(value, min, max, default)),
        Rule::IntOrOff(min, max, default) => {
            Value::from(clamp_int_allow_zero(value, min, max, default))
        }
        Rule::Float(min, max, default) => Value::from(clamp_float(value, min, max, default)),
        Rule::BarkLevel => Value::String(normalize_bark_level(value)),
        Rule::BarkVolume => Value::from(normalize_bark_volume(value)),
        Rule::BarkSound => Value::String(normalize_bark_sound(value)),
        Rule::BarkFlag => Value::Bool(as_flag(value)),
        Rule::BarkLine => Value::String(normalize_bark_line(value, BARK_LINE_MAX)),
        Rule::BarkIsArchive => Value::String(normalize_bark_is_archive(value)),
        Rule::BarkTtl => Value::from(normalize_bark_ttl(value)),
        Rule::BarkImage => Value::String(normalize_bark_image(value)),
        Rule::BoolOrText => mdns_enabled(value)?,
        Rule::TextList => {
            let Value::Array(items) = value else {
                return None;
            };
            if !items.iter().all(Value::is_string) {
                return None;
            }
            value.clone()
        }
        Rule::TrustedHops => Value::from(validate_trusted_proxy_hops(value)),
        Rule::ResubmitFollowups => texts(normalize_resubmit_followups(value)),
        Rule::ResubmitMode => Value::String(normalize_resubmit_mode(value)),
        Rule::SuffixPresets => Value::Array(
            normalize_suffix_presets(value)
                .into_iter()
                .map(Value::Object)
                .collect(),
        ),
        Rule::SkillDirs => texts(normalize_skill_dirs(value)),
        Rule::ImageDirs => texts(normalize_image_dirs(value)),
    })
}

/// `mdns.enabled`, a union of `SafeBool` and `str`. A value that reads as a bool is a bool. A
/// string that does not stays text, also `"T"`, which only the lax bool rule would accept.
fn mdns_enabled(value: &Value) -> Option<Value> {
    match super::coerce::coerce_bool(value) {
        Value::Bool(on) => Some(Value::Bool(on)),
        _ => value.is_string().then(|| value.clone()),
    }
}

/// The defaults of a section as the model dumps them. `None` for a name that has no model.
pub fn section_defaults(section: &str) -> Option<Map<String, Value>> {
    let value = match section {
        "notification" => serde_json::to_value(NotificationConfig::default()),
        "web_ui" => serde_json::to_value(WebUiConfig::default()),
        "mdns" => serde_json::to_value(MdnsConfig::default()),
        "network_security" => serde_json::to_value(NetworkSecurityConfig::default()),
        "feedback" => serde_json::to_value(FeedbackConfig::default()),
        _ => return None,
    };
    match value {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// The defaults of every section, as `_get_default_config` dumps them.
pub fn default_config() -> Map<String, Value> {
    SECTION_NAMES
        .iter()
        .filter_map(|name| {
            section_defaults(name).map(|defaults| ((*name).to_owned(), Value::Object(defaults)))
        })
        .collect()
}

/// A validated section and the keys that took their default because their value was unreadable.
#[derive(Debug, Clone, PartialEq)]
pub struct Validated {
    pub values: Map<String, Value>,
    /// In alphabetical order, as the Python log line lists them.
    pub unreadable: Vec<String>,
}

/// `_validate_section`. `raw` that is not a table is an empty one. A section without a model
/// is returned as it is. The log line names the keys and never the values: a value may be a key
/// or a token.
pub fn validate_section_detailed(section: &str, raw: &Value) -> Validated {
    let empty = Map::new();
    let raw = raw.as_object().unwrap_or(&empty);
    let Some(rules) = fields(section) else {
        return Validated {
            values: raw.clone(),
            unreadable: Vec::new(),
        };
    };
    let defaults = section_defaults(section).unwrap_or_default();
    let mut values = Map::new();
    let mut unreadable = Vec::new();
    for (name, rule) in rules {
        let value = match raw.get(*name) {
            None => None,
            Some(given) => {
                let applied = apply(*rule, given);
                if applied.is_none() {
                    unreadable.push((*name).to_owned());
                }
                applied
            }
        };
        let kept = value.or_else(|| defaults.get(*name).cloned());
        if let Some(kept) = kept {
            values.insert((*name).to_owned(), kept);
        }
    }
    for (key, value) in raw {
        if !rules.iter().any(|(name, _)| name == key) {
            values.insert(key.clone(), value.clone());
        }
    }
    unreadable.sort();
    if !unreadable.is_empty() {
        tracing::warn!(
            "section '{section}': the values of {unreadable:?} cannot be read, these keys use \
             their defaults and the rest is not affected; check the config file"
        );
    }
    Validated { values, unreadable }
}

pub fn validate_section(section: &str, raw: &Value) -> Map<String, Value> {
    validate_section_detailed(section, raw).values
}

fn typed<T: serde::de::DeserializeOwned + Default>(section: &str, values: Option<&Value>) -> T {
    let Some(values) = values else {
        return T::default();
    };
    serde_json::from_value(values.clone()).unwrap_or_else(|error| {
        tracing::warn!("section '{section}' does not fit its typed form ({error}), defaults used");
        T::default()
    })
}

/// The typed config from sections that went through [`validate_section`].
pub fn typed_config(sections: &Map<String, Value>) -> Config {
    Config {
        notification: typed("notification", sections.get("notification")),
        web_ui: typed("web_ui", sections.get("web_ui")),
        mdns: typed("mdns", sections.get("mdns")),
        network_security: typed("network_security", sections.get("network_security")),
        feedback: typed("feedback", sections.get("feedback")),
    }
}
