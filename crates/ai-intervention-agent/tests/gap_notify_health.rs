//! Mirrors of `tests/test_notification_health_streak_r145.py`: the health report gives each
//! channel a `success_streak` and a `failure_streak`, and the manager keeps them.
//!
//! The Python file has 25 cases:
//!
//! - `TestStreakKeysShape`, `TestStreakBackwardCompat`, `TestStreakMutualExclusion`,
//!   `TestStreakPiiSafety`, `TestStreakHttpIntegration` and
//!   `TestStreakSnapshotRobustnessAcrossPtypes` (12 cases) run on `notification_summary`, the
//!   function that builds the summary, and on `GET /api/system/health`.
//! - `TestStreakInRealNotificationManagerSendPath` (5 cases) runs on the real manager with
//!   scripted channels. A Python channel that raises is a channel that returns an error here.
//! - `TestStreakIntegrationViaNotificationManager` (7 cases) writes the stats by hand with its
//!   own helpers `_bump_success` and `_bump_failure`, so it tests the helpers and not the
//!   manager. Each case states a rule about the streaks, and the tests below check that rule on
//!   sends through the real manager.
//! - `TestStreakSwaggerDoc` (1 case) reads the Python source for the words `success_streak`
//!   and `failure_streak`. Decision `swagger-live-open` leaves no such text in Rust.

mod gap_notify_support;

use std::sync::Arc;

use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::models::NotificationType;
use ai_intervention_agent::web::system_health::{ProviderHealth, notification_summary};
use gap_notify_support::{Outcome, Rig, Script, quiet_manager, send_on, stats_of};
use serde_json::{Map, Value, json};

const NOW: f64 = 1_700_000_000.0;

type Snapshot = Vec<(&'static str, Option<ProviderHealth>)>;

/// `_build_provider_stats`: the record of a channel as `get_status` shows it, with no streak keys.
fn record(attempts: i64, success: i64, failure: i64) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("attempts".to_owned(), json!(attempts));
    out.insert("success".to_owned(), json!(success));
    out.insert("failure".to_owned(), json!(failure));
    for key in [
        "success_rate",
        "avg_latency_ms",
        "last_success_at",
        "last_failure_at",
        "last_error",
    ] {
        out.insert(key.to_owned(), Value::Null);
    }
    out
}

/// A record with both streak keys.
fn with_streaks(mut record: Map<String, Value>, success: i64, failure: i64) -> Value {
    record.insert("success_streak".to_owned(), json!(success));
    record.insert("failure_streak".to_owned(), json!(failure));
    Value::Object(record)
}

/// `_safe_per_provider_snapshot` on the records of some channels.
fn snapshot(providers: Value) -> Snapshot {
    let status = json!({
        "enabled": true,
        "providers": ["bark", "web"],
        "queue_size": 0,
        "stats": {"providers": providers},
    });
    notification_summary(&status, NOW)
        .expect("a summary")
        .per_provider
}

fn health<'a>(snapshot: &'a Snapshot, name: &str) -> &'a ProviderHealth {
    snapshot
        .iter()
        .find(|(known, _)| *known == name)
        .and_then(|(_, health)| health.as_ref())
        .unwrap_or_else(|| panic!("{name} has a record"))
}

fn streaks(snapshot: &Snapshot, name: &str) -> (i64, i64) {
    let health = health(snapshot, name);
    (health.success_streak, health.failure_streak)
}

/// A rig whose manager has scripted channels and does not retry.
fn rig_with(channels: &[(NotificationType, Outcome)]) -> Rig {
    let rig = Rig::in_memory();
    rig.start_manager(&json!({"retry_count": 0}));
    for (kind, outcome) in channels {
        rig.state
            .notifier
            .register_provider(*kind, Script::new(*kind, *outcome));
    }
    rig
}

async fn bark_of(rig: &Rig) -> Value {
    let answer = rig.get("/api/system/health").await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    answer.json()["checks"]["notification"]["per_provider"]["bark"].clone()
}

// TestStreakKeysShape

/// `test_streak_keys_in_provider_dict` and `test_streak_values_are_int`, on what a monitor
/// reads: the JSON of `GET /api/system/health` after three sends that went out.
#[tokio::test]
async fn the_health_route_gives_a_channel_two_streaks_that_are_whole_numbers() {
    let rig = rig_with(&[(NotificationType::Bark, Outcome::Sent)]);
    for _ in 0..3 {
        send_on(&rig.state.notifier, NotificationType::Bark).await;
    }
    let bark = bark_of(&rig).await;
    assert!(bark.get("success_streak").is_some(), "{bark}");
    assert!(bark.get("failure_streak").is_some(), "{bark}");
    assert_eq!(bark["success_streak"], json!(3));
    assert_eq!(bark["failure_streak"], json!(0));
    assert!(bark["success_streak"].is_i64() && bark["failure_streak"].is_i64());
}

/// `test_streak_values_non_negative`.
#[test]
fn a_streak_is_not_negative() {
    let snap = snapshot(json!({"web": with_streaks(record(5, 2, 3), 0, 2)}));
    let (success, failure) = streaks(&snap, "web");
    assert_eq!((success, failure), (0, 2));
    assert!(success >= 0 && failure >= 0);
}

// TestStreakBackwardCompat

/// `test_missing_streak_fields_default_to_zero`.
#[test]
fn a_record_without_streak_keys_has_streaks_of_zero() {
    let snap = snapshot(json!({"bark": Value::Object(record(10, 8, 2))}));
    assert_eq!(streaks(&snap, "bark"), (0, 0));
}

/// `test_streak_field_none_treated_as_zero`.
#[test]
fn a_streak_that_is_null_counts_as_zero() {
    let mut stats = record(1, 1, 0);
    stats.insert("success_streak".to_owned(), Value::Null);
    stats.insert("failure_streak".to_owned(), Value::Null);
    let snap = snapshot(json!({"bark": Value::Object(stats)}));
    assert_eq!(streaks(&snap, "bark"), (0, 0));
}

/// `test_streak_invalid_type_does_not_raise`: text that is no number and an empty list.
#[test]
fn a_streak_of_the_wrong_type_counts_as_zero_and_does_not_fail() {
    let mut stats = record(1, 1, 0);
    stats.insert("success_streak".to_owned(), json!("not-a-number"));
    stats.insert("failure_streak".to_owned(), json!([]));
    let snap = snapshot(json!({"bark": Value::Object(stats)}));
    assert_eq!(streaks(&snap, "bark"), (0, 0));
}

// TestStreakMutualExclusion

/// `test_typical_only_success_streak`.
#[test]
fn five_sends_in_a_row_leave_a_success_streak_only() {
    let snap = snapshot(json!({"bark": with_streaks(record(5, 5, 0), 5, 0)}));
    assert_eq!(streaks(&snap, "bark"), (5, 0));
}

/// `test_typical_only_failure_streak`.
#[test]
fn three_failures_in_a_row_leave_a_failure_streak_only() {
    let snap = snapshot(json!({"bark": with_streaks(record(3, 0, 3), 0, 3)}));
    assert_eq!(streaks(&snap, "bark"), (0, 3));
}

/// `test_initial_state_both_zero`.
#[test]
fn a_channel_that_has_not_sent_has_both_streaks_at_zero() {
    let snap = snapshot(json!({"bark": with_streaks(record(0, 0, 0), 0, 0)}));
    assert_eq!(streaks(&snap, "bark"), (0, 0));
}

// TestStreakIntegrationViaNotificationManager: the rules, on sends through the real manager.

/// A manager with a scripted Bark channel.
fn bark_lab() -> (NotificationManager, Arc<Script>) {
    let manager = quiet_manager();
    let bark = Script::new(NotificationType::Bark, Outcome::Sent);
    manager.register_provider(NotificationType::Bark, bark.clone());
    (manager, bark)
}

async fn run(manager: &NotificationManager, script: &Script, outcome: Outcome, times: usize) {
    script.set(outcome);
    for _ in 0..times {
        send_on(manager, NotificationType::Bark).await;
    }
}

fn streaks_of(manager: &NotificationManager, name: &str) -> (i64, i64) {
    let stats = stats_of(manager, name);
    (
        stats["success_streak"].as_i64().expect("a success streak"),
        stats["failure_streak"].as_i64().expect("a failure streak"),
    )
}

/// `test_consecutive_successes_accumulate`.
#[tokio::test]
async fn consecutive_successes_accumulate() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Sent, 5).await;
    assert_eq!(streaks_of(&manager, "bark"), (5, 0));
}

/// `test_consecutive_failures_accumulate`.
#[tokio::test]
async fn consecutive_failures_accumulate() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Refused, 4).await;
    assert_eq!(streaks_of(&manager, "bark"), (0, 4));
}

/// `test_failure_resets_success_streak`.
#[tokio::test]
async fn a_failure_resets_the_success_streak() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Sent, 3).await;
    run(&manager, &bark, Outcome::Refused, 1).await;
    assert_eq!(streaks_of(&manager, "bark"), (0, 1));
}

/// `test_success_resets_failure_streak`.
#[tokio::test]
async fn a_success_resets_the_failure_streak() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Refused, 2).await;
    run(&manager, &bark, Outcome::Sent, 1).await;
    assert_eq!(streaks_of(&manager, "bark"), (1, 0));
}

/// `test_alternating_pattern`: success, failure, success.
#[tokio::test]
async fn an_alternating_pattern_leaves_the_streak_of_the_last_send() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Sent, 1).await;
    run(&manager, &bark, Outcome::Refused, 1).await;
    run(&manager, &bark, Outcome::Sent, 1).await;
    assert_eq!(streaks_of(&manager, "bark"), (1, 0));
}

/// `test_long_success_then_one_failure_then_recovery`: ten sends, one failure that shows at
/// once as a failure streak of 1, and two sends that recover.
#[tokio::test]
async fn one_failure_after_a_long_run_shows_at_once_and_a_recovery_clears_it() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Sent, 10).await;
    run(&manager, &bark, Outcome::Refused, 1).await;
    assert_eq!(streaks_of(&manager, "bark").1, 1);
    run(&manager, &bark, Outcome::Sent, 2).await;
    assert_eq!(streaks_of(&manager, "bark"), (2, 0));
}

/// `test_streak_per_provider_independent`: Bark fails three times and the web channel succeeds
/// twice.
#[tokio::test]
async fn the_streaks_of_two_channels_do_not_touch_each_other() {
    let manager = quiet_manager();
    let bark = Script::new(NotificationType::Bark, Outcome::Refused);
    let web = Script::new(NotificationType::Web, Outcome::Sent);
    manager.register_provider(NotificationType::Bark, bark);
    manager.register_provider(NotificationType::Web, web);
    for _ in 0..3 {
        send_on(&manager, NotificationType::Bark).await;
    }
    for _ in 0..2 {
        send_on(&manager, NotificationType::Web).await;
    }
    assert_eq!(streaks_of(&manager, "bark"), (0, 3));
    assert_eq!(streaks_of(&manager, "web"), (2, 0));
}

// TestStreakInRealNotificationManagerSendPath

/// `test_real_send_path_success_increments_streak`: the streak is 1 after the first send and 2
/// after the second, and the failure streak stays 0.
#[tokio::test]
async fn a_send_that_goes_out_raises_the_success_streak() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Sent, 1).await;
    assert_eq!(streaks_of(&manager, "bark"), (1, 0));
    run(&manager, &bark, Outcome::Sent, 1).await;
    assert_eq!(streaks_of(&manager, "bark"), (2, 0));
}

/// `test_real_send_path_failure_increments_streak`: three refused sends.
#[tokio::test]
async fn a_send_that_is_refused_raises_the_failure_streak() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Refused, 3).await;
    assert_eq!(streaks_of(&manager, "bark"), (0, 3));
}

/// `test_real_send_path_provider_not_registered_counts_as_failure`: no channel is registered,
/// and the record says why.
#[tokio::test]
async fn a_channel_that_is_not_registered_counts_as_a_failure() {
    let manager = quiet_manager();
    send_on(&manager, NotificationType::Bark).await;
    assert_eq!(streaks_of(&manager, "bark"), (0, 1));
    assert_eq!(
        stats_of(&manager, "bark")["last_error"],
        json!("provider_not_registered")
    );
    send_on(&manager, NotificationType::Bark).await;
    assert_eq!(streaks_of(&manager, "bark"), (0, 2));
}

/// `test_real_send_path_exception_counts_as_failure`: the channel fails with an error.
#[tokio::test]
async fn a_channel_that_fails_with_an_error_counts_as_a_failure() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Raises, 1).await;
    assert_eq!(streaks_of(&manager, "bark"), (0, 1));
}

/// `test_real_send_path_success_then_failure_resets_streak`: five sends that go out and one that
/// is refused.
#[tokio::test]
async fn a_refusal_after_five_sends_resets_the_success_streak() {
    let (manager, bark) = bark_lab();
    run(&manager, &bark, Outcome::Sent, 5).await;
    run(&manager, &bark, Outcome::Refused, 1).await;
    assert_eq!(streaks_of(&manager, "bark"), (0, 1));
}

// TestStreakPiiSafety

const SECRET: &str = "device_key=xxx token=secret URL=https://api.day.app/yyy/push";

/// `test_streak_is_pure_int_no_strings`: the streaks are whole numbers whatever the last error
/// says, and the health of a channel keeps no text of the error.
#[test]
fn a_streak_is_a_number_and_the_error_text_is_not_kept() {
    let mut stats = record(3, 0, 3);
    stats.insert("last_error".to_owned(), json!(SECRET));
    let snap = snapshot(json!({"bark": with_streaks(stats, 0, 3)}));
    let bark = health(&snap, "bark");
    assert_eq!((bark.success_streak, bark.failure_streak), (0, 3));
    assert!(bark.last_error_present);
    let shown = format!("{bark:?}");
    assert!(!shown.contains("device_key=xxx"), "{shown}");
    assert!(!shown.contains("api.day.app"), "{shown}");
}

/// The same promise on the route: a channel fails with text that holds a key and an address, and
/// the report carries a class of error and no word of the text.
#[tokio::test]
async fn the_health_route_never_shows_the_text_of_an_error() {
    let rig = rig_with(&[]);
    let bark = Script::new(NotificationType::Bark, Outcome::Raises);
    bark.error_text(SECRET);
    rig.state
        .notifier
        .register_provider(NotificationType::Bark, bark);
    send_on(&rig.state.notifier, NotificationType::Bark).await;
    let status = rig.state.notifier.get_status();
    let kept = status["stats"]["providers"]["bark"]["last_error"]
        .as_str()
        .unwrap_or_default();
    assert!(
        kept.contains("device_key=xxx"),
        "the manager keeps the text: {kept}"
    );
    let answer = rig.get("/api/system/health").await;
    let report = answer.json();
    let bark = &report["checks"]["notification"]["per_provider"]["bark"];
    assert_eq!(bark["last_error_present"], json!(true), "{bark}");
    assert_eq!(bark["failure_streak"], json!(1), "{bark}");
    assert!(!answer.text.contains("device_key=xxx"), "{}", answer.text);
    assert!(!answer.text.contains("api.day.app"), "{}", answer.text);
}

// TestStreakHttpIntegration

/// `test_health_endpoint_includes_streak_fields`: the summary of a status with two channels, one
/// that sent three times and one that failed three times.
#[test]
fn the_summary_carries_the_streaks_of_each_channel() {
    let mut web = record(3, 0, 3);
    web.insert("success_rate".to_owned(), json!(0.0));
    web.insert("last_failure_at".to_owned(), json!(NOW));
    web.insert("last_error".to_owned(), json!("boom"));
    let mut bark = record(3, 3, 0);
    bark.insert("success_rate".to_owned(), json!(1.0));
    bark.insert("avg_latency_ms".to_owned(), json!(120.0));
    bark.insert("last_success_at".to_owned(), json!(NOW));
    let status = json!({
        "enabled": true,
        "providers": ["bark", "web"],
        "queue_size": 0,
        "stats": {
            "delivery_success_rate": 0.667,
            "events_finalized": 3,
            "events_in_flight": 0,
            "events_failed": 1,
            "providers": {
                "bark": with_streaks(bark, 3, 0),
                "web": with_streaks(web, 0, 3),
            },
        },
    });
    let summary = notification_summary(&status, NOW).expect("a summary");
    assert_eq!(summary.per_provider.len(), 4);
    assert_eq!(streaks(&summary.per_provider, "bark"), (3, 0));
    assert_eq!(streaks(&summary.per_provider, "web"), (0, 3));
}

// TestStreakSnapshotRobustnessAcrossPtypes

/// `test_mix_of_active_and_inactive_providers`: Bark with five sends, the web channel with two
/// failures, the sound channel that has no record, and the desktop channel that just started.
#[test]
fn four_channels_in_any_state_give_four_fixed_keys() {
    let snap = snapshot(json!({
        "bark": with_streaks(record(5, 5, 0), 5, 0),
        "web": with_streaks(record(2, 0, 2), 0, 2),
        "system": with_streaks(record(0, 0, 0), 0, 0),
    }));
    let names: Vec<&str> = snap.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["bark", "web", "sound", "system"]);
    assert_eq!(streaks(&snap, "bark"), (5, 0));
    assert_eq!(streaks(&snap, "web"), (0, 2));
    assert_eq!(streaks(&snap, "system"), (0, 0));
    assert!(
        snap.iter()
            .find(|(name, _)| *name == "sound")
            .is_some_and(|(_, health)| health.is_none()),
        "the sound channel has no record"
    );
}
