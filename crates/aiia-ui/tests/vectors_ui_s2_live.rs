//! Replays three small rules of `multi_task.js` that the live driver keeps.
//!
//! The recorder is `tools/golden/js/ui_s2_live.mjs`. It runs the old script in a vm and writes
//! `contract/vectors/ui_s2_live.json.gz`. The cases:
//!
//! - `typed_input`: `_hasTypedInput`, against `facts::has_typed_input`.
//! - `deep_link`: `getDeepLinkedTaskIdFromUrl`, against `facts::deep_link_id`. The recording holds
//!   what `URLSearchParams.get` gave for each name, because the browser does the parsing.
//! - `pill`: `_setSseStatus`, against `pill::pill`.
//!
//! The answers to `fetchFeedbackPromptsFresh` are replayed in `tasks_sync/tests.rs`, because that
//! rule lives in the driver.

use std::collections::HashMap;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::state::{ConnState, ImageItem, PerTask, TaskId, TaskLocal};
use aiia_ui::tasks_sync::facts::{deep_link_id, has_typed_input};
use aiia_ui::tasks_sync::pill::pill;
use serde_json::{Value, json};

fn parked(entries: &[Value]) -> PerTask {
    entries
        .iter()
        .map(|entry| {
            let id = entry["id"].as_str().expect("an id");
            let local = TaskLocal {
                text: entry["text"].as_str().map(str::to_owned),
                images: vec![
                    ImageItem::default();
                    entry["images"]
                        .as_u64()
                        .map_or(0, |count| usize::try_from(count).expect("a small count"))
                ],
                ..TaskLocal::default()
            };
            (TaskId::from(id), local)
        })
        .collect()
}

#[test]
fn typed_input_matches_the_old_script() {
    let vectors = load("ui_s2_live").unwrap();
    let cases = vectors["typed_input"].as_array().unwrap();
    assert!(cases.len() >= 500, "the recording is not a stub");
    let mut replay = Replay::new();
    for case in cases {
        let per_task = parked(case["per_task"].as_array().unwrap());
        let active = case["active"].as_str().map(TaskId::from);
        let shown = usize::try_from(case["shown_images"].as_u64().unwrap()).unwrap();
        let got = has_typed_input(
            case["box_text"].as_str().unwrap(),
            shown,
            &per_task,
            active.as_ref(),
        );
        replay.check("typed_input", case, &json!(got), &case["typed"]);
    }
    replay.finish("ui_s2_live typed_input");
}

#[test]
fn the_deep_link_matches_the_old_script() {
    let vectors = load("ui_s2_live").unwrap();
    let cases = vectors["deep_link"].as_array().unwrap();
    assert!(cases.len() >= 500, "the recording is not a stub");
    let mut replay = Replay::new();
    for case in cases {
        let params: HashMap<&str, Option<&str>> = case["params"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let got = deep_link_id(|name| params.get(name).copied().flatten().map(str::to_owned));
        replay.check("deep_link", case, &json!(got), &case["id"]);
    }
    replay.finish("ui_s2_live deep_link");
}

#[test]
fn the_pill_matches_the_old_script() {
    let vectors = load("ui_s2_live").unwrap();
    let cases = vectors["pill"].as_array().unwrap();
    assert!(cases.len() >= 200, "the recording is not a stub");
    let mut replay = Replay::new();
    for case in cases {
        let state = match case["state"].as_str().unwrap() {
            "connected" => ConnState::Connected,
            "reconnecting" => ConnState::Reconnecting,
            "disconnected" => ConnState::Disconnected,
            other => panic!("unknown state {other}"),
        };
        let table = case["table"].as_object().unwrap();
        let got = pill(state, |key| {
            table
                .get(key)
                .and_then(Value::as_str)
                .map_or_else(|| key.to_owned(), str::to_owned)
        });
        let got = json!({
            "attributes": {
                "data-sse-state": got.state,
                "title": got.description,
                "aria-label": got.description,
                "data-i18n-title": got.description_key,
                "data-i18n-aria-label": got.description_key,
            },
            "label_i18n": got.words_key,
            "label_text": got.words,
        });
        let want = json!({
            "attributes": case["attributes"],
            "label_i18n": case["label_i18n"],
            "label_text": case["label_text"],
        });
        replay.check("pill", case, &got, &want);
    }
    replay.finish("ui_s2_live pill");
}

#[test]
fn the_recording_reaches_every_branch_of_the_rules() {
    let vectors = load("ui_s2_live").unwrap();
    let typed = vectors["typed_input"].as_array().unwrap();
    assert!(typed.iter().any(|case| case["typed"] == json!(true)));
    assert!(typed.iter().any(|case| case["typed"] == json!(false)));
    let links = vectors["deep_link"].as_array().unwrap();
    assert!(links.iter().any(|case| case["bark_pending"] == json!(true)));
    assert!(links.iter().any(|case| case["id"] == json!("")));
    assert!(
        links
            .iter()
            .any(|case| case["id"].as_str().is_some_and(|id| id.len() > 10))
    );
    let pills = vectors["pill"].as_array().unwrap();
    for state in ["connected", "reconnecting", "disconnected"] {
        assert!(pills.iter().any(|case| case["state"] == json!(state)));
    }
}
