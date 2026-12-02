//! Replays the answers of `i18n.js` against `aiia_ui_core::lang`.
//!
//! The recorder is `tools/golden/js/ui_lang.mjs`. It runs the real script in a vm and writes
//! `contract/vectors/ui_lang.json`.

use aiia_contract::vectors::{Replay, load};
use aiia_ui_core::lang::{Hints, Lang, detect, normalize};
use serde_json::{Value, json};

fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {case}"))
}

fn maybe<'a>(case: &'a Value, key: &str) -> Option<&'a str> {
    case[key].as_str()
}

#[test]
fn normalize_matches_normalize_lang_of_the_script() {
    let vectors = load("ui_lang").unwrap();
    let mut replay = Replay::new();
    for case in vectors["normalize"].as_array().unwrap() {
        let got = normalize(text(case, "raw")).code();
        replay.check("normalize", &case["raw"], &json!(got), &case["lang"]);
    }
    replay.finish("ui_lang normalize");
}

#[test]
fn detect_matches_detect_lang_of_the_script() {
    let vectors = load("ui_lang").unwrap();
    let mut replay = Replay::new();
    for case in vectors["detect"].as_array().unwrap() {
        let hints = Hints {
            query: maybe(case, "query"),
            stored: maybe(case, "stored"),
            global: maybe(case, "global"),
            navigator: maybe(case, "navigator"),
        };
        let got = detect(&hints).code();
        let input = json!({
            "query": case["query"], "stored": case["stored"],
            "global": case["global"], "navigator": case["navigator"],
        });
        replay.check("detect", &input, &json!(got), &case["lang"]);
    }
    replay.finish("ui_lang detect");
}

#[test]
fn set_lang_writes_the_code_and_a_left_to_right_page() {
    let vectors = load("ui_lang").unwrap();
    let mut replay = Replay::new();
    for case in vectors["set_lang"].as_array().unwrap() {
        let lang = normalize(text(case, "raw"));
        let got = json!({
            "lang": lang.code(), "html_lang": lang.code(), "html_dir": lang.dir(),
            "stored": lang.code(),
        });
        let want = json!({
            "lang": case["lang"], "html_lang": case["html_lang"], "html_dir": case["html_dir"],
            "stored": case["stored"],
        });
        replay.check("set_lang", &case["raw"], &got, &want);
    }
    replay.finish("ui_lang set_lang");
}

#[test]
fn the_default_language_is_the_one_the_script_names() {
    let vectors = load("ui_lang").unwrap();
    assert_eq!(vectors["default_lang"], json!(Lang::DEFAULT.code()));
}
