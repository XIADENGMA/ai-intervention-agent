//! Which sentence the agent reads when nobody answered, and which suffix follows an answer.
//!
//! `[feedback]` holds two sentences that were once fixed strings. `resubmit_prompt` is what the
//! agent reads when a question had no answer. `prompt_suffix` is appended to every real answer.
//! This module holds the rules that choose between several sentences and the functions that
//! read the settings into their canonical shape.
//!
//! The count of rounds without an answer is kept by the MCP process. Round 1 uses
//! `resubmit_prompt`. Round 2 and later use `resubmit_followups`. In `escalate` mode the
//! sentences are used in order and the last one is repeated. In `rotate` mode
//! `resubmit_prompt` and the follow-ups take turns.
//!
//! A suffix preset may name a `phase` and a `label` of the task. The first preset whose
//! conditions both match replaces `prompt_suffix`. A condition that is not written matches any
//! task. Matching ignores case and white space at the ends, and cuts to the limit that the task
//! side has.

use serde_json::{Map, Value};

use super::casefold::casefold;
use crate::constants::{HEADER_LABEL_MAX_LENGTH, LOOP_LABEL_MAX_LENGTH};
use crate::pycompat::strip;

pub const RESUBMIT_MODE_ESCALATE: &str = "escalate";
pub const RESUBMIT_MODE_ROTATE: &str = "rotate";
pub const RESUBMIT_MODES: [&str; 2] = [RESUBMIT_MODE_ESCALATE, RESUBMIT_MODE_ROTATE];
pub const RESUBMIT_MODE_DEFAULT: &str = RESUBMIT_MODE_ESCALATE;

/// Most follow-up sentences. Nobody answered twenty times: the person is gone.
pub const RESUBMIT_FOLLOWUPS_MAX: usize = 20;
/// Most suffix presets.
pub const SUFFIX_PRESETS_MAX: usize = 20;
/// Most characters in one prompt sentence. The same number as `server_config.PROMPT_MAX_LENGTH`.
pub const PROMPT_TEXT_MAX_LENGTH: usize = 100_000;
pub const SUFFIX_PRESET_KEYS: [&str; 3] = ["phase", "label", "suffix"];

/// The first `limit` characters of `text`, as `text[:limit]` counts them.
pub fn head(text: &str, limit: usize) -> &str {
    match text.char_indices().nth(limit) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// `escalate` or `rotate`. Anything else, also the right word in the wrong type, is `escalate`.
pub fn normalize_resubmit_mode(value: &Value) -> String {
    if let Value::String(text) = value {
        let word = strip(text).to_lowercase();
        if RESUBMIT_MODES.contains(&word.as_str()) {
            return word;
        }
    }
    RESUBMIT_MODE_DEFAULT.to_owned()
}

/// The follow-up sentences of a setting. A string is one sentence. A value that is neither a
/// string nor a list is none. Blank sentences are dropped, the others stay as written, cut to
/// [`PROMPT_TEXT_MAX_LENGTH`], and at most [`RESUBMIT_FOLLOWUPS_MAX`] are kept.
pub fn normalize_resubmit_followups(value: &Value) -> Vec<String> {
    let single;
    let items: &[Value] = match value {
        Value::String(_) => {
            single = [value.clone()];
            &single
        }
        Value::Array(items) => items,
        _ => return Vec::new(),
    };
    let mut sentences = Vec::new();
    for item in items {
        let Value::String(text) = item else { continue };
        if strip(text).is_empty() {
            continue;
        }
        sentences.push(head(text, PROMPT_TEXT_MAX_LENGTH).to_owned());
        if sentences.len() >= RESUBMIT_FOLLOWUPS_MAX {
            break;
        }
    }
    sentences
}

/// One condition as it is stored: stripped and cut to the task limit. Not a string means any.
fn condition(value: Option<&Value>, limit: usize) -> String {
    match value {
        Some(Value::String(text)) => head(strip(text), limit).to_owned(),
        _ => String::new(),
    }
}

/// The presets of a setting as objects with the three string keys `phase`, `label` and
/// `suffix`. A single object is one preset. Items that are not objects are dropped, and so are
/// presets with all three empty. The suffix is not stripped, since it often starts with a line
/// break. At most [`SUFFIX_PRESETS_MAX`] are kept.
pub fn normalize_suffix_presets(value: &Value) -> Vec<Map<String, Value>> {
    let single;
    let items: &[Value] = match value {
        Value::Object(_) => {
            single = [value.clone()];
            &single
        }
        Value::Array(items) => items,
        _ => return Vec::new(),
    };
    let mut presets = Vec::new();
    for item in items {
        let Value::Object(map) = item else { continue };
        let suffix = match map.get("suffix") {
            Some(Value::String(text)) => head(text, PROMPT_TEXT_MAX_LENGTH).to_owned(),
            _ => String::new(),
        };
        let phase = condition(map.get("phase"), LOOP_LABEL_MAX_LENGTH);
        let label = condition(map.get("label"), HEADER_LABEL_MAX_LENGTH);
        if phase.is_empty() && label.is_empty() && suffix.is_empty() {
            continue;
        }
        let mut preset = Map::new();
        preset.insert("phase".into(), Value::String(phase));
        preset.insert("label".into(), Value::String(label));
        preset.insert("suffix".into(), Value::String(suffix));
        presets.push(preset);
        if presets.len() >= SUFFIX_PRESETS_MAX {
            break;
        }
    }
    presets
}

fn readable_followups(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|items| items.iter().all(Value::is_string))
}

fn readable_mode(value: &Value) -> bool {
    let Value::String(text) = value else {
        return false;
    };
    let word = strip(text);
    word.is_empty() || RESUBMIT_MODES.contains(&word.to_lowercase().as_str())
}

fn readable_presets(value: &Value) -> bool {
    value.as_array().is_some_and(|items| {
        items.iter().all(|item| {
            item.as_object().is_some_and(|map| {
                SUFFIX_PRESET_KEYS
                    .iter()
                    .all(|key| map.get(*key).is_none_or(|v| v.is_null() || v.is_string()))
            })
        })
    })
}

/// The names in `values` that a REST caller gave and that cannot be read. `null` counts as not
/// given. The config file falls back to the default for the same values, so one typo does not
/// make the whole section useless. A REST caller gets the name of the field instead of a quiet
/// success. Names that are not one of the three settings pass.
pub fn unusable_fields(values: &Map<String, Value>) -> Vec<String> {
    type Reader = fn(&Value) -> bool;
    let readers: [(&str, Reader); 3] = [
        ("resubmit_followups", readable_followups),
        ("resubmit_mode", readable_mode),
        ("prompt_suffix_presets", readable_presets),
    ];
    readers
        .into_iter()
        .filter(|(name, readable)| {
            values
                .get(*name)
                .is_some_and(|value| !value.is_null() && !readable(value))
        })
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// The sentence for round `attempt` (counted from 1) when nobody answered. `first` is the
/// sentence of round 1.
pub fn pick_resubmit_prompt(attempt: i64, first: &str, followups: &[String], mode: &str) -> String {
    if attempt <= 1 || followups.is_empty() {
        return first.to_owned();
    }
    let count = followups.len() as i64;
    if mode == RESUBMIT_MODE_ROTATE {
        // Round 2 is followups[0]. After the last sentence the cycle returns to `first`, so
        // the period is one more than the number of follow-ups.
        let position = (attempt - 1).rem_euclid(count + 1);
        return if position == 0 {
            first.to_owned()
        } else {
            followups[(position - 1) as usize].clone()
        };
    }
    followups[(attempt - 2).min(count - 1) as usize].clone()
}

/// How a task value or a condition is compared: stripped, cut to `limit` characters and case
/// folded. Not a string is empty.
fn match_key(value: Option<&Value>, limit: usize) -> String {
    match value {
        Some(Value::String(text)) => casefold(head(strip(text), limit)),
        _ => String::new(),
    }
}

/// The suffix for a task with this `loop_phase` and `header_label`. The first preset whose
/// conditions both match gives its suffix. With no match the result is `default`. An empty
/// condition matches any task. A task value that is missing matches only an empty condition.
pub fn pick_prompt_suffix(
    default: &str,
    presets: &[Map<String, Value>],
    phase: Option<&str>,
    label: Option<&str>,
) -> String {
    if presets.is_empty() {
        return default.to_owned();
    }
    let phase = phase.map(|text| Value::String(text.to_owned()));
    let label = label.map(|text| Value::String(text.to_owned()));
    let task_phase = match_key(phase.as_ref(), LOOP_LABEL_MAX_LENGTH);
    let task_label = match_key(label.as_ref(), HEADER_LABEL_MAX_LENGTH);
    for preset in presets {
        let wanted_phase = match_key(preset.get("phase"), LOOP_LABEL_MAX_LENGTH);
        let wanted_label = match_key(preset.get("label"), HEADER_LABEL_MAX_LENGTH);
        if !wanted_phase.is_empty() && wanted_phase != task_phase {
            continue;
        }
        if !wanted_label.is_empty() && wanted_label != task_label {
            continue;
        }
        return match preset.get("suffix") {
            Some(Value::String(text)) => text.clone(),
            _ => String::new(),
        };
    }
    default.to_owned()
}
