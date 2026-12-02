//! Replays `contract/vectors/pycompat.json.gz`, recorded from Python itself.

use std::collections::BTreeSet;

use ai_intervention_agent::pycompat;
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
fn white_space_and_digits_match_python_for_every_code_point() {
    let data = vectors::load("pycompat").expect("load vectors");
    let spaces = code_points(&data, "spaces");
    let unassigned = code_points(&data, "unassigned");
    let digits = data["decimal_digits"].as_object().expect("digits");
    let mut bad = Vec::new();
    for code in 0..=0x10_ffff_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        if pycompat::is_space(c) != spaces.contains(&code) {
            bad.push(format!("is_space(U+{code:04X})"));
        }
        // A newer Unicode than Python's may add digits. Skip what Python does not know.
        if unassigned.contains(&code) {
            continue;
        }
        let want = digits
            .get(&code.to_string())
            .and_then(Value::as_u64)
            .map(|d| d as u8);
        if pycompat::decimal_digit(c) != want {
            bad.push(format!("decimal_digit(U+{code:04X})"));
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
fn floats_text_and_strip_match_python() {
    let data = vectors::load("pycompat").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "float_from_str") {
        let text = case["in"].as_str().expect("text");
        let got =
            pycompat::float_from_str(text).map_or(Value::Null, |f| json!(pycompat::float_repr(f)));
        replay.check("float_from_str", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "float_repr") {
        let got = json!(pycompat::float_repr(case["in"].as_f64().expect("float")));
        replay.check("float_repr", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "strip_and_split") {
        let text = case["in"].as_str().expect("text");
        let input = &case["in"];
        replay.check(
            "strip",
            input,
            &json!(pycompat::strip(text)),
            &case["strip"],
        );
        replay.check(
            "rstrip",
            input,
            &json!(pycompat::rstrip(text)),
            &case["rstrip"],
        );
        let pieces: Vec<&str> = pycompat::split_whitespace(text).collect();
        replay.check("split", input, &json!(pieces), &case["split"]);
    }
    replay.finish("pycompat");
}
