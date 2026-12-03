//! Replays `contract/vectors/service_client.json`: the checks that the service manager makes on
//! the Web UI over HTTP.
//!
//! The recorder feeds real `httpx` responses to the Python functions. A replay hands the same
//! status, headers and body to the Rust ones, either directly or through a server that answers
//! with them, and compares the result and the lines that were logged.

mod service_support;

use ai_intervention_agent::mcp::web_client::{HttpError, HttpErrorKind, Reply, WebClient};
use ai_intervention_agent::service::client::{
    Checks, body_preview, others_still_use_web_ui, reported_version, transport_failure,
    update_web_content,
};
use ai_intervention_agent::service::error::ServiceError;
use ai_intervention_agent::service::version::HealthNotes;
use aiia_contract::vectors::{self, Replay};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use service_support::{Canned, MANAGER, Scripted, capture_lines, taken, target_at};

/// The status, the body and the header that a recorded response had.
fn reply_of(case: &Value) -> Reply {
    let body = match case.get("body_b64") {
        Some(encoded) => STANDARD
            .decode(encoded.as_str().expect("base64 text"))
            .expect("valid base64"),
        None => case["body"]
            .as_str()
            .expect("body text")
            .as_bytes()
            .to_vec(),
    };
    Reply {
        status: u16::try_from(case["status"].as_u64().expect("status")).expect("a status"),
        body,
        retry_after: None,
    }
}

fn canned_of(case: &Value) -> Canned {
    let reply = reply_of(case);
    let mut canned = Canned::new(reply.status, reply.body);
    if let Some(headers) = case.get("headers").and_then(Value::as_object) {
        for (name, value) in headers {
            canned.headers.push((
                name.clone(),
                value.as_str().expect("header text").to_owned(),
            ));
        }
    }
    canned
}

fn outcome(result: &Result<(), ServiceError>) -> Value {
    match result {
        Ok(()) => json!({"ok": true}),
        Err(error) => json!({"error": {
            "class": error.class_name(),
            "code": error.code,
            "message": error.message,
        }}),
    }
}

#[test]
fn a_body_preview_matches_python() {
    let data = vectors::load("service_client").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["preview"].as_array().expect("cases") {
        let got = json!(body_preview(&reply_of(case)));
        replay.check("body preview", &case["body"], &got, &case["out"]);
    }
    replay.finish("service_client preview");
}

#[test]
fn the_reported_version_matches_python() {
    let data = vectors::load("service_client").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["version"].as_array().expect("cases") {
        replay.check(
            "reported version",
            &json!([case["status"], case.get("body"), case.get("body_b64")]),
            &reported_version(&reply_of(case)),
            &case["out"],
        );
    }
    replay.finish("service_client version");
}

#[test]
fn the_verdict_and_its_note_match_python() {
    let data = vectors::load("service_client").expect("load vectors");
    let mut replay = Replay::new();
    let http = WebClient::new().expect("client");
    let target = target_at(8080);
    for case in data["verdict"].as_array().expect("cases") {
        let ours = case["ours"].as_str().expect("ours");
        let notes = HealthNotes::new();
        let checks = Checks {
            http: &http,
            notes: &notes,
            own_version: ours,
        };
        let (lines, guard) = capture_lines(&[MANAGER]);
        let verdict = checks.is_this_web_ui(
            &target,
            &reply_of(case),
            case["warn"].as_bool().expect("warn"),
        );
        drop(guard);
        let got = json!({"out": verdict, "lines": taken(&lines)});
        let want = json!({"out": case["out"], "lines": case["lines"]});
        replay.check(
            "is this web ui",
            &json!([
                case["status"],
                case.get("body"),
                case.get("body_b64"),
                ours,
                case["warn"]
            ]),
            &got,
            &want,
        );
    }
    replay.finish("service_client verdict");
}

#[test]
fn the_count_of_leases_matches_python() {
    let data = vectors::load("service_client").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["leases"].as_array().expect("cases") {
        let got = json!(others_still_use_web_ui(Some(&case["in"])));
        replay.check(
            "others still use the web ui",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    replay.finish("service_client leases");
}

#[tokio::test]
async fn the_idle_check_matches_python() {
    let data = vectors::load("service_client").expect("load vectors");
    let mut replay = Replay::new();
    let server = Scripted::start().await;
    let target = server.target();
    let http = WebClient::new().expect("client");
    let notes = HealthNotes::new();
    let checks = Checks {
        http: &http,
        notes: &notes,
        own_version: "1.9.2",
    };
    for case in data["idle"].as_array().expect("cases") {
        server.script(canned_of(case));
        let before = server.seen().len();
        let answer = checks.no_task_is_open(&target).await;
        let seen: Vec<Value> = server.seen()[before..]
            .iter()
            .map(|request| json!([request.path, 5]))
            .collect();
        let got = json!({"out": answer, "asked": seen});
        let want = json!({"out": case["out"], "asked": case["asked"]});
        replay.check(
            "no task is open",
            &json!([case["status"], case["body"]]),
            &got,
            &want,
        );
    }
    replay.finish("service_client idle");
}

/// Python wrote the address of its own configuration. The server of a replay listens on a port
/// of its own, so the port is put back to the recorded one before the lines are compared.
fn with_recorded_port(lines: Value, port: u16) -> Value {
    let from = format!("127.0.0.1:{port}");
    let lines = lines.as_array().expect("lines");
    Value::Array(
        lines
            .iter()
            .map(|line| {
                json!([
                    line[0],
                    line[1]
                        .as_str()
                        .expect("text")
                        .replace(&from, "127.0.0.1:8080")
                ])
            })
            .collect(),
    )
}

#[tokio::test]
async fn updating_the_content_matches_python() {
    let data = vectors::load("service_client").expect("load vectors");
    let mut replay = Replay::new();
    let server = Scripted::start().await;
    let target = server.target();
    let http = WebClient::new().expect("client");
    for case in data["update"].as_array().expect("cases") {
        let input = &case["in"];
        server.script(canned_of(&case["reply"]));
        let before = server.seen().len();
        let (lines, guard) = capture_lines(&[MANAGER]);
        let result = update_web_content(
            &http,
            &target,
            input["summary"].as_str().expect("summary"),
            input["options"].as_array().map(Vec::as_slice),
            input["task_id"].as_str(),
            input["auto_resubmit_timeout"].as_i64().expect("timeout"),
        )
        .await;
        drop(guard);
        let seen = server.seen();
        let request = &seen[before..];
        let posted = match request {
            [only] => json!({
                "method": only.method,
                "url": format!("http://127.0.0.1:8080{}", only.path),
                "json": serde_json::from_slice::<Value>(&only.body).unwrap_or(Value::Null),
            }),
            other => json!({"requests": other.len()}),
        };
        let got = json!({
            "out": outcome(&result),
            "lines": with_recorded_port(taken(&lines), server.port),
            "posted": posted,
        });
        let want = json!({
            "out": case["out"],
            "lines": case["lines"],
            "posted": {
                "method": "POST",
                "url": case["posted"]["url"],
                "json": case["posted"]["json"],
            },
        });
        replay.check(
            "update web content",
            &json!([input, case["reply"]]),
            &got,
            &want,
        );
    }
    replay.finish("service_client update");
}

fn kind_of(name: &str) -> HttpErrorKind {
    match name {
        "ConnectError" => HttpErrorKind::Connect,
        "ConnectTimeout" => HttpErrorKind::ConnectTimeout,
        "ReadTimeout" | "WriteTimeout" | "PoolTimeout" => HttpErrorKind::ReadTimeout,
        "RemoteProtocolError" | "ReadError" => HttpErrorKind::Protocol,
        _ => HttpErrorKind::Other,
    }
}

#[test]
fn a_failed_request_becomes_the_error_that_python_raised() {
    let data = vectors::load("service_client").expect("load vectors");
    let mut replay = Replay::new();
    let target = target_at(8080);
    for case in data["failures"].as_array().expect("cases") {
        let error = HttpError {
            kind: kind_of(case["kind"].as_str().expect("kind")),
            message: case["message"].as_str().expect("message").to_owned(),
        };
        let (lines, guard) = capture_lines(&[MANAGER]);
        let failure = transport_failure(&error, "http://127.0.0.1:8080/api/update", &target);
        drop(guard);
        let got = json!({"out": outcome(&Err(failure)), "lines": taken(&lines)});
        // The recorded lines start with the one that `update_web_content` writes before it sends.
        let recorded = case["lines"].as_array().expect("lines");
        let want = json!({"out": case["out"], "lines": &recorded[1..]});
        replay.check("failed request", &case["kind"], &got, &want);
    }
    replay.finish("service_client failures");
}

/// A request that cannot connect, and one that is not answered in time, end in the errors that
/// the recorder saw for `ConnectError` and `ReadTimeout`.
#[tokio::test]
async fn a_dead_port_and_a_silent_server_end_in_the_recorded_errors() {
    let data = vectors::load("service_client").expect("load vectors");
    let failures = data["failures"].as_array().expect("cases");
    let recorded = |kind: &str| -> Value {
        failures
            .iter()
            .find(|case| case["kind"] == kind)
            .expect("a recorded case")
            .clone()
    };
    let http = WebClient::new().expect("client");

    // A port that was free a moment ago and nobody listens on.
    let probe = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let dead = probe.local_addr().expect("address").port();
    drop(probe);
    let mut target = target_at(dead);
    let (lines, guard) = capture_lines(&[MANAGER]);
    let result = update_web_content(&http, &target, "hello", None, None, 240).await;
    drop(guard);
    let want = recorded("ConnectError");
    assert_eq!(outcome(&result), want["out"]);
    let lines = with_recorded_port(taken(&lines), dead);
    let tail = lines.as_array().expect("lines").last().cloned();
    assert_eq!(
        tail.as_ref(),
        want["lines"].as_array().and_then(|l| l.last())
    );

    // The recorder set a timeout of 30 seconds. The replay uses one second, and the line that
    // names the seconds is checked against the text that Python would write for one.
    let server = Scripted::start().await;
    let mut slow = Canned::new(200, r#"{"status":"success"}"#);
    slow.delay = std::time::Duration::from_secs(3);
    server.script(slow);
    target = server.target();
    target.timeout = std::time::Duration::from_secs(1);
    let (lines, guard) = capture_lines(&[MANAGER]);
    let result = update_web_content(&http, &target, "hello", None, None, 240).await;
    drop(guard);
    let want = recorded("ReadTimeout");
    assert_eq!(outcome(&result), want["out"]);
    let lines = taken(&lines);
    let last = lines.as_array().expect("lines").last().expect("a line");
    assert_eq!(last, &json!(["error", "更新内容超时 (1秒)"]));
}
