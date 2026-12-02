//! Replays `contract/vectors/mcp_casefold.json`: `str.casefold()` for every code point.

use ai_intervention_agent::config::casefold::casefold;
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn casefold_matches_python_for_every_code_point() {
    let data = vectors::load("mcp_casefold").expect("load vectors");
    let changed = data["changed"].as_object().expect("changed");
    let mut replay = Replay::new();
    for code in 0..=0x10_FFFF_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        let text = c.to_string();
        let want = changed
            .get(&format!("{code:x}"))
            .cloned()
            .unwrap_or_else(|| json!(text));
        replay.check("casefold", &json!(text), &json!(casefold(&text)), &want);
    }
    for case in data["texts"].as_array().expect("texts") {
        let got = json!(casefold(case["in"].as_str().expect("text")));
        replay.check("casefold text", &case["in"], &got, &case["out"]);
    }
    replay.finish("mcp_casefold");
}
