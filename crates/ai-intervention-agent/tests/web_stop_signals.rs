//! The stop signals of the Web UI process, set before the ready line is printed.
//!
//! The test raises real signals at its own process. A signal reaches every handler that exists,
//! and tokio keeps a handler for the rest of the life of the process. So this file holds one test,
//! and the test goes through its cases one after the other.

#![cfg(unix)]

use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::AppState;
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::run::forward_stop_signals;
use ai_intervention_agent::web::state::WebSettings;

fn state() -> AppState {
    let clock = Arc::new(ManualClock::new(1_800_000_000.0));
    AppState::with_parts(
        "127.0.0.1".to_owned(),
        8081,
        Arc::new(ConfigHandle::new(Config::default())),
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards::default()),
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    )
}

/// `kill -s <signal>` at this process. The test code has no `unsafe`.
fn raise(signal: &str) {
    let status = Command::new("kill")
        .args(["-s", signal, &std::process::id().to_string()])
        .status()
        .expect("kill runs");
    assert!(status.success(), "kill -s {signal} failed");
}

#[tokio::test]
async fn sigterm_and_sigint_ask_the_server_to_stop_and_the_ask_is_kept() {
    for signal in ["TERM", "INT"] {
        let state = state();
        forward_stop_signals(&state);
        raise(signal);

        // The process is still here, and the server was asked to stop.
        tokio::time::timeout(Duration::from_secs(10), state.shutdown_requested())
            .await
            .unwrap_or_else(|_| panic!("SIG{signal} did not ask the server to stop"));
    }

    // A stop that comes before the server waits for one is not lost. The server of the real
    // process starts to wait after the ready line, and a signal can come between the two.
    let state = state();
    forward_stop_signals(&state);
    raise("TERM");
    tokio::time::sleep(Duration::from_millis(300)).await;
    tokio::time::timeout(Duration::from_secs(1), state.shutdown_requested())
        .await
        .expect("the stop was kept");
}
