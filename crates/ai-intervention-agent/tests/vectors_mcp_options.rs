//! Replays `contract/vectors/mcp_options.json.gz`: the cleaning of a message and its options.

use ai_intervention_agent::mcp::options::validate_input_with_defaults;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn cleaning_matches_python() {
    let data = vectors::load("mcp_options").expect("load vectors");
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
    replay.finish("mcp_options");
}

#[test]
fn long_messages_are_cut_like_python() {
    let data = vectors::load("mcp_options").expect("load vectors");
    let mut replay = Replay::new();
    for probe in data["message_limit"].as_array().expect("probes") {
        let unit = probe["unit"].as_str().expect("unit");
        let count = probe["count"].as_u64().expect("count") as usize;
        let mut text = unit.repeat(count);
        if probe.get("pad").is_some() {
            text = format!(" {text} ");
        }
        let cleaned = validate_input_with_defaults(&Value::String(text), None).expect("string");
        let tail: String = {
            let chars: Vec<char> = cleaned.message.chars().collect();
            chars[chars.len() - 6..].iter().collect()
        };
        let got = json!({"length": cleaned.message.chars().count(), "tail": tail});
        let want = json!({"length": probe["length"], "tail": probe["tail"]});
        replay.check("message", &json!([unit, count]), &got, &want);
    }
    replay.finish("mcp_options limit");
}
