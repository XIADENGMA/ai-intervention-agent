//! Replays `contract/vectors/web_messages.json`, recorded from `i18n.py`.

use ai_intervention_agent::web::messages::{message, normalize_lang, preferred_request_lang};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn languages_fold_to_the_three_the_page_speaks() {
    let data = vectors::load("web_messages").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "normalize") {
        let got = normalize_lang(case["raw"].as_str().expect("raw"));
        replay.check("normalize_lang", case, &json!(got), &case["out"]);
    }
    replay.finish("web_messages normalize");
}

#[test]
fn the_best_accepted_language_is_chosen_by_quality() {
    let data = vectors::load("web_messages").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "preferred") {
        let got = preferred_request_lang(case["accept"].as_str().expect("accept"));
        replay.check("_preferred_request_lang", case, &json!(got), &case["out"]);
    }
    replay.finish("web_messages preferred");
}

#[test]
fn the_four_messages_are_filled_in_each_language() {
    let data = vectors::load("web_messages").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "messages") {
        let args: Vec<(&str, &str)> = case["args"]
            .as_object()
            .expect("args")
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str().expect("text")))
            .collect();
        let got = message(
            case["key"].as_str().expect("key"),
            case["lang"].as_str().expect("lang"),
            &args,
        );
        replay.check("get_locale_message", case, &json!(got), &case["out"]);
    }
    replay.finish("web_messages messages");
}
