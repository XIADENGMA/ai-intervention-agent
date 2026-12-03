//! Helpers that the replay tests share: reading the tagged values that the recorders write
//! (see `tools/golden/js/_ui.mjs`) and comparing two values as JavaScript would.

#![allow(dead_code)]

use std::collections::BTreeMap;

use aiia_ui_core::jscompat::{self, JsValue};
use aiia_ui_core::storage::{Storage, StorageError};
use serde_json::{Map, Value, json};

/// The elements of a recorded array, or a panic that names the set.
pub fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// `{"$utf16": [...]}` as the text that the browser boundary would give.
fn utf16_text(units: &Value) -> String {
    let units: Vec<u16> = units
        .as_array()
        .expect("utf16 units")
        .iter()
        .map(|u| u.as_u64().expect("unit") as u16)
        .collect();
    String::from_utf16_lossy(&units)
}

/// A recorded string: plain, or `$utf16` with a lone surrogate turned into U+FFFD.
pub fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Object(map) if map.len() == 1 && map.contains_key("$utf16") => {
            utf16_text(&map["$utf16"])
        }
        other => panic!("not a recorded string: {other}"),
    }
}

/// The UTF-16 code units of a recorded string, lone surrogates kept.
pub fn utf16_units(value: &Value) -> Vec<u16> {
    match value {
        Value::String(s) => s.encode_utf16().collect(),
        Value::Object(map) if map.len() == 1 && map.contains_key("$utf16") => map["$utf16"]
            .as_array()
            .expect("utf16 units")
            .iter()
            .map(|u| u.as_u64().expect("unit") as u16)
            .collect(),
        other => panic!("not a recorded string: {other}"),
    }
}

/// A recorded number: plain, or `$num` for NaN, the infinities and negative zero.
pub fn num(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().expect("f64"),
        Value::Object(map) if map.len() == 1 && map.contains_key("$num") => {
            match map["$num"].as_str().expect("tag") {
                "NaN" => f64::NAN,
                "Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                "-0" => -0.0,
                other => panic!("unknown $num tag {other}"),
            }
        }
        other => panic!("not a recorded number: {other}"),
    }
}

/// A recorded value of any type as a `JsValue`. A JSON object stands for any object.
pub fn js_value(value: &Value) -> JsValue {
    match value {
        Value::Object(map) if map.len() == 1 && map.contains_key("$utf16") => {
            JsValue::String(utf16_text(&map["$utf16"]))
        }
        Value::Object(map) if map.len() == 1 && map.contains_key("$num") => {
            JsValue::Number(num(value))
        }
        Value::Object(map) if map.len() == 1 && map.contains_key("$undefined") => {
            JsValue::Undefined
        }
        Value::Object(_) => JsValue::Object,
        Value::Array(items) => JsValue::Array(items.iter().map(js_value).collect()),
        Value::Null => JsValue::Null,
        Value::Bool(b) => JsValue::Bool(*b),
        Value::Number(n) => JsValue::Number(n.as_f64().expect("f64")),
        Value::String(s) => JsValue::String(s.clone()),
    }
}

/// How a double looks in a compared value: the JavaScript text, with `-0` kept apart from `0`.
fn canon_number(x: f64) -> Value {
    let text = if x == 0.0 && x.is_sign_negative() {
        "-0".to_owned()
    } else {
        jscompat::number_to_string(x)
    };
    json!({ "$n": text })
}

/// A form of a value that compares as JavaScript does. A number becomes its JavaScript text
/// (`1700000000000.0` and `1700000000000` are one number), a recorded special number becomes the
/// same form, and a recorded `$utf16` string becomes the lossy text. Key order is kept.
pub fn canon(value: &Value) -> Value {
    match value {
        Value::Number(n) => canon_number(n.as_f64().expect("f64")),
        Value::Object(map) if map.len() == 1 && map.contains_key("$num") => {
            canon_number(num(value))
        }
        Value::Object(map) if map.len() == 1 && map.contains_key("$utf16") => {
            Value::String(text(value))
        }
        Value::Array(items) => Value::Array(items.iter().map(canon).collect()),
        // JavaScript lists integer-like keys first, so a parsed object shows them that way.
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in jscompat::js_entries(map) {
                out.insert(key.clone(), canon(item));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// `canon` of a computed double, which may be NaN, an infinity or negative zero.
pub fn canon_f64(x: f64) -> Value {
    canon_number(x)
}

/// A recorded structure with every `$utf16` string turned into the text that the browser
/// boundary gives. Other tagged values stay as they are.
pub fn decode_strings(value: &Value) -> Value {
    match value {
        Value::Object(map) if map.len() == 1 && map.contains_key("$utf16") => {
            Value::String(text(value))
        }
        Value::Array(items) => Value::Array(items.iter().map(decode_strings).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                out.insert(key.clone(), decode_strings(item));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// The fake storage of the recorders: a map of strings that can fail on demand.
#[derive(Default)]
pub struct FakeStorage {
    pub items: BTreeMap<String, String>,
    pub fail_set: bool,
    pub fail_get: bool,
    pub fail_remove: bool,
    /// A write of this key fails while a write of any other key works.
    pub fail_set_of: Option<String>,
}

impl Storage for FakeStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
        if self.fail_get {
            return Err(StorageError("get".into()));
        }
        Ok(self.items.get(key).cloned())
    }

    fn set_item(&mut self, key: &str, value: &str) -> Result<(), StorageError> {
        if self.fail_set || self.fail_set_of.as_deref() == Some(key) {
            return Err(StorageError("quota".into()));
        }
        self.items.insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove_item(&mut self, key: &str) -> Result<(), StorageError> {
        if self.fail_remove {
            return Err(StorageError("remove".into()));
        }
        self.items.remove(key);
        Ok(())
    }
}
