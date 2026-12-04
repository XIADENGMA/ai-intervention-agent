use std::fs;
use std::io;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::config::files::{self, AtomicWrite, Probe};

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
///
/// The write goes through the one writer of the program, which makes a temporary file in the same
/// directory, flushes it to the disk and renames it over the target. The temporary file has the
/// hidden prefix `.tasks_`, and the file ends up private to its owner (0600) whatever it was
/// before, because it holds what the user typed (`test_atomic_write_single_home_r844`).
pub(super) fn store(path: &Path, text: Option<&str>) -> io::Result<()> {
    store_probed(path, text, None)
}

/// [`store`], with a probe that a test uses to look at the temporary file. The program passes
/// none.
fn store_probed(path: &Path, text: Option<&str>, probe: Option<&dyn Probe>) -> io::Result<()> {
    match text {
        Some(text) => files::atomic_write_text(
            path,
            text,
            AtomicWrite {
                temp_prefix: TEMP_PREFIX,
                probe,
                ..AtomicWrite::default()
            },
        ),
        None => match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

/// The start of the name of the temporary file of a save. The dot hides it from a listing, and
/// the prefix names the owner, so that a stray file can be traced.
const TEMP_PREFIX: &str = ".tasks_";

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, PoisonError};

    use super::*;
    use crate::config::files::Step;

    /// Writes down the step and the temporary file of every call that the writer makes.
    #[derive(Debug, Default)]
    struct Names(Mutex<Vec<(Step, PathBuf)>>);

    impl Probe for Names {
        fn before(&self, step: Step, file: &Path) -> io::Result<()> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((step, file.to_path_buf()));
            Ok(())
        }
    }

    /// `TestTaskQueueFile::test_the_temporary_file_keeps_its_hidden_prefix`. The queue writes
    /// through [`store`], and [`store`] is [`store_probed`] without a probe, so the probe sees the
    /// file that the queue makes. At every step it exists, it sits beside the target, and its name
    /// starts with the hidden prefix. Nothing depends on how long the write takes.
    #[test]
    fn the_temporary_file_keeps_its_hidden_prefix_and_sits_beside_the_target() {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("tasks.json");
        let probe = Names::default();

        store_probed(&target, Some("{}"), Some(&probe)).expect("store");

        let heard = probe.0.lock().unwrap_or_else(PoisonError::into_inner);
        let steps: Vec<Step> = heard.iter().map(|(step, _)| *step).collect();
        assert_eq!(
            steps,
            [Step::Write, Step::Sync, Step::Replace],
            "a probe that heard nothing would pass the checks below for the wrong reason"
        );
        for (step, file) in heard.iter() {
            assert_eq!(
                file.parent(),
                Some(dir.path()),
                "{step:?}: beside the target"
            );
            let name = file.file_name().expect("a name").to_string_lossy();
            assert!(
                name.starts_with(".tasks_") && name.ends_with(".tmp"),
                "{step:?}: the temporary file is named {name}"
            );
        }
        assert_eq!(fs::read_to_string(&target).expect("read"), "{}");
    }
}
