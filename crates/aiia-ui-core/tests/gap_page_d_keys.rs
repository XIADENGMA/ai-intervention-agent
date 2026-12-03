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

// ---- every text that the page code asks for ----

/// The folders of the Rust page whose sources ask for texts.
const PAGE_SOURCES: [&str; 5] = [
    "src",
    "../aiia-ui/src",
    "../aiia-ui-web/src",
    "../aiia-ui-render/src",
    "../aiia-ui-lottie/src",
];

/// The roots of `en.json` that hold texts. `aiia` holds no text: it names the storage keys.
const ROOTS: [&str; 9] = [
    "page",
    "feedback",
    "settings",
    "status",
    "validation",
    "env",
    "notify",
    "theme",
    "shortcuts",
];

/// Names that look like a key and are not one: the prefix that the notification hint tests with
/// `starts_with` and the made-up key of a unit test.
const NOT_KEYS: [&str; 2] = ["status.notifFallback", "shortcuts.x"];

fn rust_files(folder: &std::path::Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("a source folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// The string literals of a Rust source, without those in comments and without character
/// literals such as `'"'`.
fn literals(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
            }
            b'\'' => {
                // `'x'` and `'\x'` are characters. A lifetime has no closing quote that near.
                if bytes.get(at + 2) == Some(&b'\'') {
                    at += 3;
                } else if bytes.get(at + 1) == Some(&b'\\') {
                    let close = source[at + 2..].find('\'').map_or(1, |n| n + 1);
                    at += 2 + close;
                } else {
                    at += 1;
                }
            }
            b'"' => {
                let mut end = at + 1;
                while end < bytes.len() && bytes[end] != b'"' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                found.push(source[at + 1..end.min(bytes.len())].to_owned());
                at = end + 1;
            }
            _ => at += 1,
        }
    }
    found
}

fn is_key(text: &str) -> bool {
    let mut parts = text.split('.');
    let Some(root) = parts.next() else {
        return false;
    };
    let rest: Vec<&str> = parts.collect();
    ROOTS.contains(&root)
        && !rest.is_empty()
        && rest.iter().all(|part| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        && !NOT_KEYS.contains(&text)
}

/// The names between `{{` and `}}` of a text, in order.
fn placeholders(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            break;
        };
        found.push(after[..close].trim().to_owned());
        rest = &after[close + 2..];
    }
    found.sort();
    found.dedup();
    found
}

fn asked_keys() -> BTreeSet<String> {
    let mut files = Vec::new();
    for folder in PAGE_SOURCES {
        rust_files(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(folder),
            &mut files,
        );
    }
    let mut keys = BTreeSet::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("a source file");
        keys.extend(literals(&source).into_iter().filter(|text| is_key(text)));
    }
    keys
}

#[test]
fn every_text_the_page_code_asks_for_is_in_every_locale_with_the_same_placeholders() {
    // r903 `TestStrings`, r901 and r819 (the texts of the tray and its grip), r1019 (the message of
    // a refused batch), r1023 and `feat_sse_status_indicator` (the pill), mining8 (the iOS banner)
    // and r713 (the closed card): each asked that the keys of one feature exist in every locale
    // with the placeholders of English. This asks it of every key that the Rust page names.
    let asked = asked_keys();
    assert!(
        asked.len() >= 150,
        "the scan found only {} keys",
        asked.len()
    );
    let english = locale("en");
    let mut problems = Vec::new();
    for key in &asked {
        let want = text_of(&english, key).map(placeholders);
        for name in WITH_PSEUDO {
            let data = locale(name);
            match text_of(&data, key) {
                None => problems.push(format!("{name}: {key} has no text")),
                Some(text) if text.trim().is_empty() => {
                    problems.push(format!("{name}: {key} is empty"));
                }
                Some(text) => {
                    if want
                        .as_ref()
                        .is_some_and(|want| *want != placeholders(text))
                    {
                        problems.push(format!("{name}: {key} has other placeholders"));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_scan_sees_the_keys_of_the_features_that_the_old_tests_named() {
    // A guard for the scan itself: a few keys that old tests asked for by name.
    let asked = asked_keys();
    for key in [
        "page.imageEnlarge",
        "page.imageEnlargeNamed",
        "status.imageDimensionsLabel",
        "page.sseStatus.labelDisconnected",
        "status.closedTitle",
        "status.closedHint",
        "status.unauthorized",
    ] {
        assert!(
            asked.contains(key),
            "the page code no longer asks for {key}"
        );
    }
}
