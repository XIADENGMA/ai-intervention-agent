//! Replays `contract/vectors/tasks_datetime.json.gz`, recorded from Python's `datetime`.

use ai_intervention_agent::tasks::pydatetime::PyDateTime;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn parsed(text: &str) -> Value {
    match PyDateTime::from_isoformat(text) {
        Err(_) => json!({"ok": false}),
        Ok(moment) => json!({
            "ok": true,
            "fields": [
                moment.year(),
                moment.month(),
                moment.day(),
                moment.hour(),
                moment.minute(),
                moment.second(),
                moment.microsecond(),
                moment.utc_offset_micros(),
            ],
            "iso": moment.isoformat(),
            "timestamp": moment.timestamp(),
            "as_utc": moment.as_utc().isoformat(),
        }),
    }
}

/// The recorder writes a number that JSON cannot hold as text.
fn timestamp_of(value: &Value) -> f64 {
    match value {
        Value::String(text) => match text.as_str() {
            "nan" => f64::NAN,
            "inf" => f64::INFINITY,
            "-inf" => f64::NEG_INFINITY,
            other => panic!("unknown non-finite spelling {other}"),
        },
        number => number.as_f64().expect("a number"),
    }
}

#[test]
fn fromisoformat_and_isoformat_match_python() {
    let data = vectors::load("tasks_datetime").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "fromisoformat") {
        let text = case["in"].as_str().expect("text");
        replay.check("fromisoformat", &case["in"], &parsed(text), &case["out"]);
    }
    replay.finish("tasks_datetime fromisoformat");
}

#[test]
fn fromtimestamp_rounds_as_python_does() {
    let data = vectors::load("tasks_datetime").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "fromtimestamp") {
        let got = PyDateTime::from_unix_seconds_utc(timestamp_of(&case["in"]))
            .map_or(Value::Null, |moment| json!(moment.isoformat()));
        replay.check("fromtimestamp", &case["in"], &got, &case["out"]);
    }
    replay.finish("tasks_datetime fromtimestamp");
}

#[test]
fn subtraction_gives_python_total_seconds() {
    let data = vectors::load("tasks_datetime").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "total_seconds") {
        let pair = case["in"].as_array().expect("pair");
        let moments: Vec<PyDateTime> = pair
            .iter()
            .map(|text| PyDateTime::from_isoformat(text.as_str().expect("text")).expect("valid"))
            .collect();
        let got = json!(moments[0].seconds_since(&moments[1]));
        replay.check("total_seconds", &case["in"], &got, &case["out"]);
    }
    replay.finish("tasks_datetime total_seconds");
}
