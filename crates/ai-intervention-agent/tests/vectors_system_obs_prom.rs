//! Replays `contract/vectors/system_obs_prom.json.gz`: the helpers that write the Prometheus text
//! of `GET /api/system/metrics`, each on the inputs that the recorder gave Python.

use ai_intervention_agent::web::prometheus::{
    Number, Observation, Sample, escape_label_value, format_histogram_bucket_labels,
    format_histogram_family, format_labels, format_metric, format_metric_family, format_value,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::Value;

fn set(name: &str) -> Vec<Value> {
    let data = vectors::load("system_obs_prom").expect("load vectors");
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

/// `null` is no labels, like an empty list.
fn labels(value: &Value) -> Vec<(String, String)> {
    value.as_array().map_or_else(Vec::new, |pairs| {
        pairs
            .iter()
            .map(|pair| (text(&pair[0]).to_owned(), text(&pair[1]).to_owned()))
            .collect()
    })
}

fn string(text: String) -> Value {
    Value::String(text)
}

#[test]
fn label_values_are_escaped_as_python_does() {
    let mut replay = Replay::new();
    for case in set("escape") {
        let got = string(escape_label_value(text(&case["in"])));
        replay.check("escape", &case["in"], &got, &case["out"]);
    }
    replay.finish("system_obs_prom escape");
}

#[test]
fn label_lists_keep_their_order() {
    let mut replay = Replay::new();
    for case in set("labels") {
        let got = string(format_labels(&labels(&case["in"])));
        replay.check("labels", &case["in"], &got, &case["out"]);
    }
    replay.finish("system_obs_prom labels");
}

#[test]
fn bucket_labels_lead_with_le_and_keep_a_label_of_that_name() {
    let mut replay = Replay::new();
    for case in set("bucket_labels") {
        let got = string(format_histogram_bucket_labels(
            text(&case["le"]),
            &labels(&case["base"]),
        ));
        replay.check("bucket_labels", &case, &got, &case["out"]);
    }
    replay.finish("system_obs_prom bucket_labels");
}

#[test]
fn numbers_print_as_python_prints_them() {
    let mut replay = Replay::new();
    for case in set("value") {
        let got = string(format_value(number(&case["in"])));
        replay.check("value", &case["in"], &got, &case["out"]);
    }
    replay.finish("system_obs_prom value");
}

#[test]
fn a_single_metric_has_help_type_and_one_line() {
    let mut replay = Replay::new();
    for case in set("metric") {
        let got = string(format_metric(
            text(&case["name"]),
            number(&case["value"]),
            text(&case["help"]),
            text(&case["type"]),
            &labels(&case["labels"]),
        ));
        replay.check("metric", &case, &got, &case["out"]);
    }
    replay.finish("system_obs_prom metric");
}

#[test]
fn a_family_prints_help_and_type_once() {
    let mut replay = Replay::new();
    for case in set("family") {
        let samples: Vec<Sample> = case["samples"]
            .as_array()
            .expect("samples")
            .iter()
            .map(|sample| Sample {
                labels: labels(&sample[0]),
                value: number(&sample[1]),
            })
            .collect();
        let got = string(format_metric_family(
            text(&case["name"]),
            text(&case["help"]),
            text(&case["type"]),
            &samples,
        ));
        replay.check("family", &case, &got, &case["out"]);
    }
    replay.finish("system_obs_prom family");
}

#[test]
fn a_histogram_sorts_its_bounds_and_closes_with_plus_inf() {
    let mut replay = Replay::new();
    for case in set("histogram") {
        let observations: Vec<Observation> = case["observations"]
            .as_array()
            .expect("observations")
            .iter()
            .map(|observation| Observation {
                labels: labels(&observation[0]),
                buckets: observation[1]
                    .as_array()
                    .expect("buckets")
                    .iter()
                    .map(|bucket| {
                        (
                            float_of(text(&bucket[0])),
                            bucket[1].as_u64().expect("count"),
                        )
                    })
                    .collect(),
                count: observation[2].as_u64().expect("count"),
                sum_seconds: float_of(text(&observation[3])),
            })
            .collect();
        let got = string(format_histogram_family(
            text(&case["name"]),
            text(&case["help"]),
            &observations,
        ));
        replay.check("histogram", &case, &got, &case["out"]);
    }
    replay.finish("system_obs_prom histogram");
}
