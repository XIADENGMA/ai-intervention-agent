//! `GET /api/config`: what the page shows now.
//!
//! The answer has one of four shapes, tried in this order.
//!
//! 1. A task is active: its prompt, options and countdown, with the clock readings that the page
//!    needs to correct its own clock.
//! 2. No task is active but one is waiting: that task becomes the active one, and the answer is
//!    the first shape. The queue keeps one task active while any waits, so this is a guard.
//! 3. The queue holds tasks and all of them are done: the page without content.
//! 4. The queue holds no task: the single question that the process was started for.
//!
//! The first request also registers the callback that carries a change of the countdown setting
//! to the tasks (see `web::config_sync`).

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use super::get;
use crate::clock::Clock;
use crate::config::Config;
use crate::tasks::{Task, TaskQueue};
use crate::web::config_sync::ensure_task_queue_runtime_hooks;
use crate::web::countdown::default_auto_resubmit_timeout;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::single_task::{SingleTask, SingleTaskState};
use crate::web::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/config",
        get(get_api_config, Policy::Per("300 per minute")),
    )
}

async fn get_api_config(State(state): State<AppState>) -> Response {
    ensure_task_queue_runtime_hooks(&state);
    // Making a task active writes the queue's snapshot file, so the work stays off the runtime
    // threads.
    match tokio::task::spawn_blocking(move || config_body(&state)).await {
        Ok(body) => errors::json(StatusCode::OK, &body),
        Err(error) => {
            tracing::error!("could not read the configuration of the page: {error}");
            errors::json(StatusCode::INTERNAL_SERVER_ERROR, &error_body())
        }
    }
}

/// The part of the queue that the answer reads. A trait, so that a test can stand in a queue in a
/// state that the real one never reaches: a task waits and none is active.
pub trait TaskSource {
    fn get_active_task(&self) -> Option<Arc<Task>>;
    fn get_first_incomplete_task(&self) -> Option<Arc<Task>>;
    /// Python ignores a refusal, and so does the caller.
    fn set_active_task(&self, task_id: &str);
    fn has_tasks(&self) -> bool;
}

impl TaskSource for TaskQueue {
    fn get_active_task(&self) -> Option<Arc<Task>> {
        TaskQueue::get_active_task(self)
    }

    fn get_first_incomplete_task(&self) -> Option<Arc<Task>> {
        TaskQueue::get_first_incomplete_task(self)
    }

    fn set_active_task(&self, task_id: &str) {
        let _ = TaskQueue::set_active_task(self, task_id);
    }

    fn has_tasks(&self) -> bool {
        TaskQueue::has_tasks(self)
    }
}

/// The body of the answer for the state of the server.
pub fn config_body(state: &AppState) -> Value {
    body_for(
        state.tasks.as_ref(),
        &state.single_task,
        &state.config.snapshot(),
        state.clock.as_ref(),
    )
}

/// The body of the answer, as Python builds it in `get_api_config`. The queue is read in the order
/// of the shapes. The clock is read after the task is known, `now_monotonic` first.
pub fn body_for(
    queue: &dyn TaskSource,
    single: &SingleTask,
    config: &Config,
    clock: &dyn Clock,
) -> Value {
    let language = config.web_ui.language.as_str();
    if let Some(task) = queue.get_active_task() {
        return task_body(
            &task,
            language,
            clock.monotonic_seconds(),
            clock.unix_seconds(),
        );
    }
    if let Some(task) = queue.get_first_incomplete_task() {
        queue.set_active_task(&task.task_id);
        tracing::info!("made the first pending task active: {}", task.task_id);
        return task_body(
            &task,
            language,
            clock.monotonic_seconds(),
            clock.unix_seconds(),
        );
    }
    if queue.has_tasks() {
        tracing::info!("all tasks are done: the page shows no content");
        return all_done_body(language);
    }
    single_task_part(single, config, language)
}

/// The shape of a task that the page shows. `now_monotonic` and `server_time` are two readings of
/// the clock: the countdown left is computed from the first, and the page lines its own clock up
/// with the second.
pub fn task_body(task: &Task, language: &str, now_monotonic: f64, server_time: f64) -> Value {
    json!({
        "prompt": task.prompt,
        "prompt_html": "",
        "predefined_options": task.predefined_options,
        "predefined_options_defaults": task.predefined_options_defaults.clone().unwrap_or_default(),
        "task_id": task.task_id,
        "auto_resubmit_timeout": task.auto_resubmit_timeout,
        "remaining_time": task.get_remaining_time(now_monotonic),
        "server_time": server_time,
        "deadline": deadline(task),
        "language": language,
        "persistent": true,
        "has_content": true,
        "initial_empty": false,
        "feedback_placeholder": task.feedback_placeholder,
        "header_label": task.header_label,
        "loop_id": task.loop_id,
        "loop_objective": task.loop_objective,
        "loop_phase": task.loop_phase,
        "success_criteria": task.success_criteria,
        "iteration_label": task.iteration_label,
    })
}

/// Where the countdown ends in Unix seconds: the creation time plus the countdown. A creation
/// time with no offset is read as UTC, as the queue does. Python would read it as local time.
fn deadline(task: &Task) -> f64 {
    let created = task.created_at.as_utc().timestamp().unwrap_or_default();
    created + task.auto_resubmit_timeout as f64
}

/// The page when the queue holds tasks and all of them are done. It has no clock readings.
pub fn all_done_body(language: &str) -> Value {
    json!({
        "prompt": "",
        "prompt_html": "",
        "predefined_options": [],
        "predefined_options_defaults": [],
        "task_id": null,
        "auto_resubmit_timeout": 0,
        "language": language,
        "persistent": true,
        "has_content": false,
        "initial_empty": false,
    })
}

/// The shape of the single question. `effective_timeout` is the countdown shown, which is also the
/// time left because nothing counts it down.
pub fn single_task_body(single: &SingleTaskState, effective_timeout: i64, language: &str) -> Value {
    json!({
        "prompt": single.prompt,
        "prompt_html": "",
        "predefined_options": single.options,
        "predefined_options_defaults": single.options_defaults,
        "task_id": single.task_id,
        "auto_resubmit_timeout": effective_timeout,
        "remaining_time": effective_timeout,
        "language": language,
        "persistent": true,
        "has_content": single.has_content,
        "initial_empty": single.initial_empty,
    })
}

/// The single question, with the countdown that the setting gives while no caller named one. The
/// shown value is stored, so the next reader sees what the page saw.
fn single_task_part(single: &SingleTask, config: &Config, language: &str) -> Value {
    let state = single.snapshot();
    let mut effective = state.auto_resubmit_timeout;
    if !state.timeout_explicit {
        effective = default_auto_resubmit_timeout(config);
        single.lock().auto_resubmit_timeout = effective;
    }
    single_task_body(&state, effective, language)
}

/// What the page gets with a `500`: the empty page. Nothing in Rust reaches it except a panic of
/// the code above.
pub fn error_body() -> Value {
    json!({
        "prompt": "",
        "prompt_html": "",
        "predefined_options": [],
        "predefined_options_defaults": [],
        "task_id": null,
        "auto_resubmit_timeout": 0,
        "language": "auto",
        "persistent": true,
        "has_content": false,
        "initial_empty": true,
    })
}
