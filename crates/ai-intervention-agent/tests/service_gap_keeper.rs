//! The lease keeper against a Web UI that answers from a script.
//!
//! Locks `tests/test_web_ui_lease_keeper.py` (32 cases). The Python file hands the keeper a fake
//! `httpx.Client`. Here the keeper is the real one and talks to a Web UI on the loopback: the
//! `Hub` of `service_gap_support`, which answers the two lease routes from a script and writes
//! down every call with its body. An exception in the Python script is a hang-up here.
//!
//! The unit tests of `src/service/keeper.rs` hold some cases already:
//! `the_lease_is_renewed_on_a_timer_and_given_back` (a renewal every interval, a release that
//! returns the answer, renewals that stop, a second release that sends nothing),
//! `a_refused_release_gives_no_answer`, `an_abandoned_lease_is_not_given_back` and
//! `the_token_is_read_for_each_request_and_goes_to_a_remote_host_only`. The tests below take the
//! rest, and the ones whose Python twin only looks at one answer get the cases that they leave out.
//!
//! Two Python cases have no twin by design.
//!
//! - `test_a_release_on_the_thread_that_is_inside_keep_does_not_hang`: a signal handler of Python
//!   runs on the thread that holds the lock of `keep`, so the lock must be re-entrant. A Rust
//!   process takes a signal on a task of its own, `keep` is not async and holds its lock for no
//!   `await`, and the SIGTERM test of `service_gap_stays.rs` gives a real server the signal.
//! - `test_a_client_that_cannot_be_made_ends_the_thread_and_the_next_keep_starts_one`: Python
//!   makes the client inside the thread. The keeper of Rust makes it when it is made, and a client
//!   that cannot be made is an error of `LeaseKeeper::new`.
//!
//! `test_the_thread_ends_and_both_clients_are_closed` counts the clients that the fake factory
//! made. It has one client and no factory. That the task ends is shown by renewals that stop.

mod service_gap_support;
mod service_support;

use std::io::Read;
use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use ai_intervention_agent::web::lease::is_holder_name;
use aiia_contract::vectors;
use serde_json::{Value, json};
use service_gap_support::hub::{Call, Hub, Outcome};
use service_gap_support::{Problems, http, target_on, wait_until};

/// `HOLDER` of the Python file.
const HOLDER: &str = "keeper-test-0001";

fn no_token() -> TokenSource {
    Arc::new(String::new)
}

/// `make_keeper(renew_seconds)`: a keeper under the name of the Python tests.
fn keeper_every(renew: Duration) -> LeaseKeeper {
    LeaseKeeper::with_options(no_token(), renew, Some(HOLDER.to_owned())).expect("keeper")
}

/// A keeper that renews every 60 seconds, so that a second renewal inside a test is not the timer.
fn slow_keeper() -> LeaseKeeper {
    keeper_every(Duration::from_secs(60))
}

/// The call of a renewal, as the Python tests write it.
fn renewal() -> Call {
    Call {
        path: "/api/lease".to_owned(),
        body: json!({ "holder": HOLDER }),
    }
}

/// Wait until the Web UI has seen `n` renewals, then give the keeper a moment to read the last
/// answer. The Web UI counts a call before it answers, and the keeper holds the lease only once
/// it has read a 200.
async fn renewals_reach(hub: &Hub, n: usize) {
    wait_until("the renewals", || hub.renewals() >= n).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
}

// ------------------------------------------------------------------------------------ keeping

/// `test_the_first_renewal_goes_out_at_once` and `test_it_does_not_renew_sooner_than_the_interval`.
#[tokio::test]
async fn the_first_renewal_goes_out_at_once_and_the_next_waits_for_the_interval() {
    let hub = Hub::start();
    let keeper = slow_keeper();

    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(hub.calls(), [renewal()]);
}

/// `test_keeping_twice_runs_one_thread_and_renews_at_once_again`. The interval is long, so a second
/// renewal can only be the wake that the second `keep` sends. The Python test also counts the
/// clients that its factory made. The keeper of Rust has one client, and a task that a `keep`
/// replaced would end, because the sender of its stop signal goes with the old worker. So there is
/// no second renewer to count.
#[tokio::test]
async fn keeping_twice_renews_at_once_again() {
    let hub = Hub::start();
    let keeper = slow_keeper();
    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;

    keeper.keep(&hub.target());

    renewals_reach(&hub, 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(hub.renewals(), 2);
}

/// `test_a_new_address_gets_the_lease_at_once`. A Web UI that was restarted on another port is a
/// new place to hold the lease.
#[tokio::test]
async fn a_new_address_gets_the_lease_at_once() {
    let (old, new) = (Hub::start(), Hub::start());
    let keeper = slow_keeper();
    keeper.keep(&old.target());
    renewals_reach(&old, 1).await;

    keeper.keep(&new.target());

    renewals_reach(&new, 1).await;
    assert_eq!(old.renewals(), 1);
}

/// `test_it_uses_the_holder_it_was_given` and `test_every_keeper_makes_up_its_own_holder_name`.
/// The last check is the `or` of `holder or uuid.uuid4().hex`: an empty name is no name.
#[tokio::test]
async fn a_keeper_holds_the_name_it_was_given_or_makes_one_up() {
    assert_eq!(slow_keeper().holder(), HOLDER);

    let first = LeaseKeeper::new(no_token()).expect("keeper");
    let second = LeaseKeeper::new(no_token()).expect("keeper");
    assert_ne!(first.holder(), second.holder());
    assert!(is_holder_name(first.holder()), "{}", first.holder());
    assert!(is_holder_name(second.holder()), "{}", second.holder());

    let empty = LeaseKeeper::with_options(no_token(), Duration::from_secs(60), Some(String::new()))
        .expect("keeper");
    assert!(is_holder_name(empty.holder()), "{:?}", empty.holder());
}

/// `test_a_web_ui_that_does_not_answer_is_asked_again`.
#[tokio::test]
async fn a_web_ui_that_does_not_answer_is_asked_again() {
    let hub = Hub::start();
    hub.renewals_say(vec![Outcome::HangUp, Outcome::ok(&json!({"status": "ok"}))]);
    let keeper = keeper_every(Duration::from_millis(20));

    keeper.keep(&hub.target());

    renewals_reach(&hub, 3).await;
    assert!(keeper.release().await.is_some());
}

/// `test_a_refusal_is_not_a_lease`. The Python test uses 503. Any status but 200 is a refusal, so
/// a refused renewal leaves no lease to give back.
#[tokio::test]
async fn a_refusal_is_not_a_lease() {
    let mut problems = Problems::default();
    for status in [201_u16, 400, 401, 403, 429, 500, 503] {
        let case = format!("status {status}");
        let hub = Hub::start();
        hub.renewals_say(vec![Outcome::status(status, &json!({"status": "error"}))]);
        let keeper = slow_keeper();
        keeper.keep(&hub.target());
        renewals_reach(&hub, 1).await;

        let answer = keeper.release().await;

        problems.same(&case, "the answer of release", &answer, &None);
        problems.same(&case, "the releases that were sent", &hub.releases(), &0);
    }
    problems.done("a_refusal_is_not_a_lease");
}

// ----------------------------------------------------------------------- a Web UI without leases

/// `test_a_404_ends_the_renewals_for_that_web_ui` and
/// `test_it_sends_no_release_to_a_web_ui_that_never_took_a_lease`.
#[tokio::test]
async fn a_404_ends_the_renewals_for_that_web_ui_and_no_release_goes_out() {
    let hub = Hub::start();
    hub.renewals_say(vec![Outcome::not_found()]);
    let keeper = keeper_every(Duration::from_millis(20));

    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(hub.renewals(), 1);
    assert_eq!(keeper.release().await, None);
    assert_eq!(hub.releases(), 0);
}

/// `test_the_next_keep_asks_again`. The Web UI may have been replaced by one that has leases. The
/// Python test goes on at once. The pause here lets the keeper read the 404 first, because a
/// `keep` that comes before the answer is read would be undone by it.
#[tokio::test]
async fn the_next_keep_asks_again_after_a_404() {
    let hub = Hub::start();
    hub.renewals_say(vec![
        Outcome::not_found(),
        Outcome::ok(&json!({"status": "ok"})),
    ]);
    let keeper = keeper_every(Duration::from_millis(20));
    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;
    assert_eq!(hub.renewals(), 1, "nothing goes out after a 404");

    keeper.keep(&hub.target());

    renewals_reach(&hub, 3).await;
    assert!(keeper.release().await.is_some());
}

/// `test_another_address_is_not_held_back_by_the_404`.
#[tokio::test]
async fn another_address_is_not_held_back_by_the_404() {
    let (old, new) = (Hub::start(), Hub::start());
    old.renewals_say(vec![Outcome::not_found()]);
    let keeper = slow_keeper();
    keeper.keep(&old.target());
    renewals_reach(&old, 1).await;

    keeper.keep(&new.target());

    renewals_reach(&new, 1).await;
}

// -------------------------------------------------------------------------------- releasing

/// `test_it_gives_the_lease_back_and_returns_the_answer`: the answer, and the last call is the
/// release with the holder.
#[tokio::test]
async fn release_gives_the_lease_back_and_returns_the_answer() {
    let hub = Hub::start();
    let keeper = slow_keeper();
    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;

    let answer = keeper.release().await;

    assert_eq!(
        answer,
        Some(json!({"status": "ok", "leases": 0, "exiting": true}))
    );
    assert_eq!(
        hub.calls().last(),
        Some(&Call {
            path: "/api/lease/release".to_owned(),
            body: json!({ "holder": HOLDER }),
        })
    );
}

/// `test_it_goes_to_the_web_ui_that_holds_the_lease`. The Python test has both Web UIs take the
/// lease, so the last one is also the one that holds it. The second part keeps the lease on the
/// first Web UI and has the second refuse it, and the release must still go to the first.
#[tokio::test]
async fn release_goes_to_the_web_ui_that_holds_the_lease() {
    let (old, new) = (Hub::start(), Hub::start());
    let keeper = slow_keeper();
    keeper.keep(&old.target());
    renewals_reach(&old, 1).await;
    keeper.keep(&new.target());
    renewals_reach(&new, 1).await;

    keeper.release().await;

    assert_eq!(
        (old.releases(), new.releases()),
        (0, 1),
        "the newer one took it"
    );

    let (holds, refuses) = (Hub::start(), Hub::start());
    refuses.renewals_say(vec![Outcome::status(429, &json!({"status": "error"}))]);
    let keeper = slow_keeper();
    keeper.keep(&holds.target());
    renewals_reach(&holds, 1).await;
    keeper.keep(&refuses.target());
    renewals_reach(&refuses, 1).await;

    keeper.release().await;

    assert_eq!(
        (holds.releases(), refuses.releases()),
        (1, 0),
        "the one that refused did not take it"
    );
}

/// `test_a_process_that_never_kept_a_lease_sends_nothing`.
#[tokio::test]
async fn a_process_that_never_kept_a_lease_sends_nothing() {
    let hub = Hub::start();
    let keeper = slow_keeper();

    assert_eq!(keeper.release().await, None);

    assert_eq!(hub.calls(), Vec::<Call>::new());
}

/// `test_a_web_ui_that_has_gone_does_not_break_the_exit`. The release gets no answer, either
/// because the Web UI hangs up or because nothing listens any more.
#[tokio::test]
async fn a_web_ui_that_has_gone_does_not_break_the_exit() {
    let hub = Hub::start();
    let keeper = slow_keeper();
    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;
    hub.release_says(Outcome::HangUp);

    assert_eq!(keeper.release().await, None);
    assert_eq!(hub.releases(), 1);

    let hub = Hub::start();
    let keeper = slow_keeper();
    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;
    hub.go_away().await;

    assert_eq!(keeper.release().await, None);
}

/// `test_an_answer_that_is_not_an_object_counts_as_no_answer`: the five answers of the Python
/// parameter list.
#[tokio::test]
async fn an_answer_that_is_not_an_object_counts_as_no_answer() {
    let answers = [
        ("a 500", Outcome::status(500, &json!({"status": "error"}))),
        ("text that is not JSON", Outcome::text(200, "not json")),
        ("a list", Outcome::ok(&json!(["a", "list"]))),
        ("a string", Outcome::ok(&json!("a string"))),
        ("null", Outcome::ok(&Value::Null)),
    ];
    let mut problems = Problems::default();
    for (case, outcome) in answers {
        let hub = Hub::start();
        let keeper = slow_keeper();
        keeper.keep(&hub.target());
        renewals_reach(&hub, 1).await;
        hub.release_says(outcome);

        let answer = keeper.release().await;

        problems.same(case, "the answer of release", &answer, &None);
        problems.same(case, "the releases that were sent", &hub.releases(), &1);
    }
    problems.done("an_answer_that_is_not_an_object_counts_as_no_answer");
}

/// `test_a_keep_after_a_release_starts_over`.
#[tokio::test]
async fn a_keep_after_a_release_starts_over() {
    let hub = Hub::start();
    let keeper = slow_keeper();
    keeper.keep(&hub.target());
    renewals_reach(&hub, 1).await;
    keeper.release().await;

    keeper.keep(&hub.target());

    renewals_reach(&hub, 2).await;
    assert!(keeper.release().await.is_some());
}

/// `test_a_release_before_the_thread_has_started_does_not_fail`. Python makes a worker whose thread
/// never started. Here the task has not run yet, because the test did not wait since `keep`. The
/// stop is set before the task looks at it, so the task sends nothing. A Python thread that did
/// start may send one renewal first. This runtime runs the task only when the test waits, so the
/// outcome is the same every time.
#[tokio::test]
async fn a_release_before_the_task_has_run_does_not_fail() {
    let hub = Hub::start();
    let keeper = slow_keeper();
    keeper.keep(&hub.target());

    assert_eq!(keeper.release().await, None);

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(hub.calls(), Vec::<Call>::new());
}

// ------------------------------------------------------------------------------- abandoning

/// `test_it_does_nothing_when_nothing_runs`.
#[tokio::test]
async fn abandon_does_nothing_when_nothing_runs() {
    let keeper = slow_keeper();

    keeper.abandon();

    assert_eq!(keeper.release().await, None);
}

// ------------------------------------------------------------------------- the default client

/// A proxy on a port of the loopback that writes down the request line of everything it is sent
/// and answers `502`.
struct FakeProxy {
    port: u16,
    lines: Arc<Mutex<Vec<String>>>,
    stopping: Arc<AtomicBool>,
}

impl FakeProxy {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        listener.set_nonblocking(true).expect("non-blocking accept");
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let stopping = Arc::new(AtomicBool::new(false));
        let (keep, halt) = (Arc::clone(&lines), Arc::clone(&stopping));
        std::thread::spawn(move || {
            while !halt.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let keep = Arc::clone(&keep);
                        std::thread::spawn(move || {
                            if let Some(request) = http::read_request(&mut stream) {
                                keep.lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .push(format!("{} {}", request.method, request.path));
                                http::reply(&mut stream, 502, None, b"");
                            }
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        });
        Self {
            port,
            lines,
            stopping,
        }
    }

    fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for FakeProxy {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
    }
}

const PROXY_VARIABLES: [&str; 6] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
];
const CHILD_TEST: &str = "keeper_child_keeps_and_releases_with_the_proxy_environment_set";
/// The port of the Web UI, which tells the child test that it is a child.
const HUB_PORT: &str = "AIIA_KEEPER_HUB_PORT";
const MARKER: &str = "keeper child gave its lease back";

/// The work of the child. The test does nothing in a normal run. The parent starts this binary
/// again with the proxy variables set and the port of the Web UI, and this is the test that it
/// asks for. Python sets the variables with `monkeypatch.setenv`. A Rust test cannot call
/// `set_var` (it is unsafe in edition 2024, and other tests run in the same process).
#[tokio::test]
async fn keeper_child_keeps_and_releases_with_the_proxy_environment_set() {
    let Ok(port) = std::env::var(HUB_PORT) else {
        return;
    };
    let port: u16 = port.parse().expect("a port");
    // The control: a client that trusts the environment goes to the proxy, which says 502. Without
    // this, a proxy that the environment never reached would pass the test for the wrong reason.
    let control = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/api/lease"))
        .json(&json!({ "holder": HOLDER }))
        .send()
        .await
        .expect("the control reaches the proxy");
    assert_eq!(control.status().as_u16(), 502, "the answer of the proxy");

    let keeper = keeper_every(Duration::from_millis(50));
    keeper.keep(&target_on("127.0.0.1", port));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(keeper.release().await.is_some(), "the lease was not kept");
    println!("{MARKER}");
}

/// `test_it_ignores_the_proxy_settings_and_waits_a_short_time`, the first half. With every proxy
/// variable set, the control request goes to the proxy and the keeper goes straight to the Web UI.
/// Python reads the attribute `trust_env` of its client. A Rust client has no such attribute, and
/// the promise that it stands for is what the wire shows. The vector `service_gap_lease_numbers`
/// says that `trust_env` is false in Python.
#[test]
fn the_keeper_ignores_the_proxy_settings_of_the_environment() {
    let data = vectors::load("service_gap_lease_numbers").expect("load the vectors");
    assert_eq!(data["client"]["trust_env"], json!(false));
    let hub = Hub::start();
    let proxy = FakeProxy::start();
    let mut command = Command::new(std::env::current_exe().expect("the path of this program"));
    command
        .args(["--exact", CHILD_TEST, "--nocapture", "--test-threads=1"])
        .env(HUB_PORT, hub.port.to_string())
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    for name in PROXY_VARIABLES {
        command.env(name, format!("http://127.0.0.1:{}", proxy.port));
    }

    let output = command.output().expect("the child starts");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains(MARKER), "the child did not run: {stdout}");
    let lines = proxy.lines();
    assert_eq!(
        lines.len(),
        1,
        "only the control reached the proxy: {lines:?}"
    );
    assert!(hub.renewals() >= 1, "the Web UI saw a renewal");
    assert_eq!(hub.releases(), 1, "the Web UI saw the release");
}

/// `test_it_ignores_the_proxy_settings_and_waits_a_short_time`, the second half: a Web UI that
/// takes the request and never answers. The keeper gives up when the read limit of the Python
/// client is over, 2 seconds in the vector `service_gap_lease_numbers`. The stand-in notes the
/// moment the request was in and the moment the keeper closed the connection.
///
/// The 0.5 seconds to connect has no test. A connection to a closed loopback port ends at once,
/// and no address of a test makes a connect wait.
#[tokio::test]
async fn a_web_ui_that_never_answers_is_given_up_after_two_seconds() {
    let data = vectors::load("service_gap_lease_numbers").expect("load the vectors");
    let read = data["client"]["read_seconds"].as_f64().expect("a number");
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let times: Arc<Mutex<(Option<Instant>, Option<Instant>)>> = Arc::default();
    let noted = Arc::clone(&times);
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        if http::read_request(&mut stream).is_none() {
            return;
        }
        noted.lock().unwrap_or_else(PoisonError::into_inner).0 = Some(Instant::now());
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        let mut chunk = [0_u8; 64];
        // The keeper closes the connection when it gives up, and the read ends.
        while matches!(stream.read(&mut chunk), Ok(count) if count > 0) {}
        noted.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(Instant::now());
    });
    let keeper = slow_keeper();

    keeper.keep(&target_on("127.0.0.1", port));
    wait_until("the keeper gave up", || {
        times
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1
            .is_some()
    })
    .await;

    let (asked, closed) = *times.lock().unwrap_or_else(PoisonError::into_inner);
    let waited = closed.expect("closed") - asked.expect("asked");
    assert!(
        waited >= Duration::from_secs_f64(read - 0.3),
        "gave up after {waited:?}"
    );
    assert!(
        waited < Duration::from_secs_f64(read + 3.0),
        "gave up after {waited:?}"
    );
}
