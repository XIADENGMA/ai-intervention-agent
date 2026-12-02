//! Replays `contract/vectors/ui_js.json`: what the JavaScript engine answered for the
//! conversions that the page rules use. Recorded by `tools/golden/js/ui_js.mjs`.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::js;
use serde_json::{Value, json};

fn bits(x: f64) -> Value {
    if x.is_nan() {
        json!("nan")
    } else {
        json!(format!("{:016x}", x.to_bits()))
    }
}

fn from_bits(text: &str) -> f64 {
    if text == "nan" {
        f64::NAN
    } else {
        f64::from_bits(u64::from_str_radix(text, 16).expect("hex bits"))
    }
}

fn order(ordering: std::cmp::Ordering) -> i64 {
    match ordering {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[test]
fn numbers_read_from_text_like_the_engine() {
    let vectors = vectors::load("ui_js").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["numbers"].as_array().expect("numbers") {
        let text = case["text"].as_str().expect("text");
        replay.check(
            "Number(text)",
            &case["text"],
            &bits(js::string_to_number(text)),
            &case["bits"],
        );
    }
    replay.finish("ui_js numbers");
}

#[test]
fn rounding_and_printing_match_the_engine() {
    let vectors = vectors::load("ui_js").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["rounding"].as_array().expect("rounding") {
        let x = from_bits(case["x_bits"].as_str().expect("x_bits"));
        replay.check(
            "Math.round",
            &case["x"],
            &bits(js::round(x)),
            &case["round_bits"],
        );
        replay.check(
            "String(x)",
            &case["x"],
            &json!(js::number_to_string(x)),
            &case["text"],
        );
    }
    replay.finish("ui_js rounding");
}

#[test]
fn base_36_matches_the_engine() {
    let vectors = vectors::load("ui_js").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["base36"].as_array().expect("base36") {
        let n = case["n"].as_i64().expect("an integer time");
        replay.check(
            "n.toString(36)",
            &case["n"],
            &json!(js::integer_to_base36(n)),
            &case["text"],
        );
    }
    for case in vectors["fraction_digits"]
        .as_array()
        .expect("fraction_digits")
    {
        let x = case["x"].as_f64().expect("a fraction");
        replay.check(
            "x.toString(36).slice(2, 10)",
            &case["x"],
            &json!(js::fraction_base36_digits(x, 8)),
            &case["digits"],
        );
    }
    replay.finish("ui_js base 36");
}

#[test]
fn encoding_truth_text_and_order_match_the_engine() {
    let vectors = vectors::load("ui_js").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["encoded"].as_array().expect("encoded") {
        let text = case["text"].as_str().expect("text");
        replay.check(
            "encodeURIComponent",
            &case["text"],
            &json!(js::encode_uri_component(text)),
            &case["encoded"],
        );
    }
    for case in vectors["conversions"].as_array().expect("conversions") {
        let value: &Value = &case["value"];
        replay.check(
            "truthiness",
            value,
            &json!(js::truthy(value)),
            &case["truthy"],
        );
        replay.check(
            "String(value)",
            value,
            &json!(js::to_js_string(value)),
            &case["text"],
        );
    }
    for case in vectors["order"].as_array().expect("order") {
        let (a, b) = (
            case["a"].as_str().expect("a"),
            case["b"].as_str().expect("b"),
        );
        replay.check(
            "a < b",
            &json!([a, b]),
            &json!(order(js::compare_utf16(a, b))),
            &case["order"],
        );
    }
    replay.finish("ui_js encoding and order");
}

#[test]
fn trimming_the_larger_number_and_cutting_text_match_the_engine() {
    let vectors = vectors::load("ui_js").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["trims"].as_array().expect("trims") {
        let text = case["text"].as_str().expect("text");
        replay.check(
            "text.trim()",
            &case["text"],
            &json!(js::trim(text)),
            &case["trimmed"],
        );
    }
    for case in vectors["maxima"].as_array().expect("maxima") {
        let a = from_bits(case["a_bits"].as_str().expect("a_bits"));
        let b = from_bits(case["b_bits"].as_str().expect("b_bits"));
        replay.check(
            "Math.max(a, b)",
            &json!([case["a"], case["b"]]),
            &bits(js::max(a, b)),
            &case["max_bits"],
        );
    }
    for case in vectors["cuts"].as_array().expect("cuts") {
        let text = case["text"].as_str().expect("text");
        let units = usize::try_from(case["units"].as_u64().expect("units")).expect("small");
        replay.check(
            "text.length",
            &case["text"],
            &json!(js::utf16_len(text)),
            &case["length"],
        );
        replay.check(
            "text.substring(0, units)",
            &json!([text, units]),
            &json!(js::prefix_utf16(text, units)),
            &case["cut"],
        );
    }
    replay.finish("ui_js trim, max and cut");
}

#[test]
fn the_order_of_object_keys_matches_the_engine() {
    let vectors = vectors::load("ui_js").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for run in vectors["key_runs"].as_array().expect("key_runs") {
        let mut map = js::KeyedMap::new();
        for op in run["ops"].as_array().expect("ops") {
            let key = op[1].as_str().expect("key");
            match op[0].as_str().expect("op name") {
                "set" => map.insert(key, ()),
                "delete" => {
                    map.remove(key);
                }
                other => panic!("unknown operation {other}"),
            }
        }
        replay.check(
            "Object.keys after the writes",
            &run["ops"],
            &json!(map.keys()),
            &run["keys"],
        );
        replay.check(
            "for...in after the writes",
            &run["ops"],
            &json!(map.iter().map(|(key, _)| key).collect::<Vec<_>>()),
            &run["for_in"],
        );
    }
    replay.finish("ui_js key order");
}
