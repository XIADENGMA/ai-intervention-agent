//! Replays `contract/vectors/tasks_gap_options.json`: the MCP path of the options of a task, with
//! the shapes that the dual-path parity test feeds it and the labels of the HTTP parity test.
//! `tasks_gap_routes` replays the HTTP half and the recorder checks that the two agree.
//!
//! Locks `tests/test_predefined_options_dual_path_parity_cr10_f3.py` and the MCP half of
//! `tests/test_http_task_options_match_the_mcp_path_r930.py`.

use ai_intervention_agent::mcp::options::validate_input_with_defaults;
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn the_options_of_the_parity_tests_are_cleaned_like_python() {
    let data = vectors::load("tasks_gap_options").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let options = case["options"].as_array().map(Vec::as_slice);
        let got = match validate_input_with_defaults(&case["prompt"], options) {
            Ok(cleaned) => json!({"ok": [cleaned.message, cleaned.options, cleaned.defaults]}),
            Err(error) => json!({"error": error.to_string()}),
        };
        let want = &case["out"];
        let want = match want.get("error") {
            Some(text) => json!({"error": text}),
            None => want.clone(),
        };
        replay.check(
            "input",
            &json!([case["prompt"], case["options"]]),
            &got,
            &want,
        );
    }
    replay.finish("tasks_gap_options");
}
