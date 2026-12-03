//! The limit of the route that extends the countdown of a task.
//!
//! Locks `tests/test_feat_countdown_extend.py::TestBackendEndpoint::test_extend_route_has_rate_limit`.
//! The Python test reads the decorator of the route in the source and wants `N per minute`. The
//! decorator says `10 per minute`. Here the route gets twelve requests in a few seconds, and the
//! answers show where the limit is. Python answers the first ten and refuses the rest with `429`.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::json;
use tower::ServiceExt;

const TASK_ID: &str = "limit-task";

struct Rig {
    app: Router,
    clock: Arc<ManualClock>,
}

impl Rig {
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.0));
        let tasks = Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone()));
        tasks
            .add_task(NewTask::new(TASK_ID, "limit"))
            .expect("fits");
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            8081,
            Arc::new(ConfigHandle::new(Config::default())),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            tasks,
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock.clone(),
                None,
            )),
        );
        Self {
            app: web::app(state),
            clock,
        }
    }

    /// One request to the route, a second after the one before. A second apart keeps the limit of
    /// ten requests a second out of the way.
    async fn extend(&self) -> u16 {
        self.clock.advance(1.0);
        let body = json!({"seconds": 60, "reason": "typing"}).to_string();
        let mut request = Request::builder()
            .method("POST")
            .uri(format!("/api/tasks/{TASK_ID}/extend"))
            .header("host", "127.0.0.1:8081")
            .header("content-type", "application/json")
            .body(Body::from(body))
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
}

#[tokio::test]
async fn the_extend_route_lets_ten_requests_through_each_minute() {
    let rig = Rig::new();
    let mut statuses = Vec::new();
    for _ in 0..12 {
        statuses.push(rig.extend().await);
    }
    assert!(
        statuses[..10].iter().all(|status| *status != 429),
        "{statuses:?}"
    );
    assert_eq!(statuses[10..], [429, 429], "{statuses:?}");

    // A minute later the window is over.
    rig.clock.advance(61.0);
    assert_ne!(rig.extend().await, 429);
}
