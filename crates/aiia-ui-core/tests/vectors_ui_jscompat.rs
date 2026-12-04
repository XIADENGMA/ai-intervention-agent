//! Replays `contract/vectors/ui_jscompat.json`, recorded from Node by
//! `tools/golden/js/ui_jscompat.mjs`.

mod common;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::jscompat::{self, JsValue};
use common::{canon, canon_f64, cases, js_value, num, text, utf16_units};
use serde_json::{Value, json};

fn load() -> Value {
    vectors::load("ui_jscompat").expect("load vectors")
}

/// The Unicode version of the Node that recorded the vectors: `process.versions.unicode` of
/// v24.22.1 (ICU 78.3).
const RECORDED_UNICODE: (u8, u8, u8) = (17, 0, 0);

/// Letters that Unicode 18.0 gave a lower-case form and Unicode 17.0 did not. The standard library
/// of Rust 1.100 has Unicode 18.0, so it maps them and the recorded Node does not.
const NEWLY_LOWER_IN_18: [u32; 20] = [
    0xA7DD, 0xA7E2, 0xAB6C, 0xAB6D, 0x1DF40, 0x1DF48, 0x1DF4A, 0x1DF4D, 0x1DF51, 0x1DF68, 0x1DF6A,
    0x1DF6C, 0x1DF6E, 0x1DF72, 0x1DF74, 0x1DF76, 0x1DF78, 0x1DF7A, 0x1DF7C, 0x1DF7E,
];

/// The same for the upper-case form.
const NEWLY_UPPER_IN_18: [u32; 21] = [
    0x0277, 0x027C, 0xAB4B, 0xAB4C, 0x1DF41, 0x1DF49, 0x1DF4B, 0x1DF4E, 0x1DF52, 0x1DF69, 0x1DF6B,
    0x1DF6D, 0x1DF6F, 0x1DF73, 0x1DF75, 0x1DF77, 0x1DF79, 0x1DF7B, 0x1DF7D, 0x1DF7F, 0x1DF95,
];

/// The code points where this build may differ from the recording. The tables of the standard
/// library move with the toolchain and those of Node move with Node, so the two can know
/// different versions of Unicode. With the same version, or an older one, nothing may differ. With
/// the next one the letters that it cased may, and only those. A newer version than any listed
/// fails the test, so that whoever moves the toolchain has to record the vectors again with a Node
/// that knows the version, or to list the new letters here.
fn allowed_differences(newly_cased_in_18: &[u32]) -> Vec<String> {
    match std::char::UNICODE_VERSION {
        version if version <= RECORDED_UNICODE => Vec::new(),
        (18, 0, 0) => newly_cased_in_18
            .iter()
            .map(|code| format!("U+{code:04X}"))
            .collect(),
        other => panic!(
            "the standard library has Unicode {other:?}, which no list here covers: record the \
             vectors with a Node that has it, or list the letters that it cased"
        ),
    }
}

#[test]
fn white_space_matches_javascript_for_every_code_point() {
    let data = load();
    let mut spaces = std::collections::BTreeSet::new();
    for range in cases(&data, "spaces") {
        let first = range[0].as_u64().expect("first") as u32;
        let last = range[1].as_u64().expect("last") as u32;
        spaces.extend(first..=last);
    }
    let mut bad = Vec::new();
    for code in 0..=0x10_ffff_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        let want = spaces.contains(&code);
        if jscompat::is_js_space(c) != want {
            bad.push(format!("is_js_space(U+{code:04X})"));
        }
        let probe = format!("x{c}");
        if (jscompat::trim_end(&probe) == "x") != want {
            bad.push(format!("trim_end(U+{code:04X})"));
        }
        let probe = format!("{c}x");
        if (jscompat::trim_start(&probe) == "x") != want {
            bad.push(format!("trim_start(U+{code:04X})"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} differ, first: {:?}",
        bad.len(),
        &bad[..bad.len().min(10)]
    );
}

#[test]
fn to_lower_case_matches_javascript() {
    let data = load();
    let mut want = std::collections::BTreeMap::new();
    for pair in cases(&data, "lower_pairs") {
        want.insert(
            pair[0].as_u64().expect("cp") as u32,
            pair[1].as_str().expect("text").to_owned(),
        );
    }
    let mut bad = Vec::new();
    for code in 0..=0x10_ffff_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        let given = c.to_string();
        let expected = want.get(&code).cloned().unwrap_or_else(|| given.clone());
        if jscompat::to_lower_case(&given) != expected {
            bad.push(format!("U+{code:04X}"));
        }
    }
    assert_eq!(
        bad,
        allowed_differences(&NEWLY_LOWER_IN_18),
        "the code points whose lower case differs from Node"
    );
    let mut replay = Replay::new();
    for case in cases(&data, "lower_strings") {
        let got = json!(jscompat::to_lower_case(&text(&case["s"])));
        replay.check(
            "to_lower_case",
            &case["s"],
            &got,
            &json!(text(&case["lower"])),
        );
    }
    replay.finish("ui_jscompat lower");
}

#[test]
fn to_upper_case_matches_javascript() {
    let data = load();
    let mut want = std::collections::BTreeMap::new();
    for pair in cases(&data, "upper_pairs") {
        want.insert(
            pair[0].as_u64().expect("cp") as u32,
            pair[1].as_str().expect("text").to_owned(),
        );
    }
    let mut bad = Vec::new();
    for code in 0..=0x10_ffff_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        let given = c.to_string();
        let expected = want.get(&code).cloned().unwrap_or_else(|| given.clone());
        if jscompat::to_upper_case(&given) != expected {
            bad.push(format!("U+{code:04X}"));
        }
    }
    assert_eq!(
        bad,
        allowed_differences(&NEWLY_UPPER_IN_18),
        "the code points whose upper case differs from Node"
    );
    let mut replay = Replay::new();
    for case in cases(&data, "upper_strings") {
        let got = json!(jscompat::to_upper_case(&text(&case["s"])));
        replay.check(
            "to_upper_case",
            &case["s"],
            &got,
            &json!(text(&case["upper"])),
        );
    }
    replay.finish("ui_jscompat upper");
}

#[test]
fn numbers_print_round_and_parse_as_javascript_does() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "number_to_string") {
        let got = json!(jscompat::number_to_string(num(&case["n"])));
        replay.check("number_to_string", &case["n"], &got, &case["s"]);
    }
    for case in cases(&data, "to_fixed") {
        let digits = case["d"].as_u64().expect("digits") as usize;
        let got = json!(jscompat::to_fixed(num(&case["x"]), digits));
        replay.check("to_fixed", &json!([case["x"], case["d"]]), &got, &case["s"]);
    }
    for case in cases(&data, "math_round") {
        let got = canon_f64(jscompat::math_round(num(&case["x"])));
        replay.check("math_round", &case["x"], &got, &canon(&case["r"]));
    }
    for case in cases(&data, "string_to_number") {
        let got = canon_f64(jscompat::string_to_number(&text(&case["s"])));
        replay.check("string_to_number", &case["s"], &got, &canon(&case["n"]));
    }
    for case in cases(&data, "parse_int") {
        let got = canon_f64(jscompat::parse_int(&text(&case["s"])));
        replay.check("parse_int", &case["s"], &got, &canon(&case["n"]));
    }
    replay.finish("ui_jscompat numbers");
}

#[test]
fn coercions_of_values_match_javascript() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "coerce") {
        let value: JsValue = js_value(&case["value"]);
        replay.check(
            "to_js_string",
            &case["value"],
            &json!(value.to_js_string()),
            &json!(text(&case["string"])),
        );
        replay.check(
            "to_number",
            &case["value"],
            &canon_f64(value.to_number()),
            &canon(&case["number"]),
        );
        replay.check(
            "is_truthy",
            &case["value"],
            &json!(value.is_truthy()),
            &case["truthy"],
        );
        replay.check(
            "type_of",
            &case["value"],
            &json!(value.type_of()),
            &case["type"],
        );
    }
    replay.finish("ui_jscompat coerce");
}

#[test]
fn key_order_matches_for_in() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "key_order") {
        let keys: Vec<String> = case["keys"]
            .as_array()
            .expect("keys")
            .iter()
            .map(text)
            .collect();
        // The object holds each key once, at the position of its first insertion.
        let mut unique: Vec<&str> = Vec::new();
        for key in &keys {
            if !unique.contains(&key.as_str()) {
                unique.push(key);
            }
        }
        let got = json!(jscompat::js_key_order(unique));
        replay.check("js_key_order", &case["keys"], &got, &case["order"]);
    }
    replay.finish("ui_jscompat key order");
}

#[test]
fn json_parse_matches_javascript() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "parse_json") {
        let raw = case["text"].as_str().expect("text");
        let got = match jscompat::parse_json(raw) {
            Ok(value) => json!({ "ok": canon(&value) }),
            Err(_) => json!({ "error": true }),
        };
        let want = match case.get("ok") {
            Some(ok) => json!({ "ok": canon(ok) }),
            None => json!({ "error": true }),
        };
        replay.check("parse_json", &case["text"], &got, &want);
    }
    replay.finish("ui_jscompat parse_json");
}

#[test]
fn utf16_length_counts_code_units() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "utf16_len") {
        let units = utf16_units(&case["s"]);
        // The string as the boundary gives it: a lone surrogate is one U+FFFD, one unit.
        let lossy = String::from_utf16_lossy(&units);
        let got = json!(jscompat::utf16_len(&lossy));
        replay.check("utf16_len", &case["s"], &got, &json!(units.len()));
    }
    replay.finish("ui_jscompat utf16_len");
}
