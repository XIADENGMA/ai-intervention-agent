//! Replays `contract/vectors/mcp_prompts.json`, recorded from `prompt_switching.py`.
//!
//! The rules are those of `config::prompt_switching`, the one copy that the MCP process and the
//! settings validators share. `vectors_config_prompts` replays its own recording of the same
//! module.

use ai_intervention_agent::config::prompt_switching::{
    normalize_resubmit_followups, normalize_resubmit_mode, normalize_suffix_presets,
    pick_prompt_suffix, pick_resubmit_prompt,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn presets_from_json(value: &Value) -> Vec<Map<String, Value>> {
    value
        .as_array()
        .expect("presets")
        .iter()
        .map(|item| item.as_object().expect("a preset").clone())
        .collect()
}

#[test]
fn prompt_switching_matches_python() {
    let data = vectors::load("mcp_prompts").expect("load vectors");
    let mut replay = Replay::new();

    for case in cases(&data, "resubmit_mode") {
        let got = json!(normalize_resubmit_mode(&case["in"]));
        replay.check("resubmit_mode", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "resubmit_followups") {
        let got = json!(normalize_resubmit_followups(&case["in"]));
        replay.check("resubmit_followups", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "suffix_presets") {
        let got = json!(normalize_suffix_presets(&case["in"]));
        replay.check("suffix_presets", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "resubmit_prompt") {
        let followups: Vec<String> = case["followups"]
            .as_array()
            .expect("followups")
            .iter()
            .map(|v| v.as_str().expect("sentence").to_owned())
            .collect();
        let got = pick_resubmit_prompt(
            case["attempt"].as_i64().expect("attempt"),
            case["first"].as_str().expect("first"),
            &followups,
            case["mode"].as_str().expect("mode"),
        );
        let input = json!([case["attempt"], case["followups"], case["mode"]]);
        replay.check("resubmit_prompt", &input, &json!(got), &case["out"]);
    }
    for case in cases(&data, "prompt_suffix") {
        let got = pick_prompt_suffix(
            case["default"].as_str().expect("default"),
            &presets_from_json(&case["presets"]),
            case["phase"].as_str(),
            case["label"].as_str(),
        );
        let input = json!([case["presets"], case["phase"], case["label"]]);
        replay.check("prompt_suffix", &input, &json!(got), &case["out"]);
    }
    replay.finish("mcp_prompts");
}
