//! Replays `contract/vectors/mcp_pyjson.json`: `json.dumps` with every mix of `ensure_ascii` and
//! `indent`.
//!
//! The MCP process prints the info resource and `--print-config` with the one writer in
//! `config::pyjson`, which also writes the config file. The vectors of the config manager cover
//! the indented form on its own. These cover the other forms and the characters that need an
//! escape.

use ai_intervention_agent::config::pyjson::{dumps, dumps_indent2, dumps_indented};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn json_text_matches_python() {
    let data = vectors::load("mcp_pyjson").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["values"].as_array().expect("values") {
        let value = &case["in"];
        for form in case["forms"].as_array().expect("forms") {
            let ensure_ascii = form["ensure_ascii"].as_bool().expect("ensure_ascii");
            let indent = form["indent"]
                .as_u64()
                .map(|width| usize::try_from(width).expect("an indent that fits the platform"));
            let (what, got) = match indent {
                None => (
                    format!("dumps ensure_ascii={ensure_ascii}"),
                    dumps(value, ensure_ascii),
                ),
                Some(width) => (
                    format!("dumps ensure_ascii={ensure_ascii} indent={width}"),
                    dumps_indented(value, ensure_ascii, width),
                ),
            };
            replay.check(&what, value, &json!(got), &form["out"]);
            if indent == Some(2) && !ensure_ascii {
                replay.check(
                    "dumps_indent2",
                    value,
                    &json!(dumps_indent2(value)),
                    &form["out"],
                );
            }
        }
    }
    replay.finish("mcp_pyjson");
}
