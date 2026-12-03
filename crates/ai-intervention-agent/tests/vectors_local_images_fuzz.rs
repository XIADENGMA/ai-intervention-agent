//! Replays `contract/vectors/local_images_scan_fuzz.json.gz`: about 8,500 prompts that nobody
//! chose, from a grammar, from small changes to the hand-written prompts, and from soups of the
//! characters of a reference. Python recorded the references that its scanner keeps in each.
//!
//! The seeds are fixed in the recorder, so the set is the same on every run.

mod local_images_support;

use ai_intervention_agent::mcp::local_images::scan::find_refs;
use aiia_contract::vectors::{self, Replay};
use local_images_support::{row, set, text};
use serde_json::Value;

fn replay_set(name: &str) {
    let data = vectors::load("local_images_scan_fuzz").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, name) {
        let got: Vec<Value> = find_refs(text(case, "prompt")).iter().map(row).collect();
        replay.check(name, &case["prompt"], &Value::Array(got), &case["out"]);
    }
    replay.finish(&format!("local_images_scan_fuzz {name}"));
}

#[test]
fn grammar_prompts_match_python() {
    replay_set("grammar");
}

#[test]
fn changed_prompts_match_python() {
    replay_set("mutations");
}

#[test]
fn soups_of_reference_characters_match_python() {
    replay_set("soup");
}
