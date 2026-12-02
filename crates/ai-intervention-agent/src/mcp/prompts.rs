//! Which sentence the agent reads: after how many unanswered questions, and for what kind of
//! task. Port of `prompt_switching.py`.
//!
//! The config slice ports the same file for the settings validators. This copy keeps the
//! MCP process independent of that slice. The functions that only the Web UI routes use are
//! not here.

use serde_json::Value;

use super::casefold::casefold;
use crate::constants::{HEADER_LABEL_MAX_LENGTH, LOOP_LABEL_MAX_LENGTH};
use crate::pycompat::strip;

pub const RESUBMIT_MODE_ESCALATE: &str = "escalate";
pub const RESUBMIT_MODE_ROTATE: &str = "rotate";
pub const RESUBMIT_MODE_DEFAULT: &str = RESUBMIT_MODE_ESCALATE;
pub const RESUBMIT_FOLLOWUPS_MAX: usize = 20;
pub const SUFFIX_PRESETS_MAX: usize = 20;
/// Most characters in one prompt sentence.
pub const PROMPT_TEXT_MAX_LENGTH: usize = 100_000;

/// One row of `prompt_suffix_presets`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuffixPreset {
    pub phase: String,
    pub label: String,
    pub suffix: String,
}

/// The first `max` characters, as Python slices a `str`.
pub fn truncate_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// `escalate` or `rotate`. Anything else, in any case or with white space, is the default.
pub fn normalize_resubmit_mode(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        let word = strip(text).to_lowercase();
        if word == RESUBMIT_MODE_ESCALATE || word == RESUBMIT_MODE_ROTATE {
            return word;
        }
    }
    RESUBMIT_MODE_DEFAULT.to_owned()
}

/// The follow-up sentences: blank ones dropped, the rest kept as they are, at most 20.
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
        let Some(text) = item.as_str() else { continue };
        if strip(text).is_empty() {
            continue;
        }
        sentences.push(truncate_chars(text, PROMPT_TEXT_MAX_LENGTH).to_owned());
        if sentences.len() >= RESUBMIT_FOLLOWUPS_MAX {
            break;
        }
    }
    sentences
}

fn condition(value: Option<&Value>, max: usize) -> String {
    match value.and_then(Value::as_str) {
        Some(text) => truncate_chars(strip(text), max).to_owned(),
        None => String::new(),
    }
}

/// The suffix presets as three strings each. A row with all three empty is dropped, a table on
/// its own counts as a list of one, and at most 20 rows are kept.
pub fn normalize_suffix_presets(value: &Value) -> Vec<SuffixPreset> {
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
        let Value::Object(table) = item else { continue };
        let suffix = match table.get("suffix") {
            Some(Value::String(text)) => truncate_chars(text, PROMPT_TEXT_MAX_LENGTH).to_owned(),
            _ => String::new(),
        };
        let preset = SuffixPreset {
            phase: condition(table.get("phase"), LOOP_LABEL_MAX_LENGTH),
            label: condition(table.get("label"), HEADER_LABEL_MAX_LENGTH),
            suffix,
        };
        if preset.phase.is_empty() && preset.label.is_empty() && preset.suffix.is_empty() {
            continue;
        }
        presets.push(preset);
        if presets.len() >= SUFFIX_PRESETS_MAX {
            break;
        }
    }
    presets
}

/// The sentence for unanswered round `attempt`, counted from 1. `first` is round 1's sentence.
pub fn pick_resubmit_prompt(attempt: i64, first: &str, followups: &[String], mode: &str) -> String {
    if attempt <= 1 || followups.is_empty() {
        return first.to_owned();
    }
    let count = followups.len() as i64;
    if mode == RESUBMIT_MODE_ROTATE {
        // Round 2 is followups[0]. After the last sentence the cycle returns to `first`.
        let position = (attempt - 1).rem_euclid(count + 1);
        return if position == 0 {
            first.to_owned()
        } else {
            followups[(position - 1) as usize].clone()
        };
    }
    followups[(attempt - 2).min(count - 1) as usize].clone()
}

fn match_key(value: Option<&str>, max: usize) -> String {
    value.map_or_else(String::new, |text| {
        casefold(truncate_chars(strip(text), max))
    })
}

/// The suffix for a task with this `loop_phase` and `header_label`: the first preset whose
/// conditions both hold, else `default`. An empty condition holds for every task.
pub fn pick_prompt_suffix(
    default: &str,
    presets: &[SuffixPreset],
    phase: Option<&str>,
    label: Option<&str>,
) -> String {
    if presets.is_empty() {
        return default.to_owned();
    }
    let task_phase = match_key(phase, LOOP_LABEL_MAX_LENGTH);
    let task_label = match_key(label, HEADER_LABEL_MAX_LENGTH);
    for preset in presets {
        let wanted_phase = match_key(Some(&preset.phase), LOOP_LABEL_MAX_LENGTH);
        let wanted_label = match_key(Some(&preset.label), HEADER_LABEL_MAX_LENGTH);
        if !wanted_phase.is_empty() && wanted_phase != task_phase {
            continue;
        }
        if !wanted_label.is_empty() && wanted_label != task_label {
            continue;
        }
        return preset.suffix.clone();
    }
    default.to_owned()
}
