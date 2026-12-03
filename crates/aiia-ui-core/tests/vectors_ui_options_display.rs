//! Replays `contract/vectors/ui_options_display.json`, recorded from `multi_task.js` by
//! `tools/golden/js/ui_options_display.mjs`.
//!
//! The scenarios run the rules on a model of the page, the Rust twin of the fake page of the
//! recorder: the options container with its children, classes and `dataset`, the separator, and
//! the answer box. The model writes the same trace lines as the recorder, so the replay checks the
//! order of the writes as well as the result. The state that the old functions read from other
//! parts of the page (the open tasks, the active task, the saved ticks, the remembered sets) is
//! kept by the driver. The page layer of `aiia-ui` implements the same traits over the DOM.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;

use aiia_contract::vectors::{self, Replay};
use aiia_types::Task;
use aiia_ui_core::options_display::{
    OptionBox, OptionsPage, PLACEHOLDER_KEY, PlaceholderPage, Want, box_id, remembers,
    show_remembered, update_options_display, update_placeholder,
};
use common::{canon, cases};
use serde_json::{Map, Value, json};

fn load() -> Value {
    vectors::load("ui_options_display").expect("load vectors")
}

// ---- the model of the page ---------------------------------------------------------------

#[derive(Clone)]
struct Item {
    index: usize,
    value: String,
    checked: bool,
    recommended: bool,
}

struct Model {
    container: bool,
    separator: bool,
    answer: bool,
    classes: RefCell<Vec<String>>,
    separator_classes: RefCell<Vec<String>>,
    /// `container.dataset`, in the order in which the keys were first written.
    dataset: RefCell<Vec<(String, String)>>,
    items: RefCell<Vec<Item>>,
    placeholder: RefCell<Option<String>>,
    i18n_key: RefCell<Option<String>>,
    trace: RefCell<Vec<String>>,
}

impl Model {
    fn new(env: &Value) -> Self {
        let flag = |key: &str| env[key].as_bool().unwrap_or_else(|| panic!("env {key}"));
        Self {
            container: flag("container"),
            separator: flag("separator"),
            answer: flag("answer"),
            classes: RefCell::new(vec!["options-container".into(), "hidden".into()]),
            separator_classes: RefCell::new(vec!["separator".into(), "hidden".into()]),
            dataset: RefCell::default(),
            items: RefCell::default(),
            placeholder: RefCell::new(Some("start".into())),
            i18n_key: RefCell::new(Some("page.feedbackPlaceholder".into())),
            trace: RefCell::default(),
        }
    }

    fn note(&self, line: String) {
        self.trace.borrow_mut().push(line);
    }

    fn take_trace(&self) -> Vec<String> {
        std::mem::take(&mut *self.trace.borrow_mut())
    }

    fn dataset_get(&self, key: &str) -> Option<String> {
        self.dataset
            .borrow()
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    }

    fn dataset_set(&self, key: &str, value: &str) {
        let mut dataset = self.dataset.borrow_mut();
        match dataset.iter_mut().find(|(name, _)| name == key) {
            Some(entry) => entry.1 = value.to_owned(),
            None => dataset.push((key.to_owned(), value.to_owned())),
        }
    }

    fn snapshot(&self, option_sets: &Value) -> Value {
        let container = if self.container {
            let mut dataset = Map::new();
            for (key, value) in self.dataset.borrow().iter() {
                dataset.insert(key.clone(), json!(value));
            }
            let items: Vec<Value> = self
                .items
                .borrow()
                .iter()
                .map(|item| {
                    json!({
                        "class": "option-item",
                        "children": [
                            {
                                "tag": "input",
                                "type": "checkbox",
                                "id": box_id(item.index),
                                "value": item.value,
                                "checked": item.checked,
                                "recommended": if item.recommended { json!("true") } else { Value::Null },
                            },
                            { "tag": "label", "for": box_id(item.index), "text": item.value },
                        ],
                    })
                })
                .collect();
            json!({
                "classes": *self.classes.borrow(),
                "dataset": Value::Object(dataset),
                "items": items,
            })
        } else {
            Value::Null
        };
        let placeholder = if self.answer {
            json!({
                "placeholder": *self.placeholder.borrow(),
                "i18n": *self.i18n_key.borrow(),
            })
        } else {
            Value::Null
        };
        json!({
            "container": container,
            "separator": if self.separator { json!(*self.separator_classes.borrow()) } else { Value::Null },
            "placeholder": placeholder,
            "option_sets": option_sets,
        })
    }
}

fn add_class(classes: &RefCell<Vec<String>>, name: &str) {
    let mut classes = classes.borrow_mut();
    if !classes.iter().any(|other| other == name) {
        classes.push(name.to_owned());
    }
}

fn remove_class(classes: &RefCell<Vec<String>>, name: &str) {
    classes.borrow_mut().retain(|other| other != name);
}

impl OptionsPage for &Model {
    fn has_container(&self) -> bool {
        self.container
    }

    fn rendered_signature(&self) -> Option<String> {
        self.dataset_get("renderedSignature")
    }

    fn rendered_task(&self) -> String {
        self.dataset_get("renderedTaskId").unwrap_or_default()
    }

    fn box_states(&self) -> Vec<bool> {
        self.items
            .borrow()
            .iter()
            .map(|item| item.checked)
            .collect()
    }

    fn has_children(&self) -> bool {
        !self.items.borrow().is_empty()
    }

    fn mark(&self, signature: &str, task: &str) {
        for (key, value) in [("renderedSignature", signature), ("renderedTaskId", task)] {
            self.note(format!(
                "options-container.dataset {key}={}",
                serde_json::to_string(value).expect("json")
            ));
            self.dataset_set(key, value);
        }
    }

    fn clear(&self) {
        self.note("options-container.clear".to_owned());
        self.items.borrow_mut().clear();
    }

    fn append_box(&self, index: usize, option: &OptionBox<'_>) {
        self.note("options-container.append div".to_owned());
        self.items.borrow_mut().push(Item {
            index,
            value: option.value.to_owned(),
            checked: option.checked,
            recommended: option.recommended,
        });
    }

    fn set_visible(&self, visible: bool) {
        let (first, second) = if visible {
            (("remove", "hidden"), ("add", "visible"))
        } else {
            (("add", "hidden"), ("remove", "visible"))
        };
        for (id, classes, exists) in [
            ("options-container", &self.classes, true),
            ("separator", &self.separator_classes, self.separator),
        ] {
            if !exists {
                continue;
            }
            for (op, name) in [first, second] {
                self.note(format!("{id}.class {op} {name}"));
                if op == "add" {
                    add_class(classes, name);
                } else {
                    remove_class(classes, name);
                }
            }
        }
    }
}

impl PlaceholderPage for &Model {
    fn has_answer(&self) -> bool {
        self.answer
    }

    fn clear_i18n_key(&self) {
        self.note("feedback-text.attr-remove data-i18n-placeholder".to_owned());
        *self.i18n_key.borrow_mut() = None;
    }

    fn set_i18n_key(&self, key: &str) {
        self.note(format!("feedback-text.attr data-i18n-placeholder={key}"));
        *self.i18n_key.borrow_mut() = Some(key.to_owned());
    }

    fn set_placeholder(&self, text: &str) {
        self.note(format!("feedback-text.attr placeholder={text}"));
        *self.placeholder.borrow_mut() = Some(text.to_owned());
    }
}

// ---- the scenarios -----------------------------------------------------------------------

fn strings(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().expect("a string option").to_owned())
            .collect(),
        // `undefined` and `null` mean no options.
        _ => Vec::new(),
    }
}

fn flags(value: &Value) -> Vec<bool> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_bool().expect("a boolean mark"))
            .collect(),
        _ => Vec::new(),
    }
}

/// The saved ticks of a task as the page keeps them. The old page saved an array, or an object
/// that is keyed by the id of the checkbox. Both say which place is ticked.
fn ticks(value: &Value) -> Vec<bool> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_bool() == Some(true))
            .collect(),
        Value::Object(map) => {
            let mut out = Vec::new();
            for (key, ticked) in map {
                let index: usize = key
                    .strip_prefix("option-")
                    .and_then(|rest| rest.parse().ok())
                    .unwrap_or_else(|| panic!("a saved key {key}"));
                if out.len() <= index {
                    out.resize(index + 1, false);
                }
                out[index] = ticked.as_bool() == Some(true);
            }
            out
        }
        other => panic!("saved ticks {other}"),
    }
}

/// The id of a task as a step gives it: a text, a number, or none.
fn task_id(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// The options of a task and which of them the AI recommends.
type Remembered = (Vec<String>, Vec<bool>);

struct Script {
    tasks: Vec<(String, String)>,
    active: Option<String>,
    saved: BTreeMap<String, Vec<bool>>,
    /// The remembered sets, in the order of their first write.
    sets: Vec<(String, Remembered)>,
    i18n: &'static str,
}

impl Script {
    fn sets_json(&self) -> Value {
        let mut map = Map::new();
        for (id, (options, defaults)) in &self.sets {
            map.insert(
                id.clone(),
                json!({ "options": options, "defaults": defaults }),
            );
        }
        Value::Object(map)
    }

    fn default_text(&self) -> Option<String> {
        match self.i18n {
            "ok" => Some(format!("t:{PLACEHOLDER_KEY}")),
            "empty" => Some(String::new()),
            // No translator, a translator with no `t`, and a `t` that gives a number.
            _ => None,
        }
    }
}

fn record(model: &Model, script: &Script, op: &str, extra: Vec<(&str, Value)>) -> Value {
    let mut object = Map::new();
    object.insert("op".into(), json!(op));
    object.insert("trace".into(), json!(model.take_trace()));
    object.insert("state".into(), model.snapshot(&script.sets_json()));
    for (key, value) in extra {
        object.insert(key.into(), value);
    }
    Value::Object(object)
}

fn run_scenario(env: &Value, steps: &[Value]) -> Vec<Value> {
    let model = Model::new(env);
    let page = &model;
    let mut script = Script {
        tasks: Vec::new(),
        active: None,
        saved: BTreeMap::new(),
        sets: Vec::new(),
        i18n: "ok",
    };
    let mut out = vec![record(&model, &script, "load", vec![])];
    for step in steps {
        let op = step["op"].as_str().expect("op");
        let extra = match op {
            "tasks" => {
                script.tasks = step["list"]
                    .as_array()
                    .expect("list")
                    .iter()
                    .map(|task| {
                        (
                            task["task_id"].as_str().expect("id").to_owned(),
                            task["status"].as_str().expect("status").to_owned(),
                        )
                    })
                    .collect();
                vec![]
            }
            "active" => {
                script.active = step["id"].as_str().map(str::to_owned);
                vec![]
            }
            "states" => {
                let id = step["id"].as_str().expect("id").to_owned();
                match &step["value"] {
                    Value::Null => {
                        script.saved.remove(&id);
                    }
                    value => {
                        script.saved.insert(id, ticks(value));
                    }
                }
                vec![]
            }
            "remember" => {
                let id = task_id(&step["id"]);
                let list: Vec<Task> = script
                    .tasks
                    .iter()
                    .map(|(id, status)| Task {
                        task_id: id.clone(),
                        status: serde_json::from_value(json!(status)).expect("a status word"),
                        ..Task::default()
                    })
                    .collect();
                let open = remembers(&id, &list);
                if open {
                    let set = (strings(&step["options"]), flags(&step["defaults"]));
                    match script.sets.iter_mut().find(|(other, _)| *other == id) {
                        Some(entry) => entry.1 = set,
                        None => script.sets.push((id, set)),
                    }
                }
                vec![]
            }
            "show_remembered" => {
                let active = script.active.as_deref();
                let known =
                    active.and_then(|id| {
                        script.sets.iter().find(|(other, _)| other == id).map(
                            |(_, (options, defaults))| (options.as_slice(), defaults.as_slice()),
                        )
                    });
                let saved = active
                    .and_then(|id| script.saved.get(id))
                    .map(Vec::as_slice);
                show_remembered(&page, active, known, saved);
                vec![]
            }
            "show" => {
                let options = strings(&step["options"]);
                let defaults = flags(&step["defaults"]);
                let active = script.active.as_deref();
                let saved = active
                    .and_then(|id| script.saved.get(id))
                    .map(Vec::as_slice);
                update_options_display(
                    &page,
                    &Want {
                        active,
                        options: &options,
                        defaults: &defaults,
                        saved,
                    },
                );
                vec![]
            }
            "toggle" => {
                let index = step["index"].as_u64().expect("index") as usize;
                let mut items = model.items.borrow_mut();
                match items.get_mut(index) {
                    None => vec![("skipped", json!(true))],
                    Some(item) => {
                        item.checked = step["checked"].as_bool().expect("checked");
                        vec![]
                    }
                }
            }
            "dataset" => {
                let key = step["key"].as_str().expect("key");
                match step["value"].as_str() {
                    None => model.dataset.borrow_mut().retain(|(name, _)| name != key),
                    Some(value) => model.dataset_set(key, value),
                }
                vec![]
            }
            "forget_children" => {
                model.items.borrow_mut().clear();
                vec![]
            }
            "placeholder" => {
                let custom = step["value"].as_str();
                update_placeholder(&page, custom, || script.default_text());
                vec![]
            }
            "i18n" => {
                script.i18n = match step["mode"].as_str().expect("mode") {
                    "ok" => "ok",
                    "none" => "none",
                    "no_t" => "no_t",
                    "empty" => "empty",
                    "number" => "number",
                    other => panic!("i18n mode {other}"),
                };
                vec![]
            }
            other => panic!("unknown step {other}"),
        };
        // A step that only changes what the old functions read leaves the page as it is. The
        // dataset step changes the container without a write of the page.
        out.push(record(&model, &script, op, extra));
    }
    out
}

#[test]
fn the_boxes_are_drawn_as_the_page_draws_them_on_every_scenario() {
    let data = load();
    let mut replay = Replay::new();
    let scenarios = cases(&data, "scenarios");
    assert!(scenarios.len() > 250, "the scenarios are missing");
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
    replay.finish("ui_options_display scenarios");
}
