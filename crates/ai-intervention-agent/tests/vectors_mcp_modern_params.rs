//! Replays `contract/vectors/mcp_modern_params.json.gz`: how a request of the 2026-07-28 era is
//! checked after its envelope, the text of each failure, and what the handler reads from params
//! that pass.

use ai_intervention_agent::mcp::modern::params::{Checked, Parsed, check};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

/// What the recorder wrote as `read`: the same keys in the same order.
fn read(method: &str, parsed: &Parsed) -> Value {
    let level = parsed
        .level
        .map_or(Value::Null, |level| json!(format!("{level:?}").to_lowercase()));
    let mut read = Map::new();
    read.insert("token".to_owned(), parsed.token.clone().unwrap_or(Value::Null));
    read.insert("level".to_owned(), level);
    match method {
        "tools/call" | "prompts/get" => {
            read.insert("name".to_owned(), json!(parsed.name));
            read.insert(
                "arguments".to_owned(),
                parsed
                    .arguments
                    .clone()
                    .map_or(Value::Null, Value::Object),
            );
        }
        "resources/read" => {
            read.insert("uri".to_owned(), json!(parsed.uri));
        }
        "subscriptions/listen" => {
            read.insert("notifications".to_owned(), parsed.filter.honored());
        }
        _ => {}
    }
    Value::Object(read)
}

#[test]
fn the_checks_of_the_params_match_python() {
    let data = vectors::load("mcp_modern_params").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let method = case["method"].as_str().expect("method");
        let params = case["in"].as_object().expect("params object");
        let (got, got_read) = match check(method, params) {
            Checked::Ok(parsed) => (json!("OK"), Some(read(method, &parsed))),
            Checked::NotFound => (json!("NOT_FOUND"), None),
            Checked::State => (json!("STATE"), None),
            Checked::Invalid(text) => (json!(text), None),
        };
        let input = json!({"method": method, "params": params});
        replay.check("outcome", &input, &got, &case["out"]);
        if let Some(want_read) = case.get("read") {
            replay.check(
                "read",
                &input,
                &got_read.unwrap_or(Value::Null),
                want_read,
            );
        }
    }
    replay.finish("mcp_modern_params");
}
