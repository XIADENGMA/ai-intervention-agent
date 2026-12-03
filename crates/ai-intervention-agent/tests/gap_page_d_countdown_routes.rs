//! The countdown of a task, changed through the routes: who is told, and how often it is allowed.
//!
//! Locks `tests/test_countdown_changes_reach_other_clients_over_sse_r890.py::TestRoutesPushTheChange`
//! and `tests/test_feat_mining6_freeze_countdown.py::TestRouteContent::test_route_has_rate_limit`.
//! `TestQueueAnnouncesCountdownChanges` of the first file is replayed on the queue by
//! `vectors_tasks_queue` and `vectors_tasks_gap_queue`, which record the events of every
//! extension, freeze and new default. Python reads the decorator of the freeze route in the
//! source and wants `10 per minute`. Here the route gets twelve requests in a few seconds.
//!
//! The Python tests subscribe to the real bus and read what a client would read. These tests do
//! the same: the bus forwards the events of the queue, and the routes are called through the
//! real router.

use std::cell::Cell;
use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::schemas::validate_payload;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::config_sync::ensure_task_queue_runtime_hooks;
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::task_view::COUNTDOWN_EXTENDS_MAX;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::{Value, json};
use tower::ServiceExt;

const TASK: &str = "r890-task";

struct Rig {
    app: Router,
    state: AppState,
    config: Arc<ConfigHandle>,
    tasks: Arc<TaskQueue>,
    clock: Arc<ManualClock>,
    /// How many `task_changed` events the test has read off the bus.
    read: Cell<usize>,
}

impl Rig {
    /// A Web UI with one task that follows the config. The bus forwards the events of the queue
    /// from here on, as it does after the first `GET /api/events` of a running Web UI.
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.0));
        let config = Arc::new(ConfigHandle::new(Config::default()));
        let tasks = Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone()));
        let mut task = NewTask::new(TASK, "p");
        task.auto_resubmit_timeout = 300;
        tasks.add_task(task).expect("fits");
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            8081,
            Arc::clone(&config),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::clone(&tasks),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock.clone(),
                None,
            )),
        );
        state.events.ensure_task_forwarding(&tasks);
        Self {
            app: web::app(state.clone()),
            state,
            config,
            tasks,
            clock,
            read: Cell::new(0),
        }
    }

    /// One `POST` to `/api/tasks/<id>/<action>`. The status of the answer.
    async fn post(&self, task_id: &str, action: &str, body: Option<Value>) -> u16 {
        let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
        let mut request = Request::builder()
            .method("POST")
            .uri(format!("/api/tasks/{task_id}/{action}"))
            .header("host", "127.0.0.1:8081")
            .header("content-type", "application/json")
            .body(body)
            .expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            "127.0.0.1".parse().expect("address"),
            50_000,
        )));
        self.app
            .clone()
            .oneshot(request)
            .await
            .expect("served")
            .status()
            .as_u16()
    }

    /// The `task_changed` events that reached the bus since the last call, as a client reads them.
    async fn drain(&self) -> Vec<Value> {
        self.state.events.settle().await;
        let all: Vec<Value> = self
            .state
            .events
            .history_snapshot()
            .iter()
            .filter(|event| event.event_type == "task_changed")
            .map(|event| serde_json::from_str(&event.serialized).expect("a JSON payload"))
            .collect();
        let fresh = all[self.read.get()..].to_vec();
        self.read.set(all.len());
        fresh
    }

    fn status(&self) -> String {
        let task = self.tasks.get_task(TASK).expect("the task is there");
        serde_json::to_value(task.status)
            .expect("a status")
            .as_str()
            .expect("a string")
            .to_owned()
    }

    fn timeout(&self) -> i64 {
        self.tasks
            .get_task(TASK)
            .map(|task| task.auto_resubmit_timeout)
            .expect("the task is there")
    }
}

fn mine(events: Vec<Value>) -> Vec<Value> {
    events
        .into_iter()
        .filter(|event| event["task_id"] == TASK)
        .collect()
}

fn moves(events: &[Value]) -> Vec<(String, String)> {
    events
        .iter()
        .map(|event| {
            (
                event["old_status"].as_str().unwrap_or("none").to_owned(),
                event["new_status"].as_str().unwrap_or("none").to_owned(),
            )
        })
        .collect()
}

/// `test_extend_puts_a_task_changed_on_the_bus`.
#[tokio::test]
async fn extend_puts_a_task_changed_on_the_bus() {
    let rig = Rig::new();
    let status = rig.status();
    rig.drain().await;

    assert_eq!(
        rig.post(TASK, "extend", Some(json!({"seconds": 60}))).await,
        200
    );

    let events = mine(rig.drain().await);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(moves(&events), [(status.clone(), status)]);
    assert_eq!(
        validate_payload("task_changed", Some(&events[0])),
        Vec::<String>::new()
    );
    for key in ["active", "pending", "completed"] {
        assert!(events[0]["stats"].get(key).is_some(), "{key}: {events:?}");
    }
}

/// `test_a_typing_extension_does_too`.
#[tokio::test]
async fn a_typing_extension_does_too() {
    let rig = Rig::new();
    rig.drain().await;

    let body = json!({"seconds": 60, "reason": "typing"});
    assert_eq!(rig.post(TASK, "extend", Some(body)).await, 200);

    assert_eq!(mine(rig.drain().await).len(), 1);
}

/// `test_freeze_puts_a_task_changed_on_the_bus`.
#[tokio::test]
async fn freeze_puts_a_task_changed_on_the_bus() {
    let rig = Rig::new();
    let status = rig.status();
    rig.drain().await;

    assert_eq!(rig.post(TASK, "freeze", None).await, 200);

    let events = mine(rig.drain().await);
    assert_eq!(moves(&events), [(status.clone(), status)]);
    assert_eq!(rig.timeout(), 0);
}

/// `test_refused_requests_put_nothing_on_the_bus`.
#[tokio::test]
async fn refused_requests_put_nothing_on_the_bus() {
    let rig = Rig::new();
    for _ in 0..COUNTDOWN_EXTENDS_MAX {
        let seconds = Some(json!({"seconds": 60}));
        assert_eq!(rig.post(TASK, "extend", seconds).await, 200);
    }
    rig.drain().await;

    // The manual quota is spent.
    assert_eq!(
        rig.post(TASK, "extend", Some(json!({"seconds": 60}))).await,
        422
    );
    // The request itself is wrong.
    assert_eq!(
        rig.post(TASK, "extend", Some(json!({"seconds": "60"})))
            .await,
        400
    );
    assert_eq!(
        rig.post(TASK, "extend", Some(json!({"reason": "nope"})))
            .await,
        400
    );
    let too_short = json!({"seconds": 1, "reason": "typing"});
    assert_eq!(rig.post(TASK, "extend", Some(too_short)).await, 400);
    // No such task.
    assert_eq!(rig.post("ghost", "extend", Some(json!({}))).await, 404);
    assert_eq!(rig.post("ghost", "freeze", None).await, 404);
    assert_eq!(rig.drain().await, Vec::<Value>::new());

    // Frozen: announced once, and the second freeze is turned down quietly.
    assert_eq!(rig.post(TASK, "freeze", None).await, 200);
    assert_eq!(mine(rig.drain().await).len(), 1);
    assert_eq!(rig.post(TASK, "freeze", None).await, 409);
    assert_eq!(rig.drain().await, Vec::<Value>::new());
}

/// `test_a_new_default_countdown_in_the_config_puts_it_on_the_bus`.
#[tokio::test]
async fn a_new_default_countdown_in_the_config_puts_it_on_the_bus() {
    let rig = Rig::new();
    ensure_task_queue_runtime_hooks(&rig.state);
    let status = rig.status();
    rig.drain().await;
    let set_countdown = |seconds: i64| {
        let changes = json!({"frontend_countdown": seconds})
            .as_object()
            .cloned()
            .unwrap_or_default();
        rig.config.update("feedback", &changes).expect("update");
    };

    set_countdown(450);

    let events = mine(rig.drain().await);
    assert_eq!(moves(&events), [(status.clone(), status)]);
    assert_eq!(
        validate_payload("task_changed", Some(&events[0])),
        Vec::<String>::new()
    );
    assert_eq!(rig.timeout(), 450);

    // The default has not changed since: nothing moves and nothing is announced.
    set_countdown(450);
    assert_eq!(rig.drain().await, Vec::<Value>::new());
}

/// `test_route_has_rate_limit` of the freeze route. A task that is frozen answers `409` to the
/// next request, which does not matter here: only the `429` counts.
#[tokio::test]
async fn the_freeze_route_lets_ten_requests_through_each_minute() {
    let rig = Rig::new();
    let mut statuses = Vec::new();
    for _ in 0..12 {
        rig.clock.advance(1.0);
        statuses.push(rig.post(TASK, "freeze", None).await);
    }
    assert!(
        statuses[..10].iter().all(|status| *status != 429),
        "{statuses:?}"
    );
    assert_eq!(statuses[10..], [429, 429], "{statuses:?}");

    // A minute later the window is over.
    rig.clock.advance(61.0);
    assert_ne!(rig.post(TASK, "freeze", None).await, 429);
}
