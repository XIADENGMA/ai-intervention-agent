//! Replays `contract/vectors/system_host_token.json`: the token helpers of
//! `web_ui_routes/system.py`. They are the text of a new token, the stamp of a rotation, and the
//! age of a token in seconds.

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::tasks::pydatetime::PyDateTime;
use ai_intervention_agent::web::system_host::token::{
    compute_age_seconds_from_iso, rotated_at_now, safe_token_age_seconds, token_urlsafe,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("hex digits"))
        .collect()
}

fn now_of(case: &Value) -> PyDateTime {
    let unix = case["now"].as_f64().expect("a clock time");
    PyDateTime::now_utc(&ManualClock::new(unix))
}

#[test]
fn a_token_is_the_urlsafe_text_of_its_bytes() {
    let data = vectors::load("system_host_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["generated"], "generated") {
        let bytes = unhex(case["bytes"].as_str().expect("hex"));
        let token = token_urlsafe(&bytes);
        replay.check(
            "token_urlsafe",
            &case["bytes"],
            &json!(token),
            &case["token"],
        );
        replay.check(
            "token length",
            &case["bytes"],
            &json!(token.chars().count()),
            &case["length"],
        );
    }
    replay.finish("system_host_token generated");
}

#[test]
fn the_stamp_of_a_rotation_matches_python() {
    let data = vectors::load("system_host_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["stamps"], "stamps") {
        let unix = case["unix"].as_f64().expect("a clock time");
        let got = rotated_at_now(&ManualClock::new(unix));
        replay.check("rotated_at", &case["unix"], &json!(got), &case["stamp"]);
    }
    replay.finish("system_host_token stamps");
}

#[test]
fn the_age_of_a_stamp_matches_python() {
    let data = vectors::load("system_host_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["ages"], "ages") {
        let got = compute_age_seconds_from_iso(&case["value"], &now_of(case));
        replay.check(
            "_compute_age_seconds_from_iso",
            &json!({"now": case["now"], "value": case["value"]}),
            &json!(got),
            &case["age"],
        );
    }
    replay.finish("system_host_token ages");
}

#[test]
fn the_age_of_a_token_in_a_section_matches_python() {
    let data = vectors::load("system_host_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["safe_ages"], "safe_ages") {
        let section = case["section"].as_object().expect("a section");
        let got = safe_token_age_seconds(section, &now_of(case));
        replay.check(
            "_safe_token_age_seconds",
            &case["section"],
            &json!(got),
            &case["age"],
        );
    }
    replay.finish("system_host_token safe ages");
}
