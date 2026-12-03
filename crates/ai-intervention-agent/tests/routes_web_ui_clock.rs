//! The clock readings of `tests/test_web_ui_routes.py`.
//!
//! Two kinds of Python test read a clock. `TestServerClockEndpoint` calls `GET /api/time` and
//! compares the answer with `time.time()`, which a recorded scenario cannot do because the
//! harness replaces both clock readings. `TestGetTasks` and `TestGetTaskDetail` patch
//! `time.monotonic` and assert that the route reads it once and gives that one number to every
//! task. A Rust route has no module-level `time` to patch, so these tests use a clock that moves
//! on every read: two readings never give one number, and the number of reads is visible.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use ai_intervention_agent::clock::{Clock, SystemClock};
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use axum::Router;
use routes_support::{Answer, app_with, get};
use serde_json::Value;

mod routes_support;

fn json_of(answer: &Answer) -> Value {
    serde_json::from_str(&answer.text)
        .unwrap_or_else(|error| panic!("not JSON ({error}): {}", answer.text))
}

fn real_app() -> Router {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let queue = Arc::new(TaskQueue::new(10, None, clock.clone()));
    app_with(clock, queue, Arc::new(ConfigHandle::new(Config::default())))
}

fn unix_millis() -> i64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after 1970");
    i64::try_from(since_epoch.as_millis()).expect("milliseconds fit")
}

/// Locks `test_returns_integer_ms_fields`.
#[tokio::test]
async fn the_time_route_gives_whole_milliseconds() {
    let answer = get(&real_app(), "/api/time").await;

    assert_eq!(answer.status, 200, "{}", answer.text);
    let body = json_of(&answer);
    for key in ["time_ms", "monotonic_ms"] {
        assert!(
            body[key].is_i64() || body[key].is_u64(),
            "{key} is not an integer: {body}"
        );
    }
}

/// Locks `test_wall_clock_near_current_time`: the number is the time of the request, within the
/// five milliseconds that the Python test allows on each side.
#[tokio::test]
async fn the_time_route_gives_the_wall_clock_of_the_request() {
    let app = real_app();

    let before = unix_millis();
    let answer = get(&app, "/api/time").await;
    let after = unix_millis();

    let time_ms = json_of(&answer)["time_ms"].as_i64().expect("an integer");
    assert!(time_ms >= before - 5, "{time_ms} is before {before}");
    assert!(time_ms <= after + 5, "{time_ms} is after {after}");
}

/// Locks `test_monotonic_is_non_negative`.
#[tokio::test]
async fn the_time_route_gives_a_monotonic_reading_that_is_not_negative() {
    let answer = get(&real_app(), "/api/time").await;

    let monotonic_ms = json_of(&answer)["monotonic_ms"]
        .as_i64()
        .expect("an integer");
    assert!(monotonic_ms >= 0, "{monotonic_ms}");
}

const WALL_START: f64 = 1_700_000_000.0;
const WALL_STEP: f64 = 0.25;
const MONOTONIC_START: f64 = 100.0;
const MONOTONIC_STEP: f64 = 5.0;

/// A clock that moves on every read once `start` is called, and counts the reads. Before that it
/// stands still, so the tasks of a test are made at one instant.
struct TickingClock {
    ticking: AtomicBool,
    wall_reads: AtomicUsize,
    monotonic_reads: AtomicUsize,
}

impl TickingClock {
    fn new() -> Self {
        Self {
            ticking: AtomicBool::new(false),
            wall_reads: AtomicUsize::new(0),
            monotonic_reads: AtomicUsize::new(0),
        }
    }

    fn start(&self) {
        self.ticking.store(true, Ordering::SeqCst);
    }

    /// The reads of the wall clock and of the monotonic clock so far.
    fn reads(&self) -> (usize, usize) {
        (
            self.wall_reads.load(Ordering::SeqCst),
            self.monotonic_reads.load(Ordering::SeqCst),
        )
    }
}

fn reads_since(now: (usize, usize), then: (usize, usize)) -> (usize, usize) {
    (now.0 - then.0, now.1 - then.1)
}

impl Clock for TickingClock {
    fn unix_seconds(&self) -> f64 {
        if !self.ticking.load(Ordering::SeqCst) {
            return WALL_START;
        }
        let reads = self.wall_reads.fetch_add(1, Ordering::SeqCst) + 1;
        WALL_START + WALL_STEP * reads as f64
    }

    fn monotonic_seconds(&self) -> f64 {
        if !self.ticking.load(Ordering::SeqCst) {
            return MONOTONIC_START;
        }
        let reads = self.monotonic_reads.fetch_add(1, Ordering::SeqCst) + 1;
        MONOTONIC_START + MONOTONIC_STEP * reads as f64
    }
}

/// An app with `tasks` tasks made at one instant, on a clock that has not started.
fn ticking_app(tasks: &[&str]) -> (Router, Arc<TickingClock>) {
    let clock = Arc::new(TickingClock::new());
    let shared: Arc<dyn Clock> = clock.clone();
    let queue = Arc::new(TaskQueue::new(10, None, shared.clone()));
    for id in tasks {
        queue
            .add_task(NewTask::new(*id, "p"))
            .expect("a task for the clock test");
    }
    let app = app_with(
        shared,
        queue,
        Arc::new(ConfigHandle::new(Config::default())),
    );
    (app, clock)
}

/// What a route reads on top of the sweep that every task route starts with. The first request
/// sweeps for real, so the second `404` is the one that shows the cost of a sweep that the
/// throttle skips, and the same throttle holds for the request after it.
async fn cost_of_the_sweep(app: &Router, clock: &TickingClock) -> (usize, usize) {
    let first = get(app, "/api/tasks/missing").await;
    assert_eq!(first.status, 404, "{}", first.text);
    let before = clock.reads();
    let second = get(app, "/api/tasks/missing").await;
    assert_eq!(second.status, 404, "{}", second.text);
    reads_since(clock.reads(), before)
}

/// Locks `test_list_uses_single_monotonic_snapshot`. The Python test asserts one call of
/// `time.monotonic` for two tasks and the same `now_monotonic` for both. Here three tasks made
/// at one instant must show one `remaining_time`, the deadline of each must be the one
/// `server_time` plus its `remaining_time`, and the route must take exactly one more reading of
/// each clock than the sweep that it starts with.
#[tokio::test]
async fn the_list_reads_each_clock_once_for_all_tasks() {
    let (app, clock) = ticking_app(&["a", "b", "c"]);
    clock.start();
    let sweep = cost_of_the_sweep(&app, &clock).await;

    let before = clock.reads();
    let answer = get(&app, "/api/tasks").await;
    let spent = reads_since(clock.reads(), before);

    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(
        spent,
        (sweep.0 + 1, sweep.1 + 1),
        "one reading of each clock, whatever the number of tasks"
    );
    let body = json_of(&answer);
    let server_time = body["server_time"].as_f64().expect("server_time");
    let tasks = body["tasks"].as_array().expect("tasks");
    assert_eq!(tasks.len(), 3);
    let remaining = tasks[0]["remaining_time"].as_i64().expect("remaining_time");
    for task in tasks {
        assert_eq!(task["remaining_time"].as_i64(), Some(remaining), "{task}");
        let deadline = task["deadline"].as_f64().expect("deadline");
        assert!(
            (deadline - (server_time + remaining as f64)).abs() < 1e-6,
            "{deadline} is not {server_time} plus {remaining}"
        );
    }
}

/// Locks `test_detail_uses_monotonic_snapshot`. The Python test asserts that the route gives its
/// reading to `get_remaining_time`. Here the route reads each clock once, and its deadline is
/// built from the same wall reading that it reports as `server_time`.
#[tokio::test]
async fn the_detail_reads_each_clock_once_for_the_task() {
    let (app, clock) = ticking_app(&["detail-snapshot"]);
    clock.start();
    let sweep = cost_of_the_sweep(&app, &clock).await;

    let before = clock.reads();
    let answer = get(&app, "/api/tasks/detail-snapshot").await;
    let spent = reads_since(clock.reads(), before);

    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(spent, (sweep.0 + 1, sweep.1 + 1));
    let body = json_of(&answer);
    let server_time = body["server_time"].as_f64().expect("server_time");
    let remaining = body["task"]["remaining_time"].as_i64().expect("remaining");
    let deadline = body["task"]["deadline"].as_f64().expect("deadline");
    assert!((deadline - (server_time + remaining as f64)).abs() < 1e-6);
}
