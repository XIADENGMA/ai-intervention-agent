//! Replays `contract/vectors/system_obs_common.json.gz`: the small helpers that the observability
//! routes share. Each set is a list of inputs with what Python answered.

use std::net::SocketAddr;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::Config;
use ai_intervention_agent::config::env::{MapEnv, active_web_ui_overrides};
use ai_intervention_agent::logging;
use ai_intervention_agent::web::system_common::{
    compute_age_seconds_from_iso, round_digits, safe_token_age_seconds,
};
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::vectors::{self, Replay};
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

/// The clock of `AppState::for_tests_on` and the `NOW` of the recorder.
const NOW: f64 = 1_700_000_000.0;

fn text(value: &Value) -> &str {
    value.as_str().expect("text")
}

fn load() -> Value {
    vectors::load("system_obs_common").expect("load vectors")
}

fn set<'a>(data: &'a Value, name: &str) -> &'a Vec<Value> {
    data[name].as_array().expect("a set")
}

/// What the recorder writes for a float: the 8 bytes in hex, and one name for every `nan`.
fn bits(value: f64) -> String {
    if value.is_nan() {
        "nan".to_owned()
    } else {
        format!("{:016x}", value.to_bits())
    }
}

fn from_bits(text: &str) -> f64 {
    if text == "nan" {
        return f64::NAN;
    }
    f64::from_bits(u64::from_str_radix(text, 16).expect("hex bits"))
}

#[test]
fn round_matches_python_on_ties_and_neighbours() {
    let data = load();
    let mut replay = Replay::new();
    for case in set(&data, "round") {
        let digits = u32::try_from(case["digits"].as_u64().expect("digits")).expect("small");
        let got = json!(bits(round_digits(from_bits(text(&case["x"])), digits)));
        replay.check("round", case, &got, &case["out"]);
    }
    replay.finish("system_obs_common round");
}

#[test]
fn the_age_of_a_stamp_matches_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in set(&data, "age") {
        let clock = ManualClock::new(case["now"].as_f64().expect("now"));
        let got = compute_age_seconds_from_iso(text(&case["stamp"]), &clock);
        replay.check("age", case, &json!(got), &case["out"]);
    }
    replay.finish("system_obs_common age");
}

#[test]
fn the_age_of_the_token_matches_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in set(&data, "token") {
        let mut config = Config::default();
        config.network_security.api_token = text(&case["token"]).to_owned();
        config.network_security.api_token_rotated_at = text(&case["stamp"]).to_owned();
        let state = AppState::for_tests_on("127.0.0.1", 8081, config);
        assert_eq!(state.clock.unix_seconds(), NOW);
        let got = safe_token_age_seconds(&state);
        replay.check("token", case, &json!(got), &case["out"]);
    }
    replay.finish("system_obs_common token");
}

#[test]
fn the_environment_overrides_match_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in set(&data, "env") {
        let set: std::collections::BTreeMap<String, String> = case["env"]
            .as_object()
            .expect("env")
            .iter()
            .filter_map(|(name, value)| value.as_str().map(|v| (name.clone(), v.to_owned())))
            .collect();
        let got: Map<String, Value> = active_web_ui_overrides(&MapEnv(set));
        replay.check("env", case, &Value::Object(got), &case["out"]);
    }
    replay.finish("system_obs_common env");
}

/// The count of the answer is the limit that the route chose, when the ring holds a full 200.
#[tokio::test]
async fn the_limit_of_recent_logs_matches_python() {
    logging::clear_recent_logs();
    for n in 0..logging::RING_MAXLEN {
        logging::global().record_to_ring(logging::ERROR, "replay", &format!("line {n}"));
    }
    let data = load();
    let mut replay = Replay::new();
    for case in set(&data, "limit") {
        let query = text(&case["query"]);
        let target = if query.is_empty() {
            "/api/system/recent-logs".to_owned()
        } else {
            format!("/api/system/recent-logs?{query}")
        };
        // One state per request keeps the 30 a minute of the route out of the way.
        let app = web::app(AppState::for_tests_on("127.0.0.1", 8081, Config::default()));
        let mut request = Request::builder()
            .uri(target.as_str())
            .header("host", "127.0.0.1:8081")
            .body(Body::empty())
            .expect("request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = app.oneshot(request).await.expect("served");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1 << 22).await.expect("body");
        let body: Value = serde_json::from_slice(&bytes).expect("JSON");
        let got = json!({ "query": query, "status": status, "count": body["count"] });
        replay.check("limit", case, &got, case);
    }
    replay.finish("system_obs_common limit");
    logging::clear_recent_logs();
}
