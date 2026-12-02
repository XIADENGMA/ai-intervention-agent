//! Replays the answers of the Python baseline against `aiia_types::page`.
//!
//! Each recorded body is parsed into the type that the recorder named, written back and compared
//! with the recorded body. A key that a type forgets is dropped on the way back, so the compare
//! fails. The page treats a `null` and a missing key alike, so `null` keys leave the recorded side
//! before the compare. A second pass adds an unknown key to every object and expects the same
//! result.

use aiia_contract::vectors::{Replay, load};
use aiia_types::page::{
    ActivateResult, BarkTestRequest, ConfigResponse, FeedbackConfigUpdate, FeedbackPromptsResponse,
    LanguageUpdate, NetworkBaseUrlStatus, NotificationConfig, NotificationConfigResponse,
    NotificationConfigUpdate, OpenConfigFileInfo, OpenConfigFileResult, SkillsResponse,
    SubmitResult, SuccessReply, WriteReply,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

const EXTRA_KEY: &str = "zz_unknown_key";

fn sorted_without_nulls(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for key in keys {
                let inner = &map[key];
                if !inner.is_null() {
                    out.insert(key.clone(), sorted_without_nulls(inner));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted_without_nulls).collect()),
        other => other.clone(),
    }
}

fn with_extras(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out: Map<String, Value> = map
                .iter()
                .map(|(key, inner)| (key.clone(), with_extras(inner)))
                .collect();
            out.insert(EXTRA_KEY.into(), json!({"nested": [1, "two", null]}));
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(with_extras).collect()),
        other => other.clone(),
    }
}

fn round_trip<T: DeserializeOwned + Serialize>(body: &Value) -> Result<Value, String> {
    let parsed: T = serde_json::from_value(body.clone()).map_err(|err| err.to_string())?;
    let written = serde_json::to_value(parsed).map_err(|err| err.to_string())?;
    Ok(sorted_without_nulls(&written))
}

fn parse_as(kind: &str, body: &Value) -> Result<Value, String> {
    match kind {
        "ConfigResponse" => round_trip::<ConfigResponse>(body),
        "NotificationConfigResponse" => round_trip::<NotificationConfigResponse>(body),
        "FeedbackPromptsResponse" => round_trip::<FeedbackPromptsResponse>(body),
        "SubmitResult" => round_trip::<SubmitResult>(body),
        "ActivateResult" => round_trip::<ActivateResult>(body),
        "WriteReply" => round_trip::<WriteReply>(body),
        "SuccessReply" => round_trip::<SuccessReply>(body),
        "OpenConfigFileInfo" => round_trip::<OpenConfigFileInfo>(body),
        "OpenConfigFileResult" => round_trip::<OpenConfigFileResult>(body),
        "NetworkBaseUrlStatus" => round_trip::<NetworkBaseUrlStatus>(body),
        "SkillsResponse" => round_trip::<SkillsResponse>(body),
        "NotificationConfigUpdate" => round_trip::<NotificationConfigUpdate>(body),
        "FeedbackConfigUpdate" => round_trip::<FeedbackConfigUpdate>(body),
        "LanguageUpdate" => round_trip::<LanguageUpdate>(body),
        "BarkTestRequest" => round_trip::<BarkTestRequest>(body),
        other => Err(format!(
            "the recorder names a type that this test does not know: {other}"
        )),
    }
}

fn cases(vectors: &Value) -> Vec<&Value> {
    ["responses", "requests"]
        .iter()
        .flat_map(|group| vectors[group].as_array().into_iter().flatten())
        .collect()
}

#[test]
fn recorded_bodies_survive_a_round_trip() {
    let vectors = load("ui_page_types").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors) {
        let kind = case["type"].as_str().unwrap();
        let what = format!("{kind}: {}", case["label"].as_str().unwrap());
        let want = sorted_without_nulls(&case["body"]);
        let got = parse_as(kind, &case["body"]).unwrap_or_else(|err| json!({ "parse error": err }));
        replay.check(&what, &case["body"], &got, &want);
    }
    replay.finish("ui_page_types");
}

#[test]
fn unknown_keys_do_not_fail_parsing() {
    let vectors = load("ui_page_types").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors) {
        let kind = case["type"].as_str().unwrap();
        let what = format!(
            "{kind} with unknown keys: {}",
            case["label"].as_str().unwrap()
        );
        let plain = parse_as(kind, &case["body"]).unwrap();
        let noisy = with_extras(&case["body"]);
        let got = parse_as(kind, &noisy).unwrap_or_else(|err| json!({ "parse error": err }));
        replay.check(&what, &noisy, &got, &plain);
    }
    replay.finish("ui_page_types (unknown keys)");
}

#[test]
fn the_notification_config_holds_the_34_keys_of_the_server() {
    let vectors = load("ui_page_types").unwrap();
    let answers: Vec<&Value> = cases(&vectors)
        .into_iter()
        .filter(|case| case["type"] == "NotificationConfigResponse")
        .collect();
    assert!(!answers.is_empty());
    for case in answers {
        let keys = case["body"]["config"].as_object().unwrap();
        assert_eq!(keys.len(), 34, "the server sends 34 keys");
        let ours = serde_json::to_value(NotificationConfig::default()).unwrap();
        for key in keys.keys() {
            assert!(ours.get(key).is_some(), "NotificationConfig lacks `{key}`");
        }
    }
}

#[test]
fn every_recorded_status_matches_the_shape_it_claims() {
    let vectors = load("ui_page_types").unwrap();
    for case in cases(&vectors) {
        let status = case["status"].as_u64().unwrap();
        let body = &case["body"];
        match case["type"].as_str().unwrap() {
            "SubmitResult" if status == 200 && body.get("success").is_some() => {
                assert_eq!(body["success"], true);
            }
            "ActivateResult" => {
                assert_eq!(body["success"] == true, status == 200, "{}", case["label"]);
            }
            _ => {}
        }
    }
}
