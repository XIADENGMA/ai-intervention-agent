//! Twins of `tests/test_notification_shutdown_race_r114.py` (6 cases): a shutdown that comes
//! while an event is being sent must end quietly. It must not log an error, it must not wait for
//! a deadline that no send can still meet, and an error that has nothing to do with the shutdown
//! must still be logged as an error.
//!
//! The Python window is a `RuntimeError` of `ThreadPoolExecutor.submit` after the executor was
//! shut down. A Rust round meets the same state as a closed pool. The Python tests open the
//! window with a gated executor. These tests open it with a hook on the log: the line that the
//! round writes just before it queues the first send, or just after it queued one, runs a
//! shutdown at that exact point (`Logs::capture_hooked`).
//!
//! - `test_normal_path_no_log_when_no_race`: `the_normal_path_calls_the_channel_once_and_stays_quiet`.
//! - `test_real_shutdown_race_window_triggers_runtime_error` and
//!   `test_submit_runtime_error_with_shutdown_flag_silenced` (the shutdown comes between the
//!   check of the flag and the first send; the second case flips the flag with a mock): the
//!   test `a_shutdown_before_the_first_send_is_queued_ends_the_round_quietly`.
//! - `test_submit_partial_success_then_race_no_future_leak` (the shutdown comes after the first
//!   send was queued, and the round must not wait for a deadline): the test
//!   `a_shutdown_between_two_sends_ends_the_round_quietly`.
//! - `test_submit_runtime_error_without_shutdown_flag_propagates`: Rust closes the pool only in
//!   `shutdown`, after it sets the flag, so a closed pool without the flag cannot happen. The
//!   nearest rule is `an_error_that_is_no_shutdown_is_still_logged_as_an_error`: the quiet path
//!   does not hide an error of a channel.
//!
//! `TestDocumentationContract` reads the Python source for the log text and for the words
//! `except RuntimeError`, so it has no twin. Two tests have no Python case: a send after the
//! shutdown (the check at the top of `send_notification`) and a shutdown while the sends run.

mod gap_notify_support;

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::manager::{NotificationManager, NotificationRequest};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::notify::settings::SettingsHandle;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use gap_notify_support::{Line, Logs, Outcome, Script};
use tokio::time::Instant;
use tracing::Level;

/// A channel that takes a second to send.
struct Slow(NotificationType);

impl NotificationProvider for Slow {
    fn notification_type(&self) -> NotificationType {
        self.0
    }

    fn send<'a>(
        &'a self,
        _event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            Ok(Delivery::sent())
        })
    }
}

/// A manager that does not retry and gives a send one second, as the Python test does with its
/// `max_retries` of 0.
fn manager() -> NotificationManager {
    let config = NotificationConfig {
        retry_count: 0,
        bark_timeout: 1,
        ..NotificationConfig::default()
    };
    NotificationManager::new(
        SettingsHandle::new(config),
        Arc::new(SystemClock::new()),
        None,
    )
}

fn request(types: &[NotificationType]) -> NotificationRequest {
    let mut request = NotificationRequest::new("R114 Race Test", "Triggering TOCTOU window");
    request.types = Some(types.to_vec());
    request
}

/// `test_normal_path_no_log_when_no_race`: with no shutdown the channel is called once, the event
/// counts as delivered, and the log says nothing above debug level and nothing about a shutdown.
#[tokio::test]
async fn the_normal_path_calls_the_channel_once_and_stays_quiet() {
    let (logs, _guard) = Logs::capture();
    let manager = manager();
    let web = Script::new(NotificationType::Web, Outcome::Sent);
    manager.register_provider(NotificationType::Web, web.clone());

    let id = manager
        .send_notification(request(&[NotificationType::Web]))
        .await;

    assert!(!id.is_empty());
    assert_eq!(web.calls(), 1);
    assert_eq!(manager.get_status()["stats"]["events_succeeded"], 1);
    let loud = logs.at_least(Level::WARN);
    assert!(loud.is_empty(), "{loud:?}");
    let shutdown_lines: Vec<_> = logs
        .lines()
        .into_iter()
        .filter(|line| line.text.contains("shut down"))
        .collect();
    assert!(shutdown_lines.is_empty(), "{shutdown_lines:?}");
}

/// The manager is stopped before the event reaches it. Nothing is sent, nothing is counted, the
/// caller gets an empty id, and the only line is at debug level. No Python case of the file does
/// this: it is the check at the top of `send_notification`, which comes before the window.
#[tokio::test]
async fn a_send_after_shutdown_is_dropped_quietly() {
    let (logs, _guard) = Logs::capture();
    let manager = manager();
    let web = Script::new(NotificationType::Web, Outcome::Sent);
    let sound = Script::new(NotificationType::Sound, Outcome::Sent);
    manager.register_provider(NotificationType::Web, web.clone());
    manager.register_provider(NotificationType::Sound, sound.clone());
    manager.shutdown(true, Duration::ZERO).await;

    let id = manager
        .send_notification(request(&[NotificationType::Web, NotificationType::Sound]))
        .await;

    assert_eq!(id, "");
    assert_eq!((web.calls(), sound.calls()), (0, 0));
    assert_eq!(manager.get_status()["stats"]["events_total"], 0);
    let said: Vec<_> = logs
        .lines()
        .into_iter()
        .filter(|line| line.text.contains("shut down"))
        .collect();
    assert!(!said.is_empty(), "the drop is logged at debug level");
    assert!(
        said.iter().all(|line| line.level == Level::DEBUG),
        "{said:?}"
    );
    let loud = logs.at_least(Level::WARN);
    assert!(loud.is_empty(), "{loud:?}");
}

/// Stop the manager the way another thread does in the Python tests: the flag is set and the
/// pool is closed, and nothing is waited for. `shutdown` has no await point when it does not wait,
/// so one poll runs all of it.
fn stop(manager: &NotificationManager) {
    let _ = manager.shutdown(false, Duration::ZERO).now_or_never();
}

/// The lines that say a send could not be queued because of the shutdown.
fn race_lines(logs: &Logs) -> Vec<Line> {
    logs.lines()
        .into_iter()
        .filter(|line| line.text.contains("cannot be queued after the shutdown"))
        .collect()
}

/// `test_real_shutdown_race_window_triggers_runtime_error` and
/// `test_submit_runtime_error_with_shutdown_flag_silenced`: the manager is stopped after the
/// round has checked that it is running and before it queues the first send. The round ends at
/// once with one line at debug level and no error, and no channel is called. The event is
/// neither done nor failed, as in Python. The clock is paused, so a wait for the deadline of
/// the round (six seconds) would show.
#[tokio::test(start_paused = true)]
async fn a_shutdown_before_the_first_send_is_queued_ends_the_round_quietly() {
    let manager = manager();
    let web = Script::new(NotificationType::Web, Outcome::Sent);
    let sound = Script::new(NotificationType::Sound, Outcome::Sent);
    manager.register_provider(NotificationType::Web, web.clone());
    manager.register_provider(NotificationType::Sound, sound.clone());
    let (logs, _guard) = Logs::capture_hooked("the event is processed", 1, {
        let manager = manager.clone();
        move || stop(&manager)
    });

    let origin = Instant::now();
    let id = manager
        .send_notification(request(&[NotificationType::Web, NotificationType::Sound]))
        .await;
    let took = origin.elapsed();
    tokio::time::sleep(Duration::from_millis(1)).await;

    assert!(!id.is_empty(), "the event was made before the shutdown");
    assert_eq!(took, Duration::ZERO, "the round waited for its deadline");
    let said = race_lines(&logs);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].level, Level::DEBUG);
    assert!(
        said[0].text.contains("submitted=0") && said[0].text.contains("targets=2"),
        "{said:?}"
    );
    let loud = logs.at_least(Level::WARN);
    assert!(loud.is_empty(), "{loud:?}");
    assert_eq!((web.calls(), sound.calls()), (0, 0));
    let stats = &manager.get_status()["stats"];
    assert_eq!(stats["events_total"], 1);
    assert_eq!(stats["attempts_total"], 1);
    assert_eq!(stats["events_succeeded"], 0);
    assert_eq!(stats["events_failed"], 0);
}

/// `test_submit_partial_success_then_race_no_future_leak`: the manager is stopped after the first
/// of three sends was queued. The round does not wait for the send it queued, so it ends at once
/// with one line at debug level that says one of three was queued, and nothing is above debug.
#[tokio::test(start_paused = true)]
async fn a_shutdown_between_two_sends_ends_the_round_quietly() {
    let manager = manager();
    let types = [
        NotificationType::Web,
        NotificationType::Sound,
        NotificationType::System,
    ];
    for kind in types {
        manager.register_provider(kind, Arc::new(Slow(kind)));
    }
    let (logs, _guard) = Logs::capture_hooked("a send is queued", 1, {
        let manager = manager.clone();
        move || stop(&manager)
    });

    let origin = Instant::now();
    manager.send_notification(request(&types)).await;
    let took = origin.elapsed();
    tokio::time::sleep(Duration::from_millis(1)).await;

    assert!(
        took < Duration::from_secs(5),
        "the round took {took:?}, which looks like a wait for the deadline"
    );
    assert_eq!(took, Duration::ZERO);
    let said = race_lines(&logs);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].level, Level::DEBUG);
    assert!(
        said[0].text.contains("submitted=1") && said[0].text.contains("targets=3"),
        "{said:?}"
    );
    let loud = logs.at_least(Level::WARN);
    assert!(loud.is_empty(), "{loud:?}");
}

/// Three channels are sending when the manager is stopped, and `shutdown` waits for them. The
/// round ends once the sends are done, long before its deadline of six seconds, and nothing is
/// logged as an error. The clock is paused, so the times are exact. No Python case of the file
/// does this: every send has started before the shutdown, so there is no window.
#[tokio::test(start_paused = true)]
async fn a_shutdown_in_the_middle_of_a_round_ends_it_in_time_and_quietly() {
    let (logs, _guard) = Logs::capture();
    let manager = manager();
    let types = [
        NotificationType::Web,
        NotificationType::Sound,
        NotificationType::System,
    ];
    for kind in types {
        manager.register_provider(kind, Arc::new(Slow(kind)));
    }

    let origin = Instant::now();
    let round = tokio::spawn({
        let manager = manager.clone();
        async move {
            manager.send_notification(request(&types)).await;
            origin.elapsed()
        }
    });
    tokio::time::sleep(Duration::from_millis(250)).await;
    manager.shutdown(true, Duration::ZERO).await;
    let took = round.await.expect("the round ends");

    assert!(
        took < Duration::from_secs(5),
        "the round took {took:?}, which looks like a wait for the deadline"
    );
    assert_eq!(took, Duration::from_secs(1));
    let loud = logs.at_least(Level::ERROR);
    assert!(loud.is_empty(), "{loud:?}");
}

/// `test_submit_runtime_error_without_shutdown_flag_propagates`: an error that is not a race is
/// not hidden. The channel fails with an error, the log has it at error level, and the event is
/// counted as failed.
#[tokio::test]
async fn an_error_that_is_no_shutdown_is_still_logged_as_an_error() {
    let (logs, _guard) = Logs::capture();
    let manager = manager();
    let web = Script::new(NotificationType::Web, Outcome::Raises);
    web.error_text("totally unrelated runtime error");
    manager.register_provider(NotificationType::Web, web);

    manager
        .send_notification(request(&[NotificationType::Web]))
        .await;

    let errors = logs.at_least(Level::ERROR);
    assert!(
        errors
            .iter()
            .any(|line| line.text.contains("totally unrelated runtime error")),
        "{errors:?}"
    );
    assert_eq!(manager.get_status()["stats"]["events_failed"], 1);
}
