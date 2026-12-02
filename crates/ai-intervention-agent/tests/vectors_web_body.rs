//! Replays `contract/vectors/web_body.json`, recorded from `_request_body.py`.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::web::body::{
    OptionalJsonObject, RequiredJsonObject, fields_that_are_not_text, invalid_value_response,
    normalize_line_breaks, request_too_large_response,
};
use ai_intervention_agent::web::environ::{RequestFacts, RequestView};
use ai_intervention_agent::web::messages::detect_request_lang;
use aiia_contract::vectors::{self, Replay};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// What the request pipeline gives a route, without the checks of the pipeline.
async fn with_facts(mut req: Request, next: Next) -> Response {
    let peer: SocketAddr = "127.0.0.1:50000".parse().expect("peer");
    let view =
        RequestView::new(req.method(), req.uri(), req.headers(), peer).expect("request target");
    req.extensions_mut().insert(RequestFacts {
        client_ip: view.remote_addr.clone(),
        connection_ip: view.remote_addr.clone(),
        view: Arc::new(view),
        visitor_is_hidden: false,
        csp_nonce: String::new(),
        limiter_key: String::new(),
    });
    next.run(req).await
}

async fn required(RequiredJsonObject(object): RequiredJsonObject) -> Response {
    axum::Json(Value::Object(object)).into_response()
}

async fn optional(OptionalJsonObject(object): OptionalJsonObject) -> Response {
    axum::Json(Value::Object(object)).into_response()
}

fn router() -> Router {
    Router::new()
        .route("/required", post(required))
        .route("/optional", post(optional))
        .layer(from_fn(with_facts))
}

async fn text_of(response: Response) -> (StatusCode, String, String) {
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        content_type,
        String::from_utf8(bytes.to_vec()).expect("utf-8 answer"),
    )
}

async fn read(path: &str, case: &Value, bytes: Vec<u8>) -> Value {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_LENGTH, bytes.len().to_string());
    if let Some(content_type) = case["content_type"].as_str() {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    if let Some(language) = case["language"].as_str() {
        builder = builder.header(header::ACCEPT_LANGUAGE, language);
    }
    let request = builder.body(Body::from(bytes)).expect("request");
    let response = router().oneshot(request).await.expect("served");
    let (status, _, text) = text_of(response).await;
    let parsed: Value = serde_json::from_str(&text).expect("an answer in JSON");
    if status == StatusCode::OK {
        json!({ "ok": parsed })
    } else {
        assert_eq!(status, StatusCode::BAD_REQUEST, "{text}");
        json!({ "error": parsed["error"], "message": parsed["message"] })
    }
}

#[tokio::test]
async fn the_two_body_readers_accept_and_refuse_what_python_did() {
    let data = vectors::load("web_body").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "bodies") {
        let bytes = STANDARD
            .decode(case["b64"].as_str().expect("b64"))
            .expect("base64");
        let input = json!({
            "note": case["note"],
            "content_type": case["content_type"],
            "language": case["language"],
        });
        let got = read("/required", case, bytes.clone()).await;
        replay.check("require_json_object", &input, &got, &case["require"]);
        let got = read("/optional", case, bytes).await;
        replay.check("optional_json_object", &input, &got, &case["optional"]);
    }
    replay.finish("web_body bodies");
}

#[tokio::test]
async fn the_413_answer_names_the_limit_that_python_named() {
    let data = vectors::load("web_body").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "too_large") {
        let lang = detect_request_lang(case["language"].as_str(), "auto");
        let response = request_too_large_response(
            case["path"].as_str().expect("path"),
            case["content_length"].as_u64(),
            lang,
        );
        let (status, content_type, text) = text_of(response).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        let got = if content_type.starts_with("text/html") {
            json!({ "page": true })
        } else {
            json!({
                "status": status.as_u16(),
                "content_type": content_type,
                "raw": text,
            })
        };
        replay.check("request_too_large_response", case, &got, &case["out"]);
    }
    replay.finish("web_body too_large");
}

#[test]
fn only_values_that_are_present_and_not_text_are_named() {
    let data = vectors::load("web_body").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "not_text") {
        let values: &Map<String, Value> = case["values"].as_object().expect("values");
        let pairs: Vec<(&str, Option<&Value>)> = values
            .iter()
            .map(|(name, value)| (name.as_str(), Some(value)))
            .collect();
        let got = json!(fields_that_are_not_text(&pairs));
        replay.check("fields_that_are_not_text", case, &got, &case["out"]);
    }
    replay.finish("web_body not_text");
}

#[test]
fn only_the_carriage_return_changes_in_a_line_break() {
    let data = vectors::load("web_body").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "line_breaks") {
        let got = json!(normalize_line_breaks(case["text"].as_str().expect("text")));
        replay.check("normalize_line_breaks", case, &got, &case["out"]);
    }
    replay.finish("web_body line_breaks");
}

#[tokio::test]
async fn the_invalid_value_answer_names_each_field_once_in_order() {
    let data = vectors::load("web_body").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "invalid_value") {
        let fields: Vec<String> = case["fields"]
            .as_array()
            .expect("fields")
            .iter()
            .map(|field| field.as_str().expect("field").to_owned())
            .collect();
        let lang = detect_request_lang(case["language"].as_str(), "auto");
        let (status, content_type, text) = text_of(invalid_value_response(&fields, lang)).await;
        let got = json!({
            "status": status.as_u16(),
            "content_type": content_type,
            "raw": text,
        });
        replay.check("invalid_value_response", case, &got, &case["out"]);
    }
    replay.finish("web_body invalid_value");
}
