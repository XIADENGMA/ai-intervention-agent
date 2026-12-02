//! Replays `contract/vectors/mcp_redact.json`: which keys of the configuration hold secrets
//! and what `--print-config` shows in their place. `config::redact` is the one copy of the rule.

use ai_intervention_agent::config::redact::{is_sensitive_key, redact_sensitive};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn sensitive_keys_match_python() {
    let data = vectors::load("mcp_redact").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["keys"].as_array().expect("cases") {
        let key = case["key"].as_str().expect("key");
        replay.check(
            "key",
            &case["key"],
            &json!(is_sensitive_key(key)),
            &case["out"],
        );
    }
    replay.finish("mcp_redact keys");
}

#[test]
fn redacted_trees_match_python() {
    let data = vectors::load("mcp_redact").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["trees"].as_array().expect("cases") {
        replay.check(
            "tree",
            &case["in"],
            &redact_sensitive(&case["in"]),
            &case["out"],
        );
    }
    replay.finish("mcp_redact trees");
}
