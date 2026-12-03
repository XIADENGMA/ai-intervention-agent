//! The exact inputs of the Python page tests for the three rules of `notification-manager.js`
//! that a scenario cannot reach on its own: what a test answer amounts to, how a summary is
//! cut, and which user agent is an Electron host.
//!
//! The recorder is `tools/golden/js/ui_gap_page_b.mjs`. It writes the answers of the real
//! script to `contract/vectors/ui_gap_page_b.json.gz`. The larger input spaces of the same rules
//! are replayed in `vectors_ui_notify_rules.rs`. The Python files that these inputs come from
//! are named in the recorder.

use aiia_contract::vectors::{Replay, load};
use aiia_ui_core::notify::{self, Channel, ChannelResult};
use serde_json::{Value, json};

fn cases<'a>(vectors: &'a Value, name: &str) -> &'a [Value] {
    let list = vectors["rules"][name]
        .as_array()
        .unwrap_or_else(|| panic!("{name} in the recording"));
    assert!(!list.is_empty(), "{name} is empty");
    list
}

fn channel_results(list: &Value) -> Vec<ChannelResult> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let channel = match entry["type"].as_str().unwrap() {
                "web" => Channel::Web,
                _ => Channel::Sound,
            };
            let mut result = ChannelResult::new(channel, entry["success"].as_bool().unwrap());
            result.hint = entry["hint"].as_str().map(str::to_owned);
            result
        })
        .collect()
}

#[test]
fn a_test_answer_reads_as_the_python_tests_expect() {
    let vectors = load("ui_gap_page_b").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "describe") {
        let outcome = notify::describe_test_result(&channel_results(&case["results"]));
        let got = json!({"ok": outcome.ok, "hint": outcome.hint});
        replay.check("test answer", &case["results"], &got, &case["want"]);
    }
    replay.finish("ui_gap_page_b describe");
}

#[test]
fn a_summary_is_cut_as_the_python_tests_expect() {
    let vectors = load("ui_gap_page_b").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "summarize") {
        let got = notify::summarize_new_task(case["raw"].as_str().unwrap());
        replay.check("summary", &case["raw"], &json!(got), &case["want"]);
    }
    replay.finish("ui_gap_page_b summarize");
}

#[test]
fn an_electron_host_is_found_as_the_python_tests_expect() {
    let vectors = load("ui_gap_page_b").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "electron") {
        let got = json!(notify::is_electron_host(case["agent"].as_str().unwrap()));
        replay.check("electron", case, &got, &case["want"]);
    }
    replay.finish("ui_gap_page_b electron");
}
