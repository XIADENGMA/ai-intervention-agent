//! The runtime log level, as `test_system_log_level_runtime_r188.py` calls it.
//!
//! The Python test calls `get_current_log_level` and `apply_runtime_log_level` with fixed values
//! and calls `GET` and `POST /api/system/log-level` on a Flask test client. The vector
//! `gap_system_log_level` holds those calls and what Python answered, which a recorder got from
//! the real helpers and views. The vector `logging_level` holds the helpers for a long list of
//! names, and the scenarios `system_obs_log_level*` run the routes against the binary.
//!
//! The first two tests replay the vector. Each test after them names the Python test that it
//! locks and makes the same assertions on the answer of Rust. The level of the root logger
//! belongs to the process, so every test takes a turn that puts it back.
//!
//! Locks, by the name of the Python test:
//!
//! - `TestGetLogLevelHelper`: `test_returns_three_required_fields`,
//!   `test_level_fields_are_string_not_int`, `test_valid_levels_contains_all_five_enums`
//! - `TestApplyRuntimeLogLevel`: `test_accepts_uppercase_enum`, `test_case_insensitive`,
//!   `test_invalid_level_raises_value_error`, `test_returns_old_and_new_level_names`,
//!   `test_root_logger_level_updates_immediately`
//! - `TestGetLogLevelEndpoint`: `test_get_returns_200_for_any_source`,
//!   `test_get_returns_expected_payload_shape`, `test_get_does_not_require_payload`
//! - `TestPostLogLevelEndpoint`: `test_post_with_valid_level_from_loopback_returns_200`,
//!   `test_post_from_non_loopback_returns_403`, `test_post_missing_level_returns_400`,
//!   `test_post_non_string_level_returns_400`,
//!   `test_post_invalid_level_enum_returns_400_with_valid_hint`
//! - `TestSourceLevelRegressions`: `test_post_endpoint_has_loopback_check`
//!
//! Two rate-limit tests of the same file, `test_post_endpoint_has_rate_limit_decorator` and
//! `test_get_endpoint_has_rate_limit_decorator`, are locked in `gap_system_token_routes.rs`.
//!
//! Not locked, and `n/a`: `test_non_string_raises_value_error` passes a number and `None` to a
//! function that takes `&str` in Rust, and `test_handler_docstring_mentions_the_log_level` reads
//! a docstring.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use ai_intervention_agent::logging::{self, VALID_LOG_LEVELS};
use aiia_contract::vectors::{self, Replay};
use gap_system_support::{in_order, turn};
use rig::{Reply, Rig, Setup};
use serde_json::{Value, json};

const PATH: &str = "/api/system/log-level";
const LOOPBACK: &str = "127.0.0.1";
const NETWORK: &str = "192.168.1.5";

fn vector() -> Value {
    vectors::load("gap_system_log_level").expect("load vectors")
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

/// The root logger of the Python tests starts at WARNING, and so do the tests here.
fn start_at_warning() {
    logging::set_runtime_level("WARNING").expect("WARNING is a level");
}

fn root_level() -> String {
    logging::current_level().root_level
}

/// What `logging_level.py` and the recorder keep of one operation on the helpers.
fn run_helper(op: &Value) -> Value {
    if let Some(name) = op.get("set") {
        return match logging::set_runtime_level(text(name)) {
            Ok(change) => json!({"ok": change}),
            Err(error) => json!({"error": error.to_string()}),
        };
    }
    json!(logging::current_level())
}

async fn call(rig: &Rig, method: &str, peer: &str, body: &Value) -> Reply {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    rig.send(method, PATH, peer, &[], &body).await
}

async fn get(rig: &Rig, peer: &str) -> Reply {
    call(rig, "GET", peer, &Value::Null).await
}

async fn post(rig: &Rig, peer: &str, body: &Value) -> Reply {
    call(rig, "POST", peer, body).await
}

#[tokio::test]
async fn every_helper_run_gives_the_answers_that_python_gave() {
    let _turn = turn().await;
    let data = vector();
    let mut replay = Replay::new();
    for run in data["helper"].as_array().expect("helper runs") {
        start_at_warning();
        let got: Vec<Value> = run["ops"]
            .as_array()
            .expect("the operations")
            .iter()
            .map(run_helper)
            .collect();
        replay.check("helper run", run, &json!(got), &run["out"]);
    }
    assert_eq!(
        json!(VALID_LOG_LEVELS),
        data["valid_levels"],
        "the five levels that POST accepts"
    );
    replay.finish("gap_system_log_level helper");
}

#[tokio::test]
async fn every_route_call_gives_the_answer_that_python_gave() {
    let _turn = turn().await;
    let data = vector();
    let mut replay = Replay::new();
    for row in data["routes"].as_array().expect("route calls") {
        start_at_warning();
        let rig = Setup::default().build();
        let reply = call(&rig, text(&row["method"]), text(&row["peer"]), &row["body"]).await;
        let after = root_level();
        replay.check("status", row, &json!(reply.status), &row["status"]);
        replay.check(
            "answer",
            row,
            &in_order(&reply.json()),
            &in_order(&row["answer"]),
        );
        replay.check(
            "level after the call",
            row,
            &json!(after),
            &row["root_after"],
        );
    }
    start_at_warning();
    replay.finish("gap_system_log_level routes");
}

// TestGetLogLevelHelper

#[tokio::test]
async fn the_snapshot_has_three_required_fields() {
    let _turn = turn().await;
    // `test_returns_three_required_fields`
    let snapshot = json!(logging::current_level());
    for field in ["root_level", "aiia_level", "valid_levels"] {
        assert!(
            snapshot.get(field).is_some(),
            "{field} is missing: {snapshot}"
        );
    }
}

#[tokio::test]
async fn the_level_fields_are_text_not_numbers() {
    let _turn = turn().await;
    // `test_level_fields_are_string_not_int`
    let snapshot = json!(logging::current_level());
    for field in ["root_level", "aiia_level"] {
        let level = snapshot[field].as_str();
        assert!(
            level.is_some_and(|name| !name.is_empty()),
            "{field}: {snapshot}"
        );
    }
}

#[tokio::test]
async fn the_valid_levels_are_the_five_names() {
    let _turn = turn().await;
    // `test_valid_levels_contains_all_five_enums`
    assert_eq!(
        logging::current_level().valid_levels,
        ["DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"]
    );
    assert_eq!(logging::current_level().valid_levels, VALID_LOG_LEVELS);
}

// TestApplyRuntimeLogLevel

#[tokio::test]
async fn an_upper_case_level_name_is_accepted() {
    let _turn = turn().await;
    // `test_accepts_uppercase_enum`
    start_at_warning();
    let change = logging::set_runtime_level("INFO").expect("INFO is a level");
    assert_eq!(change.new_level, "INFO");
    assert_eq!(change.logger, "root");
    assert_eq!(root_level(), "INFO");
}

#[tokio::test]
async fn a_level_name_in_any_case_is_accepted() {
    let _turn = turn().await;
    // `test_case_insensitive`
    start_at_warning();
    logging::set_runtime_level("debug").expect("debug is a level");
    assert_eq!(root_level(), "DEBUG");
    logging::set_runtime_level("WaRnInG").expect("WaRnInG is a level");
    assert_eq!(root_level(), "WARNING");
}

#[tokio::test]
async fn a_name_that_is_no_level_is_refused_and_changes_nothing() {
    let _turn = turn().await;
    // `test_invalid_level_raises_value_error`
    start_at_warning();
    let before = root_level();
    let error = logging::set_runtime_level("LOUD").expect_err("LOUD is no level");
    let message = error.to_string();
    assert!(message.contains("'LOUD'"), "{message}");
    assert!(message.contains("DEBUG"), "{message}");
    assert_eq!(root_level(), before, "a refusal leaves no half-made change");
}

#[tokio::test]
async fn the_change_names_the_old_and_the_new_level() {
    let _turn = turn().await;
    // `test_returns_old_and_new_level_names`
    start_at_warning();
    logging::set_runtime_level("WARNING").expect("WARNING is a level");
    let change = logging::set_runtime_level("ERROR").expect("ERROR is a level");
    assert_eq!(change.old_level, "WARNING");
    assert_eq!(change.new_level, "ERROR");
    assert_eq!(change.logger, "root");
}

#[tokio::test]
async fn the_root_level_changes_at_once() {
    let _turn = turn().await;
    // `test_root_logger_level_updates_immediately`
    start_at_warning();
    logging::set_runtime_level("CRITICAL").expect("CRITICAL is a level");
    assert_eq!(root_level(), "CRITICAL");
    logging::set_runtime_level("DEBUG").expect("DEBUG is a level");
    assert_eq!(root_level(), "DEBUG");
}

// TestGetLogLevelEndpoint

#[tokio::test]
async fn get_answers_200_to_any_source() {
    let _turn = turn().await;
    // `test_get_returns_200_for_any_source`
    let rig = Setup::default().build();
    assert_eq!(get(&rig, NETWORK).await.status, 200);
}

#[tokio::test]
async fn get_has_the_expected_payload() {
    let _turn = turn().await;
    // `test_get_returns_expected_payload_shape`
    let rig = Setup::default().build();
    let reply = get(&rig, LOOPBACK).await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["success"], json!(true));
    for field in ["root_level", "aiia_level", "valid_levels"] {
        assert!(body.get(field).is_some(), "{field} is missing: {body}");
    }
    assert_eq!(body["valid_levels"], json!(VALID_LOG_LEVELS));
}

#[tokio::test]
async fn get_needs_no_body() {
    let _turn = turn().await;
    // `test_get_does_not_require_payload`
    let rig = Setup::default().build();
    let reply = rig.send("GET", PATH, LOOPBACK, &[], "").await;
    assert_eq!(reply.status, 200);
}

// TestPostLogLevelEndpoint

#[tokio::test]
async fn post_from_this_computer_changes_the_level() {
    let _turn = turn().await;
    // `test_post_with_valid_level_from_loopback_returns_200`
    start_at_warning();
    let rig = Setup::default().build();
    let reply = post(&rig, LOOPBACK, &json!({"level": "ERROR"})).await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["new_level"], json!("ERROR"));
    assert_eq!(body["logger"], json!("root"));
    assert_eq!(root_level(), "ERROR", "the change is at once");
}

#[tokio::test]
async fn post_from_the_network_is_refused_and_changes_nothing() {
    let _turn = turn().await;
    // `test_post_from_non_loopback_returns_403`
    start_at_warning();
    let before = root_level();
    let rig = Setup::default().build();
    let reply = post(&rig, NETWORK, &json!({"level": "DEBUG"})).await;
    assert_eq!(reply.status, 403);
    let body = reply.json();
    assert_eq!(body["success"], json!(false));
    assert!(text(&body["error"]).to_lowercase().contains("loopback"));
    assert_eq!(root_level(), before);
}

#[tokio::test]
async fn post_without_a_level_is_a_bad_request() {
    let _turn = turn().await;
    // `test_post_missing_level_returns_400`
    let rig = Setup::default().build();
    let reply = post(&rig, LOOPBACK, &json!({})).await;
    assert_eq!(reply.status, 400);
    let body = reply.json();
    assert_eq!(body["success"], json!(false));
    assert!(text(&body["error"]).to_lowercase().contains("level"));
}

#[tokio::test]
async fn post_with_a_level_that_is_no_text_is_a_bad_request() {
    let _turn = turn().await;
    // `test_post_non_string_level_returns_400`
    let rig = Setup::default().build();
    let reply = post(&rig, LOOPBACK, &json!({"level": 123})).await;
    assert_eq!(reply.status, 400);
}

#[tokio::test]
async fn post_with_a_name_that_is_no_level_lists_the_valid_ones() {
    let _turn = turn().await;
    // `test_post_invalid_level_enum_returns_400_with_valid_hint`
    let rig = Setup::default().build();
    let reply = post(&rig, LOOPBACK, &json!({"level": "VERBOSE"})).await;
    assert_eq!(reply.status, 400);
    let body = reply.json();
    assert_eq!(body["success"], json!(false));
    assert!(text(&body["error"]).contains("DEBUG"));
}

// TestSourceLevelRegressions

#[tokio::test]
async fn post_is_gated_for_a_visitor_from_the_network() {
    let _turn = turn().await;
    // `test_post_endpoint_has_loopback_check`: Python reads the source for the gate. The gate
    // shows as a refusal for every level that a visitor from the network may ask for.
    start_at_warning();
    let rig = Setup::default().build();
    for level in VALID_LOG_LEVELS {
        let reply = post(&rig, NETWORK, &json!({"level": level})).await;
        assert_eq!(reply.status, 403, "{level}");
        assert_eq!(root_level(), "WARNING", "{level} changed the level");
    }
}
