//! The cleaning of a tool call's `message` and `predefined_options`.
//!
//! The rules are those of `server_config.validate_input_with_defaults`. The Web UI applies the
//! same rules to `POST /api/tasks`, so a task looks the same whichever way it was made.

use serde_json::{Map, Value};
use thiserror::Error;

use crate::config::prompt_switching::head;
use crate::config::pyrepr::{py_repr, py_type_name};
use crate::pycompat::strip;

/// Most characters of a message. A longer one is cut here and gets [`OPTION_TRUNCATION_MARK`].
pub const MAX_MESSAGE_LENGTH: usize = 1_000_000;

/// Most characters of an option label before the mark.
pub const MAX_OPTION_LENGTH: usize = 10_000;

/// What follows a cut message or label.
pub const OPTION_TRUNCATION_MARK: &str = "...";

/// The longest label the server ever shows.
pub const MAX_STORED_OPTION_LENGTH: usize = MAX_OPTION_LENGTH + OPTION_TRUNCATION_MARK.len();

/// Why the message of a call cannot be used. The text goes back to the agent, so it names the
/// parameter as the agent sends it.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InputError {
    #[error("message is required")]
    MessageRequired,
    #[error("message must be a string, got {0}")]
    MessageNotText(&'static str),
}

/// A message and its options, ready to become a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanedInput {
    pub message: String,
    pub options: Vec<String>,
    /// For each option, whether the agent recommends it.
    pub defaults: Vec<bool>,
}

/// Read any value as a flag.
///
/// A bool stays. A number is true unless it is zero. A string is true when it reads `true`,
/// `1`, `yes`, `y`, `on` or `selected`, in any case and with white space around it. Anything
/// else is false.
pub fn normalize_option_default(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number
            .as_i64()
            .map(|n| n != 0)
            .or_else(|| number.as_u64().map(|n| n != 0))
            .unwrap_or_else(|| number.as_f64().is_some_and(|n| n != 0.0)),
        Value::String(text) => matches!(
            strip(text).to_lowercase().as_str(),
            "true" | "1" | "yes" | "y" | "on" | "selected"
        ),
        _ => false,
    }
}

/// The first of `keys` whose value is not null.
fn first_set<'a>(object: &'a Map<String, Value>, keys: [&str; 3]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|key| object.get(*key))
        .find(|value| !value.is_null())
}

/// Clean the options of a call: the labels, and for each whether it is recommended.
///
/// An option is a string, an object with `label`, `text` or `value` (and `default`,
/// `selected` or `checked`), or a `[label, default]` pair. Anything else is dropped, as is a
/// label that is not a string or is blank. A label is stripped and cut at
/// [`MAX_OPTION_LENGTH`] characters.
pub fn clean_predefined_options(options: &[Value]) -> (Vec<String>, Vec<bool>) {
    let mut labels = Vec::new();
    let mut defaults = Vec::new();
    for option in options {
        let (label_raw, default_raw) = match option {
            Value::String(_) => (Some(option), None),
            Value::Object(object) => (
                first_set(object, ["label", "text", "value"]),
                first_set(object, ["default", "selected", "checked"]),
            ),
            Value::Array(items) if !items.is_empty() => (items.first(), items.get(1)),
            _ => {
                tracing::warn!(
                    "跳过非法选项（既不是字符串也不是对象）: {}",
                    py_repr(option)
                );
                continue;
            }
        };
        let Some(Value::String(label)) = label_raw else {
            tracing::warn!(
                "跳过非字符串选项 label: {}",
                label_raw.map_or_else(|| "None".to_string(), py_repr)
            );
            continue;
        };
        let cleaned = strip(label);
        if cleaned.is_empty() {
            continue;
        }
        let length = cleaned.chars().count();
        let cleaned = if length > MAX_OPTION_LENGTH {
            tracing::warn!(
                "选项过长 ({length} 字符)，只保留前 {MAX_OPTION_LENGTH} 个字符并加省略号"
            );
            format!(
                "{}{OPTION_TRUNCATION_MARK}",
                head(cleaned, MAX_OPTION_LENGTH)
            )
        } else {
            cleaned.to_string()
        };
        labels.push(cleaned);
        defaults.push(default_raw.is_some_and(normalize_option_default));
    }
    (labels, defaults)
}

/// Clean the message and the options of a call.
///
/// The message must be a string. It is stripped and cut at [`MAX_MESSAGE_LENGTH`] characters.
/// A blank message passes here and the caller refuses it.
pub fn validate_input_with_defaults(
    message: &Value,
    options: Option<&[Value]>,
) -> Result<CleanedInput, InputError> {
    let text = match message {
        Value::String(text) => text,
        Value::Null => return Err(InputError::MessageRequired),
        other => return Err(InputError::MessageNotText(py_type_name(other))),
    };
    let stripped = strip(text);
    let length = stripped.chars().count();
    let message = if length > MAX_MESSAGE_LENGTH {
        tracing::warn!(
            "prompt 长度过长 ({length} 字符)，只保留前 {MAX_MESSAGE_LENGTH} 个字符并加省略号"
        );
        format!(
            "{}{OPTION_TRUNCATION_MARK}",
            head(stripped, MAX_MESSAGE_LENGTH)
        )
    } else {
        stripped.to_string()
    };
    let (options, defaults) = clean_predefined_options(options.unwrap_or_default());
    Ok(CleanedInput {
        message,
        options,
        defaults,
    })
}
