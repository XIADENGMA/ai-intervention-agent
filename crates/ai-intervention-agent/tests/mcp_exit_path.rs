//! What the MCP server does on its way out: close the tasks that still wait, take back their
//! pushes, give the Web UI lease back. Python does this in `_close_inflight_tasks_sync` and
//! `_close_tasks_then_die`, and every step is best effort inside a time budget.

mod fake_web_ui;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{FeedbackParts, FeedbackService, Timings};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup, WebUiError, WebUiProvider};
use fake_web_ui::{MockWebUi, Shared};
use futures_util::future::BoxFuture;
use serde_json::Value;

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes down what the exit path does, in order. Each line also says how many close requests
/// the Web UI had received by then, so the order across the two programs shows.
struct Journal {
    web: Arc<Shared>,
    events: Mutex<Vec<String>>,
    waits: Mutex<Vec<Duration>>,
    /// How long a retraction blocks, as a Bark server that does not answer.
    retract_delay: Mutex<Duration>,
}

impl Journal {
    fn note(&self, what: String) {
        let closes = lock(&self.web.closed).len();
        lock(&self.events).push(format!("{what} [closes so far: {closes}]"));
    }

    fn events(&self) -> Vec<String> {
        lock(&self.events).clone()
    }
}

impl NewTaskNotifier for Journal {
    fn new_task(&self, _task: &NewTask<'_>) {}

    fn retract(&self, task_id: &str, timeout: Option<Duration>) {
        self.note(format!("retract {task_id} timeout={timeout:?}"));
        let delay = *lock(&self.retract_delay);
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
    }

    fn wait_for_retractions(&self, timeout: Duration) -> bool {
        lock(&self.waits).push(timeout);
        self.note("wait for retractions".to_owned());
        true
    }
}

struct JournalProvider {
    inner: AttachOnly,
    journal: Arc<Journal>,
}

impl WebUiProvider for JournalProvider {
    fn target(&self) -> Result<Target, WebUiError> {
        self.inner.target()
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        self.inner.ensure_running()
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        self.journal.note("release lease".to_owned());
        self.inner.release_lease()
    }
}

struct Rig {
    web: MockWebUi,
    service: Arc<FeedbackService>,
    journal: Arc<Journal>,
    target: Target,
}

impl Rig {
    async fn start(timings: Timings) -> Self {
        let web = MockWebUi::start().await;
        let mut config = Config::default();
        config.web_ui.port = i64::from(web.port);
        config.web_ui.http_max_retries = 0;
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        let config = Arc::new(ConfigHandle::new(config));
        let env: EnvLookup = Arc::new(|_| None);
        let http = WebClient::new().expect("client");
        let journal = Arc::new(Journal {
            web: Arc::clone(&web.shared),
            events: Mutex::new(Vec::new()),
            waits: Mutex::new(Vec::new()),
            retract_delay: Mutex::new(Duration::ZERO),
        });
        let provider = Arc::new(JournalProvider {
            inner: AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider"),
            journal: Arc::clone(&journal),
        });
        let target = provider.target().expect("target");
        let service = FeedbackService::new(FeedbackParts {
            provider,
            http,
            config,
            env,
            notifier: journal.clone(),
            images: Arc::new(PassThrough),
            timings,
        });
        Self {
            web,
            service,
            journal,
            target,
        }
    }

    /// Put tasks on the list of those that wait, as a call does after it created them.
    fn track(&self, ids: &[&str]) {
        for id in ids {
            self.service.inflight().track(id, &self.target);
        }
    }
}

#[tokio::test]
async fn the_exit_closes_the_tasks_then_takes_back_their_pushes_then_gives_the_lease_back() {
    let rig = Rig::start(Timings::default()).await;
    rig.track(&["a", "b"]);
    rig.service.shutdown().await;

    assert_eq!(rig.web.closed(), ["a", "b"]);
    assert!(rig.service.inflight().is_empty());
    assert_eq!(
        rig.journal.events(),
        [
            "retract a timeout=Some(1s) [closes so far: 2]",
            "retract b timeout=Some(1s) [closes so far: 2]",
            "wait for retractions [closes so far: 2]",
            "release lease [closes so far: 2]",
        ]
    );
    let waits = lock(&rig.journal.waits).clone();
    assert_eq!(waits.len(), 1);
    assert!(
        waits[0] <= ms(1500) && waits[0] > ms(1000),
        "the wait gets what is left of the 1.5 s budget: {waits:?}"
    );
}

#[tokio::test]
async fn a_task_the_web_ui_refuses_to_close_stays_listed_and_still_has_its_push_taken_back() {
    let rig = Rig::start(Timings::default()).await;
    rig.web.answer_close_with(500);
    rig.track(&["stuck"]);
    rig.service.shutdown().await;

    assert_eq!(rig.web.closed(), ["stuck"]);
    assert_eq!(rig.service.inflight().len(), 1);
    assert_eq!(
        rig.journal.events().first().map(String::as_str),
        Some("retract stuck timeout=Some(1s) [closes so far: 1]")
    );
}

#[tokio::test]
async fn a_refused_close_does_not_stop_the_closes_that_follow() {
    // The exit may stop for one reason only: the budget is gone. Here the Web UI refuses the close
    // of `second` at once, with the whole budget left, and `third` and `fourth` are still asked.
    // The Web UI answers every other close with 200, and what it says about `second` wins over
    // that: if it did not, `second` would be closed and the list below would be empty.
    let rig = Rig::start(Timings::default()).await;
    rig.web.answer_close_with(200);
    rig.web.answer_close_of("second", 500);
    rig.track(&["first", "second", "third", "fourth"]);
    rig.service.shutdown().await;

    assert_eq!(rig.web.closed(), ["first", "second", "third", "fourth"]);
    let listed: Vec<String> = rig
        .service
        .inflight()
        .snapshot()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(listed, ["second"], "only `second` stays listed");
    let events = rig.journal.events();
    let retracted: Vec<&str> = events
        .iter()
        .filter_map(|event| event.strip_prefix("retract "))
        .map(|event| event.split(' ').next().unwrap_or_default())
        .collect();
    assert_eq!(retracted, ["first", "second", "third", "fourth"]);
    assert!(
        events
            .last()
            .is_some_and(|last| last.starts_with("release lease")),
        "the lease is given back after a refused close: {events:?}"
    );
}

#[tokio::test]
async fn a_task_the_web_ui_no_longer_knows_counts_as_closed() {
    let rig = Rig::start(Timings::default()).await;
    rig.web.answer_close_with(404);
    rig.track(&["gone"]);
    rig.service.shutdown().await;

    assert!(rig.service.inflight().is_empty());
    assert_eq!(
        rig.journal.events().first().map(String::as_str),
        Some("retract gone timeout=Some(1s) [closes so far: 1]")
    );
}

#[tokio::test]
async fn with_no_task_open_the_exit_still_waits_for_the_pushes_in_flight() {
    let rig = Rig::start(Timings::default()).await;
    rig.service.shutdown().await;

    assert!(rig.web.closed().is_empty());
    assert_eq!(
        rig.journal.events(),
        [
            "wait for retractions [closes so far: 0]",
            "release lease [closes so far: 0]",
        ]
    );
}

#[tokio::test]
async fn the_close_budget_leaves_the_slow_tasks_open_and_the_exit_goes_on() {
    // The Web UI answers `first` at once and `second` after 850 ms. The budget is 600 ms, so the
    // close of `second` ends with the budget, 250 ms before the answer comes. A machine that stalls
    // delays both timers. When both are due, `reqwest` looks at the time limit of a request before
    // it looks at the answer (`PendingRequest::poll`), so the limit wins and the test still sees a
    // timeout. What can go wrong is `first`, which has the whole budget to get its answer. An
    // earlier version answered every close after 200 ms in a budget of 300 ms, so `first` had
    // 100 ms of room, and on a busy Linux container it was too late in 12 runs of 30. The limit of
    // one close is 1 s, and 850 ms is below it, so a close that ignores the time left would
    // succeed, and the test sees it.
    let timings = Timings {
        shutdown_close_budget: ms(600),
        ..Timings::default()
    };
    let rig = Rig::start(timings).await;
    rig.web.delay_close_reply_of("second", ms(850));
    rig.track(&["first", "second", "third"]);

    let started = Instant::now();
    rig.service.shutdown().await;
    // The exit takes about the budget and not much more. A timer never ends early, so the lower
    // bound holds on any machine: `second` is given what is left of the budget, not less.
    assert!(started.elapsed() >= ms(550), "{:?}", started.elapsed());
    assert!(started.elapsed() < ms(1500), "{:?}", started.elapsed());

    // `first` is closed. `second` gets the time that remains and times out. `third` never gets a
    // request, because the budget is gone.
    assert_eq!(rig.web.closed(), ["first", "second"]);
    assert_eq!(rig.service.inflight().len(), 2);
    let events = rig.journal.events();
    let retracted: Vec<&str> = events
        .iter()
        .filter_map(|event| event.strip_prefix("retract "))
        .map(|event| event.split(' ').next().unwrap_or_default())
        .collect();
    assert_eq!(retracted, ["first", "second", "third"]);
    assert!(
        events
            .last()
            .is_some_and(|last| last.starts_with("release lease")),
        "the lease is given back even when closing ran out of time: {events:?}"
    );
}

#[tokio::test]
async fn a_push_that_will_not_retract_does_not_hold_the_exit_past_its_budget() {
    let rig = Rig::start(Timings::default()).await;
    *lock(&rig.journal.retract_delay) = Duration::from_secs(3);
    rig.track(&["slow"]);

    let started = Instant::now();
    rig.service.shutdown().await;
    let took = started.elapsed();
    assert!(
        took >= ms(1450) && took < ms(2600),
        "the exit waits 1.5 s for the retraction and no longer: {took:?}"
    );
    let events = rig.journal.events();
    assert_eq!(
        events.last().map(String::as_str),
        Some("release lease [closes so far: 1]")
    );
}
