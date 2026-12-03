//! The words of the connection pill, read from the real locale files.
//!
//! `ui_s2_live` records `_setSseStatus` with a table of translations that the recorder makes up.
//! This test gives the pill of the Rust page the catalogs that the page loads and asks what a
//! reader sees in each language and each state.
//!
//! Python test: `test_connection_pill_says_what_is_wrong_r1023.py`, classes
//! `TestTheWordsFollowTheState` and `TestTheShortStringsExist`. The colour, contrast, phone and
//! one-line classes of that file read `main.css` only.

use std::path::PathBuf;

use aiia_ui::state::ConnState;
use aiia_ui::tasks_sync::pill::{Pill, pill};
use serde_json::Value;

const LANGUAGES: [&str; 3] = ["en", "zh-CN", "zh-TW"];
const STATES: [ConnState; 3] = [
    ConnState::Connected,
    ConnState::Reconnecting,
    ConnState::Disconnected,
];

/// The key of the short words and of the long description of a state inside `page.sseStatus`.
fn keys_of(state: ConnState) -> (&'static str, &'static str) {
    match state {
        ConnState::Connected => ("label", "connected"),
        ConnState::Reconnecting => ("reconnecting", "reconnecting"),
        ConnState::Disconnected => ("labelDisconnected", "disconnected"),
    }
}

const ENGLISH_FALLBACK: [(ConnState, &str); 3] = [
    (ConnState::Connected, "Live"),
    (ConnState::Reconnecting, "Reconnecting\u{2026}"),
    (ConnState::Disconnected, "Offline"),
];

fn locale(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/ai_intervention_agent/static/locales")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).expect("the locale file is readable");
    serde_json::from_str(&text).expect("the locale file is JSON")
}

fn strings(language: &str) -> Value {
    locale(language)["page"]["sseStatus"].clone()
}

/// `AIIA_I18N.t` for a plain text: the text of the dotted key, or the key.
fn lookup(data: &Value) -> impl Fn(&str) -> String + '_ {
    move |key| {
        key.split('.')
            .try_fold(data, |node, part| node.get(part))
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_owned()
    }
}

fn pill_in(language: &str, state: ConnState) -> Pill {
    let data = locale(language);
    pill(state, lookup(&data))
}

#[test]
fn the_words_are_the_short_string_of_the_state_in_each_language() {
    for language in LANGUAGES {
        let table = strings(language);
        for state in STATES {
            let (words, long) = keys_of(state);
            let got = pill_in(language, state);
            assert_eq!(
                got.words,
                table[words].as_str().unwrap(),
                "{language} {state:?} words"
            );
            assert_eq!(
                got.description,
                table[long].as_str().unwrap(),
                "{language} {state:?} tooltip"
            );
            assert_eq!(got.state, state.as_str());
        }
    }
}

#[test]
fn the_keys_on_the_pill_are_those_a_language_change_translates_by() {
    for state in STATES {
        let (words, long) = keys_of(state);
        let got = pill_in("en", state);
        assert_eq!(got.words_key, format!("page.sseStatus.{words}"));
        assert_eq!(got.description_key, format!("page.sseStatus.{long}"));
    }
}

#[test]
fn a_story_of_states_shows_the_words_of_each_step() {
    let table = strings("en");
    let story = [
        ConnState::Reconnecting,
        ConnState::Disconnected,
        ConnState::Reconnecting,
        ConnState::Connected,
        ConnState::Disconnected,
    ];
    let words: Vec<String> = story
        .iter()
        .map(|state| pill_in("en", *state).words)
        .collect();
    let want: Vec<String> = story
        .iter()
        .map(|state| table[keys_of(*state).0].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(words, want);
}

#[test]
fn words_that_are_not_translated_fall_back_to_english() {
    let english = strings("en");
    for (state, fallback) in ENGLISH_FALLBACK {
        // A table that has no entry gives the key back, which is what a missing text looks like.
        let got = pill(state, |key| key.to_owned());
        assert_eq!(got.words, fallback, "{state:?}");
        // The English text of the tooltip is in the code as well as in the locale file.
        assert_eq!(
            got.description,
            english[keys_of(state).1].as_str().unwrap(),
            "{state:?}"
        );
    }
}

#[test]
fn words_that_are_translated_to_nothing_fall_back_to_english() {
    // A pill without words is a dot nobody can read.
    for (state, fallback) in ENGLISH_FALLBACK {
        let got = pill(state, |_| String::new());
        assert_eq!(got.words, fallback, "{state:?}");
    }
}

#[test]
fn each_language_has_short_strings_that_fit_a_pill() {
    for language in LANGUAGES {
        let table = strings(language);
        // The pill sits next to the title and two buttons on a phone.
        let limit = if language == "en" { 14 } else { 8 };
        let mut shown = Vec::new();
        for state in STATES {
            let text = table[keys_of(state).0].as_str().unwrap_or("");
            assert!(
                !text.trim().is_empty(),
                "{language} lacks the words of {state:?}"
            );
            assert!(
                text.chars().count() <= limit,
                "{language} {text:?} is too long"
            );
            shown.push(text.to_owned());
        }
        shown.sort();
        shown.dedup();
        assert_eq!(shown.len(), 3, "{language} does not tell the states apart");
    }
}
