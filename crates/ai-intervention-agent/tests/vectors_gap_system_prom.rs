//! Replays `contract/vectors/gap_system_prom.json`: the fixed values that the tests of r186 hand to
//! the three helpers that write Prometheus text.
//!
//! - `escape`: `test_escapes_backslash`, `test_escapes_double_quote`, `test_escapes_newline`,
//!   `test_escapes_all_three_together`, `test_empty_string_pass_through`.
//! - `labels`: `test_empty_dict_returns_empty_string`, `test_none_returns_empty_string`,
//!   `test_single_label`, `test_multiple_labels_preserve_insertion_order`,
//!   `test_label_value_is_escaped`. Python tells `{}` from `None`, and Rust has one empty list.
//! - `metric`: `test_counter_emits_three_lines`, `test_gauge_with_labels`,
//!   `test_int_value_renders_as_integer`, `test_float_inf_renders_as_plus_inf`,
//!   `test_float_negative_inf_renders_as_minus_inf`, `test_float_nan_renders_as_nan`.
//!
//! The Python tests look for a part of the text. Here the whole text is compared.

use ai_intervention_agent::web::prometheus::{
    Number, escape_label_value, format_labels, format_metric,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::Value;

fn set(name: &str) -> Vec<Value> {
    let data = vectors::load("gap_system_prom").expect("load vectors");
    data[name].as_array().expect("a set of cases").clone()
}

fn text(value: &Value) -> &str {
    value.as_str().expect("text")
}

/// The text of a float as the recorder wrote it: `repr`, or one of the three that JSON lacks.
fn float_of(text: &str) -> f64 {
    match text {
        "nan" => f64::NAN,
        "inf" => f64::INFINITY,
        "-inf" => f64::NEG_INFINITY,
        other => other.parse().expect("a float"),
    }
}

fn number(value: &Value) -> Number {
    let (kind, digits) = (text(&value[0]), text(&value[1]));
    match kind {
        "float" => Number::Float(float_of(digits)),
        "int" => Number::Int(digits.parse().expect("an integer")),
        other => panic!("unknown kind {other}"),
    }
}

fn labels(value: &Value) -> Vec<(String, String)> {
    value
        .as_array()
        .expect("a list of pairs")
        .iter()
        .map(|pair| (text(&pair[0]).to_owned(), text(&pair[1]).to_owned()))
        .collect()
}

#[test]
fn the_label_values_of_the_tests_are_escaped_as_python_escaped_them() {
    let mut replay = Replay::new();
    for case in set("escape") {
        let got = Value::String(escape_label_value(text(&case["in"])));
        replay.check("escape", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_system_prom escape");
}

#[test]
fn the_label_lists_of_the_tests_print_as_python_printed_them() {
    let mut replay = Replay::new();
    for case in set("labels") {
        let got = Value::String(format_labels(&labels(&case["in"])));
        replay.check("labels", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_system_prom labels");
}

#[test]
fn the_metrics_of_the_tests_print_help_type_and_the_line_python_printed() {
    let mut replay = Replay::new();
    for case in set("metric") {
        let got = Value::String(format_metric(
            text(&case["name"]),
            number(&case["value"]),
            text(&case["help"]),
            text(&case["type"]),
            &labels(&case["labels"]),
        ));
        replay.check("metric", &case, &got, &case["out"]);
    }
    replay.finish("gap_system_prom metric");
}
