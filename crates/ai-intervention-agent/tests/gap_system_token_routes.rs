//! The token routes and what a change of the token does, at the level of the crate: the tests
//! r195 (rotation), r199 (token info), r200 (the time goes with the token) and r707 (the iOS
//! banner is closed for good).
//!
//! The Python tests patch `_get_client_ip` and `update_network_security_config` and call a Flask
//! test client. Here the whole app answers on a real config file with a clock that a test owns,
//! and a visitor is a peer address. The fixed values that the tests of Python depend on are in
//! `contract/vectors/gap_system_token.json`: the pair that the check of the config keeps for each
//! input of r200, the limits of the routes, the token info for a token of each length, and what
//! Python answers when the config directory cannot be written. Each test below names the Python
//! tests that it locks.
//!
//! Locks, by the name of the Python test:
//!
//! - r195: `test_non_loopback_returns_403`, `test_non_loopback_with_valid_token_still_403`,
//!   `test_loopback_returns_200`, `test_response_contains_api_token_field`,
//!   `test_token_length_meets_minimum`, `test_two_rotations_produce_different_tokens`,
//!   `test_response_contains_rotated_at_timestamp`,
//!   `test_update_network_security_config_called_with_new_token`,
//!   `test_new_token_persists_to_real_config`,
//!   `test_cache_invalidated_so_is_authorized_uses_new_token`, `test_persist_failure_returns_500`,
//!   `test_persist_failure_response_does_not_contain_token`, `test_rate_limit_decorator_present`
//! - r199: `test_non_loopback_returns_403`, `test_loopback_returns_200`,
//!   `test_required_fields_present`, `test_no_token_response_shape`,
//!   `test_response_never_leaks_api_token`, `test_has_token_true_when_long_enough`,
//!   `test_has_token_false_when_too_short`, the five tests of `TestAgeSecondsCalculation`,
//!   `test_rotation_then_info_returns_recent_rotated_at`,
//!   `test_rotation_persists_token_length_in_info`,
//!   `test_endpoint_has_rate_limit_and_returns_no_token`
//! - r200: the five tests of `TestDirectNormalize`, the three of `TestIncrementalUpdate`, the
//!   three of `TestApiTokenInfoEndpointConsistency`, `test_normalize_is_idempotent` and
//!   `test_cascade_clear_log_includes_specific_marker`
//! - r707: the three tests of `TestDismissEndpoint` that Rust can run,
//!   `test_template_context_contains_flag`, `test_template_outputs_window_variable`,
//!   `test_web_ui_section_field_defaults_false`, `test_config_default_documents_field`,
//!   `test_is_dismissed_checks_injected_flag_first`, `test_set_dismissed_posts_to_server`
//!
//! `test_config_failure_returns_500` makes `get_section` raise, which the Rust config cannot do.
//! The nearest real fault is a config directory that cannot be written, and both servers answer
//! the dismissal with 200 then (the write waits), which `a_failed_write_does_not_fail_the_dismissal`
//! locks. The same fault gives the rotation its 500 in both.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use ai_intervention_agent::assets::embedded::Root;
use ai_intervention_agent::config::Config;
use ai_intervention_agent::config::netsec::validate_network_security;
use ai_intervention_agent::config::paths::DEFAULT_CONFIG_TEMPLATE;
use ai_intervention_agent::web::guard::configured_api_token;
use aiia_contract::vectors::{self, Replay};
use gap_system_support::capture;
use rig::{Rig, START, Setup, TOKEN};
use serde_json::{Map, Value, json};
use tracing::Level;

const ROTATE: &str = "/api/system/rotate-api-token";
const INFO: &str = "/api/system/api-token-info";
const DISMISS: &str = "/api/system/ios-a2hs-dismiss";
const OPEN_INFO: &str = "/api/system/open-config-file/info";
const CONFIG: &str = "config/config.toml";

fn vector() -> Value {
    vectors::load("gap_system_token").expect("load vectors")
}

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

/// The time that the rig started at, moved by `seconds_before` into the past, in the form that
/// the rotation writes: `datetime.isoformat()` with `Z` for `+00:00`.
fn stamp(seconds_before: f64) -> String {
    let micros = ((START - seconds_before) * 1_000_000.0).round() as i64;
    chrono::DateTime::from_timestamp_micros(micros)
        .expect("a time that exists")
        .format("%Y-%m-%dT%H:%M:%S%.6fZ")
        .to_string()
}

fn changes_of(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

/// The answer of a rotation from this computer.
async fn rotate(rig: &Rig) -> Value {
    let reply = rig.local("POST", ROTATE, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

async fn token_info(rig: &Rig) -> Value {
    let reply = rig.local("GET", INFO, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

/// The directory of the config file, made read-only until the guard drops. `None` when this user
/// can write into it anyway (the superuser), and then the fault cannot happen.
struct ReadOnly(PathBuf);

impl ReadOnly {
    fn new(rig: &Rig) -> Option<Self> {
        let dir = rig.tree.path("config");
        let guard = Self(dir.clone());
        fs::set_permissions(&dir, Permissions::from_mode(0o500)).expect("lock the directory");
        if fs::write(dir.join("probe"), "").is_ok() {
            eprintln!("skipped: this user can write into a read-only directory");
            return None;
        }
        Some(guard)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, Permissions::from_mode(0o700));
    }
}

// r195: the rotation

#[tokio::test]
async fn a_visitor_from_the_network_may_not_rotate_the_token() {
    // r195 `test_non_loopback_returns_403`
    let rig = Setup::default().build();
    let reply = rig.remote("POST", ROTATE, &[], "").await;
    assert_eq!(reply.status, 403);
    let body = reply.json();
    assert_eq!(body["success"], json!(false));
    assert!(
        text(&body["error"]).to_lowercase().contains("loopback"),
        "the error must say why: {body}"
    );
}

#[tokio::test]
async fn a_visitor_with_the_valid_token_may_still_not_rotate_the_token() {
    // r195 `test_non_loopback_with_valid_token_still_403`
    let rig = Setup {
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let bearer = format!("Bearer {TOKEN}");
    let reply = rig
        .remote("POST", ROTATE, &[("authorization", &bearer)], "")
        .await;
    assert_eq!(reply.status, 403);
    assert_eq!(
        rig.state.config.snapshot().network_security.api_token,
        TOKEN,
        "nothing is rotated"
    );
}

#[tokio::test]
async fn this_computer_may_rotate_the_token() {
    // r195 `test_loopback_returns_200`
    let rig = Setup::default().build();
    let reply = rig.local("POST", ROTATE, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
}

#[tokio::test]
async fn the_new_token_is_43_url_safe_characters_and_the_time_is_utc() {
    // r195 `test_response_contains_api_token_field`, `test_token_length_meets_minimum` (at least
    // 32 characters) and `test_response_contains_rotated_at_timestamp` (ends in `Z`). The token
    // is `secrets.token_urlsafe(32)`: 32 random bytes in base64url without padding.
    let rig = Setup::default().build();
    let body = rotate(&rig).await;
    let token = body["api_token"].as_str().expect("api_token is a string");
    assert!(token.len() >= 32, "the token is too short: {}", token.len());
    assert_eq!(token.len(), 43);
    assert!(
        token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "not url safe: {token}"
    );
    assert_eq!(body["token_length"], json!(43));
    let rotated_at = text(&body["rotated_at"]);
    assert!(rotated_at.ends_with('Z') || rotated_at.ends_with("+00:00"));
    assert_eq!(rotated_at, stamp(0.0), "the time of the clock of the rig");
}

#[tokio::test]
async fn two_rotations_give_two_different_tokens() {
    // r195 `test_two_rotations_produce_different_tokens`
    let rig = Setup::default().build();
    let first = rotate(&rig).await;
    let second = rotate(&rig).await;
    assert_ne!(first["api_token"], second["api_token"]);
}

#[tokio::test]
async fn the_rotation_changes_the_config_once_and_the_file_has_the_token() {
    // r195 `test_update_network_security_config_called_with_new_token` (one update, with the
    // token that the answer shows) and `test_new_token_persists_to_real_config`
    let rig = Setup::default().build();
    let mut changes = rig.state.config.subscribe();
    let body = rotate(&rig).await;
    let token = text(&body["api_token"]);
    let mut seen = Vec::new();
    while let Ok(change) = changes.try_recv() {
        seen.push(change);
    }
    assert_eq!(seen.len(), 1, "one change of the config");
    assert_eq!(seen[0].config.network_security.api_token, token);
    assert_eq!(
        rig.state.config.snapshot().network_security.api_token,
        token
    );
    let file = rig.config_text(CONFIG);
    assert!(file.contains(token), "the file holds the new token: {file}");
}

#[tokio::test]
async fn after_the_rotation_the_new_token_is_the_one_in_force() {
    // r195 `test_cache_invalidated_so_is_authorized_uses_new_token`: the token that the checks
    // read is the new one at once, so the old token opens nothing and the new one does.
    let rig = Setup {
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let body = rotate(&rig).await;
    let new_token = text(&body["api_token"]).to_owned();
    assert_eq!(configured_api_token(&rig.state), new_token);

    let old = format!("Bearer {TOKEN}");
    let refused = rig
        .remote("GET", OPEN_INFO, &[("authorization", &old)], "")
        .await;
    assert_eq!(refused.status, 403, "the old token must stop at once");
    let new = format!("Bearer {new_token}");
    let allowed = rig
        .remote("GET", OPEN_INFO, &[("authorization", &new)], "")
        .await;
    assert_eq!(allowed.status, 200, "{}", allowed.body);
}

#[tokio::test]
async fn a_failed_write_gives_500_and_names_the_old_token_and_shows_no_new_one() {
    // r195 `test_persist_failure_returns_500` and `test_persist_failure_response_does_not_contain_token`.
    // The Python tests make the update raise. The same answer comes from a config directory that
    // cannot be written, and that is what the vector holds.
    let data = vector();
    let rig = Setup {
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let Some(_read_only) = ReadOnly::new(&rig) else {
        return;
    };
    let reply = rig.local("POST", ROTATE, "").await;
    let fault = &data["persist_fail"];
    assert_eq!(fault["token"], json!(TOKEN), "the recorder used this token");
    assert_eq!(json!(reply.status), fault["rotate"]["status"]);
    assert_eq!(reply.json(), fault["rotate"]["body"]);
    let body = reply.json();
    assert_eq!(body["success"], json!(false));
    assert!(text(&body["error"]).to_lowercase().contains("old token"));
    assert!(body.get("api_token").is_none(), "no new token in a failure");
    assert_eq!(
        rig.state.config.snapshot().network_security.api_token,
        TOKEN,
        "the old token stays in force"
    );
}

#[tokio::test]
async fn the_routes_refuse_calls_after_the_limit_that_python_has() {
    // r195 `test_rate_limit_decorator_present` (5 an hour), r199
    // `test_endpoint_has_rate_limit_and_returns_no_token` (30 a minute), r188
    // `test_post_endpoint_has_rate_limit_decorator` (30) and
    // `test_get_endpoint_has_rate_limit_decorator` (60), r52b `test_rate_limit_present` (30) and
    // the limit of the dismissal (10). Python reads the decorator in the source. The vector holds
    // what Python answers to repeated calls of one client, and Rust must refuse from the same
    // call on, with the same answer.
    let data = vector();
    let mut replay = Replay::new();
    for row in cases(&data, "limits") {
        let rig = Setup::default().build();
        let calls = row["statuses"].as_array().expect("statuses").len();
        let body = if row["body"].is_null() {
            String::new()
        } else {
            row["body"].to_string()
        };
        let mut statuses = Vec::new();
        let mut refused = Value::Null;
        for _ in 0..calls {
            let reply = rig
                .local(text(&row["method"]), text(&row["path"]), &body)
                .await;
            if reply.status == 429 && refused.is_null() {
                refused = reply.json();
            }
            statuses.push(reply.status);
        }
        replay.check("statuses", row, &json!(statuses), &row["statuses"]);
        replay.check("first refusal", row, &refused, &row["refused"]);
    }
    replay.finish("gap_system_token limits");
}

// r199: the token info

#[tokio::test]
async fn a_visitor_from_the_network_may_not_read_the_token_info() {
    // r199 `test_non_loopback_returns_403`
    let rig = Setup::default().build();
    let reply = rig.send("GET", INFO, "10.0.0.5", &[], "").await;
    assert_eq!(reply.status, 403);
    let body = reply.json();
    assert_eq!(body["success"], json!(false));
    assert!(text(&body["error"]).to_lowercase().contains("loopback"));
}

#[tokio::test]
async fn this_computer_may_read_the_token_info() {
    // r199 `test_loopback_returns_200`
    let rig = Setup::default().build();
    let reply = rig.local("GET", INFO, "").await;
    assert_eq!(reply.status, 200);
}

/// An app that holds the section as given. The Python tests stub `get_network_security_config`,
/// so a token that the config layer would drop reaches the route. A handle with no file holds the
/// typed config as it is, and the route must judge the value itself.
fn rig_holding(token: &str, rotated_at: &str) -> Rig {
    let rig = Setup {
        config_file: None,
        ..Setup::default()
    }
    .build();
    let mut config = Config::default();
    config.network_security.api_token = token.to_owned();
    config.network_security.api_token_rotated_at = rotated_at.to_owned();
    rig.state.config.replace(config);
    rig
}

#[tokio::test]
async fn the_token_info_has_the_five_fields_and_says_no_token_for_an_empty_one() {
    // r199 `test_required_fields_present` and `test_no_token_response_shape`
    let rig = rig_holding("", "");
    let body = token_info(&rig).await;
    for key in [
        "success",
        "has_token",
        "token_length",
        "rotated_at",
        "age_seconds",
    ] {
        assert!(body.get(key).is_some(), "response missing field: {key}");
    }
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["has_token"], json!(false));
    assert!(body["token_length"].is_null());
}

#[tokio::test]
async fn the_token_info_never_shows_the_token() {
    // r199 `test_response_never_leaks_api_token`
    let secret = "supersecret-token-do-not-leak-32xx";
    let rig = rig_holding(secret, "");
    let body = token_info(&rig).await;
    assert!(body.get("api_token").is_none());
    for (key, value) in body.as_object().expect("an object") {
        if let Some(shown) = value.as_str() {
            assert!(!shown.contains(secret), "leaked token via field {key}");
        }
    }
}

#[tokio::test]
async fn the_token_info_counts_a_token_from_16_characters() {
    // r199 `test_has_token_true_when_long_enough` and `test_has_token_false_when_too_short`
    let long = token_info(&rig_holding(&"x".repeat(32), "")).await;
    assert_eq!(long["has_token"], json!(true));
    assert_eq!(long["token_length"], json!(32));
    let short = token_info(&rig_holding("too-short", "")).await;
    assert_eq!(short["has_token"], json!(false));
    assert!(short["token_length"].is_null());

    // The edge is in the route and in no Python test. The vector holds what Python answers for
    // a token of each length around it.
    let data = vector();
    let mut replay = Replay::new();
    for row in cases(&data, "info") {
        let length =
            usize::try_from(row["length"].as_u64().expect("a length")).expect("a length that fits");
        let got = token_info(&rig_holding(&"x".repeat(length), "")).await;
        replay.check("body", row, &got, &row["body"]);
    }
    replay.finish("gap_system_token info");
}

#[tokio::test]
async fn the_token_info_gives_the_age_in_whole_seconds_or_null() {
    // r199 `test_empty_rotated_at_yields_null_age`, `test_recent_rotation_yields_small_age`
    // (between 5 and 30, here exactly 10 on a clock that a test sets),
    // `test_90_days_ago_rotation_yields_correct_age` (within a minute of 90 days),
    // `test_future_timestamp_yields_null_age` and `test_malformed_rotated_at_yields_null_age`
    let token = "x".repeat(32);
    let age = |rotated_at: String| {
        let rig = rig_holding(&token, &rotated_at);
        async move { token_info(&rig).await }
    };

    let empty = age(String::new()).await;
    assert_eq!(empty["rotated_at"], json!(""));
    assert!(empty["age_seconds"].is_null());

    let recent = age(stamp(10.0)).await;
    let seconds = recent["age_seconds"].as_i64().expect("an integer");
    assert!((5..=30).contains(&seconds), "{seconds}");
    assert_eq!(seconds, 10);

    let ninety_days = 90 * 86_400;
    let old = age(stamp(f64::from(ninety_days))).await;
    let seconds = old["age_seconds"].as_i64().expect("an integer");
    assert!((i64::from(ninety_days) - 60..=i64::from(ninety_days) + 60).contains(&seconds));
    assert_eq!(seconds, i64::from(ninety_days));

    let future = age(stamp(-86_400.0)).await;
    assert!(
        future["age_seconds"].is_null(),
        "a time in the future is no age, and 0 would say just rotated"
    );

    let malformed = age("not-a-timestamp".to_owned()).await;
    assert!(malformed["age_seconds"].is_null());
}

#[tokio::test]
async fn a_rotation_is_seen_by_the_next_token_info() {
    // r199 `test_rotation_then_info_returns_recent_rotated_at` and
    // `test_rotation_persists_token_length_in_info`
    let rig = Setup::default().build();
    let rotated = rotate(&rig).await;
    let info = token_info(&rig).await;
    assert_eq!(info["rotated_at"], rotated["rotated_at"]);
    let age = info["age_seconds"].as_i64().expect("a young age");
    assert!((0..10).contains(&age), "{age}");
    assert_eq!(info["has_token"], json!(true));
    assert_eq!(
        info["token_length"],
        json!(text(&rotated["api_token"]).chars().count())
    );
}

// r200: the time goes with the token

/// How many of the lines say that the time was cleared with the token.
fn cleared(lines: &[(Level, String)]) -> usize {
    lines
        .iter()
        .filter(|(level, line)| *level == Level::WARN && line.contains("time is cleared"))
        .count()
}

#[test]
fn an_empty_token_clears_the_time_in_the_check_of_the_config() {
    // r200 `TestDirectNormalize`: `test_ghost_state_token_empty_rotated_at_set`,
    // `test_short_token_normalized_to_empty_also_cascades`, `test_whitespace_only_token_cascades`,
    // `test_valid_token_keeps_rotated_at` and `test_empty_token_empty_rotated_at_no_warning`.
    // The warning of Python is Chinese and the one of Rust is English, so what is compared is
    // that the warning comes, once, in the same cases.
    let data = vector();
    let mut replay = Replay::new();
    for case in cases(&data["cascade"], "direct") {
        let (lines, _capture) = capture();
        let checked = validate_network_security(&case["in"]);
        let got = json!({
            "api_token": checked["api_token"],
            "rotated_at": checked["api_token_rotated_at"],
            "cleared_warnings": cleared(&lines.take()),
        });
        let want = json!({
            "api_token": case["api_token"],
            "rotated_at": case["rotated_at"],
            "cleared_warnings": case["cleared_warnings"],
        });
        replay.check(text(&case["test"]), &case["in"], &got, &want);
    }
    replay.finish("gap_system_token cascade direct");
}

#[tokio::test]
async fn an_update_that_empties_the_token_clears_the_time_too() {
    // r200 `TestIncrementalUpdate`: `test_explicit_clear_token_cascades_rotated_at`,
    // `test_explicit_clear_both_no_ghost` and `test_set_short_token_cascades`
    let data = vector();
    let mut replay = Replay::new();
    for case in cases(&data["cascade"], "update") {
        let rig = Setup::default().build();
        let config = &rig.state.config;
        let pair = changes_of(&[
            ("api_token", case["before"]["api_token"].clone()),
            ("api_token_rotated_at", case["before"]["rotated_at"].clone()),
        ]);
        config
            .update("network_security", &pair)
            .expect("set a pair");
        let section = |config: &ai_intervention_agent::config::ConfigHandle| {
            let section = config
                .manager()
                .expect("a manager")
                .get_network_security_config();
            json!({"api_token": section["api_token"], "rotated_at": section["api_token_rotated_at"]})
        };
        replay.check(
            "the pair that was set",
            case,
            &section(config),
            &case["before"],
        );

        let updates = case["updates"].as_object().expect("updates").clone();
        config
            .update("network_security", &updates)
            .expect("the update");
        let want = json!({"api_token": case["api_token"], "rotated_at": case["rotated_at"]});
        replay.check(text(&case["test"]), case, &section(config), &want);
    }
    replay.finish("gap_system_token cascade update");
}

#[tokio::test]
async fn the_token_info_has_no_ghost_after_the_token_is_revoked() {
    // r200 `test_endpoint_returns_consistent_state_after_cascade`
    let rig = Setup::default().build();
    let config = &rig.state.config;
    config
        .update(
            "network_security",
            &changes_of(&[
                ("api_token", json!("z".repeat(32))),
                ("api_token_rotated_at", json!(stamp(45.0 * 86_400.0))),
            ]),
        )
        .expect("a valid pair");
    config
        .update("network_security", &changes_of(&[("api_token", json!(""))]))
        .expect("the token is cleared");
    let body = token_info(&rig).await;
    assert_eq!(body["has_token"], json!(false));
    assert_eq!(body["rotated_at"], json!(""), "no stale ghost");
    assert!(body["age_seconds"].is_null());
}

#[tokio::test]
async fn a_rotation_and_then_a_revocation_leave_the_info_consistent() {
    // r200 `test_rotation_endpoint_then_revoke_cascade` and
    // `test_rotation_endpoint_writes_consistent_pair`
    let rig = Setup::default().build();
    let rotated = rotate(&rig).await;
    let info = token_info(&rig).await;
    assert_eq!(info["has_token"], json!(true));
    assert_ne!(info["rotated_at"], json!(""));
    assert_eq!(
        info["rotated_at"], rotated["rotated_at"],
        "a pair, not cleared"
    );
    assert!(!info["age_seconds"].is_null());

    rig.state
        .config
        .update("network_security", &changes_of(&[("api_token", json!(""))]))
        .expect("the token is cleared");
    let after = token_info(&rig).await;
    assert_eq!(after["has_token"], json!(false));
    assert_eq!(after["rotated_at"], json!(""));
    assert!(after["age_seconds"].is_null());
}

#[test]
fn checking_twice_clears_once_and_warns_once() {
    // r200 `test_normalize_is_idempotent` and `test_cascade_clear_log_includes_specific_marker`
    let data = vector();
    let idempotent = &data["cascade"]["idempotent"];
    let (lines, _capture) = capture();
    let first = validate_network_security(&idempotent["in"]);
    let first_lines = lines.take();
    let second = validate_network_security(&Value::Object(first.clone()));
    let second_lines = lines.take();

    assert_eq!(first["api_token"], second["api_token"]);
    assert_eq!(
        first["api_token_rotated_at"],
        second["api_token_rotated_at"]
    );
    assert_eq!(first["api_token_rotated_at"], json!(""));
    assert_eq!(first["api_token"], idempotent["first"]["api_token"]);
    assert_eq!(
        cleared(&first_lines),
        usize::try_from(
            idempotent["first"]["cleared_warnings"]
                .as_u64()
                .expect("a count")
        )
        .expect("a small count"),
        "the first check warns once"
    );
    assert_eq!(
        cleared(&second_lines),
        usize::try_from(
            idempotent["second"]["cleared_warnings"]
                .as_u64()
                .expect("a count")
        )
        .expect("a small count"),
        "the second check on a clean state does not warn again"
    );
    let joined: Vec<&str> = first_lines.iter().map(|(_, line)| line.as_str()).collect();
    assert!(
        joined.iter().any(|line| line.contains("time is cleared")),
        "the warning must say that the time was cleared: {joined:?}"
    );
}

// r707: the iOS banner is closed for good

fn web_ui_config(extra: &str) -> String {
    format!("[web_ui]\nmystery = 5\nlanguage = \"en\"\n{extra}")
}

#[tokio::test]
async fn the_first_dismissal_sets_the_flag_and_the_section_keeps_its_keys() {
    // r707 `test_first_dismiss_persists_true`: one change of `web_ui` with the flag set. The
    // whole section goes back, so the keys that were there stay.
    let rig = Setup {
        config_text: web_ui_config(""),
        ..Setup::default()
    }
    .build();
    let mut changes = rig.state.config.subscribe();
    let reply = rig.local("POST", DISMISS, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(reply.json()["success"], json!(true));

    let mut seen = Vec::new();
    while let Ok(change) = changes.try_recv() {
        seen.push(change);
    }
    assert_eq!(seen.len(), 1, "one change of the config");
    assert!(seen[0].config.web_ui.ios_a2hs_hint_dismissed);
    let file = rig.config_text(CONFIG);
    assert!(file.contains("ios_a2hs_hint_dismissed = true"), "{file}");
    assert!(file.contains("mystery = 5"), "{file}");
    assert!(file.contains("language = \"en\""), "{file}");
    // The file is patched in place, so it keeps a line whatever memory holds. Memory is the
    // second witness: the section that went back must still have the language that it had.
    assert_eq!(rig.state.config.snapshot().web_ui.language, "en");
}

#[tokio::test]
async fn a_dismissal_that_is_set_already_writes_nothing() {
    // r707 `test_idempotent_when_already_dismissed`: no write and no hot reload
    let rig = Setup {
        config_text: web_ui_config("ios_a2hs_hint_dismissed = true\n"),
        ..Setup::default()
    }
    .build();
    let before = rig.config_text(CONFIG);
    let mut changes = rig.state.config.subscribe();
    let reply = rig.local("POST", DISMISS, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(reply.json()["success"], json!(true));
    assert!(changes.try_recv().is_err(), "the config must not change");
    assert_eq!(
        rig.config_text(CONFIG),
        before,
        "the file must not be written"
    );
}

#[tokio::test]
async fn a_visitor_from_the_network_may_dismiss_the_banner() {
    // r707 `test_non_loopback_origin_allowed`: the banner shows on remote iOS devices
    let rig = Setup::default().build();
    let reply = rig.send("POST", DISMISS, "192.168.1.23", &[], "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(reply.json()["success"], json!(true));
}

#[tokio::test]
async fn a_failed_write_does_not_fail_the_dismissal() {
    // The nearest real case to r707 `test_config_failure_returns_500`, which makes `get_section`
    // raise. A config directory that cannot be written does not fail the dismissal in Python,
    // because the write waits, and the flag is kept in memory. The vector holds that answer.
    let data = vector();
    let rig = Setup::default().build();
    let Some(_read_only) = ReadOnly::new(&rig) else {
        return;
    };
    let reply = rig.local("POST", DISMISS, "").await;
    let fault = &data["persist_fail"]["dismiss"];
    assert_eq!(json!(reply.status), fault["status"]);
    assert_eq!(reply.json(), fault["body"]);
    assert!(rig.state.config.snapshot().web_ui.ios_a2hs_hint_dismissed);
}

#[tokio::test]
async fn the_page_tells_the_script_whether_the_banner_was_closed() {
    // r707 `test_template_context_contains_flag` (a boolean) and
    // `test_template_outputs_window_variable` (the line of the template)
    let rig = Setup::default().build();
    let before = rig.local("GET", "/", "").await;
    assert_eq!(before.status, 200);
    assert!(
        before
            .body
            .contains("window.AIIA_IOS_A2HS_DISMISSED = false;"),
        "the flag is false until the banner is closed"
    );
    let reply = rig.local("POST", DISMISS, "").await;
    assert_eq!(reply.status, 200);
    let after = rig.local("GET", "/", "").await;
    assert!(
        after
            .body
            .contains("window.AIIA_IOS_A2HS_DISMISSED = true;"),
        "the page must carry the flag that the dismissal set"
    );
}

#[test]
fn the_flag_is_false_by_default() {
    // r707 `test_web_ui_section_field_defaults_false`
    assert!(!Config::default().web_ui.ios_a2hs_hint_dismissed);
}

#[test]
fn the_default_config_documents_the_flag() {
    // r707 `test_config_default_documents_field`
    assert!(
        DEFAULT_CONFIG_TEMPLATE.contains("ios_a2hs_hint_dismissed = false"),
        "config.toml.default must document the field"
    );
}

/// The text without any white space, so that the readable script and its minified copy can be
/// asked the same question.
fn squeezed(source: &str) -> String {
    source.split_whitespace().collect()
}

/// The readable script of the package, as the binary holds it. Python reads the same file.
fn readable_script() -> String {
    Root::Static
        .get("js/ios_a2hs_hint.js")
        .expect("the readable script is embedded")
        .text()
        .expect("the script is UTF-8")
        .to_owned()
}

/// The script that a page loads. The server sends the minified copy.
async fn served_script() -> String {
    let rig = Setup::default().build();
    let served = rig.local("GET", "/static/js/ios_a2hs_hint.js", "").await;
    assert_eq!(served.status, 200);
    served.body
}

/// `_isDismissed` in the squeezed text of a script. It ends where `_persistDismissToServer`
/// begins, in the readable file and in the minified one.
fn the_injected_flag_wins(script: &str) {
    let script = squeezed(script);
    let start = script
        .find("function_isDismissed(){")
        .expect("the function _isDismissed");
    let rest = &script[start..];
    let end = rest
        .find("function_persistDismissToServer")
        .expect("the function after _isDismissed");
    let body = &rest[..end];
    let injected = body
        .find("window.AIIA_IOS_A2HS_DISMISSED===true")
        .expect("the function must check the flag that the server injected");
    let storage = body
        .find("localStorage.getItem")
        .expect("the function reads localStorage");
    assert!(
        injected < storage,
        "the injected value must win over localStorage"
    );
}

fn the_dismissal_is_posted(script: &str) {
    let script = squeezed(script);
    assert!(script.contains("fetch(\"/api/system/ios-a2hs-dismiss\",{method:\"POST\""));
    assert!(script.contains("window.AIIA_IOS_A2HS_DISMISSED=true"));
}

#[tokio::test]
async fn the_script_checks_the_injected_flag_first() {
    // r707 `test_is_dismissed_checks_injected_flag_first`. Python reads the readable file of
    // the package, with the pattern `function _isDismissed\(\)\s*\{(.*?)\n  \}`. The binary
    // holds the same bytes. A page loads the minified copy, so that gets the same check. The
    // behavior is locked as well, by the vector `ui_ios_banner` (the scenario `no/flag_true`).
    let source = readable_script();
    let start = source
        .find("function _isDismissed() {")
        .expect("the function _isDismissed");
    let rest = &source[start..];
    let end = rest.find("\n  }").expect("the end of the function");
    let body = &rest[..end];
    let injected = body
        .find("window.AIIA_IOS_A2HS_DISMISSED === true")
        .expect("the function must check the flag that the server injected");
    let storage = body
        .find("localStorage.getItem")
        .expect("the function reads localStorage");
    assert!(
        injected < storage,
        "the injected value must win over localStorage"
    );

    the_injected_flag_wins(&source);
    the_injected_flag_wins(&served_script().await);
}

#[tokio::test]
async fn the_script_posts_the_dismissal_to_the_server() {
    // r707 `test_set_dismissed_posts_to_server`, on the readable file and on the copy that a
    // page loads. The behavior is locked as well, by the vector `ui_ios_banner` (the scenario
    // `dismiss/after_it_shows`).
    let source = readable_script();
    assert!(source.contains("fetch(\"/api/system/ios-a2hs-dismiss\""));
    assert!(source.contains("method: \"POST\""));
    assert!(source.contains("window.AIIA_IOS_A2HS_DISMISSED = true"));

    the_dismissal_is_posted(&source);
    the_dismissal_is_posted(&served_script().await);
}
