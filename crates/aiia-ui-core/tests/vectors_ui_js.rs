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
