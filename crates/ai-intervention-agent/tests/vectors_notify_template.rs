//! Replays `contract/vectors/notify_template.json.gz`, recorded from
//! `render_bark_url_template` and `_coerce_bark_format_value`.

use ai_intervention_agent::notify::template::{coerce_bark_format_value, render_bark_url_template};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn coerced_values_match_python() {
    let data = vectors::load("notify_template").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "coerce") {
        replay.check(
            "coerce",
            &case["in"],
            &json!(coerce_bark_format_value(&case["in"])),
            &case["out"],
        );
    }
    replay.finish("notify_template coerce");
}

#[test]
fn rendered_templates_match_python() {
    let data = vectors::load("notify_template").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "render") {
        let template = case["template"].as_str().expect("template");
        let params = case["params"].as_object().expect("params");
        replay.check(
            "render",
            &json!({"template": case["template"], "params": case["params"]}),
            &json!(render_bark_url_template(template, params)),
            &case["out"],
        );
    }
    replay.finish("notify_template render");
}
