//! Mirrors of `tests/test_server_feedback_poll_cadence_r22_1.py` and
//! `tests/test_web_ui_revived_during_wait_r825.py`: how often the wait asks the Web UI for the
//! task, and what it does when the Web UI goes away while it waits.
//!
//! Python fakes the HTTP client and puts a recording stub in place of `ensure_web_ui_running`.
//! Here the Web UI is a real socket. Killing it closes the port, so the next request is refused
//! by the operating system. The stub of the start is a hook of the test provider: it does what
//! the Python stub does, which is to bring a new fake Web UI up on the same port unless one
//! lives there already.
//!
//! Python cases that have no Rust form, and why:
//!
//! - The twelve cases of `TestSourceInvariants` read the source of `wait_for_task_completion`.
//!   What they protect is the cadence, and the tests of `TestPollIntervalFollowsTheSseState`
//!   below show it on the wire: no SSE means the fast interval, a connected SSE means the safety
//!   net, an SSE that ends wakes the poll. `a_slow_event_stream_keeps_the_fast_interval...` shows
//!   that the connection counts only once it is open.
//! - The three cases of `TestWaitDocstring` and the three of `TestCoroutineStructure` read a
//!   docstring and the signature of a Python function.
//! - `test_wait_path_reuses_config_and_async_client` counts calls of two Python helpers. What a
//!   caller sees of it is the result, which `a_completed_task_is_returned_after_one_request` locks.
//! - `test_every_outage_gets_its_own_attempts` and the others of r825 pass the config of the
//!   wait to `ensure_web_ui_running` and look at it. A Rust provider takes no argument, so the
//!   tests look at the port that the new Web UI listens on, which is the one the wait polls.
//! - `TestOnlyConsecutiveRefusalsCount::test_only_a_refused_connection_means_the_web_ui_is_gone`
//!   lists five exception classes. A slow answer and a broken answer are made on the wire;
//!   `only_a_refused_connection_counts` shows that no other kind of error counts.

mod gap_mcp_support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_intervention_agent::mcp::feedback::{
    Interrupt, LossWatch, Timings, WEB_UI_LOST_PROBES, WEB_UI_REVIVE_MAX, counts_as_refusal,
};
use ai_intervention_agent::mcp::web_client::{HttpError, HttpErrorKind};
use ai_intervention_agent::mcp::webui::WebUiError;
use gap_mcp_support::{Events, FakeUi, Get, Log, Step, Tasks, build, fast, lock, ms};
use serde_json::{Value, json};
use tracing::Level;

// ---------------------------------------------------------------------------------------------
// r22_1
// ---------------------------------------------------------------------------------------------

/// A wait of one second with a fast interval of a tenth of a second and the real safety net.
fn cadence() -> Timings {
    let mut timings = fast();
    timings.poll_fast = ms(100);
    timings.poll_safety_net = Duration::from_secs(30);
    timings.fetch_retry_backoff = vec![0.0];
    timings
}

#[test]
fn the_poll_intervals_are_two_and_thirty_seconds() {
    // TestConstantsExist: the two constants, their values, their order. That they are floats is
    // the type `Duration` here.
    let timings = Timings::default();
    assert_eq!(timings.poll_fast, Duration::from_secs(2));
    assert_eq!(timings.poll_safety_net, Duration::from_secs(30));
    assert!(timings.poll_safety_net > timings.poll_fast);
}

#[test]
fn the_poll_intervals_match_the_frontend() {
    // TestFrontendBackendConstantAlignment, both cases. The frontend was `multi_task.js` with
    // `TASKS_POLL_BASE_MS` and `TASKS_POLL_SSE_FALLBACK_MS`. The page is Rust now, and its
    // constants are in `aiia-ui-core`.
    let timings = Timings::default();
    assert_eq!(
        timings.poll_fast.as_millis(),
        u128::from(aiia_ui_core::backoff::POLL_BASE_MS)
    );
    assert_eq!(
        timings.poll_safety_net.as_millis(),
        u128::from(aiia_ui_core::backoff::POLL_SSE_FALLBACK_MS)
    );
}

/// What the Web UI saw of one wait, in seconds after the wait started.
struct Seen {
    /// When each request for the task came.
    times: Vec<f64>,
    /// When the stream of events answered, if it did.
    opened: Option<f64>,
}

/// The windows of the tests below follow the moment the stream opened, not a fixed time, and they
/// ask for a few polls where many are due. A test runs on one thread, and a container that has a
/// quota of CPU (or a busy host) stops that thread for a tenth of a second now and then. A fixed
/// window then fails on a stall of the machine and not on a wrong cadence. A wrong cadence still
/// fails every time: a poll that took the 30 s safety net too early finds no poll where two are
/// due, and one that did not wake at the end of the stream finds none after it.
async fn get_times(events: Events, wait_for_the_stream: bool) -> Seen {
    let log = Log::capture();
    let ui = FakeUi::start().await;
    let built = build(ui.port, cadence(), |_| {});
    ui.tasks_are(Tasks::Pending);
    ui.events_are(events);
    if wait_for_the_stream {
        // The first answer waits until the stream is open, as it does in Python where the fake
        // client answers at once and the stream was opened first.
        ui.hold_task_gets();
    }
    let started = ui.seconds();
    let wait = built.spawn_wait("t-cadence", 1);
    if wait_for_the_stream {
        log.wait_for("SSE 连接已建立").await;
        ui.release_task_gets();
    }
    wait.await.expect("join").expect("the wait ended");
    Seen {
        times: ui
            .hit_times("GET", "/api/tasks/t-cadence")
            .into_iter()
            .map(|at| at - started)
            .collect(),
        opened: ui.stream_opened_at().map(|at| at - started),
    }
}

#[tokio::test]
async fn without_sse_the_poll_repeats_at_the_fast_interval() {
    // The stream ends at once, which leaves nothing but the poll.
    let seen = get_times(Events::EndAfter(Duration::ZERO), false).await;
    // Nine polls are due in that window. Three are the bar, and the 30 s safety net finds none.
    let polls = seen
        .times
        .iter()
        .filter(|at| **at > 0.05 && **at < 0.95)
        .count();
    assert!(polls >= 3, "{:?}", seen.times);
}

#[tokio::test]
async fn with_sse_connected_the_poll_waits_for_the_safety_net() {
    let seen = get_times(Events::Hang, true).await;
    // The first request is at the start and the next one is the probe at the deadline. Between
    // them there is none.
    let between: Vec<_> = seen
        .times
        .iter()
        .filter(|at| **at > 0.15 && **at < 0.85)
        .collect();
    assert!(between.is_empty(), "{:?}", seen.times);
    assert!(seen.times.len() >= 2, "{:?}", seen.times);
}

#[tokio::test]
async fn when_sse_ends_the_poll_wakes_and_returns_to_the_fast_interval() {
    let seen = get_times(Events::EndAfter(ms(300)), true).await;
    let opened = seen.opened.expect("the stream answered");
    let ends = opened + 0.3;
    // No request while the stream is open. The end of the stream wakes the poll, which then goes
    // back to the fast interval.
    let during: Vec<_> = seen
        .times
        .iter()
        .filter(|at| **at > opened + 0.05 && **at < ends - 0.05)
        .collect();
    assert!(during.is_empty(), "{:?}, opened at {opened}", seen.times);
    // From the end to the deadline at one second there is room for at least three polls when the
    // stream opened before 0.6 s. Two are the bar. A poll that did not wake finds none.
    if ends < 0.6 {
        let after = seen
            .times
            .iter()
            .filter(|at| **at >= ends - 0.02 && **at < 0.95)
            .count();
        assert!(after >= 2, "{:?}, opened at {opened}", seen.times);
    }
}

#[tokio::test]
async fn a_slow_event_stream_keeps_the_fast_interval_until_it_is_open() {
    // `test_sse_listener_sets_sse_connected_inside_stream`: the stream counts as connected when
    // it is open and not when the listener starts. A listener that sets the flag too early would
    // slow the poll down for as long as the connection takes.
    let seen = get_times(Events::Delayed(ms(500)), false).await;
    let opened = seen.opened.expect("the stream answered");
    // Four polls are due before the stream opens when it takes 0.5 s. Two are the bar, and a flag
    // that was set too early finds none.
    let before_the_stream = seen
        .times
        .iter()
        .filter(|at| **at > 0.05 && **at < opened - 0.05)
        .count();
    assert!(
        before_the_stream >= 2,
        "{:?}, opened at {opened}",
        seen.times
    );
    // Once the stream is open the poll that was under way may still go out. After that none does
    // until the deadline.
    let after_the_stream: Vec<_> = seen
        .times
        .iter()
        .filter(|at| **at > opened + 0.25 && **at < 0.95)
        .collect();
    assert!(
        after_the_stream.is_empty(),
        "{:?}, opened at {opened}",
        seen.times
    );
}

#[tokio::test]
async fn the_poll_finds_a_task_that_is_done_when_the_events_are_blocked() {
    // TestPollFallbackBehaviorWithoutSSE::test_completion_via_poll_when_sse_is_blocked. Python
    // shortens the interval to 0.05 s.
    let ui = FakeUi::start().await;
    let mut timings = fast();
    timings.poll_fast = ms(50);
    timings.fetch_retry_backoff = vec![0.0];
    let built = build(ui.port, timings, |_| {});
    ui.events_are(Events::EndAfter(Duration::ZERO));
    ui.tasks_are(Tasks::Sequence(vec![
        json!({"status": "active", "result": null}),
        json!({"status": "completed", "result": {"user_input": "ok-from-poll"}}),
    ]));

    let result = built
        .spawn_wait("t-poll", 5)
        .await
        .expect("join")
        .expect("the wait ended");

    assert_eq!(result["user_input"], "ok-from-poll");
    assert_eq!(ui.hits("GET", "/api/tasks/t-poll"), 2);
}

#[tokio::test]
async fn a_completed_task_is_returned_after_one_request() {
    // The part of `test_wait_path_reuses_config_and_async_client` that a caller can see.
    let ui = FakeUi::start().await;
    let built = build(ui.port, fast(), |_| {});
    ui.tasks_are(Tasks::Completed(json!({"user_input": "reuse-ok"})));

    let result = built
        .spawn_wait("t-reuse", 5)
        .await
        .expect("join")
        .expect("the wait ended");

    assert_eq!(result["user_input"], "reuse-ok");
    assert_eq!(ui.hits("GET", "/api/tasks/t-reuse"), 1);
}

#[tokio::test]
async fn a_404_returns_the_resubmit_prompt_after_one_request() {
    let ui = FakeUi::start().await;
    let built = build(ui.port, fast(), |_| {});
    ui.tasks_are(Tasks::Missing);

    let result = built
        .spawn_wait("t-404", 5)
        .await
        .expect("join")
        .expect("the wait ended");

    let prompt = built.config.snapshot().feedback.resubmit_prompt.clone();
    assert_eq!(result, json!({"text": prompt}));
    assert_eq!(ui.hits("GET", "/api/tasks/t-404"), 1);
}

// ---------------------------------------------------------------------------------------------
// r825
// ---------------------------------------------------------------------------------------------

const TASK_ID: &str = "r825-task";

fn answer() -> Value {
    json!({"user_feedback": "the answer", "selected_options": []})
}

/// A fast poll, a wait of at least a second and one retry without a pause.
fn revival_timings() -> Timings {
    let mut timings = fast();
    timings.poll_fast = ms(30);
    timings.poll_safety_net = Duration::from_secs(30);
    timings.fetch_retry_backoff = vec![0.0];
    timings
}

/// A Web UI that can be killed, and that comes back on the same port when the tool service asks
/// the provider to start it.
struct Scenario {
    port: u16,
    uis: Arc<std::sync::Mutex<Vec<Arc<FakeUi>>>>,
    revived: Arc<std::sync::Mutex<Tasks>>,
    built: gap_mcp_support::Built,
    sse: bool,
}

impl Scenario {
    async fn new(first: Tasks, sse: bool, timings: Timings) -> Self {
        let first_ui = Arc::new(FakeUi::start().await);
        first_ui.tasks_are(first);
        if !sse {
            // The event stream ends at once, which leaves the wait with the poll alone.
            first_ui.events_are(Events::EndAfter(Duration::ZERO));
        }
        let port = first_ui.port;
        let built = build(port, timings, |_| {});
        let scenario = Self {
            port,
            uis: Arc::new(std::sync::Mutex::new(vec![first_ui])),
            revived: Arc::new(std::sync::Mutex::new(Tasks::Pending)),
            built,
            sse,
        };
        scenario.bring_back_on_start();
        scenario
    }

    /// The start of the Web UI as the real one behaves: when one lives there already, nothing
    /// happens. The lock stands for the one of the service manager, which the Python test
    /// describes in the docstring of its parallel case.
    fn bring_back_on_start(&self) {
        let gate = Arc::new(tokio::sync::Mutex::new(()));
        let uis = Arc::clone(&self.uis);
        let revived = Arc::clone(&self.revived);
        let (port, sse) = (self.port, self.sse);
        self.built.provider.on_ensure(Arc::new(move || {
            let gate = Arc::clone(&gate);
            let uis = Arc::clone(&uis);
            let revived = Arc::clone(&revived);
            Box::pin(async move {
                let _one_at_a_time = gate.lock().await;
                let alive = lock(&uis).last().is_some_and(|ui| ui.alive());
                if alive {
                    return;
                }
                let ui = FakeUi::start_on(port).await;
                ui.tasks_are(lock(&revived).clone());
                if !sse {
                    ui.events_are(Events::EndAfter(Duration::ZERO));
                }
                lock(&uis).push(Arc::new(ui));
            })
        }));
    }

    fn ui(&self) -> Arc<FakeUi> {
        Arc::clone(lock(&self.uis).last().expect("a Web UI"))
    }

    fn how_many(&self) -> usize {
        lock(&self.uis).len()
    }

    fn ensured(&self) -> usize {
        self.built.provider.ensured()
    }

    /// The process is gone and the next start brings a new one up in this state.
    fn revive_as(&self, state: Tasks) {
        *lock(&self.revived) = state;
    }

    async fn kill_and_wait_for_revival(&self, nth: usize) {
        self.ui().kill().await;
        for _ in 0..1000 {
            if self.how_many() == nth + 1 {
                return;
            }
            tokio::time::sleep(ms(20)).await;
        }
        panic!("the Web UI was not started again");
    }

    async fn until_events_were_asked(&self, times: usize) {
        self.ui()
            .until("the event stream", |ui| {
                ui.hits("GET", "/api/events") >= times
            })
            .await;
    }

    fn answered(&self) {
        self.ui().tasks_are(Tasks::Completed(answer()));
    }
}

async fn finished(wait: tokio::task::JoinHandle<Result<Value, Interrupt>>) -> Value {
    tokio::time::timeout(Duration::from_secs(30), wait)
        .await
        .expect("the wait ended in time")
        .expect("join")
        .expect("the wait ended with a result")
}

#[tokio::test]
async fn a_dead_web_ui_is_restarted_and_the_restored_task_is_answered() {
    let log = Log::capture();
    let s = Scenario::new(Tasks::Pending, true, revival_timings()).await;
    let wait = s.built.spawn_wait(TASK_ID, 20);
    s.until_events_were_asked(1).await;
    let started = Instant::now();

    s.kill_and_wait_for_revival(1).await;
    let revived_after = started.elapsed();
    s.answered();

    assert_eq!(finished(wait).await, answer());
    assert_eq!(s.ensured(), 1);
    assert!(revived_after < Duration::from_secs(5), "{revived_after:?}");
    // The log says which task, how many refusals and which attempt (`TestReviveWebUi`).
    let warned: Vec<_> = log
        .lines()
        .into_iter()
        .filter(|line| line.level == Level::WARN)
        .map(|line| line.text)
        .collect();
    let warned = warned.join(" | ");
    assert!(warned.contains(TASK_ID), "{warned}");
    assert!(warned.contains("连续 3 次"), "{warned}");
    assert!(warned.contains("第 1/3 次"), "{warned}");
}

#[tokio::test]
async fn an_infinite_wait_recovers_too() {
    let s = Scenario::new(Tasks::Pending, true, revival_timings()).await;
    let wait = s.built.spawn_wait(TASK_ID, 0);
    s.until_events_were_asked(1).await;

    s.kill_and_wait_for_revival(1).await;
    s.answered();

    assert_eq!(finished(wait).await, answer());
    assert_eq!(s.ensured(), 1);
}

#[tokio::test]
async fn a_task_the_new_web_ui_does_not_know_returns_the_resubmit_prompt_at_once() {
    let s = Scenario::new(Tasks::Pending, true, revival_timings()).await;
    s.revive_as(Tasks::Missing);
    let started = Instant::now();
    let wait = s.built.spawn_wait(TASK_ID, 60);
    s.until_events_were_asked(1).await;

    s.ui().kill().await;
    let result = finished(wait).await;

    let prompt = s.built.config.snapshot().feedback.resubmit_prompt.clone();
    assert_eq!(result, json!({"text": prompt}));
    assert_eq!(s.ensured(), 1);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the wait did not run to the timeout of 60 s"
    );
}

#[tokio::test]
async fn it_gives_up_after_three_attempts_and_keeps_waiting_for_the_timeout() {
    let log = Log::capture();
    let s = Scenario::new(Tasks::Pending, true, revival_timings()).await;
    s.built.provider.set(Step::Fail(WebUiError {
        class: None,
        message: "busy".to_owned(),
    }));
    let wait = s.built.spawn_wait(TASK_ID, 3);
    s.until_events_were_asked(1).await;

    s.ui().kill().await;
    let result = finished(wait).await;

    let prompt = s.built.config.snapshot().feedback.resubmit_prompt.clone();
    assert_eq!(result, json!({"text": prompt}));
    assert_eq!(
        s.ensured(),
        3,
        "three attempts for one outage, and a failure is only logged"
    );
    // `test_a_failed_restart_is_logged_and_not_raised`: each attempt writes two warnings, the
    // second of them about the failure.
    let failures = log.about("重新启动 Web UI 失败");
    assert_eq!(failures.len(), 3, "{:?}", log.lines());
    assert!(failures.iter().all(|line| line.level == Level::WARN));
    assert!(failures[0].text.contains("busy"), "{}", failures[0].text);
    assert_eq!(log.about("正在重新启动").len(), 3);
}

#[tokio::test]
async fn every_outage_gets_its_own_attempts() {
    // More outages than the number of attempts: the budget is for one outage and not for the
    // whole wait.
    let outages = 4;
    assert!(outages > WEB_UI_REVIVE_MAX as usize);
    let s = Scenario::new(Tasks::Pending, true, revival_timings()).await;
    let wait = s.built.spawn_wait(TASK_ID, 30);
    s.until_events_were_asked(1).await;

    for nth in 1..=outages {
        s.kill_and_wait_for_revival(nth).await;
        s.ui()
            .until("two requests for the task", |ui| {
                ui.hits("GET", "/api/tasks/") >= 2
            })
            .await;
    }
    s.answered();

    assert_eq!(finished(wait).await, answer());
    assert_eq!(s.ensured(), outages);
}

#[tokio::test]
async fn two_calls_waiting_in_parallel_both_recover_and_one_web_ui_is_started() {
    let s = Scenario::new(Tasks::Pending, true, revival_timings()).await;
    let waits: Vec<_> = [1, 2]
        .iter()
        .map(|n| s.built.spawn_wait(&format!("{TASK_ID}-{n}"), 20))
        .collect();
    s.until_events_were_asked(2).await;

    s.kill_and_wait_for_revival(1).await;
    s.answered();

    let mut results = Vec::new();
    for wait in waits {
        results.push(finished(wait).await);
    }
    assert_eq!(results, [answer(), answer()]);
    assert!(s.ensured() >= 1);
    assert_eq!(s.how_many(), 2, "two calls started one new Web UI");
}

#[tokio::test]
async fn cancelling_the_wait_during_a_restart_is_not_swallowed() {
    let s = Scenario::new(Tasks::Pending, true, revival_timings()).await;
    s.built.provider.set(Step::Hang);
    let (cancel, wait) = s.built.spawn_wait_cancellable(TASK_ID, 60);
    s.until_events_were_asked(1).await;

    s.ui().kill().await;
    for _ in 0..500 {
        if s.ensured() == 1 {
            break;
        }
        tokio::time::sleep(ms(10)).await;
    }
    assert_eq!(s.ensured(), 1, "the restart was never asked for");
    cancel.cancel();

    let outcome = tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .expect("the wait ended after the cancel")
        .expect("join");
    assert!(matches!(outcome, Err(Interrupt::Cancelled)), "{outcome:?}");
}

#[tokio::test]
async fn http_errors_are_not_a_dead_web_ui() {
    // A Web UI that answers 500 to every poll is alive.
    let s = Scenario::new(Tasks::Broken, false, revival_timings()).await;
    let wait = s.built.spawn_wait(TASK_ID, 20);
    s.ui()
        .until("eight requests for the task", |ui| {
            ui.hits("GET", "/api/tasks/") >= 8
        })
        .await;

    s.answered();

    assert_eq!(finished(wait).await, answer());
    assert_eq!(s.ensured(), 0);
}

// ---------------------------------------------------------------------------------------------
// r825: only consecutive refusals count
// ---------------------------------------------------------------------------------------------

/// The refusals are made by the port: it is closed while a test wants the poll refused, and open
/// again for the polls that must be answered. The test acts between two polls, so the interval is
/// long enough for it to do so.
fn lockstep() -> Timings {
    let mut timings = revival_timings();
    timings.poll_fast = ms(400);
    timings
}

/// The line of a poll that was refused. The warning about the restart says "refused" too, so
/// the needle is the start of the line of the poll.
const REFUSED: &str = "获取任务结果失败（连接被拒绝";

#[tokio::test]
async fn two_refusals_in_a_row_are_a_blip() {
    let log = Log::capture();
    let s = Scenario::new(Tasks::Pending, false, lockstep()).await;
    s.ui().kill().await;
    s.revive_as(Tasks::Pending);
    let wait = s.built.spawn_wait(TASK_ID, 20);

    log.wait_for_count(REFUSED, 2).await;
    s.bring_back_by_hand().await;
    s.ui()
        .until("three polls answered", |ui| {
            ui.hits("GET", "/api/tasks/") >= 3
        })
        .await;
    s.answered();

    assert_eq!(finished(wait).await, answer());
    assert_eq!(s.ensured(), 0);
    assert_eq!(log.about("连续 3 次").len(), 0);
}

#[tokio::test]
async fn an_answer_in_between_resets_the_count() {
    let log = Log::capture();
    let s = Scenario::new(Tasks::Pending, false, lockstep()).await;
    s.ui().kill().await;
    let wait = s.built.spawn_wait(TASK_ID, 20);

    log.wait_for_count(REFUSED, 2).await;
    s.bring_back_by_hand().await;
    s.ui()
        .until("one poll answered", |ui| ui.hits("GET", "/api/tasks/") >= 1)
        .await;
    s.ui().kill().await;
    log.wait_for_count(REFUSED, 4).await;
    s.bring_back_by_hand().await;
    s.ui()
        .until("one poll answered", |ui| ui.hits("GET", "/api/tasks/") >= 1)
        .await;
    s.answered();

    assert_eq!(finished(wait).await, answer());
    // 2 + 2 is not 4 in a row: the counts that the log shows start over after the answer.
    let counts: Vec<_> = log
        .about(REFUSED)
        .iter()
        .map(|line| line.text.clone())
        .collect();
    assert!(counts[0].contains("连续 1 次"), "{counts:?}");
    assert!(counts[1].contains("连续 2 次"), "{counts:?}");
    assert!(counts[2].contains("连续 1 次"), "{counts:?}");
    assert!(counts[3].contains("连续 2 次"), "{counts:?}");
    assert_eq!(s.ensured(), 0);
}

#[tokio::test]
async fn three_refusals_in_a_row_restart_the_web_ui() {
    let s = Scenario::new(Tasks::Pending, false, revival_timings()).await;
    s.ui().kill().await;
    let wait = s.built.spawn_wait(TASK_ID, 20);

    for _ in 0..1000 {
        if s.how_many() == 2 {
            break;
        }
        tokio::time::sleep(ms(20)).await;
    }
    s.answered();

    assert_eq!(finished(wait).await, answer());
    assert_eq!(s.ensured(), 1);
}

#[tokio::test]
async fn only_a_refused_connection_means_the_web_ui_is_gone() {
    // A process that answers slowly or breaks off its answer is there, and a restart would only
    // get in its way. Six of these in a row, as in Python, would start the Web UI at the third
    // if they counted.
    let s = Scenario::new(Tasks::Pending, false, revival_timings()).await;
    let steps = vec![
        Get::Slow(ms(2100)),
        Get::Broken,
        Get::Broken,
        Get::Slow(ms(2100)),
        Get::Slow(ms(2100)),
        Get::Broken,
    ];
    let wanted = steps.len() + 3;
    s.ui().script_gets(steps);
    let wait = s.built.spawn_wait(TASK_ID, 30);

    s.ui()
        .until("the failures and three answers", |ui| {
            ui.hits("GET", "/api/tasks/") >= wanted
        })
        .await;
    s.answered();

    assert_eq!(finished(wait).await, answer());
    assert_eq!(s.ensured(), 0);
}

#[test]
fn only_a_refused_connection_counts() {
    // The five classes that Python lists, as the kinds that the client tells apart. The
    // timeout of a connection is not a refusal: something may sit behind it.
    let error = |kind| HttpError {
        kind,
        message: String::new(),
    };
    assert!(counts_as_refusal(&error(HttpErrorKind::Connect)));
    for kind in [
        HttpErrorKind::ConnectTimeout,
        HttpErrorKind::ReadTimeout,
        HttpErrorKind::Protocol,
        HttpErrorKind::Other,
    ] {
        assert!(!counts_as_refusal(&error(kind)), "{kind:?}");
    }
}

#[tokio::test]
async fn attempts_are_three_refused_polls_apart() {
    let log = Log::capture();
    let s = Scenario::new(Tasks::Pending, false, revival_timings()).await;
    // The restart does nothing but write down how many polls were refused until then.
    let refused = log.counter(REFUSED);
    let at_attempt = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = Arc::clone(&at_attempt);
    s.built.provider.on_ensure(Arc::new(move || {
        let polls = refused();
        let record = Arc::clone(&record);
        Box::pin(async move { lock(&record).push(polls) })
    }));
    s.ui().kill().await;
    let (cancel, wait) = s.built.spawn_wait_cancellable(TASK_ID, 20);

    for _ in 0..1000 {
        if lock(&at_attempt).len() == 3 {
            break;
        }
        tokio::time::sleep(ms(10)).await;
    }
    // A fourth attempt must not come.
    tokio::time::sleep(ms(300)).await;
    cancel.cancel();
    let _ = wait.await;

    assert_eq!(*lock(&at_attempt), [3, 6, 9]);
}

impl Scenario {
    /// The Web UI is back in the state that `revive_as` named, without a start that the wait
    /// asked for.
    async fn bring_back_by_hand(&self) {
        let ui = FakeUi::start_on(self.port).await;
        ui.tasks_are(lock(&self.revived).clone());
        if !self.sse {
            ui.events_are(Events::EndAfter(Duration::ZERO));
        }
        lock(&self.uis).push(Arc::new(ui));
    }
}

// ---------------------------------------------------------------------------------------------
// r825: TestLossWatchPolicy
// ---------------------------------------------------------------------------------------------

/// Refuse `refusals` times in a row and say after which refusals a restart was due (from 1).
fn due_at(watch: &mut LossWatch, refusals: u32) -> Vec<u32> {
    let mut due = Vec::new();
    for nth in 1..=refusals {
        watch.refusal();
        if watch.revive_due() {
            due.push(nth);
        }
    }
    due
}

#[test]
fn the_documented_numbers() {
    // The troubleshooting guide and the changelog say these two numbers.
    assert_eq!(WEB_UI_LOST_PROBES, 3);
    assert_eq!(WEB_UI_REVIVE_MAX, 3);
}

#[test]
fn a_fresh_watch_has_seen_nothing() {
    let mut watch = LossWatch::default();
    assert_eq!((watch.refused, watch.revives), (0, 0));
    assert!(!watch.revive_due());
}

#[test]
fn two_refusals_are_not_enough() {
    let mut watch = LossWatch::default();
    assert_eq!(due_at(&mut watch, 2), Vec::<u32>::new());
}

#[test]
fn attempts_are_three_refusals_apart_and_stop_at_the_cap() {
    let mut watch = LossWatch::default();
    assert_eq!(due_at(&mut watch, 30), [3, 6, 9]);
    assert_eq!((watch.refused, watch.revives), (30, 3));
}

#[test]
fn asking_does_not_count_unless_the_answer_is_yes() {
    let mut watch = LossWatch::default();
    watch.refusal();
    assert!(!watch.revive_due());
    assert_eq!(watch.revives, 0);
    watch.refusal();
    watch.refusal();
    assert!(watch.revive_due());
    assert_eq!(watch.revives, 1);
    assert!(!watch.revive_due(), "one refusal cannot cause two restarts");
    assert_eq!(watch.revives, 1);
}

#[test]
fn an_answer_means_the_refusals_must_start_over() {
    let mut watch = LossWatch::default();
    assert_eq!(due_at(&mut watch, 2), Vec::<u32>::new());
    watch.answered();
    assert_eq!(watch.refused, 0);
    assert_eq!(
        due_at(&mut watch, 2),
        Vec::<u32>::new(),
        "2 + 2 is not 4 in a row"
    );
}

#[test]
fn an_answer_gives_the_next_outage_a_full_budget() {
    let mut watch = LossWatch::default();
    assert_eq!(due_at(&mut watch, 30), [3, 6, 9]);
    watch.answered();
    assert_eq!((watch.refused, watch.revives), (0, 0));
    assert_eq!(due_at(&mut watch, 30), [3, 6, 9]);
}
