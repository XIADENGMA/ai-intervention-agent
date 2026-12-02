//! Replays `contract/vectors/web_limiter.json.gz`, recorded from `web_ui_rate_limiter.py` with a
//! clock that the recorder moves.

use ai_intervention_agent::web::limiter::{Decision, Limiter, Policy, too_many_requests};
use aiia_contract::vectors::{self, Replay};
use axum::body::to_bytes;
use axum::http::header;
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// The limits of a route are `&'static str`, so the test lists the ones that the recorder uses.
fn policy(name: &str) -> Policy {
    match name {
        "default" => Policy::Default,
        "exempt" => Policy::Exempt,
        "1 per second" => Policy::Per("1 per second"),
        "2 per second" => Policy::Per("2 per second"),
        "10 per second" => Policy::Per("10 per second"),
        "5 per minute" => Policy::Per("5 per minute"),
        "30 per minute" => Policy::Per("30 per minute"),
        "60 per minute" => Policy::Per("60 per minute"),
        "1 per hour" => Policy::Per("1 per hour"),
        "3 per hour" => Policy::Per("3 per hour"),
        other => panic!("the vector holds a limit that the test does not know: {other}"),
    }
}

fn decision_json(decision: Option<Decision>) -> Value {
    decision.map_or(Value::Null, |d| {
        json!({
            "allowed": d.allowed,
            "limit": d.limit,
            "remaining": d.remaining,
            "reset_at": d.reset_at,
            "retry_after": d.retry_after,
        })
    })
}

#[test]
fn every_request_of_a_run_gets_the_decision_python_gave() {
    let data = vectors::load("web_limiter").expect("load vectors");
    let mut replay = Replay::new();
    let mut requests = 0;
    for run in cases(&data, "runs") {
        let limiter = Limiter::new();
        for (index, request) in run.as_array().expect("run").iter().enumerate() {
            let scope = u32::try_from(request["scope"].as_u64().expect("scope")).expect("scope");
            let got = decision_json(limiter.check(
                scope,
                request["client"].as_str().expect("client"),
                policy(request["policy"].as_str().expect("policy")),
                request["t"].as_f64().expect("time"),
            ));
            let input = json!({
                "index": index,
                "t": request["t"],
                "client": request["client"],
                "scope": request["scope"],
                "policy": request["policy"],
            });
            replay.check("_check_limits", &input, &got, &request["decision"]);
            let status = if got["allowed"] == json!(false) {
                429
            } else {
                200
            };
            replay.check("status", &input, &json!(status), &request["status"]);
            requests += 1;
        }
    }
    assert!(requests > 3000, "only {requests} requests were replayed");
    replay.finish("web_limiter runs");
}

#[test]
fn the_decision_to_report_is_chosen_like_python_does() {
    let data = vectors::load("web_limiter").expect("load vectors");
    let mut replay = Replay::new();
    let decision = |values: &Value| Decision {
        allowed: values[0].as_bool().expect("allowed"),
        limit: 1,
        remaining: u32::try_from(values[1].as_u64().expect("remaining")).expect("remaining"),
        reset_at: values[2].as_u64().expect("reset_at"),
        retry_after: 1,
    };
    for case in cases(&data, "ranking") {
        let got =
            json!(decision(&case["candidate"]).more_limiting_than(&decision(&case["current"])));
        replay.check("_is_more_limiting", case, &got, &case["out"]);
    }
    replay.finish("web_limiter ranking");
}

#[tokio::test]
async fn the_refusal_has_the_status_type_and_text_of_python() {
    let data = vectors::load("web_limiter").expect("load vectors");
    let response = too_many_requests();
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let got = json!({
        "status": status,
        "content_type": content_type,
        "raw": String::from_utf8(bytes.to_vec()).expect("utf-8"),
    });
    let mut replay = Replay::new();
    replay.check("too_many_requests", &json!(null), &got, &data["refusal"]);
    replay.finish("web_limiter refusal");
}
