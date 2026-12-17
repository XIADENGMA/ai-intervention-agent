//! The health tests r121, r132, r142, r143 and r53f at the level of the crate.
//!
//! Most of those Python tests read the source of the view, or call a helper with a mock. Here the
//! whole app answers, on a notifier whose channels are fakes that a test owns. The fixed values
//! of the helper tests are in `vectors_gap_system_health.rs`. Each test below names the Python
//! tests that it locks.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::sync::Arc;

use ai_intervention_agent::notify::manager::{NotificationManager, NotificationRequest};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::tasks::NewTask;
use ai_intervention_agent::web::system_common::uptime_seconds;
use ai_intervention_agent::web::system_health::notification_summary;
use futures_util::future::BoxFuture;
use gap_system_support::turn;
use rig::{Rig, START, Setup};
use serde_json::{Value, json};

const HEALTH: &str = "/api/system/health";

/// The six words that `last_error_class` may take, and `null`.
const CLASSES: [&str; 6] = [
    "client_error",
    "server_error",
    "timeout",
    "network_error",
    "not_registered",
    "unknown",
];

/// A channel whose answer a test chooses: it delivers, or it fails with an error.
struct Fake {
    kind: NotificationType,
    error: Option<ProviderError>,
}

impl NotificationProvider for Fake {
    fn notification_type(&self) -> NotificationType {
        self.kind
    }

    fn send<'a>(
        &'a self,
        _event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        let answer = match &self.error {
            Some(error) => Err(error.clone()),
            None => Ok(Delivery::sent()),
        };
        Box::pin(std::future::ready(answer))
    }
}

fn error(type_name: &str, message: &str) -> ProviderError {
    ProviderError {
        type_name: type_name.to_owned(),
        message: message.to_owned(),
    }
}

/// Register `provider` as the channel `kind` and send one notification through it. A failed
/// event is not tried again, because the retries wait on timers.
async fn send_through(rig: &Rig, kind: NotificationType, failure: Option<ProviderError>) {
    let notifier: &NotificationManager = &rig.state.notifier;
    notifier.update_config(|config| config.retry_count = 0);
    notifier.register_provider(
        kind,
        Arc::new(Fake {
            kind,
            error: failure,
        }),
    );
    let mut request = NotificationRequest::new("title", "message");
    request.types = Some(vec![kind]);
    notifier.send_notification(request).await;
}

fn sorted_keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

async fn report(rig: &Rig) -> Value {
    let reply = rig.local("GET", HEALTH, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

/// r121 `test_aggregates_notification_check`, `test_version_field_present`,
/// `test_uptime_seconds_field_present`, `test_config_file_path_field_present`,
/// `test_payload_dict_contains_version_key`, `test_payload_dict_contains_uptime_seconds_key`,
/// `test_payload_dict_contains_config_file_path_key`, `test_returns_string_when_healthy` (version);
/// r53f `test_aggregates_sse_bus_check`, `test_aggregates_task_queue_check`,
/// `test_aggregates_recent_errors_check`, `test_payload_includes_ts_unix`;
/// r132 `test_handler_emits_build_top_level_field`,
/// `test_returns_dict_with_three_fields_when_healthy`, `test_existing_top_level_fields_still_present`.
#[tokio::test]
async fn the_answer_holds_the_status_the_clock_the_four_checks_and_the_host_facts() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let body = report(&rig).await;
    assert_eq!(
        sorted_keys(&body),
        [
            "build",
            "checks",
            "config_file_path",
            "status",
            "ts_unix",
            "uptime_seconds",
            "version",
            "web_ui_env_overrides"
        ]
    );
    assert_eq!(body["status"], "healthy");
    assert_eq!(body["ts_unix"], START as i64);
    assert_eq!(
        sorted_keys(&body["checks"]),
        ["notification", "recent_errors", "sse_bus", "task_queue"]
    );
    for name in ["notification", "recent_errors", "sse_bus", "task_queue"] {
        assert_eq!(body["checks"][name]["ok"], true, "{name}");
    }
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    assert!(body["uptime_seconds"].is_number());
    assert!(body["config_file_path"].is_string());
    // The Python test asks for the three names and for text in each.
    let build = &body["build"];
    assert_eq!(
        sorted_keys(build),
        ["git_branch", "git_commit", "git_dirty"]
    );
    for key in ["git_branch", "git_commit", "git_dirty"] {
        assert!(build[key].is_string(), "build.{key} is text");
    }
}

/// r121 `test_returns_string_or_none` (config path): a handle with no file has no path to show,
/// and the answer is still a 200.
#[tokio::test]
async fn a_config_with_no_file_shows_a_null_path() {
    let _turn = turn().await;
    let rig = Setup {
        config_file: None,
        ..Setup::default()
    }
    .build();
    let body = report(&rig).await;
    assert!(body["config_file_path"].is_null());
    assert_eq!(body["status"], "healthy");
}

/// r53f `test_handler_does_not_check_loopback`: a probe from another computer is answered with
/// the checks. The facts about this computer are for the visitors that may see them.
#[tokio::test]
async fn a_visitor_from_the_network_gets_the_checks_and_no_host_details() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let reply = rig.remote("GET", HEALTH, &[], "").await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["status"], "healthy");
    assert_eq!(
        sorted_keys(&body["checks"]),
        ["notification", "recent_errors", "sse_bus", "task_queue"]
    );
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    for key in ["config_file_path", "web_ui_env_overrides", "build"] {
        assert!(body[key].is_null(), "{key} is hidden from a stranger");
    }
}

/// r53f `test_route_path_registered`, `test_route_method_is_get`, `test_rate_limit_is_120_per_minute`.
#[tokio::test]
async fn the_route_takes_get_only_and_stops_at_120_a_minute() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let reply = rig.local(method, HEALTH, "").await;
        assert_eq!(reply.status, 405, "{method}");
    }
    for n in 1..=120 {
        let reply = rig.local("GET", HEALTH, "").await;
        assert_eq!(reply.status, 200, "request {n}");
    }
    let refused = rig.local("GET", HEALTH, "").await;
    assert_eq!(refused.status, 429);
    assert_eq!(refused.json(), json!({"error": "rate_limit_exceeded"}));
    // A minute later the count starts again.
    rig.clock.advance(61.0);
    assert_eq!(rig.local("GET", HEALTH, "").await.status, 200);
}

/// r121 `test_returns_float_when_healthy` (uptime counts from the start, to three decimals).
#[test]
fn uptime_counts_from_the_start_to_three_decimals() {
    let now = 1_700_000_030.123_456;
    let seconds = uptime_seconds(now, now - 30.0);
    assert!((30.0..90.0).contains(&seconds), "{seconds}");
    assert_eq!(uptime_seconds(1_000.0, 970.0), 30.0);
    assert_eq!(uptime_seconds(1_000.000_4, 970.0), 30.0);
    assert_eq!(uptime_seconds(1_000.001_6, 970.0), 30.002);
}

/// r142 `test_keys_order_is_stable`. A dashboard template reads the four channels in this order.
/// The answer sorts its keys, so only the summary itself shows the order.
#[test]
fn the_four_channels_stay_in_the_order_bark_web_sound_system() {
    let summary = notification_summary(&json!({}), 0.0).expect("a summary");
    let names: Vec<&str> = summary.per_provider.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["bark", "web", "sound", "system"]);
}

/// r121 `test_dict_shape_matches_contract`, `test_no_sensitive_fields_in_summary`,
/// `test_returns_dict_or_none`; r142 `test_health_per_provider_keys_are_four`,
/// `test_snapshot_contains_all_four_keys_when_empty`, `test_summary_returns_per_provider_key`,
/// `test_health_response_contains_per_provider`; r143
/// `test_per_provider_payload_contains_last_error_class_key` (a notifier with no channel).
#[tokio::test]
async fn an_idle_notifier_shows_the_summary_and_four_empty_channels() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let body = report(&rig).await;
    let notification = &body["checks"]["notification"];
    assert_eq!(
        sorted_keys(notification),
        [
            "delivery_success_rate",
            "enabled",
            "events_finalized",
            "events_in_flight",
            "ok",
            "per_provider",
            "providers_count",
            "queue_size"
        ]
    );
    // The status of the manager holds these, and the summary must not pass them on.
    let status = rig.state.notifier.get_status();
    for key in ["config", "providers", "stats"] {
        assert!(status.get(key).is_some(), "{key} is in the status");
        assert!(notification.get(key).is_none(), "{key} leaked");
    }
    assert_eq!(
        notification["per_provider"],
        json!({"bark": null, "web": null, "sound": null, "system": null})
    );
}

/// r121 `test_reuses_request_timestamp_snapshot_for_notification_summary`,
/// `test_uses_supplied_now_for_per_provider_ages`; r142 `test_passthrough_when_present`,
/// `test_recent_success_age_smaller_than_old_success`, `test_keys_match_contract_exact`,
/// `test_no_extra_internal_fields_leak`, `test_last_error_none_yields_present_false`.
///
/// The age is counted from the time that the answer reports as `ts_unix`.
#[tokio::test]
async fn a_working_channel_shows_its_age_counted_from_the_time_of_the_request() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    send_through(&rig, NotificationType::Bark, None).await;
    rig.clock.advance(7.0);
    let body = report(&rig).await;
    assert_eq!(body["ts_unix"], (START + 7.0) as i64);
    let bark = &body["checks"]["notification"]["per_provider"]["bark"];
    assert_eq!(
        sorted_keys(bark),
        [
            "attempts",
            "avg_latency_ms",
            "failure",
            "failure_streak",
            "last_error_class",
            "last_error_present",
            "last_failure_age_seconds",
            "last_success_age_seconds",
            "success",
            "success_rate",
            "success_streak"
        ]
    );
    assert_eq!(bark["attempts"], 1);
    assert_eq!(bark["success"], 1);
    assert_eq!(bark["failure"], 0);
    assert_eq!(bark["last_success_age_seconds"], 7.0);
    assert!(bark["last_failure_age_seconds"].is_null());
    assert_eq!(bark["last_error_present"], false);
    assert!(bark["last_error_class"].is_null());
    // The channels that never sent stay `null`.
    for other in ["web", "sound", "system"] {
        assert!(body["checks"]["notification"]["per_provider"][other].is_null());
    }
}

/// r143 `test_present_true_yields_class_string`, `test_class_value_in_constant_set`,
/// `test_connection_refused_yields_network`, `test_connection_timeout_yields_timeout`; r142
/// `test_health_response_does_not_leak_last_error_text`.
///
/// A channel that fails with a text shows a class and the fact that there is an error, and the
/// text is not in the answer.
#[tokio::test]
async fn a_failing_channel_shows_the_class_of_its_error_and_never_the_text() {
    let _turn = turn().await;
    let table = [
        (
            "ConnectError",
            "Connection refused: https://api.day.app/SECRET_KEY_123/push",
            "network_error",
        ),
        ("ReadTimeout", "Request timed out SECRET_KEY_123", "timeout"),
        ("RuntimeError", "odd SECRET_KEY_123", "unknown"),
    ];
    for (type_name, message, class) in table {
        let rig = Setup::default().build();
        send_through(
            &rig,
            NotificationType::Bark,
            Some(error(type_name, message)),
        )
        .await;
        let reply = rig.local("GET", HEALTH, "").await;
        assert_eq!(reply.status, 200);
        assert!(!reply.body.contains("SECRET_KEY_123"), "{}", reply.body);
        assert!(!reply.body.to_lowercase().contains("last_error\":"));
        let bark = &reply.json()["checks"]["notification"]["per_provider"]["bark"];
        assert_eq!(bark["attempts"], 1, "{type_name}");
        assert_eq!(bark["failure"], 1, "{type_name}");
        assert_eq!(bark["last_error_present"], true, "{type_name}");
        assert_eq!(bark["last_error_class"], class, "{type_name}");
        assert!(CLASSES.contains(&class));
        assert_eq!(bark["last_failure_age_seconds"], 0.0, "{type_name}");
    }
}

/// r121 `test_no_task_prompt_in_handler_body`; r53f `test_no_task_prompt_in_payload`,
/// `test_no_config_value_passthrough`.
///
/// The Python tests look for `task.prompt` and `get_config()` in the source. What they guard is
/// that no prompt and no setting reaches the answer. A task with a prompt, a token and a Bark
/// key are set up, and none of them is in the answer, for this computer or a stranger.
#[tokio::test]
async fn the_answer_holds_no_prompt_and_no_setting() {
    let _turn = turn().await;
    let secrets = [
        "PROMPT_SECRET_TEXT",
        "TOKEN_SECRET_0123456789",
        "BARK_SECRET_KEY",
    ];
    let rig = Setup {
        config_text: format!(
            "[network_security]\napi_token = \"{}\"\n[notification]\nbark_device_key = \"{}\"\n",
            secrets[1], secrets[2]
        ),
        ..Setup::default()
    }
    .build();
    rig.state
        .tasks
        .add_task(NewTask::new("t-secret", secrets[0]))
        .expect("the task is added");
    let local = rig.local("GET", HEALTH, "").await;
    let remote = rig.remote("GET", HEALTH, &[], "").await;
    for reply in [&local, &remote] {
        assert_eq!(reply.status, 200);
        for secret in secrets {
            assert!(!reply.body.contains(secret), "{secret} in {}", reply.body);
        }
    }
    // The task is counted and not shown.
    assert_eq!(local.json()["checks"]["task_queue"]["total"], 1);
}
