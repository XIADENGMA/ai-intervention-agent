//! Replays `contract/vectors/mcp_pyrepr.json`: Python's `repr`, `str`, `bool` and type names.

use ai_intervention_agent::mcp::pyrepr::{repr, to_str, truthy, type_name};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn printing_matches_python() {
    let data = vectors::load("mcp_pyrepr").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["values"].as_array().expect("values") {
        let input = &case["in"];
        replay.check("repr", input, &json!(repr(input)), &case["repr"]);
        replay.check("str", input, &json!(to_str(input)), &case["str"]);
        replay.check("bool", input, &json!(truthy(input)), &case["bool"]);
        replay.check("type", input, &json!(type_name(input)), &case["type"]);
    }
    replay.finish("mcp_pyrepr");
}
