//! Replays `contract/vectors/service_gap_stays.json`: does the answer of a Web UI to the release
//! of a lease say that another MCP process still uses it?
//!
//! Locks `tests/test_web_ui_stays_while_in_use.py`: `TestWhatTheAnswerSays` (the 14 answers of the
//! two parameter lists) and the five answers of `test_an_answer_that_makes_no_sense_does_not_keep_
//! the_web_ui`. Python answers `None` for a Web UI that did not answer. The recorded `null` is
//! replayed both as no answer and as a JSON `null`, and both must say no.

use ai_intervention_agent::service::client::others_still_use_web_ui;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn the_reading_of_the_release_answer_matches_python() {
    let data = vectors::load("service_gap_stays").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["answers"].as_array().expect("cases") {
        let input = &case["in"];
        let got = json!(others_still_use_web_ui(Some(input)));
        replay.check("others still use the web ui", input, &got, &case["out"]);
        if input.is_null() {
            let got = json!(others_still_use_web_ui(None));
            replay.check("no answer at all", input, &got, &case["out"]);
        }
    }
    replay.finish("service_gap_stays answers");
}

#[test]
fn the_cases_hold_every_answer_of_the_python_lists() {
    let data = vectors::load("service_gap_stays").expect("load vectors");
    let recorded: Vec<Value> = data["answers"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| case["in"].clone())
        .collect();
    let answer =
        |leases: i64, exiting: bool| json!({"status": "ok", "leases": leases, "exiting": exiting});
    let lists = [
        // `test_a_lease_that_is_left_means_others_use_the_web_ui`
        answer(1, false),
        answer(3, false),
        json!({"leases": 2}),
        json!({"leases": 1, "exiting": true}),
        // `test_anything_else_does_not`
        answer(0, false),
        answer(0, true),
        json!({"leases": -1}),
        json!({"leases": true}),
        json!({"leases": false}),
        json!({"leases": "2"}),
        json!({"leases": 2.0}),
        json!({"leases": null}),
        json!({}),
        Value::Null,
        // `test_an_answer_that_makes_no_sense_does_not_keep_the_web_ui`
        json!({"leases": true}),
        json!({"leases": "2"}),
        json!({"leases": -1}),
        json!({"leases": null}),
        json!({"leases": 2.5}),
    ];
    for item in lists {
        assert!(recorded.contains(&item), "answer {item}");
    }
}
