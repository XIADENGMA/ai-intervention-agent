//! The texts that a failed request can show exist in every locale of the page.
//!
//! The old tests read `app.js`, cut the `return "status.…"` literals out of the two classifier
//! functions and looked the keys up in the locale files. The Rust page has no such text to read, so
//! this test runs the classifiers over every class of failure, collects the keys that come out and
//! looks them up in the files that the page loads. The locale files stay as data.
//!
//! Python tests: `test_feat_classifier_i18n_resolution_r360.py`,
//! `test_feat_classify_fetch_error_r289.py` (the locale half),
//! `test_feat_classify_http_response_r294.py` (the locale half) and
//! `test_feat_classify_http_5xx_subclass_r301.py` (the locale half).

use std::collections::BTreeSet;
use std::path::PathBuf;

use aiia_ui_core::submit::{FetchFailure, classify_fetch_error, classify_http_status, keys};
use serde_json::Value;

const LANGUAGES: [&str; 3] = ["en", "zh-CN", "zh-TW"];
const WITH_PSEUDO: [&str; 4] = ["en", "zh-CN", "zh-TW", "_pseudo/pseudo"];

fn locale(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/ai_intervention_agent/static/locales")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).expect("the locale file is readable");
    serde_json::from_str(&text).expect("the locale file is JSON")
}

/// The text of a dotted key, as `AIIA_I18N.t` finds it: nested objects, a string at the end.
fn text_of<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    key.split('.')
        .try_fold(data, |node, part| node.get(part))
        .and_then(Value::as_str)
}

/// Every key that either classifier gives for some failure, with the sentinel of a failure that no
/// class explains.
fn returned_keys() -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    let names = [
        "",
        "AbortError",
        "TimeoutError",
        "TypeError",
        "SyntaxError",
        "Error",
        "RangeError",
    ];
    let messages = [
        "",
        "Failed to fetch",
        "NetworkError when attempting to fetch resource.",
        "Load failed",
        "Unexpected token < in JSON at position 0",
        "x is not a function",
    ];
    found.insert(classify_fetch_error(None));
    for name in names {
        for message in messages {
            found.insert(classify_fetch_error(Some(&FetchFailure::new(
                name, message,
            ))));
        }
    }
    for status in 0..=999u16 {
        if let Some(key) = classify_http_status(status) {
            found.insert(key);
        }
    }
    found.insert(keys::SUBMIT_FAILED);
    found
}

#[test]
fn every_key_a_classifier_returns_resolves_in_every_locale() {
    // test_feat_classifier_i18n_resolution_r360: at least five keys, each one a text everywhere.
    let found = returned_keys();
    assert!(found.len() >= 5, "only {} keys came out", found.len());
    let mut missing = Vec::new();
    for name in WITH_PSEUDO {
        let data = locale(name);
        for key in &found {
            if !text_of(&data, key).is_some_and(|text| !text.trim().is_empty()) {
                missing.push(format!("{name}: {key}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "keys with no text:\n{}",
        missing.join("\n")
    );
}

#[test]
fn the_keys_that_define_the_error_messages_are_still_returned() {
    // r360 layer 3: these three carry the core error texts and must survive a refactor.
    let found = returned_keys();
    for key in [
        keys::NETWORK_ERROR,
        keys::REQUEST_TIMEOUT,
        keys::UNAUTHORIZED,
    ] {
        assert!(found.contains(key), "{key} is no longer returned");
    }
}

/// The keys that each old test named, with the words that it asked of them. Which failure gets
/// which key is recorded in `ui_submit` (`fetch_error` and `http_status`).
const FETCH_KEYS: [&str; 4] = [
    keys::REQUEST_TIMEOUT,
    keys::NETWORK_OFFLINE,
    keys::SERVER_RESPONSE_INVALID,
    keys::UI_RENDERING_ERROR,
];
const HTTP_KEYS: [&str; 2] = [keys::UNAUTHORIZED, keys::SERVICE_UNAVAILABLE];
const GATEWAY_KEYS: [&str; 3] = [
    keys::BAD_GATEWAY,
    keys::SERVICE_OVERLOADED,
    keys::GATEWAY_TIMEOUT,
];

fn cjk_count(text: &str) -> usize {
    text.chars()
        .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c))
        .count()
}

#[test]
fn the_texts_of_the_failures_are_translated_and_not_copied() {
    // r289 and r294: zh-CN has at least three Chinese characters and differs from the English text.
    let en = locale("en");
    let zh = locale("zh-CN");
    for key in FETCH_KEYS.iter().chain(&HTTP_KEYS) {
        let zh_text = text_of(&zh, key).expect("a zh-CN text");
        assert!(cjk_count(zh_text) >= 3, "{key} in zh-CN: {zh_text:?}");
        assert_ne!(
            text_of(&en, key),
            text_of(&zh, key),
            "{key} is the same in en and zh-CN"
        );
    }
    // The old test reads the Traditional file for presence only, which the first test covers.
    for name in LANGUAGES {
        assert!(
            text_of(&locale(name), keys::NETWORK_ERROR).is_some(),
            "{name} lost status.networkError"
        );
    }
}

#[test]
fn the_pseudo_locale_wraps_the_texts_of_the_failures() {
    let pseudo = locale("_pseudo/pseudo");
    for key in FETCH_KEYS {
        let text = text_of(&pseudo, key).expect("a pseudo text");
        assert!(
            text.starts_with("[!! ") && text.ends_with(" !!]"),
            "{key}: {text:?}"
        );
    }
    for key in HTTP_KEYS {
        let text = text_of(&pseudo, key).expect("a pseudo text");
        assert!(
            text.contains("[!!") && text.contains("!!]"),
            "{key}: {text:?}"
        );
    }
    for key in GATEWAY_KEYS {
        assert!(
            text_of(&pseudo, key).is_some_and(|text| !text.is_empty()),
            "{key}"
        );
    }
}
