//! Replays `contract/vectors/notify_repr.json`, recorded from CPython's `repr`, `ascii` and `str`.

use std::collections::BTreeSet;

use ai_intervention_agent::notify::pyrepr;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// The code points of a set that the recorder stored as inclusive `[first, last]` ranges.
fn code_points(data: &Value, name: &str) -> BTreeSet<u32> {
    cases(data, name)
        .iter()
        .flat_map(|range| {
            let first = range[0].as_u64().expect("first") as u32;
            let last = range[1].as_u64().expect("last") as u32;
            first..=last
        })
        .collect()
}

#[test]
fn printable_characters_match_python_for_every_code_point() {
    let data = vectors::load("notify_repr").expect("load vectors");
    let non_printable = code_points(&data, "non_printable");
    let unassigned = code_points(&data, "unassigned");
    let mut bad = Vec::new();
    for code in 0x80..=0x10_ffff_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        // A newer Unicode than Python's may assign more characters. Skip what Python does not know.
        if unassigned.contains(&code) {
            continue;
        }
        let text = c.to_string();
        let printed = pyrepr::repr_str(&text) == format!("'{c}'");
        if printed == non_printable.contains(&code) {
            bad.push(format!("repr(U+{code:04X}) printed={printed}"));
        }
        if !pyrepr::ascii_str(&text).is_ascii() {
            bad.push(format!("ascii(U+{code:04X}) has a non-ASCII character"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} differ from Python, first: {:?}",
        bad.len(),
        &bad[..bad.len().min(10)]
    );
}

#[test]
fn strings_and_values_print_as_python_does() {
    let data = vectors::load("notify_repr").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "strings") {
        let text = case["in"].as_str().expect("text");
        replay.check(
            "repr(str)",
            &case["in"],
            &json!(pyrepr::repr_str(text)),
            &case["repr"],
        );
        replay.check(
            "ascii(str)",
            &case["in"],
            &json!(pyrepr::ascii_str(text)),
            &case["ascii"],
        );
    }
    for case in cases(&data, "values") {
        replay.check(
            "repr(value)",
            &case["in"],
            &json!(pyrepr::repr_value(&case["in"])),
            &case["repr"],
        );
        replay.check(
            "str(value)",
            &case["in"],
            &json!(pyrepr::str_value(&case["in"])),
            &case["str"],
        );
    }
    replay.finish("notify_repr");
}
