//! Replays `contract/vectors/i18n.json.gz`, recorded from Python itself.

use std::collections::BTreeMap;
use std::path::Path;

use ai_intervention_agent::i18n;
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text<'a>(case: &'a Value, field: &str) -> &'a str {
    case[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} is not text in {case}"))
}

fn lang(found: Option<&str>) -> Value {
    found.map_or(Value::Null, |l| json!(l))
}

/// The bytes of a property list that the recorder stored as base64.
fn plist_bytes(plist: &Value) -> Option<Vec<u8>> {
    let encoded = plist.as_str()?;
    Some(
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("base64 plist"),
    )
}

/// The bytes of a property list as text for a failure message.
fn plist_preview(plist: &Value) -> Value {
    plist_bytes(plist).map_or(Value::Null, |bytes| json!(bytes.escape_ascii().to_string()))
}

/// A temp home directory, with the global preferences file when `plist` is given.
fn home_with(plist: &Value) -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("temp home");
    if let Some(bytes) = plist_bytes(plist) {
        let dir = home.path().join("Library").join("Preferences");
        std::fs::create_dir_all(&dir).expect("create preferences dir");
        std::fs::write(dir.join(".GlobalPreferences.plist"), bytes).expect("write plist");
    }
    home
}

#[test]
fn constants_and_catalogs_match_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    replay.check(
        "SUPPORTED_LANGS",
        &json!(null),
        &json!(i18n::SUPPORTED_LANGS),
        &data["constants"]["SUPPORTED_LANGS"],
    );
    replay.check(
        "DEFAULT_LANG",
        &json!(null),
        &json!(i18n::DEFAULT_LANG),
        &data["constants"]["DEFAULT_LANG"],
    );
    let catalogs = data["catalog"].as_object().expect("catalogs");
    replay.check(
        "catalog languages",
        &json!(null),
        &json!(catalogs.keys().collect::<Vec<_>>()),
        &json!(i18n::SUPPORTED_LANGS),
    );
    for (name, entries) in catalogs {
        let table = i18n::catalog_table(name).unwrap_or_else(|| panic!("no catalog for {name}"));
        let got: Vec<Value> = table.iter().map(|(k, v)| json!([k, v])).collect();
        replay.check(
            "catalog",
            &json!(name),
            &Value::Array(got),
            &entries.clone(),
        );
    }
    replay.finish("i18n catalogs");
}

#[test]
fn language_tags_match_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "normalize_lang") {
        let got = json!(i18n::normalize_lang(text(case, "in")));
        replay.check("normalize_lang", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "supported_lang") {
        let got = lang(i18n::supported_lang(text(case, "in")));
        replay.check("supported_lang", &case["in"], &got, &case["out"]);
    }
    replay.finish("i18n language tags");
}

#[test]
fn accept_language_matches_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "preferred_request_lang") {
        let got = lang(i18n::preferred_request_lang(text(case, "in")));
        replay.check("preferred_request_lang", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "detect_request_lang") {
        let got = json!(i18n::detect_request_lang(
            case["accept"].as_str(),
            text(case, "configured")
        ));
        let input = json!([case["accept"], case["configured"]]);
        replay.check("detect_request_lang", &input, &got, &case["out"]);
    }
    replay.finish("i18n accept-language");
}

#[test]
fn windows_language_ids_match_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "lang_from_windows_langid") {
        let id = case["in"].as_i64().expect("langid");
        let got = lang(i18n::lang_from_windows_langid(id));
        replay.check("lang_from_windows_langid", &case["in"], &got, &case["out"]);
    }
    replay.finish("i18n windows language ids");
}

#[test]
fn macos_property_lists_match_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "macos_languages") {
        let home = home_with(&case["plist"]);
        let got = json!(i18n::macos_languages(home.path()));
        let input = json!({"kind": case["kind"], "plist": plist_preview(&case["plist"])});
        replay.check("macos_languages", &input, &got, &case["out"]);
    }
    replay.finish("i18n macOS property lists");
}

#[test]
fn system_language_matches_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "detect_system_lang") {
        let home = home_with(&case["plist"]);
        let env: BTreeMap<&str, &str> = case["env"]
            .as_object()
            .expect("env")
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str().expect("env value")))
            .collect();
        let var = |name: &str| env.get(name).map(|v| (*v).to_owned());
        let got = lang(i18n::detect_system_lang_with(
            text(case, "platform"),
            &var,
            Some(home.path()),
        ));
        let input = json!({
            "platform": case["platform"],
            "env": case["env"],
            "plist": plist_preview(&case["plist"]),
        });
        replay.check("detect_system_lang", &input, &got, &case["out"]);
    }
    replay.finish("i18n system language");
}

#[test]
fn a_home_that_does_not_exist_gives_no_languages() {
    assert!(i18n::macos_languages(Path::new("/nonexistent/aiia-home")).is_empty());
    let none = |_: &str| None;
    assert_eq!(
        i18n::detect_system_lang_with("darwin", &none, Some(Path::new("/nonexistent/aiia-home"))),
        None
    );
    assert_eq!(i18n::detect_system_lang_with("darwin", &none, None), None);
}

#[test]
fn resolved_language_matches_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "resolve_lang") {
        let system = case["system"].as_str().and_then(i18n::supported_lang);
        let got = json!(i18n::resolve_lang_with(case["configured"].as_str(), || {
            system
        }));
        let input = json!([case["configured"], case["system"]]);
        replay.check("resolve_lang", &input, &got, &case["out"]);
    }
    replay.finish("i18n resolve_lang");
}

#[test]
fn locale_messages_match_python() {
    let data = vectors::load("i18n").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "get_locale_message") {
        let kwargs: Vec<(String, String)> = case["kwargs"]
            .as_object()
            .expect("kwargs")
            .iter()
            .map(|(k, v)| {
                let value = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    other => panic!("kwarg of unexpected type: {other}"),
                };
                (k.clone(), value)
            })
            .collect();
        let borrowed: Vec<(&str, &str)> = kwargs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let got = json!(i18n::get_locale_message(
            text(case, "key"),
            text(case, "lang"),
            &borrowed
        ));
        let input = json!([case["key"], case["lang"], case["kwargs"]]);
        replay.check("get_locale_message", &input, &got, &case["out"]);
    }
    replay.finish("i18n get_locale_message");
}
