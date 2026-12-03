//! The metrics tests r186, r204 and r202 at the level of the crate.
//!
//! The Python tests render the text with mocks for the config, the bus and the notifier. Here the
//! whole app answers `GET /api/system/metrics` on a clock that a test moves, with a config file
//! that a test writes. The fixed values that r186 hands to the three text helpers are in
//! `vectors_gap_system_prom.rs`. Each test below names the Python tests that it locks.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::collections::BTreeSet;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::tasks::schemas::get_known_event_types;
use ai_intervention_agent::web::prometheus::{CONTENT_TYPE, Sources, render};
use ai_intervention_agent::web::sse::EventBus;
use ai_intervention_agent::web::system_common::safe_token_age_seconds;
use aiia_contract::vectors;
use gap_system_support::turn;
use rig::{Rig, Setup};
use serde_json::{Value, json};

const METRICS: &str = "/api/system/metrics";
const TOKEN_INFO: &str = "/api/system/api-token-info";
const BY_TYPE: &str = "aiia_sse_emit_by_type_total";

/// The time of a rig is 2023-11-14 22:13:20.5 UTC. These stamps are measured from it, in the
/// form that Python writes (`isoformat` with `Z`).
const TEN_SECONDS_AGO: &str = "2023-11-14T22:13:10.500000Z";
const FIVE_SECONDS_AGO: &str = "2023-11-14T22:13:15.500000Z";
const THIRTY_DAYS_AGO: &str = "2023-10-15T22:13:20.500000Z";
const FORTY_FIVE_DAYS_AGO: &str = "2023-09-30T22:13:20.500000Z";
const TOMORROW: &str = "2023-11-15T22:13:20.500000Z";

/// A rig whose config file sets a token and the time of its rotation.
fn with_token(token: &str, rotated_at: &str) -> Rig {
    Setup {
        config_text: format!(
            "[network_security]\napi_token = \"{token}\"\napi_token_rotated_at = \"{rotated_at}\"\n"
        ),
        ..Setup::default()
    }
    .build()
}

async fn scrape(rig: &Rig) -> String {
    let reply = rig.local("GET", METRICS, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.body
}

/// The lines of one unlabeled sample, such as `aiia_token_age_seconds 5`.
fn samples<'a>(body: &'a str, name: &str) -> Vec<&'a str> {
    let prefix = format!("{name} ");
    body.lines()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}

fn names_after<'a>(body: &'a str, marker: &str) -> BTreeSet<&'a str> {
    body.lines()
        .filter_map(|line| line.strip_prefix(marker))
        .filter_map(|rest| rest.split(' ').next())
        .collect()
}

// ------------------------------------------------------------------------------------- r186

/// r186 `test_get_metrics_returns_200`, `test_content_type_is_prometheus_exposition_format`,
/// `test_body_contains_uptime_help_marker`, `test_body_does_not_include_json_envelope`.
#[tokio::test]
async fn the_metrics_route_answers_plain_prometheus_text() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let reply = rig.local("GET", METRICS, "").await;
    assert_eq!(reply.status, 200);
    let content_type = reply
        .headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .expect("a content type");
    for part in ["text/plain", "version=0.0.4", "charset=utf-8"] {
        assert!(content_type.contains(part), "{content_type}");
    }
    assert_eq!(content_type, CONTENT_TYPE);
    assert!(reply.body.contains("# HELP aiia_uptime_seconds"));
    assert!(reply.body.contains("# TYPE aiia_uptime_seconds gauge"));
    assert!(!reply.body.trim_start().starts_with('{'));
}

/// r186 `test_render_returns_non_empty_payload_by_default`,
/// `test_contains_core_uptime_and_build_info_metrics`, `test_all_metric_names_use_aiia_namespace`,
/// `test_every_metric_has_help_and_type_pair`, `test_payload_does_not_leak_pii_keys`.
///
/// The last one looks for four words. A token and a Bark key are set here, and their values must
/// not be in the text either.
#[tokio::test]
async fn the_default_text_has_the_core_families_one_namespace_and_no_secret() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let body = scrape(&rig).await;
    assert!(!body.is_empty());
    assert!(body.contains("# TYPE aiia_uptime_seconds gauge"));
    assert!(body.contains("# TYPE aiia_build_info gauge"));
    assert!(body.contains("aiia_uptime_seconds "));
    let types = names_after(&body, "# TYPE ");
    assert!(!types.is_empty());
    for name in &types {
        assert!(name.starts_with("aiia_"), "{name} is outside the namespace");
    }
    assert_eq!(names_after(&body, "# HELP "), types);
    for word in ["bark_device_key", "api_key", "password", "token"] {
        assert!(!body.contains(word), "{word} is in the text");
    }

    let secrets = ["METRICS_TOKEN_SECRET_0123456789", "METRICS_BARK_KEY_SECRET"];
    let rig = Setup {
        config_text: format!(
            "[network_security]\napi_token = \"{}\"\n[notification]\nbark_device_key = \"{}\"\n",
            secrets[0], secrets[1]
        ),
        ..Setup::default()
    }
    .build();
    let body = scrape(&rig).await;
    for secret in secrets {
        assert!(!body.contains(secret), "{secret} is in the text");
    }
}

/// r186 `test_render_does_not_explode_when_subsystem_fails`. The sources are typed values, and
/// one that failed is `None`. The text then lacks its families and keeps the others.
#[test]
fn a_text_with_failed_sources_still_renders_the_others() {
    let body = render(&Sources {
        uptime_seconds: Some(12.5),
        version: Some("1.9.2".to_owned()),
        sse: None,
        notification: None,
        ..Sources::default()
    });
    assert!(body.contains("aiia_uptime_seconds 12.5\n"));
    assert!(body.contains("# TYPE aiia_build_info gauge"));
    assert!(!body.contains("aiia_sse_"));
    assert!(!body.contains("aiia_notification_"));
    assert_eq!(render(&Sources::default()), "");
}

/// r186 `test_rate_limit_120_per_min_decorator_present`: the 121st scrape in a minute is refused.
#[tokio::test]
async fn the_metrics_route_stops_at_120_a_minute() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    for n in 1..=120 {
        assert_eq!(
            rig.local("GET", METRICS, "").await.status,
            200,
            "scrape {n}"
        );
    }
    let refused = rig.local("GET", METRICS, "").await;
    assert_eq!(refused.status, 429);
    assert_eq!(refused.json(), json!({"error": "rate_limit_exceeded"}));
}

// ------------------------------------------------------------------------------------- r204

/// r204 `test_no_token_returns_none`, `test_short_token_below_min_length_returns_none`,
/// `test_no_rotated_at_returns_none`, `test_malformed_rotated_at_returns_none`,
/// `test_future_rotated_at_returns_none`, `test_valid_recent_rotation_returns_positive_int`.
#[tokio::test]
async fn the_age_of_the_token_needs_a_long_token_and_a_stamp_in_the_past() {
    let _turn = turn().await;
    let long = "t".repeat(32);
    let table: [(&str, &str, Option<i64>); 8] = [
        ("", TEN_SECONDS_AGO, None),
        (&"x".repeat(15), TEN_SECONDS_AGO, None),
        (&long, "", None),
        (&long, "not-a-timestamp", None),
        (&long, TOMORROW, None),
        (&long, TEN_SECONDS_AGO, Some(10)),
        // Sixteen characters is the shortest token that counts.
        (&"y".repeat(16), TEN_SECONDS_AGO, Some(10)),
        (&long, THIRTY_DAYS_AGO, Some(30 * 86_400)),
    ];
    for (token, stamp, want) in table {
        let rig = with_token(token, stamp);
        assert_eq!(
            safe_token_age_seconds(&rig.state),
            want,
            "token of {} characters, stamp {stamp:?}",
            token.len()
        );
    }
}

/// r204 `test_metric_renders_when_token_set_with_recent_rotation`,
/// `test_metric_absent_when_no_token`, `test_45_day_old_token_renders_correct_age`,
/// `test_help_and_type_lines_well_formed`.
#[tokio::test]
async fn the_token_gauge_follows_the_token_and_the_stamp() {
    let _turn = turn().await;
    let token = "g".repeat(32);

    let body = scrape(&with_token(&token, FIVE_SECONDS_AGO)).await;
    assert!(body.contains("# HELP aiia_token_age_seconds "));
    assert!(body.contains("# TYPE aiia_token_age_seconds gauge\n"));
    assert_eq!(
        samples(&body, "aiia_token_age_seconds"),
        ["aiia_token_age_seconds 5"]
    );
    assert_eq!(body.matches("# HELP aiia_token_age_seconds ").count(), 1);
    assert_eq!(
        body.matches("# TYPE aiia_token_age_seconds gauge").count(),
        1
    );
    let help = body
        .lines()
        .find(|line| line.starts_with("# HELP aiia_token_age_seconds"))
        .expect("the help line");
    assert!(help.contains("api-token-info"), "{help}");
    assert!(help.to_lowercase().contains("rotated"), "{help}");

    let body = scrape(&with_token("", TEN_SECONDS_AGO)).await;
    assert!(!body.contains("aiia_token_age_seconds"));

    let body = scrape(&with_token(&token, FORTY_FIVE_DAYS_AGO)).await;
    assert_eq!(
        samples(&body, "aiia_token_age_seconds"),
        [format!("aiia_token_age_seconds {}", 45 * 86_400)]
    );
}

/// r204 `test_endpoint_age_seconds_matches_metric_value`: the route and the gauge give the age
/// of the same token, here in the same second.
#[tokio::test]
async fn the_gauge_and_the_token_info_route_give_the_same_age() {
    let _turn = turn().await;
    let rig = with_token(&"p".repeat(32), THIRTY_DAYS_AGO);
    let info = rig.local("GET", TOKEN_INFO, "").await;
    assert_eq!(info.status, 200, "{}", info.body);
    let route_age = info.json()["age_seconds"].as_i64().expect("an age");
    let body = scrape(&rig).await;
    let lines = samples(&body, "aiia_token_age_seconds");
    assert_eq!(lines.len(), 1, "{lines:?}");
    let gauge_age: i64 = lines[0]
        .split_once(' ')
        .expect("a value")
        .1
        .trim()
        .parse()
        .expect("whole seconds");
    assert!(
        (route_age - gauge_age).abs() <= 2,
        "{route_age} and {gauge_age}"
    );
    assert_eq!(route_age, 30 * 86_400);
}

// ------------------------------------------------------------------------------------- r202

async fn emit(rig: &Rig, kind: &str, payload: Value) {
    rig.state.events.emit(kind, &payload);
}

/// The lines of the by-type family, `(event type, count)`, in the order of the text.
fn by_type(body: &str) -> Vec<(String, u64)> {
    let prefix = format!("{BY_TYPE}{{event_type=\"");
    body.lines()
        .filter_map(|line| line.strip_prefix(&prefix))
        .map(|rest| {
            let (kind, tail) = rest.split_once("\"} ").expect("a labeled sample");
            (kind.to_owned(), tail.parse().expect("a count"))
        })
        .collect()
}

/// r202 `test_single_event_type_renders_one_series`.
#[tokio::test]
async fn one_event_type_renders_one_series() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    emit(&rig, "task_changed", json!({"task_id": "t1"})).await;
    let body = scrape(&rig).await;
    assert!(body.contains(BY_TYPE));
    assert!(body.contains("aiia_sse_emit_by_type_total{event_type=\"task_changed\"} 1"));
}

/// r202 `test_multiple_event_types_render_independent_series`.
#[tokio::test]
async fn several_event_types_render_independent_series() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    emit(&rig, "task_changed", json!({"task_id": "t1"})).await;
    emit(&rig, "task_changed", json!({"task_id": "t2"})).await;
    emit(&rig, "config_changed", json!({"section": "web_ui"})).await;
    let body = scrape(&rig).await;
    assert!(body.contains("aiia_sse_emit_by_type_total{event_type=\"task_changed\"} 2"));
    assert!(body.contains("aiia_sse_emit_by_type_total{event_type=\"config_changed\"} 1"));
}

/// r202 `test_zero_emits_omits_metric_family`.
#[tokio::test]
async fn no_emit_leaves_the_family_out() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let body = scrape(&rig).await;
    assert!(!body.contains(BY_TYPE));
}

/// r202 `test_exposition_format_compliant`: HELP and TYPE once, the label in quotes, and the
/// event types in the order of the alphabet.
#[tokio::test]
async fn the_by_type_family_has_one_help_one_type_and_sorted_labels() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    emit(&rig, "task_changed", json!({"task_id": "t1"})).await;
    emit(&rig, "config_changed", json!({"section": "web_ui"})).await;
    emit(
        &rig,
        "log_level_changed",
        json!({"old": "INFO", "new": "DEBUG"}),
    )
    .await;
    let body = scrape(&rig).await;
    assert_eq!(
        body.matches("# HELP aiia_sse_emit_by_type_total").count(),
        1
    );
    assert_eq!(
        body.matches("# TYPE aiia_sse_emit_by_type_total").count(),
        1
    );
    assert!(body.contains("# TYPE aiia_sse_emit_by_type_total counter\n"));
    let kinds: Vec<String> = by_type(&body).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds.len(), 3);
    let mut sorted = kinds.clone();
    sorted.sort();
    assert_eq!(kinds, sorted);
}

/// r202 `test_sum_by_type_equals_emit_total_after_emits`.
#[tokio::test]
async fn the_sum_of_the_types_is_the_total() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    emit(&rig, "task_changed", json!({"task_id": "t1"})).await;
    emit(&rig, "task_changed", json!({"task_id": "t2"})).await;
    emit(&rig, "config_changed", json!({"section": "web_ui"})).await;
    emit(
        &rig,
        "log_level_changed",
        json!({"old": "INFO", "new": "DEBUG"}),
    )
    .await;
    let snapshot = rig.state.events.stats_snapshot();
    assert_eq!(snapshot.emit_total, 4);
    assert_eq!(
        snapshot.emit_by_type.values().sum::<u64>(),
        snapshot.emit_total
    );
}

/// r202 `test_sum_invariant_holds_under_concurrent_emits`, and the two tests that read the source
/// of `emit` for the two increments under one lock (`TestSseEmitCounterLockColocation`). The
/// invariant is what the lock is for, so it is tried with eight threads.
#[test]
fn the_sum_of_the_types_is_the_total_under_concurrent_emits() {
    let threads = 8;
    let per_thread = 50;
    let kinds = ["task_changed", "config_changed", "log_level_changed"];
    let bus = EventBus::new(Arc::new(ManualClock::new(rig::START)));
    let barrier = std::sync::Barrier::new(threads);
    std::thread::scope(|scope| {
        for thread in 0..threads {
            let (bus, barrier) = (&bus, &barrier);
            scope.spawn(move || {
                barrier.wait();
                for i in 0..per_thread {
                    bus.emit(kinds[(thread + i) % kinds.len()], &json!({"i": i}));
                }
            });
        }
    });
    let snapshot = bus.stats_snapshot();
    assert_eq!(snapshot.emit_total, (threads * per_thread) as u64);
    assert_eq!(
        snapshot.emit_by_type.values().sum::<u64>(),
        snapshot.emit_total
    );
}

/// r202 `test_all_registered_event_types_renderable`, `test_unregistered_event_type_still_rendered`.
/// The registered names are the keys of `EVENT_SCHEMAS`, as the recorder read them from Python.
#[tokio::test]
async fn every_registered_event_type_and_an_unregistered_one_are_rendered() {
    let _turn = turn().await;
    let data = vectors::load("gap_system_prom").expect("load vectors");
    let registered: Vec<&str> = data["event_types"]
        .as_array()
        .expect("event types")
        .iter()
        .map(|kind| kind.as_str().expect("text"))
        .collect();
    let known: Vec<&str> = data["known_event_types"]
        .as_array()
        .expect("known event types")
        .iter()
        .map(|kind| kind.as_str().expect("text"))
        .collect();
    assert_eq!(get_known_event_types(), known);
    assert_eq!(
        known.iter().copied().collect::<BTreeSet<_>>(),
        registered.iter().copied().collect::<BTreeSet<_>>()
    );
    for kind in registered.iter().copied().chain(["a_name_no_schema_knows"]) {
        let rig = Setup::default().build();
        emit(&rig, kind, json!({})).await;
        let body = scrape(&rig).await;
        assert_eq!(by_type(&body), [(kind.to_owned(), 1)], "{kind}");
    }
}

/// r202 `test_aiia_sse_emit_total_still_exists_unlabeled`, `test_two_metric_families_are_distinct`.
#[tokio::test]
async fn the_old_counter_stays_unlabeled_beside_the_new_family() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    emit(&rig, "task_changed", json!({"task_id": "t1"})).await;
    let body = scrape(&rig).await;
    assert!(body.contains("# HELP aiia_sse_emit_total "));
    assert!(body.contains("# TYPE aiia_sse_emit_total counter\n"));
    assert!(body.contains("\naiia_sse_emit_total 1\n"));
    assert!(!body.contains("aiia_sse_emit_total{"));
    for name in ["aiia_sse_emit_total", BY_TYPE] {
        assert_eq!(
            body.matches(&format!("# HELP {name} ")).count(),
            1,
            "{name}"
        );
        assert_eq!(
            body.matches(&format!("# TYPE {name} counter")).count(),
            1,
            "{name}"
        );
    }
}
