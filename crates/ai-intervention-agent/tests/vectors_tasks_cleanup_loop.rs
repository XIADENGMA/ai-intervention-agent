//! Replays `contract/vectors/tasks_cleanup_loop.json`: the numbers inside the Python cleanup
//! loop and the defaults of the calls that clean up. Rust keeps each of them as a constant, and
//! the replay compares the constant with what the Python code did.

use ai_intervention_agent::tasks::{
    CLEANUP_AGE_SECONDS, CLEANUP_PERIOD, DEFAULT_MAX_TASKS, HOTPATH_CLEANUP_THROTTLE_SECONDS,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn the_loop_waits_and_cleans_with_the_recorded_numbers() {
    let data = vectors::load("tasks_cleanup_loop").expect("load vectors");
    let recorded = &data["loop"];
    let waits = recorded["wait_timeouts"].as_array().expect("waits").len();
    let cleanups = recorded["ages"].as_array().expect("ages").len();
    let got = json!({
        "wait_timeouts": vec![CLEANUP_PERIOD.as_secs(); waits],
        "ages": vec![CLEANUP_AGE_SECONDS; cleanups],
    });

    let mut replay = Replay::new();
    replay.check("cleanup loop", &Value::Null, &got, recorded);
    replay.finish("tasks_cleanup_loop loop");
}

#[test]
fn the_cleanup_defaults_match_python() {
    let data = vectors::load("tasks_cleanup_loop").expect("load vectors");
    let got = json!({
        "max_tasks": DEFAULT_MAX_TASKS,
        "cleanup_age_seconds": CLEANUP_AGE_SECONDS,
        "throttled_age_seconds": CLEANUP_AGE_SECONDS,
        "throttle_seconds": HOTPATH_CLEANUP_THROTTLE_SECONDS,
    });

    let mut replay = Replay::new();
    replay.check("cleanup defaults", &Value::Null, &got, &data["defaults"]);
    replay.finish("tasks_cleanup_loop defaults");
}
