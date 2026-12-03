//! The lease routes and the exit of a Web UI that nobody uses: the cases of
//! `tests/test_web_ui_lease_routes.py` that no scenario and no earlier test locks.
//!
//! The scenarios `service_web_lease_*` prove the answers of both routes against the Flask app on
//! real time. `web_lease_routes.rs` proves the half second before the exit and the look every two
//! seconds. This file adds what sits between them: a release that must not decide the exit, a
//! check that does not wait for the grace, a sleep of the computer seen by the monitor, a
//! monitor that starts again, and the rate limit. The leases read a manual clock and the waits
//! read the paused clock of tokio, so a test moves both.
//!
//! Each test names the Python test that it locks.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::constants::WEB_UI_LEASE_RENEW_SECONDS;
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::routes::lease::{LeaseMonitor, exit_if_unused};
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::vectors;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;

const PORT: u16 = 8082;
const HOLDER_A: &str = "holder-aaaa";
const HOLDER_B: &str = "holder-bbbb";
const RENEW: &str = "/api/lease";
const RELEASE: &str = "/api/lease/release";

/// `_EXIT_DELAY_SECONDS` of Python, written out so that a change of the constant in the program
/// shows here.
const HALF_A_SECOND: Duration = Duration::from_millis(500);

/// `int(_LIMIT.split()[0])` of Python, from the vector `service_gap_lease_numbers`. The route
/// keeps its own copy private, so the tests read the limit from the answers and compare it with
/// this number.
fn limit_per_minute() -> usize {
    let data = vectors::load("service_gap_lease_numbers").expect("load the vectors");
    let limit = data["numbers"]["limit_per_minute"]
        .as_u64()
        .expect("a limit");
    usize::try_from(limit).expect("a limit that fits")
}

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

    /// The status and the JSON answer of a POST with this holder. A refusal of the limiter may
    /// have a body that is not JSON, and that body reads as `null`.
    async fn send(&self, path: &str, holder: &str) -> (StatusCode, Value) {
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
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn post(&self, path: &str, holder: &str) -> Value {
        self.send(path, holder).await.1
    }

    /// Whether the server was asked to stop within `wait` on the clock of tokio. A request to stop
    /// is one permit, and a wait that sees it takes it.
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

    /// `looks` looks of the monitor, two seconds apart.
    async fn looks(&self, looks: u32) {
        for _ in 0..looks {
            self.two_seconds().await;
        }
    }

    fn monitor(&self) -> LeaseMonitor {
        LeaseMonitor::start(&self.state).expect("an armed Web UI has a monitor")
    }
}

fn answer(leases: u64, exiting: bool) -> Value {
    json!({ "status": "ok", "leases": leases, "exiting": exiting })
}

// ----------------------------------------------------------------------------- releasing

/// `test_a_holder_that_never_leased_changes_nothing`. The scenario `service_web_lease_release`
/// proves the answer on a Web UI that is not armed. This Web UI is armed.
#[tokio::test(start_paused = true)]
async fn a_stranger_does_not_arm_the_exit_while_another_lease_lives() {
    let rig = Rig::new(true);
    rig.post(RENEW, HOLDER_A).await;

    let got = rig.post(RELEASE, "stranger-1").await;

    assert_eq!(got, answer(1, false));
    assert!(!rig.stopped_within(Duration::from_secs(10)).await);
    assert_eq!(rig.state.leases.live_count(), 1);
}

/// `test_a_late_release_of_an_ended_lease_does_not_decide_the_exit`. The lease ended 1 second
/// before the release, so the holder has nothing to give back.
#[tokio::test(start_paused = true)]
async fn a_late_release_of_an_ended_lease_does_not_decide_the_exit() {
    let rig = Rig::new(true);
    rig.post(RENEW, HOLDER_A).await;
    rig.clock.advance(31.0);

    let got = rig.post(RELEASE, HOLDER_A).await;

    assert_eq!(got, answer(0, false));
    assert!(!rig.stopped_within(Duration::from_secs(10)).await);
}

// ------------------------------------------------------------------ the check after a release

/// `test_a_lease_that_came_and_went_again_does_not_keep_it_up`. The check that follows a release
/// counts the leases that are alive. It does not wait for the exit grace, so a lease that came
/// and went in the half second leaves nothing to wait for.
#[tokio::test(start_paused = true)]
async fn a_lease_that_came_and_went_again_does_not_keep_the_web_ui_up() {
    let rig = Rig::new(true);
    rig.post(RENEW, HOLDER_A).await;
    rig.post(RELEASE, HOLDER_A).await;
    rig.post(RENEW, HOLDER_B).await;

    let got = rig.post(RELEASE, HOLDER_B).await;

    assert_eq!(got, answer(0, true));
    assert!(
        rig.stopped_within(HALF_A_SECOND + Duration::from_millis(1))
            .await
    );
}

/// `test_a_lease_that_arrives_after_the_decision_keeps_the_web_ui_up` and
/// `test_the_check_stops_the_web_ui_when_no_lease_is_alive`, with the check called by hand.
#[tokio::test(start_paused = true)]
async fn the_check_declines_while_a_lease_is_alive_and_stops_the_server_when_none_is() {
    let rig = Rig::new(true);
    rig.post(RENEW, HOLDER_A).await;
    rig.post(RELEASE, HOLDER_A).await;
    // A new MCP process arrives between the release and the check.
    rig.post(RENEW, HOLDER_B).await;

    assert!(!exit_if_unused(&rig.state));
    assert!(!rig.stopped_within(Duration::ZERO).await);

    rig.post(RELEASE, HOLDER_B).await;

    assert!(exit_if_unused(&rig.state));
    assert!(rig.stopped_within(Duration::ZERO).await);
}

// ------------------------------------------------------------------------------ the monitor

/// `test_a_sleep_of_the_computer_does_not_end_a_live_lease`. The clock of the leases runs on while
/// the computer sleeps, and the monitor sees the gap at its next look.
#[tokio::test(start_paused = true)]
async fn a_sleep_of_the_computer_does_not_end_a_live_lease() {
    let rig = Rig::new(true);
    rig.post(RENEW, HOLDER_A).await;
    let monitor = rig.monitor();
    rig.looks(3).await;

    rig.clock.advance(3600.0);
    rig.looks(1).await;

    assert!(!rig.stopped_within(Duration::ZERO).await);
    assert_eq!(rig.state.leases.live_count(), 1);
    rig.stop(monitor).await;
}

/// A holder that died in the sleep still ends the wait. The forgiven lease lasts one lease time
/// from the look that saw the gap, and the exit grace follows. The vector `service_web_lease`
/// holds the same world for the watcher alone.
#[tokio::test(start_paused = true)]
async fn a_holder_that_died_in_the_sleep_still_makes_the_web_ui_leave() {
    let rig = Rig::new(true);
    rig.post(RENEW, HOLDER_A).await;
    let monitor = rig.monitor();
    rig.looks(3).await;
    rig.clock.advance(3600.0);
    rig.looks(1).await;

    // The lease runs out 30 seconds after the look that forgave the gap, and the grace of 10
    // seconds follows. The look at 40 seconds is the first that sees both.
    rig.looks(19).await;
    assert!(!rig.stopped_within(Duration::ZERO).await, "38 seconds on");

    rig.looks(2).await;
    assert!(rig.stopped_within(Duration::ZERO).await, "42 seconds on");
    rig.stop(monitor).await;
}

/// `test_a_live_lease_keeps_the_web_ui_up`. Nobody renews the lease, and the monitor looks twelve
/// times inside its 30 seconds.
#[tokio::test(start_paused = true)]
async fn a_lease_that_is_alive_keeps_the_monitor_quiet() {
    let rig = Rig::new(true);
    rig.post(RENEW, HOLDER_A).await;
    let monitor = rig.monitor();

    rig.looks(12).await;

    assert!(!rig.stopped_within(Duration::ZERO).await, "24 seconds on");
    assert_eq!(rig.state.leases.live_count(), 1);
    rig.stop(monitor).await;
}

/// `test_it_can_start_again_after_a_stop`. The second monitor does its work: it ends a Web UI
/// that no lease ever reached once the start-up grace is over. The grace counts from the birth
/// of the book, so the first monitor ends before any look.
#[tokio::test(start_paused = true)]
async fn the_monitor_can_start_again_after_a_stop() {
    let rig = Rig::new(true);
    let first = rig.monitor();
    rig.stop(first).await;

    let second = rig.monitor();
    rig.looks(14).await;
    assert!(!rig.stopped_within(Duration::ZERO).await, "28 seconds on");
    rig.looks(2).await;

    assert!(rig.stopped_within(Duration::ZERO).await, "32 seconds on");
    rig.stop(second).await;
}

// ---------------------------------------------------------------------------- the rate limit

/// How many requests of one client the route answers before the first 429.
async fn accepted_before_the_first_refusal(rig: &Rig, path: &str) -> usize {
    for sent in 0..limit_per_minute() * 2 {
        if rig.send(path, HOLDER_A).await.0 == StatusCode::TOO_MANY_REQUESTS {
            return sent;
        }
    }
    panic!("the route never refused a request");
}

/// `test_the_limit_leaves_room_for_a_hundred_mcp_processes`. One MCP process renews every
/// `WEB_UI_LEASE_RENEW_SECONDS`, so the limit per minute must cover a hundred of them. The limit
/// is the one of Python, and the sum comes out as Python's does.
#[tokio::test(start_paused = true)]
async fn the_limit_leaves_room_for_a_hundred_mcp_processes() {
    let rig = Rig::new(false);

    let limit = accepted_before_the_first_refusal(&rig, RENEW).await;

    assert_eq!(limit, limit_per_minute());
    let room = limit as f64 >= 100.0 * 60.0 / WEB_UI_LEASE_RENEW_SECONDS;
    let data = vectors::load("service_gap_lease_numbers").expect("load the vectors");
    assert_eq!(json!(room), data["fit"]["room_for_a_hundred_processes"]);
    assert!(room);
}

/// `test_the_routes_carry_a_rate_limit`. The first requests pass, and every later one in the same
/// minute is refused. The clock stands still, so all of them fall in one minute.
#[tokio::test(start_paused = true)]
async fn the_routes_carry_a_rate_limit() {
    let limit = limit_per_minute();
    for path in [RENEW, RELEASE] {
        let rig = Rig::new(false);
        let mut statuses = Vec::new();
        for _ in 0..limit + 5 {
            statuses.push(rig.send(path, HOLDER_A).await.0);
        }

        assert_eq!(statuses[..limit], vec![StatusCode::OK; limit], "{path}");
        assert_eq!(
            statuses[limit..],
            vec![StatusCode::TOO_MANY_REQUESTS; 5],
            "{path}"
        );
    }
}
