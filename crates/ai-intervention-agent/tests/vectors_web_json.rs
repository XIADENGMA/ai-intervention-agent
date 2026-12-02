//! Replays `contract/vectors/web_json.json.gz`, recorded from the Python body reader.

use ai_intervention_agent::web::json::{
    clean_code_points, flask_json, json_nesting_exceeds, loads_bounded,
};
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn decode(case: &Value) -> Vec<u8> {
    STANDARD
        .decode(case["b64"].as_str().expect("b64"))
        .expect("base64")
}

#[test]
fn loads_bounded_reads_and_refuses_what_python_did() {
    let data = vectors::load("web_json").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "loads") {
        let bytes = decode(case);
        let got = match loads_bounded(&bytes) {
            Ok(value) => json!({ "ok": value }),
            Err(_) => json!({ "err": true }),
        };
        let want = match case.get("ok") {
            Some(value) => json!({ "ok": value }),
            None => json!({ "err": true }),
        };
        replay.check("loads_bounded", &case["b64"], &got, &want);
    }
    replay.finish("web_json loads");
}

#[test]
fn nesting_limit_counts_containers_like_python() {
    let data = vectors::load("web_json").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "nesting") {
        let bytes = decode(case);
        let text = String::from_utf8_lossy(&bytes);
        // Parse with plain serde_json: the vector holds documents deeper than the limit.
        let Ok(value) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
            continue;
        };
        let limit = usize::try_from(case["limit"].as_u64().expect("limit")).expect("limit fits");
        let got = json!(json_nesting_exceeds(&value, limit));
        replay.check("json_nesting_exceeds", case, &got, &case["exceeds"]);
    }
    replay.finish("web_json nesting");
}

#[test]
fn lone_surrogates_around_the_range_become_the_replacement_character() {
    let data = vectors::load("web_json").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "code_points") {
        let points: Vec<u32> = case["in"]
            .as_array()
            .expect("in")
            .iter()
            .map(|p| u32::try_from(p.as_u64().expect("point")).expect("fits"))
            .collect();
        let cleaned = clean_code_points(&points);
        let got: Vec<u32> = cleaned.chars().map(u32::from).collect();
        replay.check("clean_code_points", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("web_json code points");
}

#[test]
fn flask_json_writes_the_bytes_that_jsonify_wrote() {
    let data = vectors::load("web_json").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "flask_json") {
        let got = json!(flask_json(&case["value"]));
        replay.check("flask_json", &case["value"], &got, &case["json"]);
    }
    replay.finish("web_json flask_json");
}
