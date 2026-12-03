//! Replays `contract/vectors/gap_system_health.json`: the fixed values of the health tests r121,
//! r132, r142, r143 and r53f, run through the real Python helpers and the real Python view.
//!
//! - `classify`: `test_dict_repr_*`, `test_bare_http_*`, `test_*_recognized`, the timeout and
//!   network tests, `test_5xx_with_timeout_keyword_yields_server_error`,
//!   `test_4xx_with_network_keyword_yields_client_error`, `test_random_string_yields_unknown`,
//!   `test_plain_word_yields_unknown` and the three tests of `TestPIIBoundary` (r143).
//! - `snapshots`: the tables of r142 and the four tests of `TestSnapshotIntegration` (r143).
//! - `summaries`: the statuses of r121 and r142.
//! - `health`: the status word and the code for the edges of the rule: 29, 30 and 31 finalized
//!   events at a rate on both sides of 0.8, each failing check alone, and a build of `unknown`.
//!
//! The tests of Python only look at a few keys of a result. Here the whole result is compared.

use std::collections::BTreeSet;

use ai_intervention_agent::process_meta::BuildInfo;
use ai_intervention_agent::web::json::flask_json;
use ai_intervention_agent::web::system_health::{
    HealthInputs, HostDetails, NotificationSummary, RecentErrorsCheck, SseBusCheck, TaskQueueCheck,
    classify_last_error, health_report, notification_summary,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn count(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

/// A check is either its figures or the text of the failure that the fake raised.
fn check<T>(case: &Value, figures: impl FnOnce(&Value) -> T) -> Result<T, String> {
    match case.get("error") {
        Some(message) => Err(message.as_str().expect("text").to_owned()),
        None => Ok(figures(case)),
    }
}

fn nothing() -> HostDetails {
    HostDetails {
        version: None,
        uptime_seconds: None,
        config_file_path: None,
        web_ui_env_overrides: None,
        build: None,
    }
}

fn inputs(case: &Value) -> HealthInputs {
    let now = case["now"].as_f64().expect("now");
    let host = &case["host"];
    HealthInputs {
        now,
        sse_bus: check(&case["sse"], |sse| SseBusCheck {
            subscriber_count: count(&sse["snapshot"]["subscriber_count"]),
            backpressure_discards: count(&sse["snapshot"]["backpressure_discards"]),
            gap_warnings_emitted: count(&sse["snapshot"]["gap_warnings_emitted"]),
        }),
        task_queue: check(&case["task_queue"], |queue| TaskQueueCheck {
            total: count(&queue["figures"]["total"]),
            max_tasks: count(&queue["figures"]["max_tasks"]),
        }),
        recent_errors: check(&case["recent_errors"], |errors| RecentErrorsCheck {
            count_last_5min: count(&errors["count"]),
            buffer_total: count(&errors["total"]),
        }),
        notification: notification_summary(&case["notification"], now),
        host: HostDetails {
            version: host["version"].as_str().map(str::to_owned),
            uptime_seconds: host["uptime"].as_f64(),
            config_file_path: host["config_file_path"].as_str().map(str::to_owned),
            web_ui_env_overrides: host["env_overrides"].as_object().cloned(),
            build: host["build"].as_object().map(|build| BuildInfo {
                git_commit: build["git_commit"].as_str().expect("text").to_owned(),
                git_branch: build["git_branch"].as_str().expect("text").to_owned(),
                git_dirty: build["git_dirty"].as_str().expect("text").to_owned(),
            }),
        },
        authorized: case["authorized"].as_bool().expect("flag"),
    }
}

/// What `_safe_notification_summary` returns: the part of the report that the view puts under
/// `checks.notification`, without the `ok` flag that the view adds. `null` when there is no
/// summary.
fn summary_value(summary: Option<NotificationSummary>, now: f64) -> Value {
    let Some(summary) = summary else {
        return Value::Null;
    };
    let (_, body) = health_report(&HealthInputs {
        now,
        sse_bus: Ok(SseBusCheck {
            subscriber_count: 0,
            backpressure_discards: 0,
            gap_warnings_emitted: 0,
        }),
        task_queue: Ok(TaskQueueCheck {
            total: 0,
            max_tasks: 0,
        }),
        recent_errors: Ok(RecentErrorsCheck {
            count_last_5min: 0,
            buffer_total: 0,
        }),
        notification: Some(summary),
        host: nothing(),
        authorized: false,
    });
    // Not `Map::remove`: it moves the last key into the place of the removed one.
    let check: Map<String, Value> = body["checks"]["notification"]
        .as_object()
        .expect("the notification check is an object")
        .iter()
        .filter(|(key, _)| key.as_str() != "ok")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Value::Object(check)
}

#[test]
fn every_error_text_of_the_tests_gets_the_class_python_gave() {
    let data = vectors::load("gap_system_health").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["classify"].as_array().expect("classify") {
        let got = json!(classify_last_error(case["in"].as_str()));
        replay.check("classify", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_system_health classify");
}

/// r143 `test_six_classes_in_constant` and `test_constant_values_are_lowercase_underscore`. The
/// constant is private to Python, so the classes show in what the texts of the tests come to.
#[test]
fn the_texts_of_the_tests_reach_six_classes_of_lowercase_words_and_no_other() {
    let data = vectors::load("gap_system_health").expect("load vectors");
    let reached: BTreeSet<&str> = data["classify"]
        .as_array()
        .expect("classify")
        .iter()
        .filter_map(|case| classify_last_error(case["in"].as_str()))
        .collect();
    assert_eq!(
        reached,
        BTreeSet::from([
            "client_error",
            "network_error",
            "not_registered",
            "server_error",
            "timeout",
            "unknown",
        ])
    );
    for class in reached {
        assert!(
            class.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{class}"
        );
    }
}

#[test]
fn every_table_of_statistics_of_the_tests_becomes_the_snapshot_python_made() {
    let data = vectors::load("gap_system_health").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["snapshots"].as_array().expect("snapshots") {
        let now = case["now"].as_f64().expect("now");
        // `_safe_per_provider_snapshot` is reached through the status that holds the table.
        let status = json!({
            "enabled": true,
            "providers": [],
            "queue_size": 0,
            "stats": {"providers": case["stats"]},
        });
        let summary = summary_value(notification_summary(&status, now), now);
        let got = summary["per_provider"].clone();
        replay.check("snapshot", &case["note"], &got, &case["out"]);
    }
    replay.finish("gap_system_health snapshots");
}

#[test]
fn every_status_of_the_tests_becomes_the_summary_python_made() {
    let data = vectors::load("gap_system_health").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["summaries"].as_array().expect("summaries") {
        let now = case["now"].as_f64().expect("now");
        let got = summary_value(notification_summary(&case["status"], now), now);
        replay.check("summary", &case["note"], &got, &case["out"]);
    }
    replay.finish("gap_system_health summaries");
}

#[test]
fn the_health_answer_for_the_edges_of_the_rule_matches_python_status_and_text() {
    let data = vectors::load("gap_system_health").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["health"].as_array().expect("health") {
        let (status, body) = health_report(&inputs(case));
        let got = json!([status.as_u16(), flask_json(&body)]);
        let want = json!([case["status_code"], case["out"]]);
        replay.check("health", &case["note"], &got, &want);
    }
    replay.finish("gap_system_health health");
}
