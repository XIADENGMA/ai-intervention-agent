//! Replays what `tools/golden/js/ui_shortcut_help.mjs` recorded from `keyboard_shortcut_help.js`:
//! the tree of the overlay for 11 platforms and 8 translation tables, the answer of
//! `_isTypingTarget` for 211 elements, and what the keydown listener does with 650 combinations
//! of key, modifiers, focus and overlay state.

use std::collections::HashMap;

use aiia_contract::vectors::{Replay, load};
use aiia_ui_core::shortcut_help::{
    Action, Element, Key, OVERLAY_ID, SHORTCUTS, TRIGGER_KEY, is_mac, is_typing_target,
    keydown_action, overlay, should_trigger, traps_tab,
};
use serde_json::{Value, json};

/// The recorder writes the tree with these keys, in this order.
fn tree(element: &Element) -> Value {
    let attrs: Vec<Value> = element
        .attrs
        .iter()
        .map(|(name, value)| json!([name, value]))
        .collect();
    json!({
        "tag": element.tag,
        "id": element.id,
        "class": (!element.class.is_empty()).then_some(element.class),
        "attrs": attrs,
        "tab_index": element.tab_index,
        "text": element.text,
        "children": element.children.iter().map(tree).collect::<Vec<_>>(),
    })
}

fn translator(table: &Value) -> impl Fn(&str) -> String + '_ {
    move |key| match table.as_object() {
        None => key.to_owned(),
        Some(table) => table
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_owned(),
    }
}

fn typing(spec: &Value) -> bool {
    if spec.is_null() {
        return false;
    }
    is_typing_target(
        spec["tagName"].as_str().unwrap_or_default(),
        spec["isContentEditable"] == json!(true),
        spec["contenteditable"].as_str(),
    )
}

fn key<'a>(event: &'a Value) -> Key<'a> {
    Key {
        key: event["key"].as_str().expect("a key"),
        ctrl: event["ctrlKey"] == json!(true),
        meta: event["metaKey"] == json!(true),
        alt: event["altKey"] == json!(true),
    }
}

#[test]
fn the_list_and_the_constants_are_those_of_the_script() {
    let vectors = load("ui_shortcut_help").unwrap();
    let mut replay = Replay::new();
    let none = json!(null);
    let list: Vec<Value> = SHORTCUTS
        .iter()
        .map(|shortcut| {
            json!({"keys": shortcut.keys, "i18nKey": shortcut.i18n_key, "fallback": shortcut.fallback})
        })
        .collect();
    replay.check("shortcuts", &none, &json!(list), &vectors["shortcuts"]);
    replay.check(
        "overlay id",
        &none,
        &json!(OVERLAY_ID),
        &vectors["overlay_id"],
    );
    replay.check(
        "trigger key",
        &none,
        &json!(TRIGGER_KEY),
        &vectors["trigger_key"],
    );
    replay.finish("ui_shortcut_help list");
}

#[test]
fn the_overlay_tree_is_the_one_the_script_built() {
    let vectors = load("ui_shortcut_help").unwrap();
    let mut replay = Replay::new();
    let overlays = vectors["overlays"].as_array().unwrap();
    assert!(overlays.len() >= 80, "the recording is not a stub");
    for case in overlays {
        let mac = is_mac(case["platform"].as_str().unwrap());
        let translate = translator(&case["table"]);
        let got = tree(&overlay(mac, &translate));
        replay.check(
            "overlay",
            &json!({"platform": case["platform"], "table": case["table"]}),
            &got,
            &case["tree"],
        );
    }
    replay.finish("ui_shortcut_help overlays");
}

#[test]
fn a_typing_target_is_what_the_script_says() {
    let vectors = load("ui_shortcut_help").unwrap();
    let mut replay = Replay::new();
    for case in vectors["typing"].as_array().unwrap() {
        replay.check(
            "typing",
            &case["element"],
            &json!(typing(&case["element"])),
            &case["result"],
        );
    }
    replay.finish("ui_shortcut_help typing");
}

#[test]
fn the_keydown_listener_does_what_the_script_does() {
    let vectors = load("ui_shortcut_help").unwrap();
    let mut replay = Replay::new();
    let cases = vectors["triggers"].as_array().unwrap();
    assert!(cases.len() >= 600, "the recording is not a stub");
    for case in cases {
        let open = case["open"] == json!(true);
        let pressed = key(&case["event"]);
        let focus = typing(&case["active"]);
        let action = keydown_action(open, &pressed, || focus);
        let got = json!({
            "should_trigger": should_trigger(&pressed, || focus),
            "prevented": action != Action::Nothing,
            "open_after": match action {
                Action::Show => true,
                Action::Hide => false,
                Action::Nothing => open,
            },
        });
        let want = json!({
            "should_trigger": case["should_trigger"],
            "prevented": case["prevented"],
            "open_after": case["open_after"],
        });
        replay.check(
            "keydown",
            &json!({"active": case["active"], "event": case["event"], "open": open}),
            &got,
            &want,
        );
    }
    for case in vectors["tabs"].as_array().unwrap() {
        let open = case["open"] == json!(true);
        let prevented = open && traps_tab(case["key"].as_str().unwrap());
        replay.check(
            "tab",
            &json!({"key": case["key"], "open": open}),
            &json!(prevented),
            &case["prevented"],
        );
    }
    replay.finish("ui_shortcut_help keys");
}

#[test]
fn the_recording_reaches_both_platforms_and_every_kind_of_key() {
    let vectors = load("ui_shortcut_help").unwrap();
    let mut seen: HashMap<&str, bool> = HashMap::new();
    let mut mark = |name: &'static str, hit: bool| {
        *seen.entry(name).or_insert(false) |= hit;
    };
    for case in vectors["overlays"].as_array().unwrap() {
        mark("a mac", is_mac(case["platform"].as_str().unwrap()));
        mark("not a mac", !is_mac(case["platform"].as_str().unwrap()));
        mark(
            "a translated overlay",
            case["table"]
                .as_object()
                .is_some_and(|table| !table.is_empty()),
        );
        mark("no translations", case["table"].is_null());
    }
    for case in vectors["triggers"].as_array().unwrap() {
        mark(
            "a show",
            case["open_after"] == json!(true) && case["open"] == json!(false),
        );
        mark(
            "a hide",
            case["open_after"] == json!(false) && case["open"] == json!(true),
        );
        mark(
            "a refused trigger",
            case["event"]["key"] == json!("?")
                && case["prevented"] == json!(false)
                && case["open"] == json!(false),
        );
    }
    for case in vectors["typing"].as_array().unwrap() {
        mark("a typing target", case["result"] == json!(true));
        mark("a plain element", case["result"] == json!(false));
    }
    let missing: Vec<&&str> = seen
        .iter()
        .filter(|(_, hit)| !**hit)
        .map(|(name, _)| name)
        .collect();
    assert!(
        missing.is_empty(),
        "the recording never reaches: {missing:?}"
    );
}
