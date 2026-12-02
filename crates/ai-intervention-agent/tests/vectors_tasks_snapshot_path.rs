//! Replays `contract/vectors/tasks_snapshot_path.json`, recorded from `task_queue_singleton.py`.
//!
//! Python accepts a port only when it is a plain integer from 1 to 65535. Rust makes that a
//! type, `NonZeroU16`, so the replay turns each recorded value into one the way a caller would.

use std::fs;
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue, snapshot_path};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn port_of(value: &Value) -> Option<NonZeroU16> {
    value
        .as_i64()
        .and_then(|port| u16::try_from(port).ok())
        .and_then(NonZeroU16::new)
}

fn file_name(port: Option<NonZeroU16>) -> String {
    snapshot_path(Path::new("data"), port)
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a file name")
        .to_owned()
}

#[test]
fn the_snapshot_name_follows_the_port() {
    let data = vectors::load("tasks_snapshot_path").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["bind"].as_array().expect("bind") {
        let port = port_of(&case["port"]);
        let got = json!({
            "port": case["port"],
            "bound": port.is_some(),
            "name": file_name(port),
        });
        replay.check("snapshot_path", &case["port"], &got, case);
    }
    replay.finish("tasks_snapshot_path");
}

#[test]
fn the_web_ui_queue_has_the_recorded_size_and_name() {
    let data = vectors::load("tasks_snapshot_path").expect("load vectors");
    let got = json!({"max_tasks": DEFAULT_MAX_TASKS, "name": file_name(None)});
    assert_eq!(got, data["queue"]);
}

#[test]
fn a_queue_in_a_data_dir_writes_the_recorded_file() {
    let data = vectors::load("tasks_snapshot_path").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["bind"].as_array().expect("bind") {
        let dir = tempfile::tempdir().expect("temp dir");
        let clock = Arc::new(ManualClock::new(1_800_000_000.0));
        let queue =
            TaskQueue::in_data_dir(DEFAULT_MAX_TASKS, dir.path(), port_of(&case["port"]), clock);
        queue.add_task(NewTask::new("a", "question")).expect("add");

        let mut files: Vec<String> = fs::read_dir(dir.path())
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
        replay.check(
            "queue in a data dir",
            &case["port"],
            &json!(files),
            &json!([case["name"]]),
        );
    }
    replay.finish("tasks_snapshot_path in_data_dir");
}
