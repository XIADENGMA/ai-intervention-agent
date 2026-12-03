//! Replays `contract/vectors/service_gap_versions.json`: the version rules of the replacement of an
//! older Web UI, with the lists of texts that the Python tests use.
//!
//! Locks `tests/test_an_older_web_ui_that_nobody_uses_is_replaced.py`:
//! `TestReleaseNumbers` (the release part, what is no release, numbers compare as numbers) and
//! `TestWhichReleasesAreOlder` (the 19 texts against a process of `1.10.0`, and the four
//! processes that do not know their release). The recorder holds a superset of those lists.

use ai_intervention_agent::service::version::{Release, is_older_than, release_numbers};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// The numbers of a release as the recorder writes them: whole numbers, not text.
fn numbers(release: &Release) -> Vec<u64> {
    release
        .parts()
        .iter()
        .map(|part| part.parse().expect("a part of a release is a number"))
        .collect()
}

#[test]
fn the_release_of_a_text_is_the_one_python_reads() {
    let data = vectors::load("service_gap_versions").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["release"].as_array().expect("cases") {
        let got = match release_numbers(&case["in"]) {
            Ok(release) => json!(release.as_ref().map(numbers)),
            Err(error) => json!({ "error": error.to_string() }),
        };
        replay.check("release numbers", &case["in"], &got, &case["out"]);
    }
    replay.finish("service_gap_versions release");
}

#[test]
fn an_older_release_is_the_one_python_finds_older() {
    let data = vectors::load("service_gap_versions").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["older"].as_array().expect("cases") {
        let ours = case["ours"].as_str().expect("ours");
        let got = match is_older_than(ours, &case["theirs"]) {
            Ok(older) => json!(older),
            Err(error) => json!({ "error": error.to_string() }),
        };
        replay.check(
            "older than this process",
            &json!([ours, case["theirs"]]),
            &got,
            &case["out"],
        );
    }
    replay.finish("service_gap_versions older");
}

#[test]
fn releases_order_as_tuples_of_numbers() {
    let data = vectors::load("service_gap_versions").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["order"].as_array().expect("cases") {
        let read = |key: &str| {
            release_numbers(&case[key])
                .expect("digits")
                .expect("a release")
        };
        let less = read("left") < read("right");
        replay.check(
            "order of releases",
            &json!([case["left"], case["right"]]),
            &json!(less),
            &case["less"],
        );
    }
    replay.finish("service_gap_versions order");
}

#[test]
fn the_cases_hold_every_text_of_the_python_lists() {
    // The tests of Python name these texts. A recording that lost one would let a rule go
    // unchecked without a failure.
    let data = vectors::load("service_gap_versions").expect("load vectors");
    let texts = |set: &str, key: &str| -> Vec<Value> {
        data[set]
            .as_array()
            .expect("cases")
            .iter()
            .map(|case| case[key].clone())
            .collect()
    };
    let release = texts("release", "in");
    for text in [
        "1.9.1",
        "1.10.0",
        "1.10",
        "2",
        "2.0.0",
        "v2.1",
        "  1.9.1  ",
        "1.9.1rc1",
        "1.9.1.dev0",
        "1.9.1+local",
        "1.9.1-beta.2",
        "2026.11.23",
        "0.0.0",
        "",
        "  ",
        "unknown",
        "main",
        "-1.0",
        ".5",
    ] {
        assert!(release.contains(&json!(text)), "release text {text:?}");
    }
    for value in [json!(null), json!(12), json!(1.5), json!(["1.9.1"])] {
        assert!(release.contains(&value), "release value {value}");
    }
    assert!(release.contains(&json!({ "version": "1.9.1" })));

    let older = data["older"].as_array().expect("cases");
    let has = |ours: &str, theirs: &Value| {
        older
            .iter()
            .any(|case| case["ours"] == json!(ours) && case["theirs"] == *theirs)
    };
    for theirs in [
        "1.9.1",
        "1.9.99",
        "1.9",
        "0.9.0",
        "1.9.1rc1",
        "1.10.0",
        "1.10",
        "1.10.0rc1",
        "1.10.0.dev3",
        "1.10.1",
        "1.11.0",
        "2.0.0",
        "",
        "unknown",
        "0.0.0+local",
        "main",
    ] {
        assert!(has("1.10.0", &json!(theirs)), "theirs {theirs:?}");
    }
    for theirs in [json!(null), json!(12), json!(["1.9.1"])] {
        assert!(has("1.10.0", &theirs), "theirs {theirs}");
    }
    for ours in ["", "unknown", "0.0.0+local", "main"] {
        assert!(has(ours, &json!("0.0.1")), "ours {ours:?}");
    }
}
