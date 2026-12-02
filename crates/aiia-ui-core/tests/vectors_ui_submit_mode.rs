//! Replays `contract/vectors/ui_submit_mode.json.gz`, recorded from `feedback_submit_mode.js` by
//! `tools/golden/js/ui_submit_mode.mjs`.

mod common;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::shortcuts::submit_mode::{self, Mode, SubmitModeStore};
use aiia_ui_core::shortcuts::{ButtonState, KeyEvent};
use common::{FakeStorage, canon, cases, text};
use serde_json::{Value, json};

fn load() -> Value {
    vectors::load("ui_submit_mode").expect("load vectors")
}

/// A flag of a recorded key event. A missing field is recorded as `$undefined`, which is falsy.
fn flag(spec: &Value, name: &str) -> bool {
    spec[name].as_bool().unwrap_or(false)
}

fn event_of(spec: &Value) -> KeyEvent {
    KeyEvent {
        key: text(&spec["key"]),
        code: String::new(),
        ctrl: flag(spec, "ctrl"),
        alt: flag(spec, "alt"),
        shift: flag(spec, "shift"),
        meta: flag(spec, "meta"),
        repeat: flag(spec, "repeat"),
        is_composing: flag(spec, "composing"),
        key_code: spec["keyCode"]
            .as_u64()
            .map_or(0, |n| u32::try_from(n).expect("key code")),
    }
}

fn button_of(name: &str) -> ButtonState {
    match name {
        "enabled" => ButtonState::Enabled,
        "disabled" => ButtonState::Disabled,
        "missing" => ButtonState::Missing,
        other => panic!("unknown button state {other}"),
    }
}

#[test]
fn the_constants_are_the_ones_of_the_page() {
    let data = load();
    let c = &data["constants"];
    assert_eq!(c["STORAGE_KEY"], submit_mode::STORAGE_KEY);
    assert_eq!(c["SCHEMA_VERSION"], submit_mode::SCHEMA_VERSION);
    assert_eq!(c["DEFAULT_MODE"], Mode::DEFAULT.as_str());
    assert_eq!(c["VALID_MODES"], json!(submit_mode::VALID_MODES));
    assert_eq!(c["TARGET_ID"], submit_mode::TARGET_ID);
    assert_eq!(c["SUBMIT_BTN_ID"], submit_mode::SUBMIT_BTN_ID);
}

#[test]
fn a_stored_text_gives_the_mode_of_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "read") {
        let raw = case["raw"].as_str();
        let got = submit_mode::read_mode(raw).as_str();
        replay.check("read_mode", &case["raw"], &json!(got), &case["ret"]);
    }
    // A storage that cannot be read gives the default.
    let mut storage = FakeStorage::default();
    storage.items.insert(
        submit_mode::STORAGE_KEY.to_owned(),
        r#"{"schema_version":1,"mode":"enter","saved_at":1}"#.to_owned(),
    );
    storage.fail_get = true;
    let store = SubmitModeStore::new(storage);
    replay.check(
        "get_mode with a failing read",
        &json!(null),
        &json!(store.get_mode().as_str()),
        &data["read_fault"]["ret"],
    );
    replay.finish("ui_submit_mode read");
}

#[test]
fn only_a_plain_enter_outside_an_input_method_submits() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "enter") {
        let event = event_of(&case["spec"]);
        replay.check(
            "should_submit_on_enter",
            &case["spec"],
            &json!(submit_mode::should_submit_on_enter(&event)),
            &case["ret"],
        );
    }
    replay.finish("ui_submit_mode enter");
}

#[test]
fn scripts_of_calls_match_the_page() {
    let data = load();
    let mut replay = Replay::new();
    let mut checks = 0;
    for script in cases(&data, "scripts") {
        let name = script["name"].as_str().expect("name");
        let mut store = SubmitModeStore::new(FakeStorage::default());
        let mut clock = script["start"].as_f64().expect("start");
        let mut button = ButtonState::Enabled;
        let mut keydown_wired = false;
        let mut select_wired = false;
        for (index, op) in script["ops"].as_array().expect("ops").iter().enumerate() {
            let what = format!("{name} op {index} {}", op["op"].as_str().expect("op"));
            clock += op["advance"].as_f64().unwrap_or(0.0);
            assert_eq!(Some(clock), op["now"].as_f64(), "{what}: clock");
            let mut got = serde_json::Map::new();
            match op["op"].as_str().expect("op") {
                "faults" => {
                    let faults = &op["faults"];
                    let storage = store.storage_mut();
                    storage.fail_set = faults["set"].as_bool().expect("flag");
                    storage.fail_get = faults["get"].as_bool().expect("flag");
                    storage.fail_remove = faults["remove"].as_bool().expect("flag");
                    storage.fail_set_of = faults["mode_set"]
                        .as_bool()
                        .expect("flag")
                        .then(|| submit_mode::STORAGE_KEY.to_owned());
                }
                "raw" => match op["value"].as_str() {
                    Some(value) => {
                        store
                            .storage_mut()
                            .items
                            .insert(submit_mode::STORAGE_KEY.to_owned(), value.to_owned());
                    }
                    None => {
                        store.storage_mut().items.remove(submit_mode::STORAGE_KEY);
                    }
                },
                "set" => {
                    let ok = store.set_mode(&text(&op["mode"]), clock);
                    got.insert("ret".into(), json!(ok));
                }
                "get" => {
                    got.insert("ret".into(), json!(store.get_mode().as_str()));
                }
                "probe" => {
                    got.insert("ret".into(), json!(store.is_storage_available()));
                }
                "button" => button = button_of(op["submit"].as_str().expect("state")),
                "setup_keydown" => {
                    keydown_wired = true;
                    // The interceptor listens in the capture phase, so that it runs before
                    // the other handlers of the answer box.
                    assert_eq!(op["ret"], json!(true), "{what}");
                    assert_eq!(op["capture"], json!(true), "{what}");
                }
                "setup_select" => {
                    select_wired = true;
                    got.insert("ret".into(), json!(true));
                    got.insert("select_value".into(), json!(store.select_value()));
                }
                "select_change" => {
                    got.insert(
                        "ret".into(),
                        json!(if select_wired { "called" } else { "no-handler" }),
                    );
                    if select_wired {
                        let _ = store.set_mode(&text(&op["value"]), clock);
                    }
                }
                "key" => {
                    got.insert(
                        "ret".into(),
                        json!(if keydown_wired {
                            "called"
                        } else {
                            "no-handler"
                        }),
                    );
                    if keydown_wired {
                        let event = event_of(&op["spec"]);
                        let decision =
                            submit_mode::textarea_keydown(store.get_mode(), &event, button);
                        got.insert("prevented".into(), json!(decision.prevent_default));
                        let effects: Vec<&str> = if decision.click_submit {
                            vec!["click:submit-btn"]
                        } else {
                            vec![]
                        };
                        got.insert("effects".into(), json!(effects));
                    }
                }
                other => panic!("unknown op {other}"),
            }
            for (field, value) in &got {
                replay.check(
                    &format!("{what} {field}"),
                    &json!(null),
                    &canon(value),
                    &canon(&op[field.as_str()]),
                );
                checks += 1;
            }
            // The storage after the operation, key for key.
            let stored: serde_json::Map<String, Value> = store
                .storage()
                .items
                .iter()
                .map(|(k, v)| (k.clone(), json!(v)))
                .collect();
            replay.check(
                &format!("{what} storage"),
                &json!(null),
                &Value::Object(stored),
                &op["storage"],
            );
            checks += 1;
        }
    }
    assert!(checks > 5_000, "the script replay checked {checks} values");
    replay.finish("ui_submit_mode scripts");
}
