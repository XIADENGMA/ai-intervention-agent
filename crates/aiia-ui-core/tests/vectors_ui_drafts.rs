//! Replays `contract/vectors/ui_drafts.json.gz`, recorded from `feedback_drafts.js` by
//! `tools/golden/js/ui_drafts.mjs`.

mod common;

use std::collections::BTreeMap;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::drafts::{
    self, DraftSession, DraftStorage, Memory, PageState, StorageError, TimerActions,
};
use aiia_ui_core::jscompat;
use common::{canon, cases, decode_strings, text};
use serde_json::{Map, Value, json};

fn load() -> Value {
    vectors::load("ui_drafts").expect("load vectors")
}

/// The fake storage of the recorder: a map of strings that can fail on demand.
#[derive(Default)]
struct FakeStorage {
    items: BTreeMap<String, String>,
    fail_set: bool,
    fail_get: bool,
    fail_remove: bool,
    fail_drafts_set: bool,
}

impl DraftStorage for FakeStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
        if self.fail_get {
            return Err(StorageError("get".into()));
        }
        Ok(self.items.get(key).cloned())
    }

    fn set_item(&mut self, key: &str, value: &str) -> Result<(), StorageError> {
        if self.fail_set || (self.fail_drafts_set && key == drafts::STORAGE_KEY) {
            return Err(StorageError("quota".into()));
        }
        self.items.insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove_item(&mut self, key: &str) -> Result<(), StorageError> {
        if self.fail_remove {
            return Err(StorageError("remove".into()));
        }
        self.items.remove(key);
        Ok(())
    }
}

/// The drafts object that the page gets from `JSON.parse`: an object, or an array whose indexes
/// are the keys.
fn drafts_map(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map.clone(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| (i.to_string(), item.clone()))
            .collect(),
        other => panic!("not a drafts object: {other}"),
    }
}

#[test]
fn the_constants_are_the_ones_of_the_page() {
    let data = load();
    let c = &data["constants"];
    assert_eq!(c["STORAGE_KEY"], drafts::STORAGE_KEY);
    assert_eq!(c["SCHEMA_VERSION"], drafts::SCHEMA_VERSION);
    assert_eq!(c["TARGET_ID"], drafts::TARGET_ID);
    assert_eq!(c["TTL_MS"].as_f64(), Some(drafts::TTL_MS));
    assert_eq!(c["MAX_DRAFTS"], drafts::MAX_DRAFTS);
    assert_eq!(c["INPUT_DEBOUNCE_MS"], drafts::INPUT_DEBOUNCE_MS);
    assert_eq!(c["SYNC_INTERVAL_MS"], drafts::SYNC_INTERVAL_MS);
}

#[test]
fn entries_normalize_as_in_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "normalize") {
        let entry = jscompat::parse_json(case["raw"].as_str().expect("raw")).expect("json");
        let got = match drafts::normalize_draft(&entry) {
            Some(draft) => {
                json!({ "text": draft.text, "saved_at": jscompat::json_number(draft.saved_at) })
            }
            None => Value::Null,
        };
        replay.check(
            "normalize_draft",
            &case["raw"],
            &canon(&got),
            &canon(&decode_strings(&case["ret"])),
        );
    }
    replay.finish("ui_drafts normalize");
}

#[test]
fn ttl_order_and_cap_match_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "apply") {
        let parsed = jscompat::parse_json(case["raw"].as_str().expect("raw")).expect("json");
        let now = case["now"].as_f64().expect("now");
        let got = drafts::apply_ttl_and_lru(&drafts_map(&parsed), now).to_json();
        replay.check(
            "apply_ttl_and_lru",
            &json!([case["raw"], case["now"]]),
            &canon(&got),
            &canon(&decode_strings(&case["ret"])),
        );
    }
    replay.finish("ui_drafts apply");
}

/// The text of a recorded answer-box value or task id, which may be a `$utf16` string.
fn string_arg(value: &Value) -> String {
    text(value)
}

/// `window.activeTaskId` as recorded: only a string counts. The empty string is kept, so that the
/// rule for it lives in the code under test.
fn active_task(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// The memory cache of an operation: the recorded object, or the object that the recorder parsed
/// from a text whose key order is not the JavaScript order.
fn memory_of(op: &Value) -> Memory {
    let value = match op.get("memory_raw").and_then(Value::as_str) {
        Some(raw) => jscompat::parse_json(raw).expect("memory text"),
        None => decode_strings(&op["memory"]),
    };
    match value {
        Value::Object(map) => map,
        other => panic!("memory is not an object: {other}"),
    }
}

/// Compare the storage text of the recorder with the text that Rust wrote. They must be equal. A
/// text with a lone surrogate escape cannot be equal, because Rust holds U+FFFD there, so those
/// are compared as parsed values.
fn storage_matches(got: &BTreeMap<String, String>, want: &Value) -> bool {
    let want = want.as_object().expect("storage dump");
    if got.len() != want.len() {
        return false;
    }
    got.iter().all(|(key, text)| {
        let Some(recorded) = want.get(key).and_then(Value::as_str) else {
            return false;
        };
        if text == recorded {
            return true;
        }
        if serde_json::from_str::<Value>(recorded).is_ok() {
            return false;
        }
        match (jscompat::parse_json(text), jscompat::parse_json(recorded)) {
            (Ok(a), Ok(b)) => canon(&a) == canon(&b),
            _ => false,
        }
    })
}

fn actions_trace(actions: TimerActions, set_timeout: &[u64]) -> Value {
    json!({
        "set_timeout": set_timeout,
        "clear_timeout": u32::from(actions.clear_debounce),
        "set_interval": if actions.start_interval { vec![drafts::SYNC_INTERVAL_MS] } else { vec![] },
        "clear_interval": u32::from(actions.clear_interval),
    })
}

#[test]
fn scripts_of_calls_match_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for script in cases(&data, "scripts") {
        let name = script["name"].as_str().expect("name");
        let mut storage = FakeStorage::default();
        for (key, value) in script["storage_init"].as_object().expect("init") {
            storage
                .items
                .insert(key.clone(), value.as_str().expect("text").to_owned());
        }
        let no_textarea = script["no_textarea"].as_bool().expect("flag");
        let mut session = DraftSession::new(storage);
        let mut clock = script["start"].as_f64().expect("start");
        for (index, op) in script["ops"].as_array().expect("ops").iter().enumerate() {
            let what = format!("{name} op {index} {}", op["op"].as_str().expect("op"));
            clock += op["advance"].as_f64().unwrap_or(0.0);
            assert_eq!(Some(clock), op["now"].as_f64(), "{what}: clock");
            let now = clock;
            let mut got = Map::new();
            let mut memory_after: Option<Memory> = None;
            let active = op.get("active").and_then(active_task);
            let area = op.get("textarea").map(string_arg);
            let textarea = if no_textarea { None } else { area.as_deref() };
            match op["op"].as_str().expect("op") {
                "faults" => {
                    let faults = &op["faults"];
                    let storage = session.store_mut().storage_mut();
                    storage.fail_set = faults["set"].as_bool().expect("flag");
                    storage.fail_get = faults["get"].as_bool().expect("flag");
                    storage.fail_remove = faults["remove"].as_bool().expect("flag");
                    storage.fail_drafts_set = faults["drafts_set"].as_bool().expect("flag");
                }
                "save" => {
                    let ok = session.store_mut().save_draft(
                        &string_arg(&op["id"]),
                        &string_arg(&op["text"]),
                        now,
                    );
                    got.insert("ret".into(), json!(ok));
                }
                "clear" => {
                    let ok = session.store_mut().clear_draft(&string_arg(&op["id"]), now);
                    got.insert("ret".into(), json!(ok));
                }
                "clear_all" => {
                    let ok = session.store_mut().clear_all_drafts();
                    got.insert("ret".into(), json!(ok));
                }
                "get" => {
                    let found = session.store().get_draft(&string_arg(&op["id"]), now);
                    got.insert("ret".into(), found.map_or(Value::Null, Value::String));
                }
                "load" => {
                    got.insert("ret".into(), session.store().load_all(now).to_json());
                }
                "hydrate" => {
                    let mut memory = memory_of(op);
                    let added = session.store().hydrate_memory_cache(&mut memory, now);
                    got.insert("ret".into(), json!(added));
                    memory_after = Some(memory);
                }
                "reconcile" => {
                    let memory = memory_of(op);
                    let ok = session
                        .store_mut()
                        .reconcile_memory_to_storage(&memory, now);
                    got.insert("ret".into(), json!(ok));
                }
                "flush" => {
                    let mut memory = memory_of(op);
                    let page = PageState {
                        memory: &mut memory,
                        active_task_id: active.as_deref(),
                        textarea,
                    };
                    let (ok, actions) = session.flush_active_textarea_draft(page, now);
                    got.insert("ret".into(), json!(ok));
                    got.insert("trace".into(), actions_trace(actions, &[]));
                    memory_after = Some(memory);
                }
                "init" => {
                    let mut memory = memory_of(op);
                    let hidden = op["hidden"].as_bool().expect("flag");
                    let page = PageState {
                        memory: &mut memory,
                        active_task_id: active.as_deref(),
                        textarea,
                    };
                    let outcome = session.init(hidden, page, now);
                    got.insert(
                        "ret".into(),
                        outcome.map_or(
                            Value::Null,
                            |o| json!({ "has_input": o.has_input, "has_interval": o.has_interval }),
                        ),
                    );
                    got.insert(
                        "trace".into(),
                        actions_trace(outcome.map(|o| o.actions).unwrap_or_default(), &[]),
                    );
                    memory_after = Some(memory);
                }
                "visibility" | "pagehide" => {
                    let recorded = op["ret"].as_str().expect("ret");
                    got.insert("ret".into(), json!(recorded));
                    if recorded == "called" {
                        let mut memory = memory_of(op);
                        let page = PageState {
                            memory: &mut memory,
                            active_task_id: active.as_deref(),
                            textarea,
                        };
                        let actions = if op["op"] == "visibility" {
                            let hidden = op["hidden"].as_bool().expect("flag");
                            session.handle_visibility_change(hidden, page, now)
                        } else {
                            session.flush_for_page_exit(page, now).1
                        };
                        got.insert("trace".into(), actions_trace(actions, &[]));
                        memory_after = Some(memory);
                    } else {
                        got.insert("trace".into(), actions_trace(TimerActions::default(), &[]));
                        memory_after = Some(memory_of(op));
                    }
                }
                "input" => {
                    let recorded = op["ret"].as_str().expect("ret");
                    got.insert("ret".into(), json!(recorded));
                    let mut set_timeout = Vec::new();
                    let mut cleared = 0;
                    if recorded == "handled" {
                        let times = op["times"].as_u64().expect("times");
                        for _ in 0..times {
                            let actions = session.on_input();
                            cleared += u32::from(actions.clear_debounce);
                        }
                        // Every input event starts one timer of the same delay.
                        set_timeout =
                            vec![drafts::INPUT_DEBOUNCE_MS; usize::try_from(times).expect("count")];
                        got.insert("pending_timers".into(), json!([drafts::INPUT_DEBOUNCE_MS]));
                        if op["fire"].as_bool().expect("flag") {
                            let _ = session.on_debounce_fire(
                                active.as_deref(),
                                area.as_deref().unwrap_or(""),
                                now,
                            );
                        }
                    }
                    got.insert(
                        "trace".into(),
                        json!({
                            "set_timeout": set_timeout,
                            "clear_timeout": cleared,
                            "set_interval": [],
                            "clear_interval": 0,
                        }),
                    );
                }
                other => panic!("unknown op {other}"),
            }
            // Compare what the operation reports.
            for (field, value) in &got {
                if field == "trace" || field == "pending_timers" || field == "ret" {
                    let want = if op[field.as_str()].is_null() && field != "ret" {
                        Value::Null
                    } else {
                        canon(&decode_strings(&op[field.as_str()]))
                    };
                    replay.check(
                        &format!("{what} {field}"),
                        &json!(null),
                        &canon(value),
                        &want,
                    );
                }
            }
            if let Some(memory) = memory_after {
                replay.check(
                    &format!("{what} memory_after"),
                    &json!(null),
                    &canon(&Value::Object(memory)),
                    &canon(&decode_strings(&op["memory_after"])),
                );
            }
            let storage_ok = storage_matches(&session.store().storage().items, &op["storage"]);
            replay.check(
                &format!("{what} storage"),
                &op["storage"],
                &json!(storage_ok),
                &json!(true),
            );
        }
    }
    replay.finish("ui_drafts scripts");
}
