//! Replays `contract/vectors/web_headers.json.gz`, recorded from the `after_request` hooks of
//! the security mixin, the rate limiter and Flask-Compress.

use ai_intervention_agent::web::environ::RequestView;
use ai_intervention_agent::web::headers::{
    add_rate_limit_headers, add_security_headers, add_vary_accept_encoding,
};
use ai_intervention_agent::web::limiter::Decision;
use aiia_contract::vectors::{self, Replay};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn response(status: &Value) -> Response {
    StatusCode::from_u16(u16::try_from(status.as_u64().expect("status")).expect("status"))
        .expect("status code")
        .into_response()
}

/// The headers by name, sorted, as the recorder writes them.
fn headers_of(response: &Response) -> Value {
    let mut sorted: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                value.to_str().expect("text header").to_owned(),
            )
        })
        .collect();
    sorted.sort();
    Value::Object(
        sorted
            .into_iter()
            .map(|(name, value)| (name, Value::String(value)))
            .collect::<Map<String, Value>>(),
    )
}

#[test]
fn the_security_headers_and_the_cache_policy_are_the_ones_of_python() {
    let data = vectors::load("web_headers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "security") {
        let target = case["target"].as_str().expect("target");
        let uri: Uri = target.parse().expect("a request target");
        let view = RequestView::new(
            &Method::GET,
            &uri,
            &HeaderMap::new(),
            "127.0.0.1:1".parse().expect("peer"),
        )
        .expect("view");
        let mut answer = response(&case["status"]);
        add_security_headers(&mut answer, case["nonce"].as_str().unwrap_or(""), &view);
        replay.check(
            "add_security_headers",
            case,
            &headers_of(&answer),
            &case["out"],
        );
    }
    replay.finish("web_headers security");
}

#[test]
fn the_rate_limit_headers_follow_the_decision_and_keep_a_retry_after() {
    let data = vectors::load("web_headers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "rate_limit") {
        let decision = case["decision"].as_object().map(|d| Decision {
            allowed: d["allowed"].as_bool().expect("allowed"),
            limit: u32::try_from(d["limit"].as_u64().expect("limit")).expect("limit"),
            remaining: u32::try_from(d["remaining"].as_u64().expect("remaining")).expect("left"),
            reset_at: d["reset_at"].as_u64().expect("reset_at"),
            retry_after: d["retry_after"].as_u64().expect("retry_after"),
        });
        let mut answer = response(&case["status"]);
        if let Some(before) = case["retry_after_before"].as_str() {
            answer.headers_mut().insert(
                header::RETRY_AFTER,
                HeaderValue::from_str(before).expect("header value"),
            );
        }
        add_rate_limit_headers(&mut answer, decision);
        replay.check(
            "_aiia_add_rate_limit_headers",
            case,
            &headers_of(&answer),
            &case["out"],
        );
    }
    replay.finish("web_headers rate_limit");
}

#[test]
fn vary_gets_accept_encoding_and_keeps_only_its_first_line() {
    let data = vectors::load("web_headers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "vary") {
        let mut answer = response(&case["status"]);
        for line in case["before"].as_array().expect("before") {
            answer.headers_mut().append(
                header::VARY,
                HeaderValue::from_str(line.as_str().expect("line")).expect("header value"),
            );
        }
        add_vary_accept_encoding(&mut answer);
        let got: Vec<&str> = answer
            .headers()
            .get_all(header::VARY)
            .iter()
            .map(|value| value.to_str().expect("text header"))
            .collect();
        replay.check("Compress.after_request", case, &json!(got), &case["out"]);
    }
    replay.finish("web_headers vary");
}
