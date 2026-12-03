//! The `500` answers of `tests/test_web_ui_routes.py`.
//!
//! A Python test makes `get_task_queue` or the config manager raise and reads the answer: a status
//! of 500 and a fixed text, never the text of the exception. The Rust routes call typed code with
//! no failing call, so the only failure is a panic in the work of a route, which runs on a
//! blocking thread. Two things make that panic here. `FailsOnCue` panics on a read of a clock
//! from the cue on: the queue reads the monotonic clock to sweep and to stamp a task, and the wall
//! clock to stamp an answer and to write its snapshot file. The rate limiter reads the wall clock
//! on the thread of the request, so the wall clock fails on blocking threads only. A change
//! callback of the config that panics fails a settings route in the same way. The cause carries a
//! path and a store name, so each test also checks that the answer does not repeat them.
//!
//! Python tests with no twin here: a queue that raises on `/api/test-bark` (the provider never
//! returns an error), a lock that raises on `/api/update` (the page state ignores poison), and the
//! reads of the notification settings (no call of them can fail). The note of the judgment row
//! lists them.

use std::path::Path;
use std::sync::Arc;

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use axum::Router;
use routes_support::{Answer, FailsOnCue, app_with, get, post};
use serde_json::{Value, json};

mod routes_support;

const START: f64 = 1_700_000_000.0;
const JSON: &str = "application/json";
const FORM: &str = "application/x-www-form-urlencoded";

/// What the failing clock says when it panics. No answer may repeat a word of it.
const LEAKS: [&str; 3] = ["secret", "exploded", "config store"];

/// An app on a failing clock, with a queue that writes its snapshot file in `snapshot_dir` when
/// that is given. Every route that changes the queue then also reads the wall clock to write the
/// snapshot.
fn app_on(
    clock: &Arc<FailsOnCue>,
    snapshot_dir: Option<&Path>,
) -> (Router, Arc<TaskQueue>, Arc<ConfigHandle>) {
    let shared: Arc<dyn Clock> = clock.clone();
    let queue = Arc::new(TaskQueue::new(
        10,
        snapshot_dir.map(|dir| dir.join("tasks.json")),
        shared.clone(),
    ));
    let config = Arc::new(ConfigHandle::new(Config::default()));
    let app = app_with(shared, queue.clone(), config.clone());
    (app, queue, config)
}

fn json_of(answer: &Answer) -> Value {
    serde_json::from_str(&answer.text)
        .unwrap_or_else(|error| panic!("not JSON ({error}): {}", answer.text))
}

fn assert_no_leak(answer: &Answer) {
    for word in LEAKS {
        assert!(
            !answer.text.contains(word),
            "the answer repeats `{word}`: {}",
            answer.text
        );
    }
}

/// The answer that every task route gives when its work fails.
fn assert_fixed_task_failure(answer: &Answer) {
    assert_eq!(answer.status, 500, "{}", answer.text);
    assert_eq!(
        json_of(answer),
        json!({"success": false, "error": "服务器内部错误"})
    );
    assert_no_leak(answer);
}

fn two_tasks(queue: &TaskQueue) {
    queue
        .add_task(NewTask::new("first", "p"))
        .expect("the first task");
    queue
        .add_task(NewTask::new("second", "p"))
        .expect("the second task");
}

/// Locks `TestGetTasks::test_exception_returns_500`: status 500 and `success` false. The sweep of
/// answered tasks is the first call that reads the monotonic clock.
#[tokio::test]
async fn the_list_route_gives_a_fixed_500_when_its_work_fails() {
    let clock = Arc::new(FailsOnCue::new(START));
    let (app, queue, _) = app_on(&clock, None);
    queue
        .add_task(NewTask::new("t1", "p"))
        .expect("a task to list");
    clock.arm();

    assert_fixed_task_failure(&get(&app, "/api/tasks").await);
}

/// Locks `TestGetTaskDetail::test_exception_returns_500`.
#[tokio::test]
async fn the_detail_route_gives_a_fixed_500_when_its_work_fails() {
    let clock = Arc::new(FailsOnCue::new(START));
    let (app, _, _) = app_on(&clock, None);
    clock.arm();

    assert_fixed_task_failure(&get(&app, "/api/tasks/any-id").await);
}

/// Locks `TestCreateTask::test_create_exception_500`. A new task takes both clocks.
#[tokio::test]
async fn the_create_route_gives_a_fixed_500_when_its_work_fails() {
    let clock = Arc::new(FailsOnCue::new(START));
    let (app, queue, _) = app_on(&clock, None);
    clock.arm();

    let body = br#"{"task_id":"err","prompt":"test"}"#.to_vec();
    assert_fixed_task_failure(&post(&app, "/api/tasks", Some(JSON), None, body).await);
    assert!(
        queue.get_task("err").is_none(),
        "a failed create leaves no task"
    );
}

/// Locks `TestActivateTask::test_activate_exception_500`. Switching the active task writes the
/// snapshot, and the snapshot carries the wall time.
#[tokio::test]
async fn the_activate_route_gives_a_fixed_500_when_its_work_fails() {
    let dir = tempfile::tempdir().expect("snapshot dir");
    let clock = Arc::new(FailsOnCue::new(START));
    let (app, queue, _) = app_on(&clock, Some(dir.path()));
    two_tasks(&queue);
    clock.arm_blocking();

    let answer = post(&app, "/api/tasks/second/activate", None, None, Vec::new()).await;

    assert_fixed_task_failure(&answer);
}

/// Locks `TestCloseTask::test_close_exception_500`: the status, and an `error` key.
#[tokio::test]
async fn the_close_route_gives_a_fixed_500_when_its_work_fails() {
    let dir = tempfile::tempdir().expect("snapshot dir");
    let clock = Arc::new(FailsOnCue::new(START));
    let (app, queue, _) = app_on(&clock, Some(dir.path()));
    two_tasks(&queue);
    clock.arm_blocking();

    let answer = post(&app, "/api/tasks/second/close", None, None, Vec::new()).await;

    assert_fixed_task_failure(&answer);
    assert!(json_of(&answer).get("error").is_some());
}

/// Locks `TestSubmitTaskFeedback::test_outer_exception_500`. An answer takes the wall time.
#[tokio::test]
async fn the_task_submit_route_gives_a_fixed_500_when_its_work_fails() {
    let clock = Arc::new(FailsOnCue::new(START));
    let (app, queue, _) = app_on(&clock, None);
    queue
        .add_task(NewTask::new("any", "p"))
        .expect("a task to answer");
    clock.arm_blocking();

    let body = b"feedback_text=x&selected_options=%5B%5D".to_vec();
    let answer = post(&app, "/api/tasks/any/submit", Some(FORM), None, body).await;

    assert_fixed_task_failure(&answer);
}

/// An app whose config panics on every change that reaches it, as a settings file that cannot be
/// saved. A change that changes nothing runs no callback, so each request needs a new app.
fn app_with_failing_config() -> Router {
    let clock = Arc::new(FailsOnCue::new(START));
    let (app, _, config) = app_on(&clock, None);
    config.register_local_change_callback(Arc::new(|| {
        panic!("the work fails: /Users/secret/path exploded, config store unavailable")
    }));
    app
}

/// Locks `TestUpdateNotificationConfig::test_outer_exception_returns_500`: status 500 and
/// `status` `error`. The text is the catalog text of the language, never the text of the failure.
#[tokio::test]
async fn the_notification_update_gives_a_fixed_500_when_the_config_fails() {
    for (language, message) in [("en", "Update failed"), ("zh-CN", "更新失败")] {
        let app = app_with_failing_config();

        let answer = post(
            &app,
            "/api/update-notification-config",
            Some(JSON),
            Some(language),
            br#"{"enabled":false}"#.to_vec(),
        )
        .await;

        assert_eq!(answer.status, 500, "{language}: {}", answer.text);
        assert_eq!(
            json_of(&answer),
            json!({"status": "error", "message": message}),
            "{language}"
        );
        assert_no_leak(&answer);
    }
}

/// Locks `TestUpdateFeedbackConfigEndpoint::test_config_manager_exception_returns_500`: status
/// 500, `status` `error`, and no text of the failure in the message.
#[tokio::test]
async fn the_feedback_config_update_gives_a_fixed_500_when_the_config_fails() {
    let app = app_with_failing_config();

    let answer = post(
        &app,
        "/api/update-feedback-config",
        Some(JSON),
        Some("en"),
        br#"{"frontend_countdown":120}"#.to_vec(),
    )
    .await;

    assert_eq!(answer.status, 500, "{}", answer.text);
    assert_eq!(
        json_of(&answer),
        json!({"status": "error", "message": "Update failed"})
    );
    assert_no_leak(&answer);
}
