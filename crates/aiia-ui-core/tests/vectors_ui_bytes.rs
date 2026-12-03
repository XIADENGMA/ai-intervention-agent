//! Replays `contract/vectors/ui_bytes.json`, recorded from `feedback_char_counter.js` by
//! `tools/golden/js/ui_bytes.mjs`.

mod common;

use std::collections::HashMap;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::bytes::{self, Level};
use aiia_ui_core::intl::NumberFormat;
use aiia_ui_core::jscompat;
use common::{cases, text, utf16_units};
use serde_json::{Value, json};

fn load() -> Value {
    vectors::load("ui_bytes").expect("load vectors")
}

/// `Intl.NumberFormat()` as the recorder saw it: a table for the normal mode, and no answer for
/// the three modes in which the page falls back to `String(count)`.
struct RecordedFormat<'a> {
    mode: &'a str,
    table: &'a serde_json::Map<String, Value>,
}

impl NumberFormat for RecordedFormat<'_> {
    fn format(&self, lang: Option<&str>, n: f64) -> Option<String> {
        assert!(lang.is_none(), "the counter uses the default locale");
        match self.mode {
            "normal" => {
                let key = jscompat::number_to_string(n);
                let formatted = self
                    .table
                    .get(&key)
                    .unwrap_or_else(|| panic!("the recorder never formatted {key}"));
                Some(formatted.as_str().expect("text").to_owned())
            }
            _ => None,
        }
    }
}

/// What the page translator gave in each recorder mode: a string only in three of them.
fn translated(mode: &str, size: &str) -> Option<String> {
    match mode {
        "template" => Some(format!("[{size}]")),
        "empty" => Some(String::new()),
        "key" => Some(bytes::I18N_KEY.to_owned()),
        "none" | "not_function" | "non_string" | "throws" => None,
        other => panic!("unknown translator mode {other}"),
    }
}

fn limit_of(value: &Value) -> Option<u64> {
    value.as_u64()
}

fn level_classes(level: Level) -> Value {
    json!(level.class().into_iter().collect::<Vec<_>>())
}

#[test]
fn wire_bytes_match_the_page_for_every_kind_of_text() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "wire_bytes") {
        let units = utf16_units(&case["text"]);
        let lossy = String::from_utf16_lossy(&units);
        replay.check(
            "wire_bytes_utf16",
            &case["text"],
            &json!(bytes::wire_bytes_utf16(&units)),
            &case["bytes"],
        );
        // The browser boundary gives U+FFFD for a lone surrogate. The count must not change.
        replay.check(
            "wire_bytes",
            &case["text"],
            &json!(bytes::wire_bytes(&lossy)),
            &case["bytes"],
        );
    }
    replay.finish("ui_bytes wire_bytes");
}

#[test]
fn the_limit_is_read_from_the_attribute() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "read_limit") {
        let raw = case["raw"].as_str();
        let got = json!(bytes::read_limit(raw));
        replay.check("read_limit", &case["raw"], &got, &case["limit"]);
    }
    replay.finish("ui_bytes read_limit");
}

#[test]
fn the_level_follows_the_limit() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "threshold") {
        let level = bytes::level(
            case["bytes"].as_u64().expect("bytes"),
            limit_of(&case["limit"]),
        );
        replay.check(
            "level",
            &json!([case["bytes"], case["limit"]]),
            &level_classes(level),
            &case["classes"],
        );
    }
    replay.finish("ui_bytes threshold");
}

#[test]
fn labels_and_counts_follow_the_translator_and_intl() {
    let data = load();
    let table = data["number_table"].as_object().expect("table");
    let mut replay = Replay::new();
    for case in cases(&data, "format_count") {
        let mode = case["intl"].as_str().expect("mode");
        let numbers = RecordedFormat { mode, table };
        let got = json!(bytes::format_count(common::num(&case["count"]), &numbers));
        replay.check(
            "format_count",
            &json!([case["count"], case["intl"]]),
            &got,
            &case["text"],
        );
    }
    for case in cases(&data, "label") {
        let intl = case["intl"].as_str().expect("mode");
        let translator = case["translator"].as_str().expect("mode");
        let numbers = RecordedFormat { mode: intl, table };
        let bytes_used = case["bytes"].as_u64().expect("bytes");
        let size = bytes::size_text(bytes_used, limit_of(&case["limit"]), &numbers);
        let got = json!(bytes::label(
            &size,
            translated(translator, &size).as_deref()
        ));
        replay.check(
            "label",
            &json!([
                case["bytes"],
                case["limit"],
                case["intl"],
                case["translator"]
            ]),
            &got,
            &case["label"],
        );
    }
    replay.finish("ui_bytes label");
}

#[test]
fn the_counter_view_matches_update_counter() {
    let data = load();
    let table = data["number_table"].as_object().expect("table");
    let mut replay = Replay::new();
    for case in cases(&data, "update") {
        let intl = case["intl"].as_str().expect("mode");
        let translator = case["translator"].as_str().expect("mode");
        let numbers = RecordedFormat { mode: intl, table };
        // `textarea.value` can be null or undefined, which the page reads as the empty text.
        let value = match &case["value"] {
            Value::Null => String::new(),
            Value::Object(map) if map.contains_key("$undefined") => String::new(),
            other => text(other),
        };
        let view = bytes::counter_view(&value, case["attr"].as_str(), &numbers, &|size| {
            translated(translator, size)
        });
        let got = json!({
            "bytes": view.bytes,
            "hidden": view.hidden,
            "text": view.text,
            "after": level_classes(view.level),
        });
        let want = json!({
            "bytes": case["bytes"],
            "hidden": case["hidden"],
            "text": text(&case["text"]),
            "after": case["after"],
        });
        replay.check("counter_view", &case["value"], &got, &want);
    }
    replay.finish("ui_bytes update");
}

#[test]
fn recorded_tables_are_not_empty() {
    let data = load();
    let table: HashMap<_, _> = data["number_table"]
        .as_object()
        .expect("table")
        .iter()
        .collect();
    assert!(table.len() >= 20);
    assert_eq!(cases(&data, "update_missing"), [json!(0), json!(0)]);
}
