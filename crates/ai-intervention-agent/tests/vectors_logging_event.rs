//! Replays `contract/vectors/logging_event.json`, recorded from `enhanced_logging.py`.

use ai_intervention_agent::logging::{EventValue, format_event};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use unicode_general_category::{GeneralCategory, get_general_category};

/// A value of the kinds that a vector can hold.
enum Sample {
    Text(String),
    Flag(bool),
    Int(i128),
    Float(f64),
    Nothing,
}

impl Sample {
    fn from_tagged(tagged: &Value) -> Self {
        let (tag, payload) = tagged
            .as_object()
            .and_then(|object| object.iter().next())
            .expect("a tagged value");
        match tag.as_str() {
            "s" => Sample::Text(payload.as_str().expect("text").to_owned()),
            "b" => Sample::Flag(payload.as_bool().expect("a flag")),
            "i" => Sample::Int(
                payload
                    .as_str()
                    .expect("digits")
                    .parse()
                    .expect("an integer"),
            ),
            "f" => Sample::Float(payload.as_str().expect("a float").parse().expect("a float")),
            "n" => Sample::Nothing,
            other => panic!("unknown tag {other}"),
        }
    }
}

impl EventValue for Sample {
    fn render(&self) -> String {
        match self {
            Sample::Text(text) => text.render(),
            Sample::Flag(flag) => flag.render(),
            Sample::Int(number) => number.render(),
            Sample::Float(number) => number.render(),
            Sample::Nothing => None::<bool>.render(),
        }
    }
}

#[test]
fn values_print_like_python() {
    let data = vectors::load("logging_event").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["values"].as_array().expect("cases") {
        let got = Sample::from_tagged(&case["in"]).render();
        replay.check("value", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("logging_event values");
}

#[test]
fn event_lines_match_python() {
    let data = vectors::load("logging_event").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["lines"].as_array().expect("cases") {
        let context: Vec<(&str, Sample)> = case["context"]
            .as_array()
            .expect("context")
            .iter()
            .map(|pair| {
                (
                    pair[0].as_str().expect("a key"),
                    Sample::from_tagged(&pair[1]),
                )
            })
            .collect();
        let pairs: Vec<(&str, &dyn EventValue)> = context
            .iter()
            .map(|(key, value)| (*key, value as &dyn EventValue))
            .collect();
        let got = format_event(case["name"].as_str().expect("a name"), &pairs);
        replay.check(
            "event",
            &json!([case["name"], case["context"]]),
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("logging_event lines");
}

/// The text that a verdict stands for, for the code point `ch` after `prefix`.
fn expected(kind: &str, prefix: &str, ch: char, special: &[(u32, String)]) -> String {
    let code = u32::from(ch);
    match kind {
        "bare" => format!("{prefix}{ch}"),
        "quoted" => format!("'{prefix}{ch}'"),
        "x" => format!("'{prefix}\\x{code:02x}'"),
        "u" => format!("'{prefix}\\u{code:04x}'"),
        "U" => format!("'{prefix}\\U{code:08x}'"),
        "other" => special
            .iter()
            .find(|(point, _)| *point == code)
            .map(|(_, text)| text.clone())
            .expect("a special case is listed"),
        other => panic!("unknown verdict {other}"),
    }
}

#[test]
fn every_code_point_is_printed_like_python() {
    let data = vectors::load("logging_event").expect("load vectors");
    let points = &data["code_points"];
    // Python 3.13 knows Unicode 15.1 and this crate knows 16.0. Python calls the new
    // characters unassigned and escapes them, so they are not compared. The characters that no
    // version assigns, such as U+FFFF, are compared.
    let unassigned: Vec<(u32, u32)> = points["unassigned"]
        .as_array()
        .expect("ranges")
        .iter()
        .map(|range| {
            (
                u32::try_from(range[0].as_u64().expect("start")).expect("a code point"),
                u32::try_from(range[1].as_u64().expect("end")).expect("a code point"),
            )
        })
        .collect();
    let is_new_in_rust = |code: u32, ch: char| {
        let at = unassigned.partition_point(|(_, last)| *last < code);
        unassigned.get(at).is_some_and(|(first, _)| *first <= code)
            && get_general_category(ch) != GeneralCategory::Unassigned
    };

    let mut replay = Replay::new();
    for (name, probe) in points["probes"].as_object().expect("probes") {
        let prefix = probe["prefix"].as_str().expect("a prefix");
        let special: Vec<(u32, String)> = probe["special"]
            .as_array()
            .expect("special cases")
            .iter()
            .map(|pair| {
                (
                    u32::try_from(pair[0].as_u64().expect("a code point")).expect("a code point"),
                    pair[1].as_str().expect("text").to_owned(),
                )
            })
            .collect();
        for class in probe["classes"].as_array().expect("classes") {
            let first = u32::try_from(class[0].as_u64().expect("first")).expect("a code point");
            let last = u32::try_from(class[1].as_u64().expect("last")).expect("a code point");
            let kind = class[2].as_str().expect("a verdict");
            let wrong: Vec<u32> = (first..=last)
                .filter_map(|code| char::from_u32(code).map(|ch| (code, ch)))
                .filter(|(code, ch)| !is_new_in_rust(*code, *ch))
                .filter(|(_, ch)| {
                    let text = format!("{prefix}{ch}");
                    text.render() != expected(kind, prefix, *ch, &special)
                })
                .map(|(code, _)| code)
                .collect();
            replay.check(
                &format!("code points, probe {name}"),
                &json!([first, last, kind]),
                &json!(wrong),
                &json!([]),
            );
        }
    }
    replay.finish("logging_event code points");
}
