//! `OsNotifier` builds the notification from what it gets and gives it to the call that sends
//! (round 19).
//!
//! Before this file, nothing tested what `show` does with its four values, because the only way to
//! see it was to send a real banner. `show_through` takes the call that sends, so these tests pass
//! a call that sends nothing. On macOS the call also names the sender first, once for the
//! process. That sends no banner and asks for no permission, but it does ask macOS (LaunchServices)
//! for Terminal, which every Mac has, and the answer holds for the whole process.

use std::time::Duration;

use ai_intervention_agent::notify::providers::system::OsNotifier;
use notify_rust::{Notification, Timeout};

/// What `OsNotifier` gives to the call that sends, for one set of values.
fn given(title: &str, message: &str, app_name: &str, timeout: Duration) -> Notification {
    let mut got = None;
    let result = OsNotifier.show_through(title, message, app_name, timeout, |notification| {
        got = Some(notification);
        Ok(())
    });
    assert_eq!(result, Ok(()));
    got.expect("the call that sends ran")
}

#[test]
fn the_values_reach_the_notification() {
    let notification = given(
        "the title",
        "the body",
        "the app",
        Duration::from_millis(2500),
    );
    assert_eq!(notification.summary, "the title");
    assert_eq!(notification.body, "the body");
    assert_eq!(notification.appname, "the app");
    assert_eq!(notification.timeout, Timeout::Milliseconds(2500));
}

#[test]
fn a_timeout_that_does_not_fit_in_32_bits_is_capped() {
    // 60 days are 5,184,000,000 ms, which is more than `u32::MAX` (4,294,967,295).
    let notification = given("t", "b", "a", Duration::from_secs(60 * 24 * 60 * 60));
    assert_eq!(notification.timeout, Timeout::Milliseconds(u32::MAX));
}

#[test]
fn the_error_of_the_call_that_sends_is_the_error_of_show() {
    let result = OsNotifier.show_through("t", "b", "a", Duration::from_secs(1), |_| {
        Err("the service said no".to_string())
    });
    assert_eq!(result, Err("the service said no".to_string()));
}
