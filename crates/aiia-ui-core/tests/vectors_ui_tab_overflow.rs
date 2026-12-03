//! Replays `contract/vectors/ui_tab_overflow.json`: the flags that `_updateTabsOverflowHint` of the
//! old page put on the tab bar for the numbers that the bar reported. Recorded by
//! `tools/golden/js/ui_tab_overflow.mjs`.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::tab_overflow::overflow;
use serde_json::{Value, json};

/// A number that the recording left out is one that the old page read as missing.
fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

#[test]
fn the_flags_match_the_old_page_for_every_recorded_bar() {
    let vectors = vectors::load("ui_tab_overflow").expect("the vectors are recorded");
    let cases = vectors["cases"].as_array().expect("cases");
    assert!(cases.len() >= 500, "the recording is not a stub");
    let mut replay = Replay::new();
    for case in cases {
        let got = overflow(
            number(&case["scroll_left"]),
            number(&case["client_width"]),
            number(&case["scroll_width"]),
        );
        replay.check(
            "overflow",
            &json!({
                "scroll_left": case["scroll_left"],
                "client_width": case["client_width"],
                "scroll_width": case["scroll_width"],
            }),
            &json!({"left": got.left, "right": got.right}),
            &case["want"],
        );
    }
    replay.finish("ui_tab_overflow");
}

#[test]
fn the_recording_has_bars_with_a_fade_on_each_side_and_on_none() {
    let vectors = vectors::load("ui_tab_overflow").expect("the vectors are recorded");
    let mut seen = [false; 4];
    for case in vectors["cases"].as_array().expect("cases") {
        let left = case["want"]["left"] == json!(true);
        let right = case["want"]["right"] == json!(true);
        seen[usize::from(left) * 2 + usize::from(right)] = true;
    }
    assert_eq!(seen, [true; 4]);
}
