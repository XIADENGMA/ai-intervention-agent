//! Replays `contract/vectors/notify_urls.json.gz`, recorded from the click-URL checks of
//! `notification_providers.py` and from `server_config.is_loopback_url`.

use ai_intervention_agent::notify::urls::{
    bark_url_is_loopback, is_acceptable_bark_click_url, is_loopback_url, quote_component,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn url_checks_match_python() {
    let data = vectors::load("notify_urls").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "urls") {
        let url = case["in"].as_str().expect("url");
        replay.check(
            "acceptable",
            &case["in"],
            &json!(is_acceptable_bark_click_url(url)),
            &case["acceptable"],
        );
        replay.check(
            "bark_loopback",
            &case["in"],
            &json!(bark_url_is_loopback(url)),
            &case["bark_loopback"],
        );
        replay.check(
            "loopback",
            &case["in"],
            &json!(is_loopback_url(url)),
            &case["loopback"],
        );
    }
    replay.finish("notify_urls");
}

#[test]
fn percent_encoding_matches_python() {
    let data = vectors::load("notify_urls").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "quote") {
        let text = case["in"].as_str().expect("text");
        replay.check(
            "quote",
            &case["in"],
            &json!(quote_component(text)),
            &case["out"],
        );
    }
    replay.finish("notify_urls quote");
}
