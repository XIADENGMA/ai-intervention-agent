//! The typing extension: when the page asks for 60 more seconds for a task that somebody is typing
//! in, and when it stops asking and holding.
//!
//! The Python test of r883 pins these rules on the script of the page and on the script of the
//! editor panel. The expected values here are the ones of that test. The page of the port keeps the
//! rules in `Countdowns`, so every case drives it with the same clock and the same keystrokes.
//!
//! Locks `tests/test_typing_extension_keeps_the_task_alive_r883.py`: `TestWebPage` and the cases of
//! `TestNumbersAgree` that name a number. The cases of `TestNumbersAgree` that compare the page
//! with the editor panel have no counterpart, because the port has one page. `TestVscodePanel` runs
//! the script of the editor extension, which stays JavaScript, so the cases of that class are not
//! locked here. The model and the route are replayed by `vectors_tasks_gap_queue` and
//! `tasks_gap_routes` in the other crate.

use aiia_types::{ExtendReason, ExtendRequest, ExtendResult, Task, TaskStatus};
use aiia_ui_core::board::Effect;
use aiia_ui_core::countdown::{
    Countdowns, Facts, TYPING_EXTEND_MIN_GAP_MS, TYPING_EXTEND_SECONDS, TYPING_HOLD_IDLE_MS,
};
use serde_json::json;

/// A wall clock reading that is far from zero, as the script of the test has.
const NOW_MS: i64 = 1_700_000_000_000;

fn task_of(id: &str, timeout: i64) -> Task {
    Task {
        task_id: id.to_owned(),
        status: TaskStatus::Active,
        auto_resubmit_timeout: Some(timeout),
        ..Task::default()
    }
}

/// One tick of the shared timer with `active` on screen.
fn tick_on(
    countdowns: &mut Countdowns,
    now_ms: i64,
    active: Option<&str>,
    tasks: &[Task],
) -> Vec<Effect> {
    let mut effects = Vec::new();
    let facts = Facts {
        now_ms,
        hidden: false,
        active,
        tasks,
    };
    countdowns.tick_all(&facts, &mut effects);
    effects
}

/// One tick of the shared timer with `t1` on screen.
fn tick(countdowns: &mut Countdowns, now_ms: i64, tasks: &[Task]) -> Vec<Effect> {
    tick_on(countdowns, now_ms, Some("t1"), tasks)
}

fn asks(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Extend { .. }))
        .count()
}

fn submits(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::AutoSubmit { task_id } => Some(task_id.as_str()),
            _ => None,
        })
        .collect()
}

/// A countdown of `t1` that has `left` seconds on the server's clock at `NOW_MS`.
fn countdown_with(left: f64) -> Countdowns {
    let mut countdowns = Countdowns::new();
    let mut effects = Vec::new();
    countdowns.start("t1", left, Some(240.0), &mut effects);
    if !left.is_nan() {
        countdowns.set_deadline("t1", NOW_MS as f64 / 1000.0 + left);
    }
    countdowns
}

fn refusal(code: &str) -> ExtendResult {
    ExtendResult {
        success: false,
        code: Some(code.to_owned()),
        ..ExtendResult::default()
    }
}

/// Locks `TestWebPage::test_it_sends_the_typing_reason_and_ignores_the_manual_quota` and
/// `TestNumbersAgree::test_both_front_ends_send_the_same_typing_extension`. The task has used 3 of
/// its 3 manual extensions, and the page asks all the same.
#[test]
fn the_page_asks_with_the_typing_reason_and_sixty_seconds() {
    let body = ExtendRequest {
        seconds: TYPING_EXTEND_SECONDS,
        reason: ExtendReason::Typing,
    };
    assert_eq!(
        serde_json::to_value(&body).expect("a request writes JSON"),
        json!({"seconds": 60, "reason": "typing"})
    );

    let mut quota_gone = task_of("t1", 240);
    quota_gone.extends_used = Some(3);
    quota_gone.extends_max = Some(3);
    let mut countdowns = countdown_with(10.0);
    countdowns.typed(NOW_MS, Some("t1"));
    let effects = tick(&mut countdowns, NOW_MS, &[quota_gone]);
    assert!(matches!(
        effects.iter().find(|effect| matches!(effect, Effect::Extend { .. })),
        Some(Effect::Extend { task_id }) if task_id == "t1"
    ));
}

/// Locks `TestWebPage::test_it_also_asks_while_holding_at_zero_but_not_above_the_window` and
/// `TestNumbersAgree::test_the_trigger_window_is_the_same_in_both`.
#[test]
fn it_asks_only_in_the_last_fifteen_seconds_and_at_zero() {
    let cases = [(0.0, 1), (16.0, 0), (f64::NAN, 0), (15.0, 1), (1000.0, 0)];
    for (left, want) in cases {
        let mut countdowns = countdown_with(left);
        countdowns.typed(NOW_MS, Some("t1"));
        let effects = tick(&mut countdowns, NOW_MS, &[task_of("t1", 240)]);
        assert_eq!(asks(&effects), want, "with {left} seconds left");
    }
}

/// Locks `TestWebPage::test_two_attempts_are_at_least_the_minimum_gap_apart`. The Python test
/// calls the function with a fixed ten seconds. Here the first request fails, so the countdown
/// does not move and the three ticks see twelve, seven and about six seconds left.
#[test]
fn two_asks_are_at_least_the_minimum_gap_apart() {
    let mut countdowns = countdown_with(12.0);
    let tasks = [task_of("t1", 240)];
    countdowns.typed(NOW_MS, Some("t1"));
    assert_eq!(asks(&tick(&mut countdowns, NOW_MS, &tasks)), 1);
    // The first request failed, which does not move the next time that is allowed.
    countdowns.extend_done(NOW_MS + 100, "t1", false, None, &mut [task_of("t1", 240)]);

    let too_soon = NOW_MS + TYPING_EXTEND_MIN_GAP_MS as i64 - 1000;
    countdowns.typed(too_soon, Some("t1"));
    assert_eq!(asks(&tick(&mut countdowns, too_soon, &tasks)), 0);

    let later = too_soon + 1100;
    countdowns.typed(later, Some("t1"));
    assert_eq!(asks(&tick(&mut countdowns, later, &tasks)), 1);
}

/// Locks `TestWebPage::test_the_server_refusing_for_good_stops_the_asking_and_the_holding`.
#[test]
fn a_refusal_for_good_stops_the_asking_and_the_holding() {
    let mut countdowns = countdown_with(0.0);
    let mut tasks = [task_of("t1", 240)];
    countdowns.typed(NOW_MS, Some("t1"));

    // The page asks and holds the task while the answer is out.
    let first = tick(&mut countdowns, NOW_MS, &tasks);
    assert_eq!((asks(&first), submits(&first)), (1, vec![]));
    assert!(countdowns.is_running("t1"), "the countdown is held");

    countdowns.extend_done(
        NOW_MS + 100,
        "t1",
        false,
        Some(&refusal("extends_limit_reached")),
        &mut tasks,
    );
    assert_eq!(
        countdowns.state().extend_blocked.get("t1"),
        Some(&true),
        "the task is marked as refused"
    );

    // What was typed goes out at the next tick, and nothing is asked again.
    countdowns.typed(NOW_MS + 1000, Some("t1"));
    let second = tick(&mut countdowns, NOW_MS + 1000, &tasks);
    assert_eq!((asks(&second), submits(&second)), (0, vec!["t1"]));
    assert!(!countdowns.is_running("t1"), "the countdown is gone");
}

/// Locks `TestWebPage::test_a_failure_that_is_not_a_refusal_keeps_holding`.
#[test]
fn a_failure_that_is_no_refusal_keeps_holding() {
    let mut countdowns = countdown_with(0.0);
    let mut tasks = [task_of("t1", 240)];
    countdowns.typed(NOW_MS, Some("t1"));
    let mut asked = 0;
    let mut submitted = Vec::new();

    for step in 0..4_i64 {
        let now = NOW_MS + step * 1000;
        let effects = tick(&mut countdowns, now, &tasks);
        asked += asks(&effects);
        submitted.extend(submits(&effects).into_iter().map(str::to_owned));
        assert!(countdowns.is_running("t1"), "held at step {step}");
        if asks(&effects) == 1 {
            countdowns.extend_done(now + 50, "t1", false, Some(&refusal("boom")), &mut tasks);
        }
        countdowns.typed(now + 1000, Some("t1"));
    }

    assert_eq!(submitted, Vec::<String>::new());
    assert!(countdowns.state().extend_blocked.is_empty());
    assert_eq!(asked, 1);
}

/// Locks `TestWebPage::test_it_still_submits_when_the_user_has_stopped_typing`.
#[test]
fn it_still_submits_when_the_user_has_stopped_typing() {
    let mut countdowns = countdown_with(0.0);
    countdowns.typed(NOW_MS - TYPING_HOLD_IDLE_MS as i64 - 1, Some("t1"));
    let effects = tick(&mut countdowns, NOW_MS, &[task_of("t1", 240)]);
    assert_eq!((asks(&effects), submits(&effects)), (0, vec!["t1"]));
}

/// Locks `TestWebPage::test_it_does_not_ask_when_the_user_is_not_typing_or_the_task_is_not_on_screen`.
/// The third countdown is the same as the second with the task on screen, so the second is not quiet
/// for another reason.
#[test]
fn it_does_not_ask_when_nobody_types_or_the_task_is_not_on_screen() {
    let tasks = [task_of("t1", 240)];

    let mut idle = countdown_with(5.0);
    idle.typed(NOW_MS - TYPING_HOLD_IDLE_MS as i64 - 1, Some("t1"));
    assert_eq!(
        asks(&tick(&mut idle, NOW_MS, &tasks)),
        0,
        "the last key is old"
    );

    // A key pressed while no task was on screen belongs to no task, so only the screen stops it.
    let mut off_screen = countdown_with(5.0);
    off_screen.typed(NOW_MS, None);
    let effects = tick_on(&mut off_screen, NOW_MS, Some("other"), &tasks);
    assert_eq!(asks(&effects), 0, "the task is not on screen");

    let mut on_screen = countdown_with(5.0);
    on_screen.typed(NOW_MS, None);
    assert_eq!(asks(&tick(&mut on_screen, NOW_MS, &tasks)), 1);
}

/// Locks `TestWebPage::test_a_failing_request_is_not_retried_on_every_tick`.
#[test]
fn a_failing_request_is_not_retried_on_every_tick() {
    let mut countdowns = countdown_with(10.0);
    let mut tasks = [task_of("t1", 240)];
    let mut asked = 0;
    for step in 0..5_i64 {
        let now = NOW_MS + step * 1000;
        countdowns.typed(now, Some("t1"));
        let effects = tick(&mut countdowns, now, &tasks);
        if asks(&effects) == 1 {
            asked += 1;
            countdowns.extend_done(now + 50, "t1", false, Some(&refusal("boom")), &mut tasks);
        }
    }
    assert_eq!(asked, 1);
}

/// Locks `TestNumbersAgree::test_typing_counts_as_recent_for_the_same_time_in_both`: a key counts
/// for ten seconds, and the tenth second is out, as `Date.now() - lastFeedbackTypingAtMs <
/// TYPING_HOLD_IDLE_MS` has it.
#[test]
fn a_key_counts_as_recent_for_ten_seconds() {
    assert_eq!(TYPING_HOLD_IDLE_MS, 10_000.0);
    let mut countdowns = Countdowns::new();
    countdowns.typed(NOW_MS - 9_999, Some("t1"));
    assert!(countdowns.is_typing(NOW_MS, Some("t1")));
    countdowns.typed(NOW_MS - 10_000, Some("t1"));
    assert!(!countdowns.is_typing(NOW_MS, Some("t1")));
}

/// Locks `TestNumbersAgree::test_the_minimum_gap_is_the_same_and_fits_the_route_limit`. The route
/// says ten requests in a minute.
#[test]
fn the_gap_between_asks_fits_the_limit_of_the_route() {
    assert_eq!(TYPING_EXTEND_MIN_GAP_MS, 6000.0);
    const { assert!(60_000.0 / TYPING_EXTEND_MIN_GAP_MS <= 10.0) };
}
