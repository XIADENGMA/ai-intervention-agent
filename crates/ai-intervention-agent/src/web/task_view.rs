//! What the task routes show of a task, and the small rules that they share.
//!
//! The Python views build their JSON inline in `web_ui_routes/task.py`. The write routes need some
//! of the same rules, such as the task id check and the countdown limits, so they live here and
//! not in one route module. Each item names the Python helper that it copies.

use std::borrow::Cow;
use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};
use thiserror::Error;
use tokio::task::JoinError;

use crate::clock::Clock;
use crate::pycompat::strip;
use crate::tasks::pydatetime::PyDateTime;
use crate::tasks::{
    CLEANUP_AGE_SECONDS, HOTPATH_CLEANUP_THROTTLE_SECONDS, Task, TaskQueue, TaskResult, TaskStatus,
};
use crate::web::errors;

/// Manual extends allowed per task.
pub const COUNTDOWN_EXTENDS_MAX: i64 = 3;
pub const COUNTDOWN_EXTEND_DEFAULT_SECONDS: i64 = 60;
pub const COUNTDOWN_EXTEND_SECONDS_MIN: i64 = 10;
pub const COUNTDOWN_EXTEND_SECONDS_MAX: i64 = 300;

/// The `reason` of an extend that the user asked for. It uses up `COUNTDOWN_EXTENDS_MAX`.
pub const COUNTDOWN_EXTEND_REASON_MANUAL: &str = "manual";
/// The `reason` of an extend that the page makes while the user types. It has an allowance of
/// its own, `COUNTDOWN_TYPING_EXTENDS_MAX`.
pub const COUNTDOWN_EXTEND_REASON_TYPING: &str = "typing";
pub const COUNTDOWN_EXTEND_REASONS: [&str; 2] = [
    COUNTDOWN_EXTEND_REASON_MANUAL,
    COUNTDOWN_EXTEND_REASON_TYPING,
];
/// Thirty extends of 60 seconds: half an hour of typing. The page must hit this limit before the
/// backend gives up on the task, so the cap stays below the time that the backend probe lasts.
pub const COUNTDOWN_TYPING_EXTENDS_MAX: i64 = 30;

/// A generated task id is a directory name (up to 255 characters), a dash and a 36-character
/// UUID.
pub const TASK_ID_MAX_LENGTH: usize = 512;

/// Why a task id does not fit into the addresses that the page and the VS Code panel build.
/// `Display` is the text that `_task_id_unusable_reason` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum UnusableTaskId {
    #[error("task_id 不能是 . 或 ..")]
    DotOrDotDot,
    #[error("task_id 不能含 /")]
    Slash,
    #[error("task_id 不能含控制字符")]
    ControlCharacter,
    #[error("task_id 最长 {} 个字符", TASK_ID_MAX_LENGTH)]
    TooLong,
}

/// `_task_id_unusable_reason`. The checks run in the order of the variants, and the first that
/// fails names the reason. The length counts characters, as `len` does.
pub fn task_id_unusable_reason(task_id: &str) -> Option<UnusableTaskId> {
    if task_id == "." || task_id == ".." {
        return Some(UnusableTaskId::DotOrDotDot);
    }
    if task_id.contains('/') {
        return Some(UnusableTaskId::Slash);
    }
    if task_id
        .chars()
        .any(|c| c < '\u{20}' || ('\u{7f}'..'\u{a0}').contains(&c))
    {
        return Some(UnusableTaskId::ControlCharacter);
    }
    if task_id.chars().count() > TASK_ID_MAX_LENGTH {
        return Some(UnusableTaskId::TooLong);
    }
    None
}

/// `_longest_backtick_run`: the length of the longest run of backticks, 0 when there is none.
pub fn longest_backtick_run(text: &str) -> usize {
    let (mut longest, mut current) = (0, 0);
    for c in text.chars() {
        if c == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}

/// `_markdown_fence`: the fence around `text`. It has at least four backticks and one more than
/// the longest run inside, because CommonMark ends a fenced block at the first line of backticks
/// that is as long as the opening one.
pub fn markdown_fence(text: &str) -> String {
    "`".repeat((longest_backtick_run(text) + 1).max(4))
}

/// `_markdown_code_span`: `text` as inline code that reads back as written. The delimiter is
/// one longer than the longest run of backticks. A text that starts or ends with a backtick or a
/// space gets a space on both sides, and CommonMark strips one from each side.
pub fn markdown_code_span(text: &str) -> String {
    let ticks = "`".repeat(longest_backtick_run(text) + 1);
    let edge = |c: Option<char>| matches!(c, Some('`' | ' '));
    let pad = if edge(text.chars().next()) || edge(text.chars().next_back()) {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{text}{pad}{ticks}")
}

/// `_markdown_list_item`: `- <marker> <text>` on one line. Each of the three line breaks that
/// CommonMark knows (`\r\n`, `\r`, `\n`) becomes one space, so an option cannot open a heading,
/// a rule or a code block of its own.
pub fn markdown_list_item(marker: &str, text: &str) -> String {
    let mut line = String::with_capacity(text.len() + marker.len() + 3);
    line.push_str("- ");
    line.push_str(marker);
    line.push(' ');
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                line.push(' ');
            }
            '\n' => line.push(' '),
            other => line.push(other),
        }
    }
    line
}

/// `_parse_bool_query`: `true`, `1`, `yes` and `on` are true, `false`, `0`, `no` and `off` are
/// false, in any case and with white space around. Anything else, or no value, is `default`.
pub fn parse_bool_query(raw: Option<&str>, default: bool) -> bool {
    let Some(raw) = raw else {
        return default;
    };
    match strip(raw).to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => default,
    }
}

/// `since` is not an ISO 8601 time. `Display` is the `message` of the 400 answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("since 必须是 ISO 8601 时间戳（如 2024-01-15T00:00:00Z）")]
pub struct InvalidSince;

/// `_parse_since_iso`: `?since=` as an aware time. No value or a blank one is `Ok(None)`, and the
/// caller then exports everything. A trailing `Z` stands for `+00:00`. A time with no offset is
/// read as UTC. An offset that the text names stays.
pub fn parse_since_iso(raw: Option<&str>) -> Result<Option<PyDateTime>, InvalidSince> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = strip(raw);
    if trimmed.is_empty() {
        return Ok(None);
    }
    let text: Cow<'_, str> = match trimmed.strip_suffix('Z') {
        Some(head) => Cow::Owned(format!("{head}+00:00")),
        None => Cow::Borrowed(trimmed),
    };
    PyDateTime::from_isoformat(&text)
        .map(|parsed| Some(parsed.as_utc()))
        .map_err(|_| InvalidSince)
}

/// `_task_modified_since`: the task was created or answered at `since` or later. Moments compare
/// as instants, so `12:00+08:00` is before `05:00Z`.
pub fn task_modified_since(task: &Task, since: &PyDateTime) -> bool {
    let at_or_after = |moment: &PyDateTime| instant(moment) >= instant(since);
    at_or_after(&task.created_at) || task.completed_at.as_ref().is_some_and(at_or_after)
}

/// Microseconds since the epoch. A value without an offset counts as UTC, as `_as_utc` makes it
/// in the queue, so the number always exists.
fn instant(moment: &PyDateTime) -> i64 {
    moment.as_utc().utc_micros().unwrap_or(i64::MIN)
}

/// `_strip_images_from_result`. With `include_images` the answer is returned as it is. Without
/// it, a result whose `images` is a list gets a copy where each image that is an object lost its
/// `data`, and `images_stripped` is set to `true` (at the end, unless the key was there). Any
/// other result is returned as it is. The borrowed form tells the caller that nothing changed.
pub fn strip_images_from_result(
    result: Option<&TaskResult>,
    include_images: bool,
) -> Option<Cow<'_, TaskResult>> {
    let result = result?;
    if include_images {
        return Some(Cow::Borrowed(result));
    }
    let Some(Value::Array(images)) = result.get("images") else {
        return Some(Cow::Borrowed(result));
    };
    let stripped: Vec<Value> = images
        .iter()
        .map(|image| match image {
            Value::Object(fields) => Value::Object(
                fields
                    .iter()
                    .filter(|(key, _)| key.as_str() != "data")
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            ),
            other => other.clone(),
        })
        .collect();
    let mut sanitized = result.clone();
    sanitized.insert("images".to_owned(), Value::Array(stripped));
    sanitized.insert("images_stripped".to_owned(), Value::Bool(true));
    Some(Cow::Owned(sanitized))
}

/// The clocks, read once for a whole answer. Python reads `time.time()` and `time.monotonic()`
/// after it took the tasks, and every task of the answer uses the same two numbers, so
/// `server_time + remaining_time` is one deadline for the client to count down to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub server_time: f64,
    pub now_monotonic: f64,
}

impl Reading {
    pub fn take(clock: &dyn Clock) -> Self {
        Self {
            server_time: clock.unix_seconds(),
            now_monotonic: clock.monotonic_seconds(),
        }
    }

    /// `task.get_remaining_time(now_monotonic=...)`.
    pub fn remaining(&self, task: &Task) -> i64 {
        task.get_remaining_time(self.now_monotonic)
    }

    /// `server_time + remaining`, a float plus an integer.
    pub fn deadline(&self, remaining: i64) -> f64 {
        self.server_time + remaining as f64
    }
}

/// The first hundred characters of a prompt, `task.prompt[:100]`.
fn prompt_head(prompt: &str) -> String {
    prompt.chars().take(100).collect()
}

/// One entry of `GET /api/tasks`.
pub fn list_item(task: &Task, reading: &Reading) -> Value {
    let remaining = reading.remaining(task);
    json!({
        "task_id": task.task_id,
        "status": task.status.as_str(),
        "prompt": prompt_head(&task.prompt),
        "created_at": task.created_at.isoformat(),
        "auto_resubmit_timeout": task.auto_resubmit_timeout,
        "remaining_time": remaining,
        "deadline": reading.deadline(remaining),
        "extends_used": task.extends_used,
        "extends_max": COUNTDOWN_EXTENDS_MAX,
        "feedback_placeholder": task.feedback_placeholder,
        "header_label": task.header_label,
        "loop_id": task.loop_id,
        "loop_objective": task.loop_objective,
        "loop_phase": task.loop_phase,
        "success_criteria": task.success_criteria,
        "iteration_label": task.iteration_label,
    })
}

/// The `task` of `GET /api/tasks/<task_id>`. It has the whole prompt and the answer, and it has
/// no `extends_used`, `extends_max` or `completed_at`.
pub fn detail_item(task: &Task, reading: &Reading) -> Value {
    let remaining = reading.remaining(task);
    json!({
        "task_id": task.task_id,
        "prompt": task.prompt,
        "predefined_options": task.predefined_options,
        "predefined_options_defaults": task.predefined_options_defaults,
        "status": task.status.as_str(),
        "created_at": task.created_at.isoformat(),
        "auto_resubmit_timeout": task.auto_resubmit_timeout,
        "remaining_time": remaining,
        "deadline": reading.deadline(remaining),
        "result": task.result,
        "feedback_placeholder": task.feedback_placeholder,
        "header_label": task.header_label,
        "loop_id": task.loop_id,
        "loop_objective": task.loop_objective,
        "loop_phase": task.loop_phase,
        "success_criteria": task.success_criteria,
        "iteration_label": task.iteration_label,
    })
}

/// One task of the export, with the fields that the JSON file and the Markdown file both read.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportedTask {
    pub task_id: String,
    pub status: TaskStatus,
    pub prompt: String,
    pub predefined_options: Option<Vec<String>>,
    pub predefined_options_defaults: Option<Vec<bool>>,
    pub auto_resubmit_timeout: i64,
    pub remaining_time: i64,
    pub deadline: f64,
    pub extends_used: u32,
    pub feedback_placeholder: Option<String>,
    pub header_label: Option<String>,
    pub loop_id: Option<String>,
    pub loop_objective: Option<String>,
    pub loop_phase: Option<String>,
    pub success_criteria: Option<String>,
    pub iteration_label: Option<String>,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub result: Option<TaskResult>,
}

impl ExportedTask {
    /// The task as `export_tasks` copies it. Without `include_images` the result has no image
    /// bytes.
    pub fn new(task: &Task, reading: &Reading, include_images: bool) -> Self {
        let remaining_time = reading.remaining(task);
        Self {
            task_id: task.task_id.clone(),
            status: task.status,
            prompt: task.prompt.clone(),
            predefined_options: task.predefined_options.clone(),
            predefined_options_defaults: task.predefined_options_defaults.clone(),
            auto_resubmit_timeout: task.auto_resubmit_timeout,
            remaining_time,
            deadline: reading.deadline(remaining_time),
            extends_used: task.extends_used,
            feedback_placeholder: task.feedback_placeholder.clone(),
            header_label: task.header_label.clone(),
            loop_id: task.loop_id.clone(),
            loop_objective: task.loop_objective.clone(),
            loop_phase: task.loop_phase.clone(),
            success_criteria: task.success_criteria.clone(),
            iteration_label: task.iteration_label.clone(),
            created_at: task.created_at.isoformat(),
            completed_at: task.completed_at.as_ref().map(PyDateTime::isoformat),
            result: strip_images_from_result(task.result.as_ref(), include_images)
                .map(Cow::into_owned),
        }
    }

    /// The dict of the JSON export. The keys keep the order of the Python dict, because the
    /// export is written without sorting.
    pub fn to_value(&self) -> Value {
        json!({
            "task_id": self.task_id,
            "status": self.status.as_str(),
            "prompt": self.prompt,
            "predefined_options": self.predefined_options,
            "predefined_options_defaults": self.predefined_options_defaults,
            "auto_resubmit_timeout": self.auto_resubmit_timeout,
            "remaining_time": self.remaining_time,
            "deadline": self.deadline,
            "extends_used": self.extends_used,
            "extends_max": COUNTDOWN_EXTENDS_MAX,
            "feedback_placeholder": self.feedback_placeholder,
            "header_label": self.header_label,
            "loop_id": self.loop_id,
            "loop_objective": self.loop_objective,
            "loop_phase": self.loop_phase,
            "success_criteria": self.success_criteria,
            "iteration_label": self.iteration_label,
            "created_at": self.created_at,
            "completed_at": self.completed_at,
            "result": self.result,
        })
    }
}

/// `task_queue.cleanup_completed_tasks_throttled(age_seconds=10, throttle_seconds=30.0)`, which
/// the list and the detail route call before they read. It takes the write lock of the queue, so
/// it runs on the blocking pool. `Err` means that the call panicked.
pub async fn sweep_answered(queue: &Arc<TaskQueue>) -> Result<usize, JoinError> {
    let queue = Arc::clone(queue);
    tokio::task::spawn_blocking(move || {
        queue.cleanup_completed_tasks_throttled(
            CLEANUP_AGE_SECONDS,
            HOTPATH_CLEANUP_THROTTLE_SECONDS,
        )
    })
    .await
}

/// What a read route answers when it failed inside its `try`:
/// `jsonify({"success": False, "error": "服务器内部错误"}), 500`. The cause goes to the log.
pub fn internal_error() -> Response {
    errors::json(
        StatusCode::INTERNAL_SERVER_ERROR,
        &json!({ "success": false, "error": "服务器内部错误" }),
    )
}
