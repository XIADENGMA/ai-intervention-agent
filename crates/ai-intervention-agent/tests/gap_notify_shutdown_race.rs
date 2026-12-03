//! Twins of `tests/test_notification_shutdown_race_r114.py` (6 cases): a shutdown that comes
//! while an event is being sent must end quietly. It must not log an error, it must not wait for
//! a deadline that no send can still meet, and an error that has nothing to do with the shutdown
//! must still be logged as an error.
//!
//! The Python window is a `RuntimeError` of `ThreadPoolExecutor.submit` after the executor was
//! shut down. A Rust manager has no executor and no submit that can fail, so that window does not
//! exist. The tests below run the outcomes that the Python file protects, on the real manager:
//!
//! - `test_normal_path_no_log_when_no_race`: `the_normal_path_calls_the_channel_once_and_stays_quiet`.
//! - `test_real_shutdown_race_window_triggers_runtime_error` (shutdown before the first send of
//!   the round): `a_send_after_shutdown_is_dropped_quietly`.
//! - `test_submit_partial_success_then_race_no_future_leak` (shutdown after the first send was
//!   submitted, and the round must not wait for a deadline): `a_shutdown_in_the_middle_of_a_round_ends_it_in_time_and_quietly`.
//! - `test_submit_runtime_error_without_shutdown_flag_propagates` (an error that is no race is
//!   logged at error level): `an_error_that_is_no_shutdown_is_still_logged_as_an_error`.
//!
//! Two cases have no twin. `test_submit_runtime_error_with_shutdown_flag_silenced` replaces the
//! executor with a mock that raises and the flag with an object that flips on its second read.
//! `TestDocumentationContract` reads the Python source for the log text and for the words
//! `except RuntimeError`.

mod gap_notify_support;

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::manager::{NotificationManager, NotificationRequest};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::notify::settings::SettingsHandle;
use futures_util::future::BoxFuture;
use gap_notify_support::{Logs, Outcome, Script};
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

/// `test_real_shutdown_race_window_triggers_runtime_error`: the manager is stopped before the
/// event reaches it. Nothing is sent, nothing is counted, the caller gets an empty id, and the
/// only line is at debug level.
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

/// `test_submit_partial_success_then_race_no_future_leak`: three channels are sending when the
/// manager is stopped. The round ends once the sends are done, long before its deadline of six
/// seconds, and nothing is logged as an error. The clock is paused, so the times are exact.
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
