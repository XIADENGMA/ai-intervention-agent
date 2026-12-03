//! Replays `contract/vectors/ui_textarea_height.json`, recorded from `feedback_textarea_height.js`
//! by `tools/golden/js/ui_textarea_height.mjs`.
//!
//! The scenarios run the binding on a model of the page, the Rust twin of the fake page of the
//! recorder. The page layer of `aiia-ui` owns the observer and the timer, and the model owns
//! their stand-ins here: a size report starts the 150 ms timer, and a step called `settle` lets it
//! run out. The model has no real layout. The browser rows of `tools/browser/s5_composer.mjs`
//! drag the real grip in Chromium and WebKit.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::jscompat::{number_to_string, parse_json};
use aiia_ui_core::textarea_height::{
    DEBOUNCE_MS, HeightBinding, HeightPage, STORAGE_KEY, clamp, persist_text, read_persisted_height,
};
use common::{canon, canon_f64, cases, num};
use serde_json::{Map, Value, json};

fn load() -> Value {
    vectors::load("ui_textarea_height").expect("load vectors")
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(_) => Some(num(value)),
        Value::Object(map) if map.len() == 1 && map.contains_key("$num") => Some(num(value)),
        _ => None,
    }
}

fn raw_text(value: &Value) -> Option<&str> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text),
        other => panic!("not a stored text: {other}"),
    }
}

// ---- the model of the page ---------------------------------------------------------------

const WALL_CLOCK: f64 = 1_796_184_000_000.0;

#[derive(Clone)]
struct Env {
    stored: Option<String>,
    inline: String,
    offset: f64,
    throws_get: bool,
    throws_set: bool,
    observer: bool,
    no_box: bool,
}

impl Env {
    fn plain() -> Self {
        Self {
            stored: None,
            inline: String::new(),
            offset: 180.0,
            throws_get: false,
            throws_set: false,
            observer: true,
            no_box: false,
        }
    }

    fn of(value: &Value) -> Self {
        let flag = |key: &str| value[key].as_bool().unwrap_or_else(|| panic!("env {key}"));
        Self {
            stored: value["stored"].as_str().map(str::to_owned),
            inline: value["inline"].as_str().expect("inline").to_owned(),
            offset: number(&value["offset"]).expect("offset"),
            throws_get: flag("throws_get"),
            throws_set: flag("throws_set"),
            observer: flag("observer"),
            no_box: flag("no_box"),
        }
    }
}

struct Model {
    env: Env,
    now: Cell<f64>,
    inline: RefCell<String>,
    offset: Cell<f64>,
    throws_get: Cell<bool>,
    throws_set: Cell<bool>,
    trace: RefCell<Vec<String>>,
    storage: RefCell<BTreeMap<String, String>>,
    /// The timer of the debounce, which the page layer owns: its time in ms, when one waits.
    timer: Cell<Option<u32>>,
}

impl Model {
    fn new(env: Env) -> Self {
        let mut storage = BTreeMap::new();
        if let Some(text) = &env.stored {
            storage.insert(STORAGE_KEY.to_owned(), text.clone());
        }
        Self {
            now: Cell::new(WALL_CLOCK),
            inline: RefCell::new(env.inline.clone()),
            offset: Cell::new(env.offset),
            throws_get: Cell::new(env.throws_get),
            throws_set: Cell::new(env.throws_set),
            trace: RefCell::default(),
            storage: RefCell::new(storage),
            timer: Cell::new(None),
            env,
        }
    }

    fn note(&self, line: String) {
        self.trace.borrow_mut().push(line);
    }

    fn take_trace(&self) -> Vec<String> {
        std::mem::take(&mut *self.trace.borrow_mut())
    }

    /// What the page layer does when the observer (or `mouseup`, or `touchend`) reports: the timer
    /// that waits is cleared and a new one starts.
    fn report(&self) {
        if self.timer.get().is_some() {
            self.note("timer.clear".to_owned());
        }
        self.note(format!("timer.start {DEBOUNCE_MS}"));
        self.timer.set(Some(DEBOUNCE_MS));
    }

    fn snapshot(&self, bound: bool) -> Value {
        let storage = self.storage.borrow();
        let raw = storage.get(STORAGE_KEY);
        let saved = match raw {
            None => Value::Null,
            Some(raw) => match parse_json(raw) {
                Ok(Value::Object(object)) => {
                    object.get("height_px").cloned().unwrap_or(Value::Null)
                }
                _ => json!("unparseable"),
            },
        };
        // A bound page has one observer, or the two listeners where it has no observer.
        let (observers, listeners) = match (bound, self.env.observer) {
            (false, _) => (0, 0),
            (true, true) => (1, 0),
            (true, false) => (0, 1),
        };
        json!({
            "inline": *self.inline.borrow(),
            "offset": number_to_string(self.offset.get()),
            "saved": saved,
            "stored_raw": raw,
            "timers": self.timer.get().into_iter().collect::<Vec<_>>(),
            "observers": observers,
            "listeners": { "mouseup": listeners, "touchend": listeners },
        })
    }
}

impl HeightPage for &Model {
    fn inline_height(&self) -> String {
        self.inline.borrow().clone()
    }

    fn set_inline_height(&self, text: &str) {
        self.note(format!("style.height={text}"));
        *self.inline.borrow_mut() = text.to_owned();
    }

    fn offset_height(&self) -> f64 {
        self.offset.get()
    }

    fn stored(&self, key: &str) -> Option<String> {
        if self.throws_get.get() {
            return None;
        }
        self.storage.borrow().get(key).cloned()
    }

    fn store(&self, key: &str, value: &str) -> bool {
        if self.throws_set.get() {
            return false;
        }
        self.note(format!("storage.set {key}={value}"));
        self.storage
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
        true
    }

    fn now_ms(&self) -> f64 {
        self.now.get()
    }
}

// ---- the pure rules ----------------------------------------------------------------------

#[test]
fn the_constants_are_the_ones_of_the_page() {
    use aiia_ui_core::textarea_height as height;
    let data = load();
    let constants = &data["constants"];
    assert_eq!(constants["storage_key"], height::STORAGE_KEY);
    assert_eq!(constants["target_id"], height::TARGET_ID);
    assert_eq!(
        number(&constants["schema_version"]),
        Some(height::SCHEMA_VERSION)
    );
    assert_eq!(
        number(&constants["min_height_px"]),
        Some(height::MIN_HEIGHT_PX)
    );
    assert_eq!(
        number(&constants["max_height_px"]),
        Some(height::MAX_HEIGHT_PX)
    );
    assert_eq!(
        number(&constants["debounce_ms"]),
        Some(f64::from(height::DEBOUNCE_MS))
    );
}

#[test]
fn the_clamp_is_the_one_of_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "clamp") {
        let value = number(&case["input"]).expect("a number");
        replay.check(
            "clamp",
            &case["input"],
            &canon_f64(clamp(value)),
            &canon(&case["output"]),
        );
    }
    replay.finish("ui_textarea_height clamp");
}

#[test]
fn stored_heights_are_read_as_the_page_reads_them() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "read") {
        let got = read_persisted_height(raw_text(&case["raw"])).map_or(Value::Null, canon_f64);
        replay.check(
            "read_persisted_height",
            &case["raw"],
            &got,
            &canon(&case["read"]),
        );
        // Storage that refuses to answer reads as an absent key.
        let got = read_persisted_height(None).map_or(Value::Null, canon_f64);
        replay.check(
            "read_persisted_height with a failing storage",
            &case["raw"],
            &got,
            &canon(&case["read_failing"]),
        );
    }
    replay.finish("ui_textarea_height read");
}

/// What the write of a height leaves: whether it worked, and what reached the page.
fn write_on(env: Env, height: f64) -> (bool, Vec<String>) {
    let model = Model::new(env);
    model.take_trace();
    let returned = aiia_ui_core::textarea_height::persist_height(&&model, height);
    (returned, model.take_trace())
}

#[test]
fn heights_are_written_as_the_page_writes_them() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "persist") {
        // Anything that is no number is refused like NaN: nothing is written.
        let height = number(&case["input"]).unwrap_or(f64::NAN);
        let (returned, trace) = write_on(Env::plain(), height);
        replay.check(
            "persist_height",
            &case["input"],
            &json!({ "returned": returned, "trace": trace }),
            &json!({ "returned": case["returned"], "trace": case["trace"] }),
        );
        let failing = Env {
            throws_set: true,
            ..Env::plain()
        };
        let (returned, _) = write_on(failing, height);
        replay.check(
            "persist_height with a failing storage",
            &case["input"],
            &json!(returned),
            &case["failing"],
        );
        // The text itself, apart from the page.
        let text = persist_text(height, WALL_CLOCK);
        replay.check(
            "persist_text agrees with the write",
            &case["input"],
            &json!(text.is_some()),
            &json!(!case["trace"].as_array().expect("trace").is_empty()),
        );
    }
    replay.finish("ui_textarea_height persist");
}

// ---- the scenarios -----------------------------------------------------------------------

fn record(model: &Model, bound: bool, op: &str, extra: Vec<(&str, Value)>) -> Value {
    let mut object = Map::new();
    object.insert("op".into(), json!(op));
    object.insert("trace".into(), json!(model.take_trace()));
    object.insert("state".into(), model.snapshot(bound));
    for (key, value) in extra {
        object.insert(key.into(), value);
    }
    Value::Object(object)
}

fn run_scenario(env: &Value, steps: &[Value]) -> Vec<Value> {
    let model = Model::new(Env::of(env));
    let mut out = Vec::new();
    // The file starts itself when it loads.
    let mut binding: Option<HeightBinding<&Model>> =
        (!model.env.no_box).then(|| HeightBinding::new(&model));
    out.push(record(&model, binding.is_some(), "load", vec![]));
    for step in steps {
        let op = step["op"].as_str().expect("op");
        let extra = match op {
            "init" => {
                // A second `init()` applies the stored height again and hands back the binding
                // that is there. A first one binds.
                match &binding {
                    Some(bound) => {
                        bound.apply_persisted();
                    }
                    None if !model.env.no_box => binding = Some(HeightBinding::new(&model)),
                    None => {}
                }
                let mode = match (binding.is_some(), model.env.observer) {
                    (false, _) => Value::Null,
                    (true, true) => json!("resize_observer"),
                    (true, false) => json!("mouseup_fallback"),
                };
                vec![("bound", json!(binding.is_some())), ("mode", mode)]
            }
            "apply" => {
                let applied = binding.as_ref().is_some_and(|b| b.apply_persisted());
                vec![("applied", json!(applied))]
            }
            "resized" => {
                if binding.is_some() && model.env.observer {
                    model.report();
                }
                vec![]
            }
            "mouseup" | "touchend" => {
                if binding.is_some() && !model.env.observer {
                    model.report();
                }
                vec![]
            }
            "settle" => {
                if model.timer.take().is_some()
                    && let Some(bound) = &binding
                {
                    bound.on_settled();
                }
                vec![]
            }
            "drag" => {
                // What the native grip does, and then the observer reports.
                let px = number(&step["px"]).expect("px");
                *model.inline.borrow_mut() = format!("{}px", number_to_string(px));
                model.offset.set(px);
                if binding.is_some() && model.env.observer {
                    model.report();
                }
                vec![]
            }
            "relayout" => {
                model.offset.set(number(&step["px"]).expect("px"));
                if binding.is_some() && model.env.observer {
                    model.report();
                }
                vec![]
            }
            "offset" => {
                model.offset.set(number(&step["px"]).expect("px"));
                vec![]
            }
            "inline" => {
                *model.inline.borrow_mut() = step["text"].as_str().expect("text").to_owned();
                vec![]
            }
            "storage" => {
                let mut storage = model.storage.borrow_mut();
                match &step["value"] {
                    Value::Null => {
                        storage.remove(STORAGE_KEY);
                    }
                    Value::String(text) => {
                        storage.insert(STORAGE_KEY.to_owned(), text.clone());
                    }
                    other => panic!("bad storage step {other}"),
                }
                vec![]
            }
            "clock" => {
                model.now.set(number(&step["now"]).expect("now"));
                vec![]
            }
            "fail" => {
                if let Some(get) = step.get("get").and_then(Value::as_bool) {
                    model.throws_get.set(get);
                }
                if let Some(set) = step.get("set").and_then(Value::as_bool) {
                    model.throws_set.set(set);
                }
                vec![]
            }
            other => panic!("unknown step {other}"),
        };
        out.push(record(&model, binding.is_some(), op, extra));
    }
    out
}

#[test]
fn the_binding_does_what_the_page_does_on_every_scenario() {
    let data = load();
    let mut replay = Replay::new();
    let scenarios = cases(&data, "scenarios");
    assert!(scenarios.len() > 100, "the scenarios are missing");
    for (index, scenario) in scenarios.iter().enumerate() {
        let steps = scenario["steps"].as_array().expect("steps");
        let got = run_scenario(&scenario["env"], steps);
        let want = scenario["snapshots"].as_array().expect("snapshots");
        assert_eq!(
            got.len(),
            want.len(),
            "scenario {index}: one record per step"
        );
        for (at, (got, want)) in got.iter().zip(want).enumerate() {
            let step = if at == 0 {
                &Value::Null
            } else {
                &steps[at - 1]
            };
            replay.check(
                &format!("scenario {index}, record {at}"),
                &json!({ "env": scenario["env"], "step": step }),
                &canon(got),
                &canon(want),
            );
        }
    }
    replay.finish("ui_textarea_height scenarios");
}
