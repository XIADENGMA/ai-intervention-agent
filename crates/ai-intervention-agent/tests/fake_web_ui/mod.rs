//! A scripted stand-in for the Web UI, for tests of the MCP tool.
//!
//! It keeps the tasks that were posted, answers the routes the tool calls and sends events on the
//! stream. A test decides when a task is done and what the Web UI answers.

// Every test crate compiles this file on its own and uses a part of it.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

#[derive(Default)]
pub struct Shared {
    pub posted: Mutex<Vec<Value>>,
    pub closed: Mutex<Vec<String>>,
    pub tasks: Mutex<HashMap<String, Value>>,
    pub post_reply: Mutex<Option<(u16, Value)>>,
    pub get_status: Mutex<Option<u16>>,
    pub events_status: Mutex<Option<u16>>,
    pub post_delay: Mutex<std::time::Duration>,
    pub close_status: Mutex<Option<u16>>,
    pub close_statuses: Mutex<HashMap<String, u16>>,
    pub close_delay: Mutex<std::time::Duration>,
    pub close_delays: Mutex<HashMap<String, std::time::Duration>>,
    pub subscribers: Mutex<Vec<mpsc::UnboundedSender<String>>>,
    pub get_hits: Mutex<usize>,
    pub logs: Mutex<Vec<Value>>,
    pub system_status: Mutex<Option<u16>>,
}

pub struct MockWebUi {
    pub port: u16,
    pub shared: Arc<Shared>,
    server: JoinHandle<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MockWebUi {
    pub async fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let router = Router::new()
            .route(
                "/api/health",
                get(|| async {
                    Json(json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")}))
                }),
            )
            .route("/api/tasks", post(create_task).get(list_tasks))
            .route("/api/system/sse-stats", get(sse_stats))
            .route("/api/system/recent-logs", get(recent_logs))
            .route("/api/tasks/{id}", get(get_task))
            .route("/api/tasks/{id}/close", post(close_task))
            .route("/api/events", get(events))
            .route(
                "/api/lease",
                post(|| async { Json(json!({"status": "ok", "leases": 1})) }),
            )
            .route(
                "/api/lease/release",
                post(|| async { Json(json!({"status": "ok", "leases": 0, "exiting": false})) }),
            )
            .with_state(Arc::clone(&shared));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Self {
            port,
            shared,
            server,
        }
    }

    /// Stop accepting connections, as a Web UI that exited.
    pub fn stop(&self) {
        self.server.abort();
    }

    pub fn posted(&self) -> Vec<Value> {
        lock(&self.shared.posted).clone()
    }

    pub fn closed(&self) -> Vec<String> {
        lock(&self.shared.closed).clone()
    }

    pub async fn wait_for_post(&self) -> Value {
        for _ in 0..500 {
            if let Some(first) = lock(&self.shared.posted).first() {
                return first.clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("no task was posted");
    }

    /// The task id of the first posted task.
    pub async fn first_task_id(&self) -> String {
        self.wait_for_post().await["task_id"]
            .as_str()
            .expect("task id")
            .to_owned()
    }

    /// Mark the task as done with `result` and tell the listeners.
    pub fn complete(&self, task_id: &str, result: &Value, event: bool) {
        if let Some(task) = lock(&self.shared.tasks).get_mut(task_id) {
            task["status"] = json!("completed");
            task["result"] = result.clone();
        }
        if event {
            self.event(&json!({"task_id": task_id, "new_status": "completed"}));
        }
    }

    pub fn event(&self, body: &Value) {
        let line = format!("data: {body}\n\n");
        lock(&self.shared.subscribers).retain(|sender| sender.send(line.clone()).is_ok());
    }

    pub fn reply_to_post(&self, status: u16, body: Value) {
        *lock(&self.shared.post_reply) = Some((status, body));
    }

    pub fn answer_gets_with(&self, status: u16) {
        *lock(&self.shared.get_status) = Some(status);
    }

    pub fn delay_post_reply(&self, delay: std::time::Duration) {
        *lock(&self.shared.post_delay) = delay;
    }

    /// The status of `POST /api/tasks/{id}/close`, instead of 200. A refused close keeps the task.
    pub fn answer_close_with(&self, status: u16) {
        *lock(&self.shared.close_status) = Some(status);
    }

    /// The status of the close of one task. It wins over `answer_close_with`.
    pub fn answer_close_of(&self, task_id: &str, status: u16) {
        lock(&self.shared.close_statuses).insert(task_id.to_owned(), status);
    }

    /// How long the Web UI takes to answer a close. The close is counted when it arrives.
    pub fn delay_close_reply(&self, delay: std::time::Duration) {
        *lock(&self.shared.close_delay) = delay;
    }

    /// How long the Web UI takes to answer the close of one task. It wins over `delay_close_reply`.
    pub fn delay_close_reply_of(&self, task_id: &str, delay: std::time::Duration) {
        lock(&self.shared.close_delays).insert(task_id.to_owned(), delay);
    }

    pub fn answer_events_with(&self, status: u16) {
        *lock(&self.shared.events_status) = Some(status);
    }

    /// The status of `GET /api/tasks`, the statistics and the recent logs, instead of 200.
    pub fn answer_system_routes_with(&self, status: u16) {
        *lock(&self.shared.system_status) = Some(status);
    }

    pub fn set_logs(&self, logs: Vec<Value>) {
        *lock(&self.shared.logs) = logs;
    }
}

async fn create_task(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    lock(&shared.posted).push(body.clone());
    let delay = *lock(&shared.post_delay);
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    if let Some((status, reply)) = lock(&shared.post_reply).clone() {
        return (StatusCode::from_u16(status).expect("status"), Json(reply));
    }
    let id = body["task_id"].as_str().unwrap_or_default().to_owned();
    lock(&shared.tasks).insert(
        id.clone(),
        json!({"task_id": id, "status": "active", "prompt": body["prompt"]}),
    );
    (
        StatusCode::OK,
        Json(json!({"success": true, "task_id": id})),
    )
}

async fn get_task(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> impl IntoResponse {
    *lock(&shared.get_hits) += 1;
    if let Some(status) = *lock(&shared.get_status) {
        return (
            StatusCode::from_u16(status).expect("status"),
            Json(json!({"success": false})),
        );
    }
    match lock(&shared.tasks).get(&id) {
        Some(task) => (StatusCode::OK, Json(json!({"success": true, "task": task}))),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"success": false, "error": "not found"})),
        ),
    }
}

async fn close_task(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    lock(&shared.closed).push(id.clone());
    let own = lock(&shared.close_delays).get(&id).copied();
    let delay = own.unwrap_or_else(|| *lock(&shared.close_delay));
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    let own = lock(&shared.close_statuses).get(&id).copied();
    let status = own.or_else(|| *lock(&shared.close_status));
    if let Some(status) = status {
        return (
            StatusCode::from_u16(status).expect("status"),
            Json(json!({"success": false})),
        );
    }
    lock(&shared.tasks).remove(&id);
    (StatusCode::OK, Json(json!({"success": true})))
}

async fn events(State(shared): State<Arc<Shared>>) -> axum::response::Response {
    if let Some(status) = *lock(&shared.events_status) {
        return StatusCode::from_u16(status)
            .expect("status")
            .into_response();
    }
    let (sender, receiver) = mpsc::unbounded_channel::<String>();
    lock(&shared.subscribers).push(sender);
    let stream = futures_util::stream::unfold(receiver, |mut receiver| async move {
        let line = receiver.recv().await?;
        Some((Ok::<_, std::io::Error>(line), receiver))
    });
    (
        [("content-type", "text/event-stream")],
        Body::from_stream(stream),
    )
        .into_response()
}

async fn list_tasks(State(shared): State<Arc<Shared>>) -> impl IntoResponse {
    if let Some(status) = *lock(&shared.system_status) {
        return (
            StatusCode::from_u16(status).expect("status"),
            Json(json!({"success": false})),
        );
    }
    let tasks = lock(&shared.tasks);
    let active = tasks
        .values()
        .filter(|task| task["status"] == "active")
        .count();
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "tasks": tasks.values().collect::<Vec<_>>(),
            "stats": {"total": tasks.len(), "pending": 0, "active": active, "completed": 0},
        })),
    )
}

async fn sse_stats(State(shared): State<Arc<Shared>>) -> impl IntoResponse {
    if let Some(status) = *lock(&shared.system_status) {
        return (
            StatusCode::from_u16(status).expect("status"),
            Json(json!({"success": false})),
        );
    }
    let subscribers = lock(&shared.subscribers).len();
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "emit_total": 3,
            "latest_event_id": 7,
            "gap_warnings_emitted": 0,
            "backpressure_discards": 0,
            "subscriber_count": subscribers,
            "history_size": 2,
            "heartbeat_total": 1,
            "oversize_drops": 0,
            "emit_by_type": {"task_changed": 3},
            "ignored_extra": true,
        })),
    )
}

async fn recent_logs(State(shared): State<Arc<Shared>>) -> impl IntoResponse {
    if let Some(status) = *lock(&shared.system_status) {
        return (
            StatusCode::from_u16(status).expect("status"),
            Json(json!({"success": false})),
        );
    }
    let entries = lock(&shared.logs).clone();
    (
        StatusCode::OK,
        Json(json!({"success": true, "entries": entries})),
    )
}
