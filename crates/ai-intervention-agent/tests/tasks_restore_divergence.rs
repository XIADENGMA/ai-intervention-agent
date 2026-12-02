//! Snapshot files that Python restores and Rust restores differently. No recorded vector can
//! cover them, as the replay would differ by design.
//!
//! Decision D1: Rust parses the file with `serde_json`, which refuses `NaN`, `Infinity` and lone
//! surrogate escapes, so the whole file counts as corrupt. The Python queue keeps the other
//! tasks of such a file.
//!
//! Countdowns are `i64` in Rust. A larger integer does not fit, so that task is skipped, where
//! Python keeps it with its huge countdown.
//!
//! A file that Python wrote holds neither: its countdowns are bounded and its text is scrubbed
//! at the edge. Only a hand-edited file is affected.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::tasks::TaskQueue;

/// 2027-01-15T08:00:00Z, the stamp that the quarantine name must carry.
const START: f64 = 1_800_000_000.0;
const QUARANTINED: &str = "tasks.json.corrupt-20270115T080000Z";

fn task(task_id: &str, prompt: &str, timeout: &str) -> String {
    format!(
        r#"{{"task_id":"{task_id}","prompt":"{prompt}","predefined_options":null,"predefined_options_defaults":null,"auto_resubmit_timeout":{timeout},"auto_resubmit_timeout_explicit":false,"created_at":"2027-01-15T07:59:00+00:00","status":"pending"}}"#
    )
}

fn snapshot(tasks: &[String]) -> String {
    format!(
        r#"{{"version":1,"active_task_id":null,"tasks":[{}],"saved_at":"2027-01-15T07:59:30+00:00"}}"#,
        tasks.join(",")
    )
}

fn open(text: &str) -> (tempfile::TempDir, TaskQueue) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("tasks.json");
    fs::write(&path, text).expect("write the snapshot");
    let queue = TaskQueue::new(10, Some(path), Arc::new(ManualClock::new(START)));
    (dir, queue)
}

fn restored_ids(queue: &TaskQueue) -> Vec<String> {
    queue
        .get_all_tasks()
        .iter()
        .map(|task| task.task_id.clone())
        .collect()
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = fs::read_dir(dir)
        .expect("read the directory")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    files.sort();
    files
}

#[test]
fn a_file_with_a_value_serde_refuses_is_quarantined_whole() {
    let cases = [
        ("not a number", "p", "NaN"),
        ("infinity", "p", "Infinity"),
        ("lone surrogate", r"\ud800", "240"),
    ];
    for (name, prompt, timeout) in cases {
        let text = snapshot(&[task("a", prompt, timeout), task("b", "p", "240")]);
        let (dir, queue) = open(&text);

        assert!(restored_ids(&queue).is_empty(), "{name}: no task restored");
        assert_eq!(
            files_in(dir.path()),
            [QUARANTINED],
            "{name}: the file moved aside"
        );
    }
}

#[test]
fn a_countdown_beyond_64_bits_drops_that_task_only() {
    let text = snapshot(&[
        task("a", "p", "1000000000000000000000000000000"),
        task("b", "p", "240"),
    ]);
    let (dir, queue) = open(&text);

    assert_eq!(restored_ids(&queue), ["b"]);
    assert_eq!(files_in(dir.path()), ["tasks.json"]);
}

#[test]
fn the_same_file_without_the_odd_value_restores() {
    let text = snapshot(&[task("a", "p", "240"), task("b", "p", "240")]);
    let (_dir, queue) = open(&text);

    assert_eq!(restored_ids(&queue), ["a", "b"]);
}
