//! Replays `contract/vectors/ui_unsent.json`: which closed task's text the old page offers back,
//! how it cuts the preview and what "restore" writes into the box. Recorded by
//! `tools/golden/js/ui_unsent.mjs`.

use std::collections::HashMap;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::jscompat::utf16_len;
use aiia_ui_core::unsent::{self, Closed};
use serde_json::{Value, json};

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|item| item.as_str().expect("a string").to_owned())
        .collect()
}

#[test]
fn the_offered_text_and_its_preview_follow_the_old_page() {
    let vectors = vectors::load("ui_unsent").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["picks"].as_array().expect("picks") {
        let (removed, completed) = (strings(&case["removed"]), strings(&case["completed"]));
        let parked: HashMap<String, String> = case["parked"]
            .as_object()
            .expect("parked texts")
            .iter()
            .map(|(id, text)| (id.clone(), text.as_str().expect("a text").to_owned()))
            .collect();
        let lookup = |id: &str| parked.get(id).cloned();
        let found = unsent::pick(&Closed {
            removed: &removed,
            completed: &completed,
            active: case["active"].as_str(),
            box_text: case["box_text"].as_str(),
            parked: &lookup,
        });
        replay.check(
            "offered text",
            case,
            &json!(found.clone().unwrap_or_default()),
            &case["unsent"],
        );
        let shown = found.as_deref().map(unsent::preview).unwrap_or_default();
        replay.check("bar preview", case, &json!(shown), &case["bar_preview"]);
    }
    for case in vectors["previews"].as_array().expect("previews") {
        let text = case["text"].as_str().expect("a text");
        replay.check(
            "preview",
            case,
            &json!(unsent::preview(text)),
            &case["preview"],
        );
    }
    replay.finish("ui_unsent pick and preview");
}

#[test]
fn restore_merges_like_the_old_page_and_puts_the_caret_at_the_end() {
    let vectors = vectors::load("ui_unsent").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["restores"].as_array().expect("restores") {
        let current = case["current"].as_str().expect("a text");
        let offered = case["unsent"].as_str().expect("a text");
        let value = unsent::restored(current, offered);
        replay.check("box after restore", case, &json!(value), &case["value"]);
        let end = utf16_len(&value);
        replay.check("caret", case, &json!([end, end]), &case["selection"]);
    }
    replay.finish("ui_unsent restore");
}
