//! Replays `contract/vectors/mcp_pyerror.json.gz`: the error text of a bad tool call.

use ai_intervention_agent::mcp::pyerror::validation_error_text;
use ai_intervention_agent::mcp::tool::{CALL_TITLE, check_arguments};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn tool_argument_errors_match_python() {
    let data = vectors::load("mcp_pyerror").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let arguments = case["in"].as_object().expect("arguments object");
        let got = match check_arguments(arguments) {
            Ok(()) => "OK".to_string(),
            Err(errors) => validation_error_text(CALL_TITLE, &errors),
        };
        replay.check("arguments", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("mcp_pyerror");
}
