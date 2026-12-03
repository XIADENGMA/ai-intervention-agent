//! Replays `contract/vectors/ui_options_dock.json`, recorded from `feedback_options_dock.js` by
//! `tools/golden/js/ui_options_dock.mjs`.
//!
//! The pure rules are replayed on their own: `clamp`, `normalize`, `key` and the stored texts. The
//! scenarios run the whole dock on a model of the page, the Rust twin of the fake page of the
//! recorder: the same layout rule, the same trace lines for every call that reaches the page, and
//! the same state read back after every step. A real layout engine is not part of this test. The
//! browser rows of `tools/browser/s5_composer.mjs` cover it.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::jscompat::{math_round, number_to_string, parse_json};
use aiia_ui_core::options_dock::{
    Dock, DockPage, HEIGHT_VAR, PIN_STORAGE_KEY, PinWrite, RESERVE_VAR, Rect, STORAGE_KEY,
    clamp_height, normalize_stored_height, pin_write, read_persisted_height, read_persisted_pinned,
    resolve_key,
};
use common::{canon, canon_f64, cases, num};
use serde_json::{Map, Value, json};

fn load() -> Value {
    vectors::load("ui_options_dock").expect("load vectors")
}

/// The number of a recorded value, or `None` for a value that is no number (a string, `null`,
/// `undefined`, an object, an array, a boolean). The page checks `typeof x === "number"`.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(_) => Some(num(value)),
        Value::Object(map) if map.len() == 1 && map.contains_key("$num") => Some(num(value)),
        _ => None,
    }
}

fn opt_number(value: Option<f64>) -> Value {
    value.map_or(Value::Null, canon_f64)
}

fn raw_text(value: &Value) -> Option<&str> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text),
        other => panic!("not a stored text: {other}"),
    }
}

// ---- the model of the page ---------------------------------------------------------------

const NATURAL_TOP: f64 = 1500.0;
const WALL_CLOCK: f64 = 1_796_184_000_000.0;

#[derive(Clone)]
struct Env {
    stored: Option<String>,
    pin_stored: Option<String>,
    content: f64,
    hidden: bool,
    inner_height: f64,
    scroll_y: f64,
    throws_get: bool,
    throws_set: bool,
    stuck: bool,
    has_dock: bool,
    has_pin: bool,
    observer: bool,
    no_scroll_by: bool,
    capture_throws: bool,
}

impl Env {
    /// The page of `withStorage` in the recorder.
    fn plain() -> Self {
        Self {
            stored: None,
            pin_stored: None,
            content: 1000.0,
            hidden: false,
            inner_height: 800.0,
            scroll_y: 0.0,
            throws_get: false,
            throws_set: false,
            stuck: true,
            has_dock: true,
            has_pin: true,
            observer: true,
            no_scroll_by: false,
            capture_throws: false,
        }
    }

    fn of(value: &Value) -> Self {
        let text = |key: &str| value[key].as_str().map(str::to_owned);
        let flag = |key: &str| value[key].as_bool().unwrap_or_else(|| panic!("env {key}"));
        let count = |key: &str| number(&value[key]).unwrap_or_else(|| panic!("env {key}"));
        Self {
            stored: text("stored"),
            pin_stored: text("pin_stored"),
            content: count("content"),
            hidden: flag("hidden"),
            inner_height: count("inner_height"),
            scroll_y: count("scroll_y"),
            throws_get: flag("throws_get"),
            throws_set: flag("throws_set"),
            stuck: value["mode"] == "stuck",
            has_dock: flag("has_dock"),
            has_pin: flag("has_pin"),
            observer: flag("observer"),
            no_scroll_by: flag("no_scroll_by"),
            capture_throws: flag("capture_throws"),
        }
    }
}

struct Model {
    env: Env,
    now: Cell<f64>,
    content: Cell<f64>,
    hidden: Cell<bool>,
    inner_height: Cell<f64>,
    scroll_y: Cell<f64>,
    trace: RefCell<Vec<String>>,
    storage: RefCell<BTreeMap<String, String>>,
    root: RefCell<BTreeMap<String, String>>,
    handle_attrs: RefCell<BTreeMap<String, String>>,
    pin_attrs: RefCell<BTreeMap<String, String>>,
    dock_classes: RefCell<BTreeSet<String>>,
    handle_classes: RefCell<BTreeSet<String>>,
    captured: Cell<Option<i32>>,
}

impl Model {
    fn new(env: Env) -> Self {
        let mut storage = BTreeMap::new();
        if let Some(text) = &env.stored {
            storage.insert(STORAGE_KEY.to_owned(), text.clone());
        }
        if let Some(text) = &env.pin_stored {
            storage.insert(PIN_STORAGE_KEY.to_owned(), text.clone());
        }
        Self {
            now: Cell::new(WALL_CLOCK),
            content: Cell::new(env.content),
            hidden: Cell::new(env.hidden),
            inner_height: Cell::new(env.inner_height),
            scroll_y: Cell::new(env.scroll_y),
            trace: RefCell::default(),
            storage: RefCell::new(storage),
            root: RefCell::default(),
            handle_attrs: RefCell::default(),
            pin_attrs: RefCell::default(),
            dock_classes: RefCell::default(),
            handle_classes: RefCell::default(),
            captured: Cell::new(None),
            env,
        }
    }

    fn note(&self, line: String) {
        self.trace.borrow_mut().push(line);
    }

    fn take_trace(&self) -> Vec<String> {
        std::mem::take(&mut *self.trace.borrow_mut())
    }

    fn pinnable(&self) -> bool {
        self.env.has_dock && self.env.has_pin
    }

    fn is_unpinned(&self) -> bool {
        self.dock_classes.borrow().contains("is-unpinned")
    }

    /// A pinned list is capped by the variable (40vh when it is not set) and by 70vh. An unpinned
    /// list is as tall as its options.
    fn cap(&self) -> f64 {
        let inner = self.inner_height.get();
        let px = match self.root.borrow().get(HEIGHT_VAR) {
            None => 0.4 * inner,
            Some(raw) => raw
                .strip_suffix("px")
                .and_then(|text| text.parse::<f64>().ok())
                .unwrap_or_else(|| panic!("unexpected height variable {raw}")),
        };
        px.min(0.7 * inner)
    }

    fn rendered_height(&self) -> f64 {
        if self.hidden.get() {
            return 0.0;
        }
        let natural = self.content.get() + 2.0;
        if self.is_unpinned() {
            natural
        } else {
            natural.min(self.cap())
        }
    }

    fn rect(&self) -> Rect {
        let height = self.rendered_height();
        let top = if self.env.stuck {
            self.inner_height.get() - height
        } else {
            NATURAL_TOP - self.scroll_y.get()
        };
        Rect { top, height }
    }

    fn snapshot(&self) -> Value {
        let rect = self.rect();
        let storage = self.storage.borrow();
        let height_raw = storage.get(STORAGE_KEY);
        let stored = match height_raw {
            None => Value::Null,
            Some(raw) => match parse_json(raw) {
                Ok(Value::Object(object)) => {
                    object.get("height_px").cloned().unwrap_or(Value::Null)
                }
                _ => json!("unparseable"),
            },
        };
        let root = self.root.borrow();
        let text = |map: &BTreeMap<String, String>, key: &str| {
            map.get(key).map_or(Value::Null, |value| json!(value))
        };
        let handle = self.handle_attrs.borrow();
        json!({
            "var": text(&root, HEIGHT_VAR),
            "reserve": text(&root, RESERVE_VAR),
            "height": number_to_string(math_round(rect.height)),
            "top": number_to_string(rect.top),
            "scroll_y": number_to_string(self.scroll_y.get()),
            "min": text(&handle, "aria-valuemin"),
            "now": text(&handle, "aria-valuenow"),
            "max": text(&handle, "aria-valuemax"),
            "pressed": text(&self.pin_attrs.borrow(), "aria-pressed"),
            "unpinned": self.is_unpinned(),
            "dragging": self.handle_classes.borrow().contains("is-dragging"),
            "captured": self.captured.get(),
            "stored": stored,
            "stored_raw": height_raw,
            "pin_raw": storage.get(PIN_STORAGE_KEY),
        })
    }
}

impl DockPage for &Model {
    fn list_rect(&self) -> Rect {
        self.rect()
    }

    fn list_offset_height(&self) -> f64 {
        math_round(self.rendered_height())
    }

    fn list_client_height(&self) -> f64 {
        if self.hidden.get() {
            0.0
        } else {
            math_round(self.rendered_height()) - 2.0
        }
    }

    fn list_scroll_height(&self) -> f64 {
        if self.hidden.get() {
            0.0
        } else {
            self.content.get()
        }
    }

    fn window_inner_height(&self) -> f64 {
        self.inner_height.get()
    }

    fn can_scroll_by(&self) -> bool {
        !self.env.no_scroll_by
    }

    fn scroll_by(&self, dy: f64) {
        self.note(format!("window.scrollBy 0,{}", number_to_string(dy)));
        self.scroll_y.set(self.scroll_y.get() + dy);
    }

    fn set_root_var(&self, name: &str, value: &str) {
        self.note(format!("root.set {name}={value}"));
        self.root
            .borrow_mut()
            .insert(name.to_owned(), value.to_owned());
    }

    fn remove_root_var(&self, name: &str) {
        self.note(format!("root.remove {name}"));
        self.root.borrow_mut().remove(name);
    }

    fn set_handle_attr(&self, name: &str, value: &str) {
        self.note(format!("handle.attr {name}={value}"));
        self.handle_attrs
            .borrow_mut()
            .insert(name.to_owned(), value.to_owned());
    }

    fn toggle_dock_class(&self, name: &str, on: bool) {
        self.note(format!("dock.class toggle {name}={on}"));
        let mut classes = self.dock_classes.borrow_mut();
        if on {
            classes.insert(name.to_owned());
        } else {
            classes.remove(name);
        }
    }

    fn set_pin_attr(&self, name: &str, value: &str) {
        self.note(format!("pin.attr {name}={value}"));
        self.pin_attrs
            .borrow_mut()
            .insert(name.to_owned(), value.to_owned());
    }

    fn set_dragging(&self, on: bool) {
        let verb = if on { "add" } else { "remove" };
        self.note(format!("handle.class {verb} is-dragging"));
        let mut classes = self.handle_classes.borrow_mut();
        if on {
            classes.insert("is-dragging".to_owned());
        } else {
            classes.remove("is-dragging");
        }
    }

    fn capture_pointer(&self, id: i32) {
        self.note(format!("handle.capture {id}"));
        if !self.env.capture_throws {
            self.captured.set(Some(id));
        }
    }

    fn release_pointer(&self, id: i32) {
        self.note(format!("handle.release {id}"));
        // The page throws when the pointer is not captured, and the dock swallows the error.
        if self.captured.get() == Some(id) {
            self.captured.set(None);
        }
    }

    fn stored(&self, key: &str) -> Option<String> {
        if self.env.throws_get {
            return None;
        }
        self.storage.borrow().get(key).cloned()
    }

    fn store(&self, key: &str, value: &str) -> bool {
        if self.env.throws_set {
            return false;
        }
        self.note(format!("storage.set {key}={value}"));
        self.storage
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
        true
    }

    fn forget(&self, key: &str) -> bool {
        if self.env.throws_set {
            return false;
        }
        self.note(format!("storage.remove {key}"));
        self.storage.borrow_mut().remove(key);
        true
    }

    fn now_ms(&self) -> f64 {
        self.now.get()
    }
}

// ---- the pure rules ----------------------------------------------------------------------

#[test]
fn clamp_height_matches_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "clamp") {
        let input = &case["input"];
        let got = clamp_height(
            number(&input["value"]),
            number(&input["min"]),
            number(&input["max"]),
        );
        replay.check(
            "clamp_height",
            input,
            &opt_number(got),
            &canon(&case["output"]),
        );
    }
    replay.finish("ui_options_dock clamp");
}

#[test]
fn normalize_stored_height_matches_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "normalize") {
        let got = normalize_stored_height(number(&case["input"]));
        replay.check(
            "normalize_stored_height",
            &case["input"],
            &opt_number(got),
            &canon(&case["output"]),
        );
    }
    replay.finish("ui_options_dock normalize");
}

#[test]
fn resolve_key_matches_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "key") {
        let input = &case["input"];
        let got = resolve_key(
            input["key"].as_str().expect("key"),
            input["shift"].as_bool().expect("shift"),
            number(&input["current"]),
            number(&input["min"]),
            number(&input["max"]),
        );
        replay.check(
            "resolve_key",
            input,
            &json!({ "handled": got.handled, "height": opt_number(got.height) }),
            &canon(&case["output"]),
        );
    }
    replay.finish("ui_options_dock key");
}

#[test]
fn the_constants_are_the_ones_of_the_page() {
    use aiia_ui_core::options_dock as dock;
    let data = load();
    let constants = &data["constants"];
    assert_eq!(constants["storage_key"], dock::STORAGE_KEY);
    assert_eq!(constants["pin_storage_key"], dock::PIN_STORAGE_KEY);
    assert_eq!(
        number(&constants["schema_version"]),
        Some(dock::SCHEMA_VERSION)
    );
    assert_eq!(
        number(&constants["min_height_px"]),
        Some(dock::MIN_HEIGHT_PX)
    );
    assert_eq!(
        number(&constants["max_stored_height_px"]),
        Some(dock::MAX_STORED_HEIGHT_PX)
    );
    assert_eq!(constants["height_var"], dock::HEIGHT_VAR);
    assert_eq!(constants["reserve_var"], dock::RESERVE_VAR);
}

// ---- storage -----------------------------------------------------------------------------

#[test]
fn stored_heights_and_pins_are_read_as_the_page_reads_them() {
    let data = load();
    let stored = &data["stored"];
    let mut replay = Replay::new();
    for case in cases(stored, "heights") {
        let raw = raw_text(&case["raw"]);
        replay.check(
            "read_persisted_height",
            &case["raw"],
            &opt_number(read_persisted_height(raw)),
            &canon(&case["read"]),
        );
        // Storage that refuses to answer reads as an absent key.
        replay.check(
            "read_persisted_height with a failing storage",
            &case["raw"],
            &opt_number(read_persisted_height(None)),
            &canon(&case["read_failing"]),
        );
    }
    for case in cases(stored, "pins") {
        let raw = raw_text(&case["raw"]);
        replay.check(
            "read_persisted_pinned",
            &case["raw"],
            &json!(read_persisted_pinned(raw)),
            &case["read"],
        );
        replay.check(
            "read_persisted_pinned with a failing storage",
            &case["raw"],
            &json!(read_persisted_pinned(None)),
            &case["read_failing"],
        );
    }
    replay.finish("ui_options_dock stored reads");
}

/// What a write of the dock leaves: whether it worked, and what reached the page.
fn height_write_on(env: Env, height: Option<f64>) -> (bool, Vec<String>) {
    let model = Model::new(env);
    let dock = Dock::new(&model, true);
    model.take_trace();
    let returned = dock.persist_height(height);
    (returned, model.take_trace())
}

fn failing() -> Env {
    Env {
        throws_set: true,
        ..Env::plain()
    }
}

fn stored_value(value: &Value) -> Option<f64> {
    match value {
        Value::Null => None,
        // Nothing but a number, or `null`, is a height. The page refuses the rest.
        other => Some(number(other).unwrap_or(f64::NAN)),
    }
}

#[test]
fn heights_are_written_as_the_page_writes_them() {
    let data = load();
    let stored = &data["stored"];
    let mut replay = Replay::new();
    for case in cases(stored, "persist_height") {
        let height = stored_value(&case["input"]);
        let (returned, trace) = height_write_on(Env::plain(), height);
        replay.check(
            "persist_height",
            &case["input"],
            &json!({ "returned": returned, "trace": trace }),
            &json!({ "returned": case["returned"], "trace": case["trace"] }),
        );
        let (returned, _) = height_write_on(failing(), height);
        replay.check(
            "persist_height with a failing storage",
            &case["input"],
            &json!(returned),
            &case["failing"],
        );
    }
    let case = &stored["persist_height_null"];
    let (returned, trace) = height_write_on(
        Env {
            stored: Some(r#"{"schema_version":1,"height_px":200,"saved_at":1}"#.to_owned()),
            ..Env::plain()
        },
        None,
    );
    replay.check(
        "persist_height(null)",
        &Value::Null,
        &json!({ "returned": returned, "trace": trace }),
        &json!({ "returned": case["returned"], "trace": case["trace"] }),
    );
    let (returned, _) = height_write_on(failing(), None);
    replay.check(
        "persist_height(null) with a failing storage",
        &Value::Null,
        &json!(returned),
        &case["failing"],
    );
    replay.finish("ui_options_dock persist height");
}

/// `persistPinned(value)`: only the value `false` is stored.
fn pin_write_on(env: Env, unpinned: bool) -> (bool, Vec<String>) {
    let model = Model::new(env);
    let page = &model;
    let returned = match pin_write(unpinned, page.now_ms()) {
        PinWrite::Remove => page.forget(PIN_STORAGE_KEY),
        PinWrite::Set(text) => page.store(PIN_STORAGE_KEY, &text),
    };
    (returned, model.take_trace())
}

#[test]
fn the_pin_is_written_as_the_page_writes_it() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data["stored"], "persist_pinned") {
        let unpinned = case["input"] == Value::Bool(false);
        let (returned, trace) = pin_write_on(Env::plain(), unpinned);
        replay.check(
            "persist_pinned",
            &case["input"],
            &json!({ "returned": returned, "trace": trace }),
            &json!({ "returned": case["returned"], "trace": case["trace"] }),
        );
        let (returned, _) = pin_write_on(failing(), unpinned);
        replay.check(
            "persist_pinned with a failing storage",
            &case["input"],
            &json!(returned),
            &case["failing"],
        );
    }
    replay.finish("ui_options_dock persist pinned");
}

// ---- the scenarios -----------------------------------------------------------------------

/// The pointer event types of the recorder, and what the dock does for each.
fn run_pointer(dock: &Dock<&Model>, step: &Value) -> bool {
    let id = step["id"].as_i64().expect("pointer id") as i32;
    let y = number(&step["y"]).expect("clientY");
    match step["type"].as_str().expect("pointer type") {
        "down" => {
            // An event with no `button` counts as the primary button.
            let button = step
                .get("button")
                .map(|b| b.as_i64().expect("button") as i32);
            dock.on_pointer_down(button, id, y)
        }
        "move" => {
            dock.on_pointer_move(id, y);
            false
        }
        "up" | "cancel" | "lostcapture" => {
            dock.on_pointer_end(id);
            false
        }
        other => panic!("unknown pointer step {other}"),
    }
}

fn record(model: &Model, op: &str, extra: Vec<(&str, Value)>) -> Value {
    let mut object = Map::new();
    object.insert("op".into(), json!(op));
    object.insert("trace".into(), json!(model.take_trace()));
    object.insert("state".into(), model.snapshot());
    for (key, value) in extra {
        object.insert(key.into(), value);
    }
    Value::Object(object)
}

fn run_scenario(env: &Value, steps: &[Value]) -> Vec<Value> {
    let model = Model::new(Env::of(env));
    let pinnable = model.pinnable();
    let mut out = Vec::new();
    // The file starts the dock when it loads.
    let mut dock = Some(Dock::new(&model, pinnable));
    out.push(record(&model, "load", vec![]));
    for step in steps {
        let op = step["op"].as_str().expect("op");
        let extra = match op {
            "init" => {
                // `init()` takes down the binding that is there. The old dock leaves with no
                // effect on the page, which is what `destroy()` does when no drag is on.
                dock = Some(Dock::new(&model, pinnable));
                vec![("bound", json!(true)), ("pin_bound", json!(pinnable))]
            }
            "destroy" => {
                dock = None;
                vec![]
            }
            "key" => {
                let shift = step["shift"].as_bool().expect("shift");
                let key = step["key"].as_str().expect("key");
                let prevented = dock.as_ref().is_some_and(|d| d.on_key_down(key, shift));
                vec![("prevented", json!(prevented))]
            }
            "pointer" => {
                let prevented = dock.as_ref().is_some_and(|d| run_pointer(d, step));
                vec![("prevented", json!(prevented))]
            }
            "dblclick" => {
                let prevented = dock.as_ref().is_some_and(|d| d.on_double_click());
                vec![("prevented", json!(prevented))]
            }
            "focus" => {
                if let Some(dock) = &dock {
                    dock.sync();
                }
                vec![]
            }
            "pin" => {
                if let Some(dock) = &dock {
                    dock.on_pin_click();
                }
                vec![]
            }
            "window" => {
                if let Some(height) = number(&step["inner_height"]) {
                    model.inner_height.set(height);
                }
                if let Some(dock) = &dock {
                    dock.sync();
                }
                vec![]
            }
            "layout" => {
                if let Some(content) = number(&step["content"]) {
                    model.content.set(content);
                }
                if let Some(hidden) = step["hidden"].as_bool() {
                    model.hidden.set(hidden);
                }
                // The observer calls `sync`, when the page has an observer at all.
                if let (Some(dock), true) = (&dock, model.env.observer) {
                    dock.sync();
                }
                vec![]
            }
            "scroll" => {
                model.scroll_y.set(number(&step["y"]).expect("scroll y"));
                vec![]
            }
            "storage" => {
                // Somebody else changed the stored values: a text sets one, `null` removes it.
                let mut storage = model.storage.borrow_mut();
                for (field, key) in [("height", STORAGE_KEY), ("pinned", PIN_STORAGE_KEY)] {
                    match step.get(field) {
                        Some(Value::Null) => {
                            storage.remove(key);
                        }
                        Some(Value::String(text)) => {
                            storage.insert(key.to_owned(), text.clone());
                        }
                        _ => {}
                    }
                }
                vec![]
            }
            "clock" => {
                model.now.set(number(&step["now"]).expect("now"));
                vec![]
            }
            other => panic!("unknown step {other}"),
        };
        out.push(record(&model, op, extra));
    }
    out
}

#[test]
fn the_dock_does_what_the_page_does_on_every_scenario() {
    let data = load();
    let mut replay = Replay::new();
    let scenarios = cases(&data, "scenarios");
    assert!(scenarios.len() > 150, "the scenarios are missing");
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
    replay.finish("ui_options_dock scenarios");
}
