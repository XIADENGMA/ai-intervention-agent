//! Replays `contract/vectors/mcp_urls.json`: the Web UI address helpers and the loopback check.

use ai_intervention_agent::mcp::urls::{
    format_url_host, get_target_base_url, get_target_host, is_loopback_url,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn loopback_check_matches_python() {
    let data = vectors::load("mcp_urls").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["loopback"].as_array().expect("loopback") {
        let got = case["in"].as_str().is_some_and(is_loopback_url);
        replay.check("url", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("mcp_urls loopback");
}

#[test]
fn base_urls_match_python() {
    let data = vectors::load("mcp_urls").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["base"].as_array().expect("base") {
        let host = case["host"].as_str().expect("host");
        let port = case["port"].as_i64().unwrap_or(8080);
        if case.get("target").is_some() {
            replay.check(
                "target",
                &case["host"],
                &json!(get_target_host(host)),
                &case["target"],
            );
            replay.check(
                "url host",
                &case["host"],
                &json!(format_url_host(host)),
                &case["url_host"],
            );
        }
        replay.check(
            "base",
            &json!([host, port]),
            &json!(get_target_base_url(host, port)),
            &case["base"],
        );
    }
    replay.finish("mcp_urls base");
}
