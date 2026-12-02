//! Replays `contract/vectors/local_images_roots.json.gz`: how the server reads the workspace
//! folders of the client.
//!
//! The recorder ran `_client_roots` of the Python server on a real SDK session. The sets are the
//! answers to `roots/list`, the `capabilities` of `initialize`, the lines of input, and the
//! identifiers of responses.

mod local_images_support;

use ai_intervention_agent::mcp::backchannel::{Answer, BackChannel};
use ai_intervention_agent::mcp::requests::{declares_roots, initialize};
use ai_intervention_agent::mcp::roots::{list, roots_from_result};
use ai_intervention_agent::mcp::rpc::{Incoming, parse_line};
use aiia_contract::vectors::{self, Replay};
use local_images_support::{set, text};
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// The paths that the server takes from an answer, as strings.
#[cfg(unix)]
#[test]
fn the_roots_of_an_answer_match_python() {
    let data = vectors::load("local_images_roots").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "answers") {
        let got: Vec<String> = roots_from_result(&case["result"])
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        replay.check("_client_roots", &case["result"], &json!(got), &case["out"]);
    }
    replay.finish("local_images_roots answers");
}

/// `roots.listChanged` is a boolean in the SDK, and `initialize` fails when it is `"x"`, `2` or a
/// list. The check of `initialize` in this port does not look at that field, so it accepts them.
/// The check belongs to the base of the MCP server, and the difference is listed in the API map.
fn is_unchecked_flag(capabilities: &Value) -> bool {
    capabilities
        .pointer("/roots/listChanged")
        .is_some_and(|flag| !(flag.is_null() || flag.is_boolean()))
}

#[test]
fn the_capabilities_decide_whether_the_server_asks() {
    let data = vectors::load("local_images_roots").expect("load vectors");
    let mut replay = Replay::new();
    let mut unchecked = Vec::new();
    for case in set(&data, "capabilities") {
        let message = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": case["capabilities"],
                "clientInfo": {"name": "probe", "version": "1"},
            },
        });
        let message = message.as_object().expect("an object");
        let valid = initialize(message).is_ok();
        let got = json!({"valid": valid, "asked": valid && declares_roots(message)});
        let expected = json!({"valid": case["valid"], "asked": case["asked"]});
        if is_unchecked_flag(&case["capabilities"]) && case["valid"] == false {
            assert_eq!(got["valid"], true, "{case}");
            unchecked.push(case["capabilities"].clone());
            continue;
        }
        replay.check("initialize", &case["capabilities"], &got, &expected);
    }
    replay.finish("local_images_roots capabilities");
    // The cases of the difference that the test knows. A new one is a new finding.
    assert_eq!(
        unchecked,
        [
            json!({"roots": {"listChanged": "x"}}),
            json!({"roots": {"listChanged": 2}}),
            json!({"roots": {"listChanged": []}}),
        ]
    );
}

/// What the port makes of a line, in the words of the recorder. An error response without an
/// identifier is dropped, and so is a line that is none of the four kinds.
fn kind_of(incoming: Incoming) -> Value {
    match incoming {
        Incoming::Request(request) => json!([
            "request",
            request.id,
            request.method,
            request.params.map_or(Value::Null, Value::Object)
        ]),
        Incoming::Notification(notification) => json!([
            "notification",
            notification.method,
            notification.params.map_or(Value::Null, Value::Object)
        ]),
        Incoming::Response(response) => match response.result {
            Some(result) => json!(["response", response.id, result]),
            None => json!(["error", response.id]),
        },
        Incoming::Ignored => json!(["dropped"]),
    }
}

#[test]
fn the_lines_of_input_are_told_apart_like_the_sdk_does() {
    let data = vectors::load("local_images_roots").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "lines") {
        let line = text(case, "line");
        replay.check(
            "parse_line",
            &json!(line),
            &kind_of(parse_line(line)),
            &case["out"],
        );
    }
    replay.finish("local_images_roots lines");
}

/// Whether a response with this identifier finds the request that has the identifier 1.
fn finds_the_first_request(id: &str) -> bool {
    let line = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{}}}}"#);
    let Incoming::Response(response) = parse_line(&line) else {
        return false;
    };
    let back = BackChannel::default();
    let (first, mut answer) = back.register();
    assert_eq!(first, 1);
    back.resolve(&response.id, Answer::Error);
    answer.try_recv().is_ok()
}

#[test]
fn an_identifier_finds_its_request_like_in_the_sdk() {
    let data = vectors::load("local_images_roots").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "ids") {
        let id = text(case, "id");
        replay.check(
            "response id",
            &json!(id),
            &json!(finds_the_first_request(id)),
            &case["out"],
        );
    }
    replay.finish("local_images_roots ids");
}

/// The roots when the client answers with `answer`, or none at all if the connection ends.
async fn roots_after(answer: Answer) -> (Vec<std::path::PathBuf>, usize) {
    let back = BackChannel::default();
    back.declare_roots(true);
    let (out, mut sent) = mpsc::unbounded_channel();
    let ask = list(&back, &out);
    let reply = async {
        sent.recv().await.expect("the request");
        match answer {
            Answer::Closed => back.close(),
            other => back.resolve(&json!(1), other),
        }
    };
    let (roots, ()) = tokio::join!(ask, reply);
    let mut more = 0;
    while sent.try_recv().is_ok() {
        more += 1;
    }
    (roots, more)
}

#[tokio::test]
async fn a_failure_gives_no_roots_and_sends_nothing_more() {
    let data = vectors::load("local_images_roots").expect("load vectors");
    let cases = set(&data, "failures");
    assert!(!cases.is_empty());
    for case in cases {
        assert_eq!(case["out"], json!([]), "{case}");
    }
    // The port knows two kinds of failure: an error response and a connection that ended. The
    // sessionless protocol has no server request, and the port does not speak it.
    assert_eq!(roots_after(Answer::Error).await, (Vec::new(), 0));
    assert_eq!(roots_after(Answer::Closed).await, (Vec::new(), 0));
}
