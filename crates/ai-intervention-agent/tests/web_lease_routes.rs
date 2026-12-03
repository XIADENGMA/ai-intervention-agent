//! The lease routes and the exit of a Web UI that nobody uses, on the clocks of a test.
//!
//! The scenarios `service_web_lease_*` prove the answers of the routes against the Flask app on
//! real time. These tests cover the timing around them without waiting for it: the half second
//! between a release and the exit, and the look every two seconds. The leases read a manual
//! clock and the waits read the paused clock of tokio, so a test moves both.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::routes::lease::LeaseMonitor;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::{Value, json};
use tower::ServiceExt;

const PORT: u16 = 8081;
const HOLDER_A: &str = "mcp-process-0001";
const HOLDER_B: &str = "mcp-process-0002";

/// `_EXIT_DELAY_SECONDS` of Python, written out so that a change of the constant in the program
/// shows here.
const HALF_A_SECOND: Duration = Duration::from_millis(500);

/// A Web UI on a manual clock, with the app that serves it.
struct Rig {
    clock: Arc<ManualClock>,
    state: AppState,
    app: Router,
}

impl Rig {
    fn new(exit_when_unused: bool) -> Self {
        let clock = Arc::new(ManualClock::new(1_800_000_000.0));
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            PORT,
            Arc::new(ConfigHandle::new(Config::default())),
            WebSettings {
                exit_when_unused,
                ..WebSettings::default()
            },
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock.clone(),
                None,
            )),
        );
        let app = web::app(state.clone());
        Self { clock, state, app }
    }

    /// The JSON answer of a POST with this holder.
    async fn post(&self, path: &str, holder: &str) -> Value {
        let mut request = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", format!("127.0.0.1:{PORT}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({ "holder": holder }).to_string()))
            .expect("request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        serde_json::from_slice(&bytes).expect("a JSON answer")
    }

    /// Whether the server was asked to stop within `wait` on the clock of tokio.
    async fn stopped_within(&self, wait: Duration) -> bool {
        tokio::time::timeout(wait, self.state.shutdown_requested())
            .await
            .is_ok()
    }

    /// Tell the monitor to end. A monitor that ignores it would keep the test waiting for ever, so
    /// the wait has an end on the paused clock.
    async fn stop(&self, monitor: LeaseMonitor) {
        tokio::time::timeout(Duration::from_secs(1), monitor.stop())
            .await
            .expect("the monitor ends when it is told to");
    }

    /// Two seconds go by on both clocks. This is one look of the monitor.
    async fn two_seconds(&self) {
        self.clock.advance(2.0);
        tokio::time::advance(Duration::from_secs(2)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_last_release_of_an_armed_web_ui_stops_the_server_after_the_delay() {
    let rig = Rig::new(true);
    rig.post("/api/lease", HOLDER_A).await;

    let answer = rig.post("/api/lease/release", HOLDER_A).await;

    assert_eq!(
        answer,
        json!({ "status": "ok", "leases": 0, "exiting": true })
    );
    assert!(
        !rig.stopped_within(HALF_A_SECOND - Duration::from_millis(1))
            .await
    );
    assert!(rig.stopped_within(Duration::from_millis(2)).await);
}

#[tokio::test(start_paused = true)]
async fn a_lease_that_comes_back_inside_the_delay_keeps_the_server_up() {
    let rig = Rig::new(true);
    rig.post("/api/lease", HOLDER_A).await;
    rig.post("/api/lease/release", HOLDER_A).await;

    rig.post("/api/lease", HOLDER_B).await;

    assert!(!rig.stopped_within(HALF_A_SECOND * 20).await);
}

#[tokio::test(start_paused = true)]
async fn a_release_that_leaves_another_lease_does_not_arm_the_exit() {
    let rig = Rig::new(true);
    rig.post("/api/lease", HOLDER_A).await;
    rig.post("/api/lease", HOLDER_B).await;

    let answer = rig.post("/api/lease/release", HOLDER_A).await;

    assert_eq!(
        answer,
        json!({ "status": "ok", "leases": 1, "exiting": false })
    );
    assert!(!rig.stopped_within(Duration::from_secs(10)).await);
}

#[tokio::test(start_paused = true)]
async fn a_release_of_a_holder_without_a_lease_does_not_arm_the_exit() {
    let rig = Rig::new(true);

    let answer = rig.post("/api/lease/release", HOLDER_A).await;

    assert_eq!(
        answer,
        json!({ "status": "ok", "leases": 0, "exiting": false })
    );
    assert!(!rig.stopped_within(Duration::from_secs(10)).await);
}

#[tokio::test(start_paused = true)]
async fn a_second_release_of_the_same_holder_does_not_arm_the_exit_again() {
    let rig = Rig::new(true);
    rig.post("/api/lease", HOLDER_A).await;
    rig.post("/api/lease/release", HOLDER_A).await;
    assert!(rig.stopped_within(Duration::from_secs(1)).await);

    let answer = rig.post("/api/lease/release", HOLDER_A).await;

    assert_eq!(
        answer,
        json!({ "status": "ok", "leases": 0, "exiting": false })
    );
    assert!(!rig.stopped_within(Duration::from_secs(10)).await);
}

#[tokio::test(start_paused = true)]
async fn a_web_ui_that_was_started_by_hand_never_exits_on_its_own() {
    let rig = Rig::new(false);
    rig.post("/api/lease", HOLDER_A).await;

    let answer = rig.post("/api/lease/release", HOLDER_A).await;

    assert_eq!(
        answer,
        json!({ "status": "ok", "leases": 0, "exiting": false })
    );
    assert!(!rig.stopped_within(Duration::from_secs(10)).await);
    assert!(LeaseMonitor::start(&rig.state).is_none());
}

#[tokio::test(start_paused = true)]
async fn the_monitor_stops_a_web_ui_that_no_lease_ever_reached_after_the_startup_grace() {
    let rig = Rig::new(true);
    let monitor = LeaseMonitor::start(&rig.state).expect("an armed Web UI has a monitor");

    for _ in 0..14 {
        rig.two_seconds().await;
    }
    assert!(!rig.stopped_within(Duration::ZERO).await, "28 seconds in");

    for _ in 0..2 {
        rig.two_seconds().await;
    }
    assert!(rig.stopped_within(Duration::ZERO).await, "32 seconds in");
    rig.stop(monitor).await;
}

#[tokio::test(start_paused = true)]
async fn the_monitor_waits_for_the_lease_to_run_out_and_then_for_the_exit_grace() {
    let rig = Rig::new(true);
    let monitor = LeaseMonitor::start(&rig.state).expect("an armed Web UI has a monitor");
    rig.post("/api/lease", HOLDER_A).await;

    // The lease is alive for 30 seconds, and the grace after it is 10.
    for _ in 0..19 {
        rig.two_seconds().await;
    }
    assert!(!rig.stopped_within(Duration::ZERO).await, "38 seconds in");

    for _ in 0..4 {
        rig.two_seconds().await;
    }
    assert!(rig.stopped_within(Duration::ZERO).await, "46 seconds in");
    rig.stop(monitor).await;
}

#[tokio::test(start_paused = true)]
async fn a_renewed_lease_keeps_the_monitor_quiet() {
    let rig = Rig::new(true);
    let monitor = LeaseMonitor::start(&rig.state).expect("an armed Web UI has a monitor");

    // An MCP process renews every ten seconds.
    for round in 0..30 {
        if round % 5 == 0 {
            rig.post("/api/lease", HOLDER_A).await;
        }
        rig.two_seconds().await;
    }

    assert!(!rig.stopped_within(Duration::ZERO).await);
    rig.stop(monitor).await;
}

#[tokio::test(start_paused = true)]
async fn a_stopped_monitor_does_not_stop_the_server_any_more() {
    let rig = Rig::new(true);
    let monitor = LeaseMonitor::start(&rig.state).expect("an armed Web UI has a monitor");
    rig.two_seconds().await;

    rig.stop(monitor).await;
    for _ in 0..30 {
        rig.two_seconds().await;
    }

    assert!(!rig.stopped_within(Duration::ZERO).await);
}
