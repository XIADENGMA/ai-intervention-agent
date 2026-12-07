//! A send names the sender before it hands the banner on (round 19). macOS only.
//!
//! The tests of round 18 check the name and that this system takes it. They do not call `show`, so
//! a change that dropped the call from `show` kept them green, and the next banner went out as
//! Finder again, which macOS turns down without a sign. This test goes through `show_through`
//! with a call that sends nothing, and looks at the order: the sender is named when the call that
//! sends starts.
//!
//! This file holds one test, because the answer of `name_the_macos_sender` lives as long as the
//! process, and the test starts from a process that has not named anything.
#![cfg(target_os = "macos")]

use std::time::Duration;

use ai_intervention_agent::notify::providers::system::{OsNotifier, macos_sender_was_tried};

#[test]
fn a_send_names_the_sender_before_the_banner_leaves() {
    assert!(
        !macos_sender_was_tried(),
        "this process has not named a sender yet"
    );
    let mut seen_by_the_call_that_sends = None;
    let result = OsNotifier.show_through("title", "body", "app", Duration::from_secs(1), |_| {
        seen_by_the_call_that_sends = Some(macos_sender_was_tried());
        Ok(())
    });
    assert_eq!(result, Ok(()));
    assert_eq!(
        seen_by_the_call_that_sends,
        Some(true),
        "the call that sends must find the sender named"
    );
    assert!(macos_sender_was_tried());
}
