//! The `interactive_feedback` tool: its parameters and the check of a call's arguments.

use serde_json::{Map, Value};

use super::pyerror::{ErrorType, LineError, check_lax_int};

/// The name of the tool.
pub const TOOL_NAME: &str = "interactive_feedback";

/// What pydantic calls the validation of this tool's arguments in an error text.
pub const CALL_TITLE: &str = "call[interactive_feedback]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParamKind {
    Text,
    List,
    Int,
}

/// The parameters in the order of the Python signature. pydantic reports errors in this
/// order, then lists the unknown keys in the order the client sent them.
const PARAMS: [(&str, ParamKind); 22] = [
    ("message", ParamKind::Text),
    ("predefined_options", ParamKind::List),
    ("summary", ParamKind::Text),
    ("prompt", ParamKind::Text),
    ("options", ParamKind::List),
    ("project_directory", ParamKind::Text),
    ("submit_button_text", ParamKind::Text),
    ("timeout", ParamKind::Int),
    ("feedback_placeholder", ParamKind::Text),
    ("header_label", ParamKind::Text),
    ("loop_id", ParamKind::Text),
    ("loop_objective", ParamKind::Text),
    ("loop_phase", ParamKind::Text),
    ("success_criteria", ParamKind::Text),
    ("iteration_label", ParamKind::Text),
    ("feedback_type", ParamKind::Text),
    ("priority", ParamKind::Text),
    ("language", ParamKind::Text),
    ("tags", ParamKind::List),
    ("user_id", ParamKind::Text),
    ("timeout_seconds", ParamKind::Int),
    ("task_id", ParamKind::Text),
];

/// Check the arguments of a call the way FastMCP does before it runs the tool.
///
/// Every parameter is optional and may be null. A wrong type or an unknown key fails, and
/// the failure lists every problem at once.
pub fn check_arguments(arguments: &Map<String, Value>) -> Result<(), Vec<LineError>> {
    let mut errors = Vec::new();
    for (name, kind) in PARAMS {
        let Some(value) = arguments.get(name) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let failure = match kind {
            ParamKind::Text if !value.is_string() => Some(ErrorType::StringType),
            ParamKind::List if !value.is_array() => Some(ErrorType::ListType),
            ParamKind::Int => check_lax_int(value).err(),
            _ => None,
        };
        if let Some(error) = failure {
            errors.push(LineError {
                location: vec![name.to_string()],
                error,
                input: value.clone(),
            });
        }
    }
    for (key, value) in arguments {
        if PARAMS.iter().all(|(name, _)| name != key) {
            errors.push(LineError {
                location: vec![key.clone()],
                error: ErrorType::UnexpectedKeywordArgument,
                input: value.clone(),
            });
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
