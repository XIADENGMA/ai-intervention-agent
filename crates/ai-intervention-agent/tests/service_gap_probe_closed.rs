//! `ensure_web_ui_running` does not wait in the retry back-off of a closed port. The Python tests are
//! `tests/test_web_ui_probe_skips_retry_when_port_closed_r888.py` (5 cases).
//!
//! Python hands the call a client that records its requests, and replaces `start_web_service` with a
//! function that records the port. Here the client is the real one, the start is the real start
//! on a fake spawner, and a listening port is a program that records what it is asked
//! ([`Program`]). Where a count of Python's fake client was exact, the real start looks at the
//! port once more, so a program that is not a Web UI is asked twice and not once.
//!
//! Where each case is locked:
//!
//! - `TestNothingListens`: `nothing_listens_and_the_start_is_attempted` and
//!   `the_retrying_client_does_not_make_it_wait`. A closed port cannot count the requests that
//!   it did not get, so "no HTTP request is sent" is the second test: the client retries a refused
//!   connection three times with a back-off of 0.5 s and 1 s, and a call that took the back-off
//!   takes more than a second.
//! - `TestSomethingListens`: `our_web_ui_is_left_alone` and
//!   `a_program_that_is_not_our_web_ui_still_goes_to_the_start`.
//! - `TestThePreCheck`: `the_pre_check_asks_about_the_configured_address` holds the target of the
//!   probe. The other half, that the check runs off the event loop, has no twin. The probe here
//!   is an `async` function of `tokio`, so it has no thread to compare with the one of the loop.

mod service_gap_support;
mod service_support;

use std::time::{Duration, Instant};

use ai_intervention_agent::config::Config;
use ai_intervention_agent::mcp::webui::WebUiProvider;
use ai_intervention_agent::service::version::own_version;
use serde_json::json;
use service_gap_support::program::Program;
use service_gap_support::{Rig, config_for};
use service_support::world::{FakeSpawner, Script, free_port};

/// `_config(port)`: `max_retries=3`.
fn config_with_retries(port: u16, host: &str) -> Config {
    let mut config = config_for(port, host, false);
    config.web_ui.http_max_retries = 3;
    config
}

fn rig(config: Config) -> (Rig, std::sync::Arc<FakeSpawner>) {
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = Rig::new(config, own_version(), &spawner, |_timing| {});
    (rig, spawner)
}

/// `test_no_http_request_is_sent_and_the_start_is_attempted`.
#[tokio::test]
async fn nothing_listens_and_the_start_is_attempted() {
    let port = free_port();
    let (rig, spawner) = rig(config_with_retries(port, "127.0.0.1"));

    rig.ensure().await;

    assert_eq!(rig.said().starts(), 1, "the start was attempted once");
    let launched = spawner.launched();
    assert_eq!(launched.len(), 1);
    assert_eq!(launched[0].flag("--port"), Some(port.to_string().as_str()));
    for web in spawner.webs() {
        web.stop(0);
    }
}

/// `test_the_retrying_transport_does_not_make_it_wait`.
#[tokio::test]
async fn the_retrying_client_does_not_make_it_wait() {
    let port = free_port();
    let (rig, spawner) = rig(config_with_retries(port, "127.0.0.1"));

    let began = Instant::now();
    rig.ensure().await;
    let elapsed = began.elapsed();

    assert_eq!(spawner.launched().len(), 1);
    assert!(
        elapsed < Duration::from_secs(1),
        "took {elapsed:?}: the first health probe sat in the retry back-off of a port that nobody \
         listens on"
    );
    for web in spawner.webs() {
        web.stop(0);
    }
}

/// `test_our_web_ui_is_left_alone`: one health request, and no start.
#[tokio::test]
async fn our_web_ui_is_left_alone() {
    let program = Program::web_ui(&json!({}));
    let (rig, spawner) = rig(config_with_retries(program.port, "127.0.0.1"));

    rig.ensure().await;

    assert!(spawner.launched().is_empty(), "a Web UI was started");
    assert_eq!(rig.said().starts(), 0);
    assert_eq!(
        program.requests(),
        vec![("GET".to_owned(), "/api/health".to_owned())]
    );
}

/// `test_a_program_that_is_not_our_web_ui_still_goes_to_the_start`. The start of Python is
/// replaced, and the real one finds the port taken. It looks at the program once more, so the
/// program gets a second health request.
#[tokio::test]
async fn a_program_that_is_not_our_web_ui_still_goes_to_the_start() {
    let program = Program::start(
        200,
        br#"{"hello": "not a web ui"}"#.to_vec(),
        Some("application/json"),
    );
    let (rig, spawner) = rig(config_with_retries(program.port, "127.0.0.1"));

    let error = rig
        .manager
        .ensure_running()
        .await
        .expect_err("the port is taken by another program");

    assert!(
        error.message.starts_with(&format!(
            "端口 127.0.0.1:{} 已被占用（health-check 未识别为本服务）。",
            program.port
        )),
        "{}",
        error.message
    );
    assert_eq!(rig.said().starts(), 1, "the start was attempted once");
    assert!(spawner.launched().is_empty(), "nothing was spawned");
    let asked = program.requests();
    assert!(!asked.is_empty());
    assert!(
        asked
            .iter()
            .all(|(method, path)| method == "GET" && path == "/api/health"),
        "{asked:?}"
    );
    assert_eq!(
        asked.len(),
        2,
        "the call of ensure and the look of the start"
    );
}

/// `test_it_runs_off_the_event_loop_and_asks_about_the_probe_target`, the target. A wildcard host
/// is the address that the pre-check gets as it is, and it reaches the program on this computer.
#[tokio::test]
async fn the_pre_check_asks_about_the_configured_address() {
    let program = Program::web_ui(&json!({}));
    let (rig, spawner) = rig(config_with_retries(program.port, "0.0.0.0"));

    rig.ensure().await;

    assert!(spawner.launched().is_empty(), "a Web UI was started");
    assert_eq!(program.health_requests(), 1);
}
