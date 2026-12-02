//! Replays `contract/vectors/tasks_snapshot_path.json`, recorded from `task_queue_singleton.py`.
//!
//! Python accepts a port only when it is a plain integer from 1 to 65535. Rust makes that a
//! type, `NonZeroU16`, so the replay turns each recorded value into one the way a caller would.

use std::num::NonZeroU16;
use std::path::Path;

use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, snapshot_path};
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
