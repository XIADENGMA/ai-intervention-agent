//! Replays `contract/vectors/process_meta.json`, recorded from `process_meta.py`.

use ai_intervention_agent::process_meta::is_this_project;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn process_meta_matches_python() {
    let data = vectors::load("process_meta").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["is_this_project"].as_array().expect("cases") {
        // Python answers false for a value that is not a string.
        let got = case["in"].as_str().is_some_and(is_this_project);
        replay.check("is_this_project", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("process_meta");
    // The replay only means something if both answers occur.
    let yes = data["is_this_project"]
        .as_array()
        .expect("cases")
        .iter()
        .filter(|c| c["out"] == Value::Bool(true))
        .count();
    assert!(yes > 10, "the recorded cases hold too few matching names");
}
