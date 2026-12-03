//! Replays `contract/vectors/uploads_options.json.gz`, recorded from `parse_options_header` of
//! Werkzeug and from `parse_qsl` of the standard library.

use ai_intervention_agent::web::uploads::options::{parse_options_header, parse_qsl};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn option_headers_are_split_as_werkzeug_splits_them() {
    let data = vectors::load("uploads_options").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "options") {
        let (value, options) = parse_options_header(case["in"].as_str());
        let parameters: Map<String, Value> = options
            .iter()
            .map(|(key, value)| (key.to_owned(), json!(value)))
            .collect();
        replay.check(
            "options",
            &case["in"],
            &json!([value, parameters]),
            &case["out"],
        );
    }
    replay.finish("uploads_options options");
}

#[test]
fn urlencoded_text_is_split_as_parse_qsl_splits_it() {
    let data = vectors::load("uploads_options").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "qsl") {
        let pairs = parse_qsl(case["in"].as_str().expect("text"));
        let got: Vec<Value> = pairs
            .iter()
            .map(|(name, value)| json!([name, value]))
            .collect();
        replay.check("qsl", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("uploads_options qsl");
}
