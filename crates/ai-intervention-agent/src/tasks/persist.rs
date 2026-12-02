use std::fs;
use std::io::{self, Write};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::pydatetime::PyDateTime;
use super::pyvalue::dumps;
use super::state::State;
use super::status::TaskStatus;
use super::task::Task;

/// The queue size of the Web UI process.
pub const DEFAULT_MAX_TASKS: usize = 10;

/// Where a Web UI process keeps its snapshot: `tasks.json`, or `tasks-<port>.json` once the
/// process knows its port. Several Web UIs can share one data directory, and a file per port
/// keeps one process from restoring the tasks of another.
///
/// Python decides this in `task_queue_singleton.py` with a module-level port that must be bound
/// before the queue exists. Here the caller picks the directory and the port when it creates
/// the queue.
pub fn snapshot_path(data_dir: &Path, port: Option<NonZeroU16>) -> PathBuf {
    match port {
        None => data_dir.join("tasks.json"),
        Some(port) => data_dir.join(format!("tasks-{port}.json")),
    }
}

/// The snapshot file text for the tasks that still wait for an answer, or `None` when there is
/// nothing to keep and the file should go.
///
/// Answered tasks are not saved, and neither are the counters of extends or the prompt images.
pub(super) fn render(state: &State, saved_at: PyDateTime) -> Option<String> {
    let tasks: Vec<Value> = state
        .tasks
        .values()
        .filter(|task| task.status != TaskStatus::Completed)
        .map(|task| task_json(task))
        .collect();
    if tasks.is_empty() && state.ledger.is_empty() {
        return None;
    }
    let data = json!({
        "version": 1,
        "active_task_id": state.active_task_id,
        "tasks": tasks,
        "loop_history": state.ledger.to_json(),
        "saved_at": saved_at.isoformat(),
    });
    Some(dumps(&data))
}

fn task_json(task: &Task) -> Value {
    let mut map = Map::new();
    map.insert("task_id".into(), json!(task.task_id));
    map.insert("prompt".into(), json!(task.prompt));
    map.insert("predefined_options".into(), json!(task.predefined_options));
    map.insert(
        "predefined_options_defaults".into(),
        json!(task.predefined_options_defaults),
    );
    map.insert(
        "auto_resubmit_timeout".into(),
        json!(task.auto_resubmit_timeout),
    );
    map.insert(
        "auto_resubmit_timeout_explicit".into(),
        json!(task.auto_resubmit_timeout_explicit),
    );
    map.insert("created_at".into(), json!(task.created_at.isoformat()));
    map.insert("status".into(), json!(task.status));
    map.insert(
        "feedback_placeholder".into(),
        json!(task.feedback_placeholder),
    );
    map.insert("header_label".into(), json!(task.header_label));
    map.insert("loop_id".into(), json!(task.loop_id));
    map.insert("loop_objective".into(), json!(task.loop_objective));
    map.insert("loop_phase".into(), json!(task.loop_phase));
    map.insert("success_criteria".into(), json!(task.success_criteria));
    map.insert("iteration_label".into(), json!(task.iteration_label));
    Value::Object(map)
}

/// Writes the snapshot, or removes the file when there is none. A missing file is fine.
pub(super) fn store(path: &Path, text: Option<&str>) -> io::Result<()> {
    match text {
        Some(text) => atomic_write_text(path, text, ".tasks_"),
        None => match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

const REPLACE_RETRY_DELAYS: [Duration; 5] = [
    Duration::from_millis(10),
    Duration::from_millis(20),
    Duration::from_millis(50),
    Duration::from_millis(100),
    Duration::from_millis(200),
];

/// Replaces the whole file with `text`: a temporary file in the same directory is written,
/// flushed to disk and then renamed over the target. A reader sees the old content or the new
/// one, and a crash leaves no half-written file. The temporary file is private to the owner
/// (mode 0600), as the file may hold what the user typed. Port of `atomic_write_text`.
///
/// On Windows the rename fails while another process holds the target open, which antivirus
/// and indexers do for a few milliseconds after a write. It is retried up to five times,
/// 0.38 seconds in all.
pub(super) fn atomic_write_text(path: &Path, text: &str, temp_prefix: &str) -> io::Result<()> {
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let mut temp = tempfile::Builder::new()
        .prefix(temp_prefix)
        .suffix(".tmp")
        .tempfile_in(dir)?;
    temp.write_all(text.as_bytes())?;
    temp.flush()?;
    temp.as_file().sync_all()?;

    let mut delays = REPLACE_RETRY_DELAYS.iter();
    loop {
        match temp.persist(path) {
            Ok(_) => return Ok(()),
            Err(failure) => {
                let delay = delays.next();
                match delay {
                    Some(delay) if windows_file_busy(&failure.error) => {
                        thread::sleep(*delay);
                        temp = failure.file;
                    }
                    // Dropping the temporary file removes it.
                    _ => return Err(failure.error),
                }
            }
        }
    }
}

/// Windows error codes 5, 32 and 33: another process has the file open.
fn windows_file_busy(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}
