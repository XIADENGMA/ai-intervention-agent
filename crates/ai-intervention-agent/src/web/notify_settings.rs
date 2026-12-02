//! The rules of the settings routes: how the JSON body of a request becomes a change of the
//! notification settings or of the feedback settings.
//!
//! Port of the logic in `update_notification_config`, `get_feedback_prompts_api`,
//! `update_feedback_config` and `reset_feedback_config` of `web_ui_routes/notification.py`,
//! without the HTTP and the I/O. A route in `web::routes::notify` reads the section, asks one of
//! the `plan_*` functions what to do, and carries the plan out. Every function here is pure, so a
//! vector can feed it what the Python route was given.
//!
//! A body value has any JSON type. The Python route runs it through `float()`, `int()`, `str()`
//! and Pydantic's `bool`, and falls back to the old setting when a number cannot be read. The
//! same coercions are ported here one by one.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::config::coerce::{lax_bool, py_float};
use crate::config::model::{FeedbackConfig, NotificationConfig};
use crate::config::prompt_switching::{
    self, PROMPT_TEXT_MAX_LENGTH, RESUBMIT_MODE_DEFAULT, normalize_resubmit_followups,
    normalize_resubmit_mode, normalize_suffix_presets,
};
use crate::config::pyint::parse_int;
use crate::config::pyrepr::{py_str, py_truthy};
use crate::config::utils::{clamp_value, truncate_string};
use crate::constants::{
    AUTO_RESUBMIT_TIMEOUT_DEFAULT, AUTO_RESUBMIT_TIMEOUT_MAX, AUTO_RESUBMIT_TIMEOUT_MIN,
    FEEDBACK_TIMEOUT_DEFAULT,
};
use crate::notify::bark_options::{camel_case_name, normalize_option, unusable_option_fields};
use crate::pycompat::{decimal_digit, strip};

use super::body::fields_that_are_not_text;

/// The most digits that `int()` reads from a text (`sys.int_info.default_max_str_digits`). A text
/// with more is a `ValueError`, also when every character is a digit.
const MAX_INT_DIGITS: usize = 4300;

/// The range that the route holds the volume and the timeout to.
const SOUND_VOLUME_RANGE: (i64, i64) = (0, 100);
const WEB_TIMEOUT_RANGE: (i64, i64) = (1, 600_000);

/// `int(value)` for a JSON value. `None` is Python's `TypeError`, `ValueError` or
/// `OverflowError`: `null`, a list or an object, a text that is no integer or has too many
/// digits, and a float that is infinite or NaN.
///
/// A float is cut towards zero. A number beyond 128 bits stops at the limit of `i128`, which no
/// range of a setting reaches.
pub fn python_int(value: &Value) -> Option<i128> {
    match value {
        Value::Bool(on) => Some(i128::from(*on)),
        Value::Number(number) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from))
            .or_else(|| {
                let float = number.as_f64()?;
                float.is_finite().then(|| float.trunc() as i128)
            }),
        Value::String(text) => {
            let digits = text
                .chars()
                .filter(|c| c.is_ascii_digit() || decimal_digit(*c).is_some())
                .count();
            if digits > MAX_INT_DIGITS {
                return None;
            }
            parse_int(text)
        }
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// What Pydantic accepts for a plain `bool` field of the notification manager, in lax mode: a
/// bool, the integers 0 and 1, the floats 0.0 and 1.0, and the words `0 f n no off false` and
/// `1 t y yes on true` in any ASCII case with no white space around them.
///
/// The manager has no `_coerce_bool` in front of its fields, which the section model has, so
/// `"maybe"`, `null`, a list, `2` and `" true"` are refused where the section would read them.
pub fn pydantic_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(0.0) => Some(false),
            Some(1.0) => Some(true),
            _ => None,
        },
        other => lax_bool(other),
    }
}

/// `int(clamp_value(float(raw), min, max))`. `None` is a `TypeError` or a `ValueError`: a value
/// that `float()` refuses, or a NaN, which no bound moves and `int()` refuses.
fn clamped_int(raw: &Value, (min, max): (i64, i64)) -> Option<i64> {
    let number = py_float(raw)?;
    if number.is_nan() {
        return None;
    }
    // A float outside the range goes to the bound, and one inside is cut towards zero.
    Some(number.clamp(min as f64, max as f64).trunc() as i64)
}

/// `int(notification_config.get(key, default))`: the number that a value which cannot be read
/// leaves as it is. `None` when the section's own value is no number either, which makes Python
/// raise inside its `except` block and the route answer `500`. A number beyond 64 bits that
/// `int()` takes counts as unreadable here, because the typed config cannot hold it.
fn kept_int(section: &Map<String, Value>, key: &str, default: i64) -> Option<i64> {
    match section.get(key) {
        None => Some(default),
        Some(value) => python_int(value).and_then(|number| i64::try_from(number).ok()),
    }
}

/// `normalize_sound_volume`: 0 to 100, as a whole number. A value that is no number keeps the
/// volume of `section`.
pub fn normalize_sound_volume(raw: &Value, section: &Map<String, Value>) -> Option<i64> {
    clamped_int(raw, SOUND_VOLUME_RANGE).or_else(|| kept_int(section, "sound_volume", 80))
}

/// `normalize_web_timeout`: 1 to 600000 milliseconds. A value that is no number keeps the
/// timeout of `section`.
pub fn normalize_web_timeout(raw: &Value, section: &Map<String, Value>) -> Option<i64> {
    clamped_int(raw, WEB_TIMEOUT_RANGE).or_else(|| kept_int(section, "web_timeout", 5000))
}

/// `normalize_string`: `null` is the empty text and everything else is `str(value)`, so `true`
/// is `True` and `1.0` is `1.0`.
pub fn normalize_string(raw: &Value) -> String {
    if raw.is_null() {
        String::new()
    } else {
        py_str(raw)
    }
}

/// `normalize_pasted_string`: [`normalize_string`] without the white space at the ends. Text
/// copied from a chat or a note often has some.
pub fn normalize_pasted_string(raw: &Value) -> String {
    strip(&normalize_string(raw)).to_owned()
}

/// How the value of a setting is made from what the body holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// The raw value goes to the manager, which accepts what [`pydantic_bool`] accepts, and to
    /// the section as it came. The section model reads it as a bool when the section is read.
    Flag,
    Text,
    Pasted,
    WebTimeout,
    SoundVolume,
    /// A Bark option, which `bark_options` normalizes.
    Option,
}

type Setter = fn(&mut NotificationConfig, &Value);

fn set_flag(slot: &mut bool, value: &Value) {
    if let Some(on) = pydantic_bool(value) {
        *slot = on;
    }
}

fn set_text(slot: &mut String, value: &Value) {
    if let Some(text) = value.as_str() {
        text.clone_into(slot);
    }
}

fn set_int(slot: &mut i64, value: &Value) {
    if let Some(number) = value.as_i64() {
        *slot = number;
    }
}

/// One setting of the page.
struct Setting {
    /// The key of the section and of the file. The page writes it in camelCase, and a request
    /// may use either.
    config: &'static str,
    /// The attribute of the manager. Python names it `web_permission_auto_request` for the
    /// section key `auto_request_permission` and keeps the other names.
    manager: &'static str,
    rule: Rule,
    /// Puts a value that the rule made into the typed settings.
    set: Setter,
}

/// The settings in the order of `field_specs` in Python, which is the order of the manager
/// arguments. The Bark options come last, in the order of `bark_options`.
static SETTINGS: [Setting; 29] = [
    Setting {
        config: "enabled",
        manager: "enabled",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.enabled, v),
    },
    Setting {
        config: "web_enabled",
        manager: "web_enabled",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.web_enabled, v),
    },
    Setting {
        config: "web_icon",
        manager: "web_icon",
        rule: Rule::Text,
        set: |c, v| set_text(&mut c.web_icon, v),
    },
    Setting {
        config: "web_timeout",
        manager: "web_timeout",
        rule: Rule::WebTimeout,
        set: |c, v| set_int(&mut c.web_timeout, v),
    },
    Setting {
        config: "auto_request_permission",
        manager: "web_permission_auto_request",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.auto_request_permission, v),
    },
    Setting {
        config: "macos_native_enabled",
        manager: "macos_native_enabled",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.macos_native_enabled, v),
    },
    Setting {
        config: "sound_enabled",
        manager: "sound_enabled",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.sound_enabled, v),
    },
    Setting {
        config: "sound_file",
        manager: "sound_file",
        rule: Rule::Text,
        set: |c, v| set_text(&mut c.sound_file, v),
    },
    Setting {
        config: "sound_mute",
        manager: "sound_mute",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.sound_mute, v),
    },
    Setting {
        config: "sound_volume",
        manager: "sound_volume",
        rule: Rule::SoundVolume,
        // The manager of Python holds the volume as 0.0 to 1.0. The typed settings hold it as
        // the file does, 0 to 100, and the save of Python writes `round(volume * 100)`.
        set: |c, v| {
            if let Some(volume) = v.as_f64() {
                c.sound_volume = (volume * 100.0).round() as i64;
            }
        },
    },
    Setting {
        config: "mobile_optimized",
        manager: "mobile_optimized",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.mobile_optimized, v),
    },
    Setting {
        config: "mobile_vibrate",
        manager: "mobile_vibrate",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.mobile_vibrate, v),
    },
    Setting {
        config: "bark_enabled",
        manager: "bark_enabled",
        rule: Rule::Flag,
        set: |c, v| set_flag(&mut c.bark_enabled, v),
    },
    Setting {
        config: "bark_url",
        manager: "bark_url",
        rule: Rule::Pasted,
        set: |c, v| set_text(&mut c.bark_url, v),
    },
    Setting {
        config: "bark_device_key",
        manager: "bark_device_key",
        rule: Rule::Pasted,
        set: |c, v| set_text(&mut c.bark_device_key, v),
    },
    Setting {
        config: "bark_icon",
        manager: "bark_icon",
        rule: Rule::Pasted,
        set: |c, v| set_text(&mut c.bark_icon, v),
    },
    Setting {
        config: "bark_action",
        manager: "bark_action",
        rule: Rule::Text,
        set: |c, v| set_text(&mut c.bark_action, v),
    },
    Setting {
        config: "bark_url_template",
        manager: "bark_url_template",
        rule: Rule::Text,
        set: |c, v| set_text(&mut c.bark_url_template, v),
    },
    Setting {
        config: "bark_level",
        manager: "bark_level",
        rule: Rule::Option,
        set: |c, v| set_text(&mut c.bark_level, v),
    },
    Setting {
        config: "bark_volume",
        manager: "bark_volume",
        rule: Rule::Option,
        set: |c, v| set_int(&mut c.bark_volume, v),
    },
    Setting {
        config: "bark_sound",
        manager: "bark_sound",
        rule: Rule::Option,
        set: |c, v| set_text(&mut c.bark_sound, v),
    },
    Setting {
        config: "bark_call",
        manager: "bark_call",
        rule: Rule::Option,
        set: |c, v| set_flag(&mut c.bark_call, v),
    },
    Setting {
        config: "bark_group",
        manager: "bark_group",
        rule: Rule::Option,
        set: |c, v| set_text(&mut c.bark_group, v),
    },
    Setting {
        config: "bark_is_archive",
        manager: "bark_is_archive",
        rule: Rule::Option,
        set: |c, v| set_text(&mut c.bark_is_archive, v),
    },
    Setting {
        config: "bark_ttl",
        manager: "bark_ttl",
        rule: Rule::Option,
        set: |c, v| set_int(&mut c.bark_ttl, v),
    },
    Setting {
        config: "bark_subtitle",
        manager: "bark_subtitle",
        rule: Rule::Option,
        set: |c, v| set_text(&mut c.bark_subtitle, v),
    },
    Setting {
        config: "bark_image",
        manager: "bark_image",
        rule: Rule::Option,
        set: |c, v| set_text(&mut c.bark_image, v),
    },
    Setting {
        config: "bark_markdown",
        manager: "bark_markdown",
        rule: Rule::Option,
        set: |c, v| set_flag(&mut c.bark_markdown, v),
    },
    Setting {
        config: "bark_retract",
        manager: "bark_retract",
        rule: Rule::Option,
        set: |c, v| set_flag(&mut c.bark_retract, v),
    },
];

impl Setting {
    /// `first_present(camelCase, snake_case)`: the value of the first of the two keys that the
    /// body has, which can be `null`. The key of the page wins.
    fn given<'a>(&self, body: &'a Map<String, Value>) -> Option<&'a Value> {
        body.get(&camel_case_name(self.config))
            .or_else(|| body.get(self.config))
    }

    /// The value for the manager and the value for the section, from what the body holds.
    /// `section` is the section before the change, which a number that cannot be read keeps.
    /// `None` when that section value cannot be read either.
    fn values(&self, raw: &Value, section: &Map<String, Value>) -> Option<(Value, Value)> {
        let same = |value: Value| Some((value.clone(), value));
        match self.rule {
            Rule::Flag => same(raw.clone()),
            Rule::Text => same(Value::from(normalize_string(raw))),
            Rule::Pasted => same(Value::from(normalize_pasted_string(raw))),
            Rule::WebTimeout => same(Value::from(normalize_web_timeout(raw, section)?)),
            Rule::SoundVolume => {
                let volume = normalize_sound_volume(raw, section)?;
                Some((Value::from(volume as f64 / 100.0), Value::from(volume)))
            }
            Rule::Option => same(normalize_option(self.config, raw).unwrap_or(Value::Null)),
        }
    }
}

/// What `update_notification_config` decides to do with a body.
#[derive(Debug, Clone, PartialEq)]
pub enum NotificationPlan {
    /// A value cannot be used, and nothing is changed. The names of the fields, sorted. The
    /// answer is a `400`.
    Refused(Vec<String>),
    /// The body names none of the settings. The answer is a `200` that says so.
    NothingToChange,
    /// A number of the body cannot be read and the number of the section cannot be read either.
    /// Python raises, nothing is changed and the answer is a `500`.
    Failed,
    Update(NotificationUpdate),
}

/// A change that the route carries out: the manager first, then the section.
#[derive(Debug, Clone, PartialEq)]
pub struct NotificationUpdate {
    /// What the manager is given, in order, by the name that the manager has for it. The volume
    /// is a float from 0.0 to 1.0, as it is in Python.
    pub manager_arguments: Vec<(&'static str, Value)>,
    /// The whole section after the change, which `update_section` takes. A key that is not one
    /// of the settings of the page keeps the value it had.
    pub section: Map<String, Value>,
}

impl NotificationUpdate {
    /// Make the assignments to the manager's settings, in order.
    pub fn apply_to(&self, config: &mut NotificationConfig) {
        for (name, value) in &self.manager_arguments {
            if let Some(setting) = SETTINGS.iter().find(|setting| setting.manager == *name) {
                (setting.set)(config, value);
            }
        }
    }
}

/// Decide what to do with the body of `POST /api/update-notification-config`. `section` is the
/// notification section as it is read now.
///
/// The checks run in the order of Python. A text field that holds a list or an object, or a Bark
/// option that cannot be read, is refused first. A body with no known key changes nothing. The
/// manager takes the settings one by one, and the first that Pydantic refuses stops it: a value
/// that is not a bool for a plain bool field names that field alone.
pub fn plan_notification_update(
    body: &Map<String, Value>,
    section: &Map<String, Value>,
) -> NotificationPlan {
    let given: Vec<(&'static Setting, &Value)> = SETTINGS
        .iter()
        .filter_map(|setting| setting.given(body).map(|raw| (setting, raw)))
        .collect();

    let mut unusable: BTreeSet<String> = BTreeSet::new();
    let mut options = Map::new();
    for (setting, raw) in &given {
        match setting.rule {
            Rule::Text | Rule::Pasted if matches!(raw, Value::Array(_) | Value::Object(_)) => {
                unusable.insert(setting.config.to_owned());
            }
            Rule::Option => {
                options.insert(setting.config.to_owned(), (*raw).clone());
            }
            _ => {}
        }
    }
    unusable.extend(unusable_option_fields(&options));
    if !unusable.is_empty() {
        return NotificationPlan::Refused(unusable.into_iter().collect());
    }

    if given.is_empty() {
        return NotificationPlan::NothingToChange;
    }

    let mut after = section.clone();
    let mut manager_arguments = Vec::with_capacity(given.len());
    let mut refused_flag = None;
    for (setting, raw) in given {
        let Some((for_manager, for_section)) = setting.values(raw, section) else {
            return NotificationPlan::Failed;
        };
        if refused_flag.is_none()
            && setting.rule == Rule::Flag
            && pydantic_bool(&for_manager).is_none()
        {
            refused_flag = Some(setting.manager);
        }
        manager_arguments.push((setting.manager, for_manager));
        after.insert(setting.config.to_owned(), for_section);
    }
    // The manager is given the settings after Python has read every number, so a number that
    // raises wins over a flag that Pydantic refuses.
    if let Some(name) = refused_flag {
        return NotificationPlan::Refused(vec![name.to_owned()]);
    }
    NotificationPlan::Update(NotificationUpdate {
        manager_arguments,
        section: after,
    })
}

/// What `update_feedback_config` decides to do with a body.
#[derive(Debug, Clone, PartialEq)]
pub enum FeedbackPlan {
    /// A value cannot be used, and nothing is changed. The names of the fields, sorted.
    Refused(Vec<String>),
    NothingToChange,
    /// The whole feedback section after the change, which `update_section` takes.
    Update(Map<String, Value>),
}

/// The keys of the prompt rules that a body may carry. [`prompt_switching::unusable_fields`]
/// reads their values.
const PROMPT_RULE_KEYS: [&str; 3] = [
    "resubmit_followups",
    "resubmit_mode",
    "prompt_suffix_presets",
];

/// Decide what to do with the body of `POST /api/update-feedback-config`. `section` is the
/// feedback section as it is read now.
///
/// Every field is checked before one is written, so a body with one bad field changes nothing.
/// The countdown reads like `int()`: `"90"`, `90.9` and `true` work and `null` and `"1e3"` do
/// not. Zero or below turns the countdown off, and a positive one is held to 10 to 3600.
pub fn plan_feedback_update(
    body: &Map<String, Value>,
    section: &Map<String, Value>,
) -> FeedbackPlan {
    let mut unusable: Vec<String> = fields_that_are_not_text(&[
        ("resubmit_prompt", body.get("resubmit_prompt")),
        ("prompt_suffix", body.get("prompt_suffix")),
    ]);
    let mut countdown = 0_i128;
    if let Some(raw) = body.get("frontend_countdown") {
        match python_int(raw) {
            Some(seconds) => countdown = seconds,
            None => unusable.push("frontend_countdown".to_owned()),
        }
    }
    let rules: Map<String, Value> = PROMPT_RULE_KEYS
        .iter()
        .filter_map(|key| body.get(*key).map(|raw| ((*key).to_owned(), raw.clone())))
        .collect();
    unusable.extend(prompt_switching::unusable_fields(&rules));
    if !unusable.is_empty() {
        let named: BTreeSet<String> = unusable.into_iter().collect();
        return FeedbackPlan::Refused(named.into_iter().collect());
    }

    let defaults = FeedbackConfig::default();
    let mut after = section.clone();
    let mut changed = false;
    if body.contains_key("frontend_countdown") {
        let seconds = if countdown <= 0 {
            0
        } else {
            clamp_value(
                countdown,
                i128::from(AUTO_RESUBMIT_TIMEOUT_MIN),
                i128::from(AUTO_RESUBMIT_TIMEOUT_MAX),
                "frontend_countdown",
                true,
            )
        };
        after.insert("frontend_countdown".to_owned(), json!(seconds as i64));
        changed = true;
    }
    for (key, default) in [
        ("resubmit_prompt", &defaults.resubmit_prompt),
        ("prompt_suffix", &defaults.prompt_suffix),
    ] {
        if let Some(raw) = body.get(key) {
            let text = truncate_string(
                raw.as_str(),
                PROMPT_TEXT_MAX_LENGTH,
                &format!("feedback.{key}"),
                Some(default),
                true,
            );
            after.insert(key.to_owned(), Value::from(text));
            changed = true;
        }
    }
    if let Some(raw) = body.get("resubmit_followups") {
        let sentences = normalize_resubmit_followups(raw);
        after.insert("resubmit_followups".to_owned(), json!(sentences));
        changed = true;
    }
    if let Some(raw) = body.get("resubmit_mode") {
        let mode = normalize_resubmit_mode(raw);
        after.insert("resubmit_mode".to_owned(), json!(mode));
        changed = true;
    }
    if let Some(raw) = body.get("prompt_suffix_presets") {
        let presets = normalize_suffix_presets(raw);
        after.insert("prompt_suffix_presets".to_owned(), json!(presets));
        changed = true;
    }
    if changed {
        FeedbackPlan::Update(after)
    } else {
        FeedbackPlan::NothingToChange
    }
}

/// The prompt `key` of the section, cut to the limit. Blank and missing mean `default`, and so
/// does any falsy value, because Python tests `not value` before it calls `strip`. `None` is the
/// exception that Python raises for a truthy value that is no text.
fn stored_prompt(section: &Map<String, Value>, key: &str, default: &str) -> Option<String> {
    let raw = match section.get(key) {
        None => None,
        Some(Value::String(text)) => Some(text.as_str()),
        Some(other) if !py_truthy(other) => None,
        Some(_) => return None,
    };
    Some(truncate_string(
        raw,
        PROMPT_TEXT_MAX_LENGTH,
        &format!("feedback.{key}"),
        Some(default),
        true,
    ))
}

/// The `config` of `GET /api/get-feedback-prompts`, from the feedback section.
///
/// The prompts are read like the MCP process reads them, so the settings page shows what the
/// loop uses: a blank prompt is the default one, and the lists and the mode are normalized.
/// `None` when a prompt of the section is no text, which Python cannot cut to length: the route
/// answers `500`. The config never holds such a value, because it reads the section as text.
pub fn feedback_prompts(section: &Map<String, Value>) -> Option<Value> {
    let raw_countdown = section
        .get("frontend_countdown")
        .or_else(|| section.get("auto_resubmit_timeout"));
    let countdown = raw_countdown
        .and_then(python_int)
        .and_then(|seconds| i64::try_from(seconds).ok())
        .unwrap_or(AUTO_RESUBMIT_TIMEOUT_DEFAULT);
    let defaults = FeedbackConfig::default();
    let null = Value::Null;
    let get = |key: &str| section.get(key).unwrap_or(&null);
    Some(json!({
        "frontend_countdown": countdown,
        "resubmit_prompt": stored_prompt(section, "resubmit_prompt", &defaults.resubmit_prompt)?,
        "prompt_suffix": stored_prompt(section, "prompt_suffix", &defaults.prompt_suffix)?,
        "resubmit_followups": normalize_resubmit_followups(get("resubmit_followups")),
        "resubmit_mode": normalize_resubmit_mode(get("resubmit_mode")),
        "prompt_suffix_presets": normalize_suffix_presets(get("prompt_suffix_presets")),
    }))
}

/// The `defaults` of `POST /api/reset-feedback-config`: the nine settings that the reset puts
/// back, in the order of Python.
pub fn feedback_defaults() -> Map<String, Value> {
    let defaults = FeedbackConfig::default();
    let mut map = Map::new();
    map.insert(
        "backend_max_wait".to_owned(),
        json!(FEEDBACK_TIMEOUT_DEFAULT),
    );
    map.insert(
        "frontend_countdown".to_owned(),
        json!(AUTO_RESUBMIT_TIMEOUT_DEFAULT),
    );
    map.insert(
        "resubmit_prompt".to_owned(),
        json!(defaults.resubmit_prompt),
    );
    map.insert("resubmit_followups".to_owned(), json!(Vec::<String>::new()));
    map.insert("resubmit_mode".to_owned(), json!(RESUBMIT_MODE_DEFAULT));
    map.insert("prompt_suffix".to_owned(), json!(defaults.prompt_suffix));
    map.insert(
        "prompt_suffix_presets".to_owned(),
        json!(Vec::<Value>::new()),
    );
    map.insert("skill_dirs".to_owned(), json!(defaults.skill_dirs));
    map.insert(
        "local_image_dirs".to_owned(),
        json!(defaults.local_image_dirs),
    );
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            other => panic!("not an object: {other}"),
        }
    }

    fn keys_that_differ(before: &NotificationConfig, after: &NotificationConfig) -> Vec<String> {
        let (Ok(Value::Object(then)), Ok(Value::Object(now))) =
            (serde_json::to_value(before), serde_json::to_value(after))
        else {
            panic!("a section is an object");
        };
        now.into_iter()
            .filter(|(key, value)| then.get(key) != Some(value))
            .map(|(key, _)| key)
            .collect()
    }

    #[test]
    fn every_option_setting_is_a_bark_option() {
        let options: Vec<&Setting> = SETTINGS.iter().filter(|s| s.rule == Rule::Option).collect();
        assert_eq!(
            options.len(),
            crate::notify::bark_options::OPTION_KEYS.len()
        );
        for setting in options {
            assert!(
                normalize_option(setting.config, &Value::Null).is_some(),
                "{} is no Bark option",
                setting.config
            );
        }
    }

    #[test]
    fn every_setting_sets_the_field_that_its_name_says() {
        let before = NotificationConfig::default();
        for setting in &SETTINGS {
            let mut changed = BTreeSet::new();
            for sample in [json!(true), json!(false), json!(0.5), json!(7), json!("x")] {
                let mut after = before.clone();
                (setting.set)(&mut after, &sample);
                changed.extend(keys_that_differ(&before, &after));
            }
            assert_eq!(
                changed.into_iter().collect::<Vec<_>>(),
                [setting.config],
                "{}",
                setting.config
            );
        }
    }

    #[test]
    fn a_volume_makes_the_round_trip_through_the_float_of_the_manager() {
        let update = |volume: i64| {
            let body = object(json!({ "soundVolume": volume }));
            let NotificationPlan::Update(update) = plan_notification_update(&body, &Map::new())
            else {
                panic!("an update");
            };
            let mut config = NotificationConfig::default();
            update.apply_to(&mut config);
            config.sound_volume
        };
        for volume in 0..=100 {
            assert_eq!(update(volume), volume);
        }
    }

    #[test]
    fn the_page_names_win_over_the_file_names() {
        let body = object(json!({"webTimeout": 1000, "web_timeout": 2000, "soundMute": true}));
        let section = object(json!({"web_timeout": 5000}));
        let NotificationPlan::Update(update) = plan_notification_update(&body, &section) else {
            panic!("an update");
        };
        assert_eq!(update.section["web_timeout"], json!(1000));
        let names: Vec<&str> = update
            .manager_arguments
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(names, ["web_timeout", "sound_mute"]);
    }

    #[test]
    fn a_text_that_is_a_list_names_the_config_key_and_changes_nothing() {
        let body = object(json!({"webIcon": [], "barkUrl": {"a": 1}, "enabled": null}));
        assert_eq!(
            plan_notification_update(&body, &Map::new()),
            NotificationPlan::Refused(vec!["bark_url".to_owned(), "web_icon".to_owned()])
        );
    }

    #[test]
    fn the_first_flag_that_pydantic_refuses_is_the_only_one_named() {
        let body = object(json!({"barkEnabled": "maybe", "enabled": null, "webEnabled": 2}));
        assert_eq!(
            plan_notification_update(&body, &Map::new()),
            NotificationPlan::Refused(vec!["enabled".to_owned()])
        );
    }

    #[test]
    fn a_number_that_cannot_be_read_keeps_the_old_one_or_fails_with_it() {
        let body = object(json!({"soundVolume": "loud", "webTimeout": [1]}));
        let section = object(json!({"sound_volume": 35, "web_timeout": "9000"}));
        let NotificationPlan::Update(update) = plan_notification_update(&body, &section) else {
            panic!("an update");
        };
        assert_eq!(update.section["sound_volume"], json!(35));
        assert_eq!(update.section["web_timeout"], json!(9000));

        let broken = object(json!({"sound_volume": "quiet"}));
        let flagged = object(json!({"enabled": null, "soundVolume": "loud"}));
        assert_eq!(
            plan_notification_update(&flagged, &broken),
            NotificationPlan::Failed
        );
    }

    #[test]
    fn the_names_of_the_page_are_the_camel_case_of_the_names_of_the_file() {
        let names: Vec<String> = SETTINGS
            .iter()
            .take(18)
            .map(|setting| camel_case_name(setting.config))
            .collect();
        assert_eq!(
            names,
            [
                "enabled",
                "webEnabled",
                "webIcon",
                "webTimeout",
                "autoRequestPermission",
                "macosNativeEnabled",
                "soundEnabled",
                "soundFile",
                "soundMute",
                "soundVolume",
                "mobileOptimized",
                "mobileVibrate",
                "barkEnabled",
                "barkUrl",
                "barkDeviceKey",
                "barkIcon",
                "barkAction",
                "barkUrlTemplate",
            ]
        );
    }

    #[test]
    fn a_body_with_no_known_key_changes_nothing() {
        let body = object(json!({"debug": true, "retry_count": 3, "unknown": 1}));
        assert_eq!(
            plan_notification_update(&body, &Map::new()),
            NotificationPlan::NothingToChange
        );
    }

    #[test]
    fn a_countdown_of_zero_or_less_turns_it_off_and_a_big_one_is_held() {
        for (raw, want) in [
            (json!(0), 0),
            (json!(-5), 0),
            (json!("-5"), 0),
            (json!(5), 10),
            (json!(90.9), 90),
            (json!(" 90 "), 90),
            (json!(true), 10),
            (json!(99_999), 3600),
        ] {
            let body = object(json!({ "frontend_countdown": raw.clone() }));
            let FeedbackPlan::Update(after) = plan_feedback_update(&body, &Map::new()) else {
                panic!("an update for {raw}");
            };
            assert_eq!(after["frontend_countdown"], json!(want), "{raw}");
        }
    }

    #[test]
    fn a_countdown_that_int_refuses_is_named() {
        for raw in [
            json!(null),
            json!("1e3"),
            json!([]),
            json!("9".repeat(4301)),
        ] {
            let body = object(json!({ "frontend_countdown": raw.clone() }));
            assert_eq!(
                plan_feedback_update(&body, &Map::new()),
                FeedbackPlan::Refused(vec!["frontend_countdown".to_owned()]),
                "{raw}"
            );
        }
    }

    #[test]
    fn the_defaults_of_a_reset_have_the_nine_keys_in_order() {
        let keys: Vec<String> = feedback_defaults().keys().cloned().collect();
        assert_eq!(
            keys,
            [
                "backend_max_wait",
                "frontend_countdown",
                "resubmit_prompt",
                "resubmit_followups",
                "resubmit_mode",
                "prompt_suffix",
                "prompt_suffix_presets",
                "skill_dirs",
                "local_image_dirs",
            ]
        );
    }
}
