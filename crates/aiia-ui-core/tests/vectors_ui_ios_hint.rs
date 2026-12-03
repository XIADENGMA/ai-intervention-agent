//! Replays the rules of `ios_a2hs_hint.js` against `aiia_ui_core::ios_hint`.
//!
//! The recorder is `tools/golden/js/ui_ios_hint.mjs`. It loads the real script in a Node vm with a
//! fake page and writes the answers to `contract/vectors/ui_ios_hint.json`.

use aiia_contract::vectors::{Replay, load};
use aiia_ui_core::{ios_hint, js};
use serde_json::{Value, json};

fn cases<'a>(vectors: &'a Value, name: &str) -> &'a [Value] {
    let list = vectors[name]
        .as_array()
        .unwrap_or_else(|| panic!("{name} in the recording"));
    assert!(!list.is_empty(), "{name} is empty");
    list
}

#[test]
fn the_hint_goes_to_the_browsers_that_the_old_page_picks() {
    let vectors = load("ui_ios_hint").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "agents") {
        let got = ios_hint::is_ios_safari(
            case["agent"].as_str().unwrap(),
            case["platform"].as_str().unwrap(),
            case["max_touch_points"].as_f64().unwrap(),
        );
        replay.check("ios safari", case, &json!(got), &case["want"]);
    }
    replay.finish("ui_ios_hint agents");
}

#[test]
fn a_stored_dismissal_counts_like_it_does_on_the_old_page() {
    let vectors = load("ui_ios_hint").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "storage") {
        let got = ios_hint::dismissed_in_storage(case["raw"].as_str());
        // `typeof null === "object" && null` is `null`, so the old function answers `null` for a
        // stored `null`. The caller only asks whether it is true.
        let want = json!(js::truthy(&case["want"]));
        replay.check("dismissed", case, &json!(got), &want);
    }
    replay.finish("ui_ios_hint storage");
}

#[test]
fn a_dismissal_writes_the_text_that_the_old_page_writes() {
    let vectors = load("ui_ios_hint").unwrap();
    let record = &vectors["record"];
    let written = ios_hint::dismissed_record(record["now"].as_f64().unwrap());
    let writes = record["writes"].as_array().unwrap();
    let last = writes.last().expect("the old page wrote the record");
    assert_eq!(last[0], json!(ios_hint::STORAGE_KEY));
    assert_eq!(last[1], json!(written));
    assert_eq!(ios_hint::SHOW_DELAY_MS, 1500);
}

#[test]
fn the_recording_reaches_both_answers_of_each_rule() {
    // A recording of only one answer would pass any implementation.
    let vectors = load("ui_ios_hint").unwrap();
    for name in ["agents", "storage"] {
        let list = cases(&vectors, name);
        assert!(
            list.iter().any(|case| case["want"] == json!(true)),
            "{name}: no true"
        );
        assert!(
            list.iter().any(|case| case["want"] == json!(false)),
            "{name}: no false"
        );
    }
}
