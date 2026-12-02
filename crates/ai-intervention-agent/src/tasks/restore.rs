use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value};
use tracing::{info, warn};

use super::loops::Ledger;
use super::pydatetime::PyDateTime;
use super::pyvalue::{coerce_bool_list, coerce_int, coerce_str, coerce_str_list, truthy};
use super::state::State;
use super::status::TaskStatus;
use super::task::{Task, normalize_optional_text};
use crate::clock::Clock;
use crate::constants::{
    AUTO_RESUBMIT_TIMEOUT_DEFAULT, HEADER_LABEL_MAX_LENGTH, LOOP_ID_MAX_LENGTH,
    LOOP_LABEL_MAX_LENGTH, LOOP_TEXT_MAX_LENGTH, PLACEHOLDER_MAX_LENGTH,
};
use crate::pycompat::strip;

/// Loads the tasks that a snapshot file holds into `state`. It runs once, when the queue is
/// created. It never fails: a file that cannot be read or parsed is renamed out of the way
/// (see [`quarantine`]) and the queue starts with whatever was restored before the error.
///
/// Every restored task starts as pending. The file's `active_task_id` or, failing that, the
/// first task becomes the active one. A task's age counts: its countdown started when it was
/// created, not when the process restarted.
pub(super) fn restore(state: &mut State, path: &Path, clock: &dyn Clock) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            warn!("task restore failed, the queue starts empty: {error}");
            quarantine(path, clock, &error.to_string());
            return;
        }
    };
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => {
            warn!("task restore failed, the queue starts empty: {error}");
            quarantine(path, clock, &error.to_string());
            return;
        }
    };
    if strip(&text).is_empty() {
        return;
    }
    if let Err(reason) = restore_text(state, &text, clock) {
        warn!("task restore failed, the queue starts empty: {reason}");
        quarantine(path, clock, &reason);
    }
}

/// The parts of a restore that Python runs in one `try`. An `Err` means the file is corrupt.
fn restore_text(state: &mut State, text: &str, clock: &dyn Clock) -> Result<(), String> {
    let data: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let Value::Object(data) = data else {
        warn!("the snapshot file has another version, ignored");
        return Ok(());
    };
    if !is_version_one(data.get("version")) {
        warn!("the snapshot file has another version, ignored");
        return Ok(());
    }

    let restore_now = PyDateTime::now_utc(clock);
    let saved_at = match data.get("saved_at") {
        Some(value) if truthy(value) => value
            .as_str()
            .ok_or_else(|| "fromisoformat: argument must be str".to_owned())
            .and_then(|text| {
                PyDateTime::from_isoformat(text)
                    .map_err(|_| format!("Invalid isoformat string: {text:?}"))
            })?,
        _ => restore_now,
    };
    let elapsed_since_save = restore_now
        .seconds_since(&saved_at)
        .ok_or_else(|| "can't subtract offset-naive and offset-aware datetimes".to_owned())?
        .max(0.0);

    let mut restored = 0_usize;
    let mut skipped = 0_usize;
    let items: &[Value] = match data.get("tasks") {
        Some(Value::Array(items)) => items,
        _ => &[],
    };
    for item in items {
        let Value::Object(item) = item else {
            skipped += 1;
            continue;
        };
        let null = Value::Null;
        let task_id = item.get("task_id").unwrap_or(&null);
        let prompt = item.get("prompt").unwrap_or(&null);
        if !truthy(task_id) || !truthy(prompt) {
            skipped += 1;
            continue;
        }
        if item.get("status").and_then(Value::as_str) == Some(TaskStatus::Completed.as_str()) {
            continue;
        }
        match restore_task(item, task_id, prompt, restore_now, clock) {
            Ok(task) => {
                state.tasks.insert(task.task_id.clone(), Arc::new(task));
                restored += 1;
            }
            Err(reason) => {
                skipped += 1;
                warn!(
                    "skipped one task that could not be restored: task_id={task_id} err={reason}"
                );
            }
        }
    }

    let active_id = data.get("active_task_id").unwrap_or(&Value::Null);
    let mut activated = None;
    if truthy(active_id) {
        match active_id {
            // Python looks the value up in a dict, and an unhashable key raises `TypeError`.
            // Whatever was restored stays, and the file is set aside.
            Value::Array(_) | Value::Object(_) => return Err("unhashable type".to_owned()),
            Value::String(id) if state.tasks.contains_key(id) => activated = Some(id.clone()),
            _ => {}
        }
    }
    let activated = activated.or_else(|| state.tasks.keys().next().cloned());
    if let Some(id) = activated {
        if let Some(task) = state.tasks.get_mut(&id) {
            Arc::make_mut(task).status = TaskStatus::Active;
        }
        state.active_task_id = Some(id);
    }

    let ledger = Ledger::restore(data.get("loop_history").unwrap_or(&Value::Null));
    if !ledger.is_empty() {
        state.ledger = ledger;
    }

    if restored > 0 {
        info!(
            "restored {restored} unfinished tasks from the snapshot file (saved {elapsed_since_save:.0}s ago, {skipped} damaged items skipped)"
        );
    } else if skipped > 0 {
        warn!("all {skipped} tasks in the snapshot file are damaged, skipped");
    }
    Ok(())
}

/// `data.get("version") != 1` is false for `1`, for `1.0` and for `true`.
fn is_version_one(version: Option<&Value>) -> bool {
    match version {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64() == Some(1.0),
        _ => false,
    }
}

/// One task of the file. Python builds a pydantic model here, so a wrong type is an error.
/// The caller has checked that `task_id` and `prompt` are not empty.
fn restore_task(
    item: &Map<String, Value>,
    task_id: &Value,
    prompt: &Value,
    restore_now: PyDateTime,
    clock: &dyn Clock,
) -> Result<Task, String> {
    let created_text = item
        .get("created_at")
        .ok_or_else(|| "'created_at'".to_owned())?
        .as_str()
        .ok_or_else(|| "fromisoformat: argument must be str".to_owned())?;
    let created_at = PyDateTime::from_isoformat(created_text)
        .map_err(|_| format!("Invalid isoformat string: {created_text:?}"))?;
    // A clock set back between the save and the restore makes `created_at` later than now. The
    // age is never below zero, so such a task does not gain the seconds that were set back.
    let age_since_creation = restore_now
        .seconds_since(&created_at)
        .ok_or_else(|| "can't subtract offset-naive and offset-aware datetimes".to_owned())?
        .max(0.0);

    let null = Value::Null;
    let field = |key: &str| item.get(key).unwrap_or(&null);
    let text = |key: &str, max_chars: usize| {
        normalize_optional_text(item.get(key).and_then(Value::as_str), max_chars)
    };

    let invalid = |name: &str| format!("validation error for Task: {name}");
    let task_id = coerce_str(task_id).ok_or_else(|| invalid("task_id"))?;
    let prompt = coerce_str(prompt).ok_or_else(|| invalid("prompt"))?;
    let predefined_options = coerce_str_list(field("predefined_options"))
        .ok_or_else(|| invalid("predefined_options"))?;
    let predefined_options_defaults = coerce_bool_list(field("predefined_options_defaults"))
        .ok_or_else(|| invalid("predefined_options_defaults"))?;
    let auto_resubmit_timeout = match item.get("auto_resubmit_timeout") {
        Some(value) => coerce_int(value).ok_or_else(|| invalid("auto_resubmit_timeout"))?,
        None => AUTO_RESUBMIT_TIMEOUT_DEFAULT,
    };

    Ok(Task {
        task_id,
        prompt,
        predefined_options,
        predefined_options_defaults,
        auto_resubmit_timeout,
        auto_resubmit_timeout_explicit: truthy(field("auto_resubmit_timeout_explicit")),
        created_at,
        created_at_monotonic: clock.monotonic_seconds() - age_since_creation,
        status: TaskStatus::Pending,
        result: None,
        completed_at: None,
        extends_used: 0,
        typing_extends_used: 0,
        feedback_placeholder: text("feedback_placeholder", PLACEHOLDER_MAX_LENGTH),
        header_label: text("header_label", HEADER_LABEL_MAX_LENGTH),
        loop_id: text("loop_id", LOOP_ID_MAX_LENGTH),
        loop_objective: text("loop_objective", LOOP_TEXT_MAX_LENGTH),
        loop_phase: text("loop_phase", LOOP_LABEL_MAX_LENGTH),
        success_criteria: text("success_criteria", LOOP_TEXT_MAX_LENGTH),
        iteration_label: text("iteration_label", LOOP_LABEL_MAX_LENGTH),
        prompt_images: Arc::from([]),
    })
}

/// Renames a damaged snapshot file to `<name>.corrupt-<UTC time>` so that the next save does
/// not overwrite it. A person can then look at it, or delete it. A second file in the same
/// second replaces the first.
fn quarantine(path: &Path, clock: &dyn Clock, reason: &str) {
    let stamp = PyDateTime::now_utc(clock).compact_stamp();
    let Some(name) = path.file_name() else {
        return;
    };
    let mut renamed = name.to_os_string();
    renamed.push(format!(".corrupt-{stamp}"));
    let target = path.with_file_name(renamed);
    match fs::rename(path, &target) {
        Ok(()) => warn!(
            "renamed the damaged snapshot file to {} (reason: {reason}). Keep it to look into a power loss or a failed fsync, or delete it",
            target.display()
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => warn!("could not rename the damaged snapshot file, ignored: {error}"),
    }
}
