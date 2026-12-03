//! Replays `contract/vectors/ui_code_paste.json`, recorded from `app.js` by
//! `tools/golden/js/ui_code_paste.mjs`.
//!
//! The scenarios run the insert-code flow on a model of the page, the Rust twin of the fake page
//! of the recorder: a tree of elements (so that the dialog can make the rest of the page inert),
//! a focus, a clipboard whose answer the scenario gives by hand, and timers that the scenario
//! fires by hand. The model writes the same trace lines as the recorder. The page layer of
//! `aiia-ui` owns the real timers and listeners. The browser rows of
//! `tools/browser/s5_composer.mjs` drive the real dialog in Chromium and WebKit.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::code_paste::{
    AnswerCursor, CodePaste, InsertPlan, KeyFacts, PastePage, Read, ReadFailure, Tree,
    build_markdown_code_fence, failure_hint_key, plan_insert,
};
use aiia_ui_core::shortcuts::global::{Platform, detect_platform};
use common::{canon, cases, text};
use serde_json::{Map, Value, json};

fn load() -> Value {
    vectors::load("ui_code_paste").expect("load vectors")
}

fn string_or_empty(value: &Value) -> String {
    match value {
        Value::String(_) => text(value),
        Value::Object(map) if map.len() == 1 && map.contains_key("$utf16") => text(value),
        // `undefined` and `null` are no language: the file leaves the info string out.
        _ => String::new(),
    }
}

// ---- the pure rules ----------------------------------------------------------------------

#[test]
fn fences_are_built_as_the_page_builds_them() {
    let data = load();
    let mut replay = Replay::new();
    let fences = cases(&data, "fence");
    assert!(fences.len() > 300, "the fence cases are missing");
    for case in fences {
        let input = &case["input"];
        let got =
            build_markdown_code_fence(&text(&input["text"]), &string_or_empty(&input["lang"]))
                .map_or(Value::Null, Value::String);
        replay.check(
            "build_markdown_code_fence",
            input,
            &canon(&got),
            &canon(&case["output"]),
        );
    }
    replay.finish("ui_code_paste fence");
}

/// The model of the answer box for the insert cases: the plan of the rule and the page's effect.
fn answer_cursor_of(value: &[u16], caret: usize) -> AnswerCursor {
    let caret = caret.min(value.len());
    AnswerCursor {
        cursor: caret,
        before_ends_with_newline: caret > 0 && value[caret - 1] == 10,
        after_len: value.len() - caret,
        after_starts_with_newline: value.get(caret) == Some(&10),
    }
}

fn apply_plan(value: &[u16], plan: &InsertPlan) -> Vec<u16> {
    let caret = plan.cursor.min(value.len());
    let mut out = value[..caret].to_vec();
    out.extend(plan.block().encode_utf16());
    out.extend_from_slice(&value[caret..]);
    out
}

#[test]
fn code_goes_into_the_answer_where_the_page_puts_it() {
    let data = load();
    let mut replay = Replay::new();
    let inserts = cases(&data, "insert");
    assert!(inserts.len() > 400, "the insert cases are missing");
    for case in inserts {
        let input = &case["input"];
        let code = text(&input["code"]);
        let (value, selection, trace) = match &input["value"] {
            Value::Null => (Value::Null, Value::Null, json!([])),
            raw => {
                let units = common::utf16_units(raw);
                let caret = input["caret"].as_u64().expect("caret") as usize;
                let at = answer_cursor_of(&units, caret);
                match plan_insert(&code, &at) {
                    None => (
                        Value::String(String::from_utf16_lossy(&units)),
                        json!([caret, caret]),
                        json!([]),
                    ),
                    Some(plan) => {
                        let after = apply_plan(&units, &plan);
                        let at = plan.new_cursor();
                        (
                            Value::String(String::from_utf16_lossy(&after)),
                            json!([at, at]),
                            json!([
                                format!("feedback-text.select {at},{at}"),
                                "focus feedback-text",
                                "feedback-text.dispatch input bubbles=true"
                            ]),
                        )
                    }
                }
            }
        };
        replay.check(
            "insert into the answer",
            input,
            &canon(&json!({ "value": value, "selection": selection, "trace": trace })),
            &canon(&json!({
                "value": case["value"],
                "selection": case["selection"],
                "trace": case["trace"],
            })),
        );
    }
    replay.finish("ui_code_paste insert");
}

#[test]
fn the_hint_is_the_one_the_page_gives() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "hint") {
        let input = &case["input"];
        let secure = input["secure"].as_bool().expect("secure");
        let failure = match &input["error"] {
            Value::Object(map) if map.contains_key("$undefined") => None,
            Value::Null => None,
            error => Some(ReadFailure::new(
                error["name"].as_str().unwrap_or(""),
                error["message"].as_str().unwrap_or(""),
            )),
        };
        let key = failure_hint_key(secure, failure.as_ref());
        replay.check(
            "failure_hint_key",
            input,
            &json!({ "key": key, "text": format!("t:{key}") }),
            &case["output"],
        );
    }
    replay.finish("ui_code_paste hint");
}

// ---- the model of the page ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Nested,
    Flat,
    Outside,
    NoContainer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Clipboard {
    Ok,
    None,
    NoRead,
    Throws,
}

#[derive(Clone)]
struct Env {
    secure: bool,
    clipboard: Clipboard,
    platform: &'static str,
    user_agent: &'static str,
    layout: Layout,
    has_hint: bool,
    no_panel: bool,
    no_dialog_textarea: bool,
    no_answer: bool,
    active: Option<&'static str>,
    answer: Vec<u16>,
    caret: usize,
}

/// The ids of the elements of the fake page, as `'static` names so that nodes are cheap to copy.
const IDS: &[&str] = &[
    "body",
    "feedback-text",
    "insert-code-btn",
    "code-paste-panel",
    "code-paste-textarea",
    "code-paste-hint",
    "code-paste-cancel-btn",
    "code-paste-insert-btn",
    "header",
    "footer",
    "main",
    "content",
    "dialogs",
    "settings-panel",
    "bar",
    "container",
];

fn id_of(name: &str) -> &'static str {
    IDS.iter()
        .find(|id| **id == name)
        .unwrap_or_else(|| panic!("unknown element {name}"))
}

impl Env {
    /// Whether `document.getElementById` keeps the element: the recorder drops some ids from its
    /// registry before it looks up the element that has the focus.
    fn in_registry(&self, id: &str) -> bool {
        match id {
            "code-paste-hint" => self.has_hint,
            "code-paste-textarea" => !self.no_dialog_textarea,
            "code-paste-panel" => !self.no_panel,
            "feedback-text" => !self.no_answer,
            _ => true,
        }
    }

    fn of(value: &Value) -> Self {
        let flag = |key: &str| value[key].as_bool().unwrap_or_else(|| panic!("env {key}"));
        let (platform, user_agent) = match value["platform"].as_str().expect("platform") {
            "mac" => (
                "MacIntel",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
            ),
            "windows" => ("Win32", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),
            "linux" => ("Linux x86_64", "Mozilla/5.0 (X11; Linux x86_64)"),
            other => panic!("platform {other}"),
        };
        Self {
            secure: flag("secure"),
            clipboard: match value["clipboard"].as_str().expect("clipboard") {
                "ok" => Clipboard::Ok,
                "none" => Clipboard::None,
                "no_read" => Clipboard::NoRead,
                "throws" => Clipboard::Throws,
                other => panic!("clipboard {other}"),
            },
            platform,
            user_agent,
            layout: match value["layout"].as_str().expect("layout") {
                "nested" => Layout::Nested,
                "flat" => Layout::Flat,
                "outside" => Layout::Outside,
                "no_container" => Layout::NoContainer,
                other => panic!("layout {other}"),
            },
            has_hint: flag("has_hint"),
            no_panel: flag("no_panel"),
            no_dialog_textarea: flag("no_dialog_textarea"),
            no_answer: flag("no_answer"),
            active: value["active"].as_str().map(id_of),
            answer: value["answer"]["value"]
                .as_str()
                .expect("answer value")
                .encode_utf16()
                .collect(),
            caret: value["answer"]["caret"].as_u64().expect("caret") as usize,
        }
    }
}

#[derive(Clone)]
enum TimerKind {
    Read(Read),
    Focus,
}

struct Timer {
    kind: TimerKind,
    ms: u32,
}

struct Model {
    env: Env,
    trace: RefCell<Vec<String>>,
    classes: RefCell<BTreeSet<String>>,
    dialog: RefCell<String>,
    hint_key: RefCell<Option<String>>,
    hint_text: RefCell<String>,
    inert: RefCell<BTreeSet<&'static str>>,
    active: Cell<Option<&'static str>>,
    answer: RefCell<Vec<u16>>,
    caret: Cell<usize>,
    keydown: Cell<usize>,
    timers: RefCell<Vec<Timer>>,
    detached: RefCell<BTreeSet<&'static str>>,
}

impl Model {
    fn new(env: Env) -> Self {
        let mut classes = BTreeSet::new();
        classes.insert("hidden".to_owned());
        Self {
            trace: RefCell::default(),
            classes: RefCell::new(classes),
            dialog: RefCell::default(),
            hint_key: RefCell::default(),
            hint_text: RefCell::new("default hint".to_owned()),
            inert: RefCell::default(),
            active: Cell::new(env.active.filter(|id| env.in_registry(id))),
            answer: RefCell::new(env.answer.clone()),
            caret: Cell::new(env.caret),
            keydown: Cell::new(0),
            timers: RefCell::default(),
            detached: RefCell::default(),
            env,
        }
    }

    fn note(&self, line: String) {
        self.trace.borrow_mut().push(line);
    }

    fn take_trace(&self) -> Vec<String> {
        std::mem::take(&mut *self.trace.borrow_mut())
    }

    fn in_registry(&self, id: &str) -> bool {
        self.env.in_registry(id)
    }

    fn parent_of(&self, id: &str) -> Option<&'static str> {
        let layout = self.env.layout;
        match id {
            "code-paste-hint"
            | "code-paste-textarea"
            | "code-paste-cancel-btn"
            | "code-paste-insert-btn" => Some("code-paste-panel"),
            "code-paste-panel" => Some(match layout {
                Layout::Nested => "dialogs",
                Layout::Flat => "container",
                Layout::Outside | Layout::NoContainer => "body",
            }),
            "feedback-text" => (!self.env.no_answer).then_some("content"),
            "insert-code-btn" => Some("content"),
            "content" => Some(match layout {
                Layout::Nested => "main",
                Layout::Flat | Layout::Outside => "container",
                Layout::NoContainer => "body",
            }),
            "header" | "footer" => (layout != Layout::NoContainer).then_some("container"),
            "main" => (layout == Layout::Nested).then_some("container"),
            "dialogs" | "bar" => (layout == Layout::Nested).then_some("main"),
            "settings-panel" => (layout == Layout::Nested).then_some("dialogs"),
            "container" => (layout != Layout::NoContainer).then_some("body"),
            "body" => None,
            other => panic!("unknown element {other}"),
        }
    }

    fn children_of(&self, id: &str) -> Vec<&'static str> {
        let layout = self.env.layout;
        match id {
            "body" => match layout {
                Layout::Nested | Layout::Flat => vec!["container"],
                Layout::Outside => vec!["container", "code-paste-panel"],
                Layout::NoContainer => vec!["content", "code-paste-panel"],
            },
            "container" => match layout {
                Layout::Nested => vec!["header", "main", "footer"],
                Layout::Flat => vec!["header", "content", "code-paste-panel", "footer"],
                Layout::Outside => vec!["header", "content", "footer"],
                Layout::NoContainer => vec![],
            },
            "main" if layout == Layout::Nested => vec!["content", "dialogs", "bar"],
            "dialogs" if layout == Layout::Nested => vec!["settings-panel", "code-paste-panel"],
            "content" => {
                let mut out = Vec::new();
                if !self.env.no_answer {
                    out.push("feedback-text");
                }
                out.push("insert-code-btn");
                out
            }
            _ => vec![],
        }
    }

    /// `el.inDocument()` of the recorder: no element on the way up is detached.
    fn in_document(&self, id: &str) -> bool {
        let detached = self.detached.borrow();
        let mut at = Some(id_of(id));
        while let Some(current) = at {
            if detached.contains(current) {
                return false;
            }
            at = self.parent_of(current);
        }
        true
    }

    /// `document.getElementById(id) !== null`.
    fn found(&self, id: &str) -> bool {
        self.in_registry(id) && self.in_document(id)
    }

    fn snapshot(&self) -> Value {
        let timers: Vec<u32> = self.timers.borrow().iter().map(|timer| timer.ms).collect();
        json!({
            "panel": self.classes.borrow().iter().cloned().collect::<Vec<_>>(),
            "dialog": *self.dialog.borrow(),
            "hint_key": *self.hint_key.borrow(),
            "hint_text": *self.hint_text.borrow(),
            "inert": self.inert.borrow().iter().copied().collect::<Vec<_>>(),
            "active": self.active.get(),
            "answer": {
                "value": String::from_utf16_lossy(&self.answer.borrow()),
                "caret": self.caret.get(),
            },
            "keydown": self.keydown.get(),
            "timers": timers,
        })
    }
}

impl Tree for &Model {
    type Node = &'static str;

    fn container(&self) -> Option<&'static str> {
        (self.env.layout != Layout::NoContainer).then_some("container")
    }

    fn contains(&self, ancestor: &&'static str, node: &&'static str) -> bool {
        let mut at = Some(*node);
        while let Some(current) = at {
            if current == *ancestor {
                return true;
            }
            at = self.parent_of(current);
        }
        false
    }

    fn parent(&self, node: &&'static str) -> Option<&'static str> {
        self.parent_of(node)
    }

    fn children(&self, node: &&'static str) -> Vec<&'static str> {
        self.children_of(node)
    }
}

impl PastePage for &Model {
    type El = &'static str;

    fn translate(&self, key: &str) -> String {
        format!("t:{key}")
    }

    fn show_error(&self, text: &str) {
        self.note(format!("status error {text}"));
    }

    fn show_success(&self, text: &str) {
        self.note(format!("status success {text}"));
    }

    fn log_read_failure(&self, failure: &ReadFailure) {
        self.note(format!(
            "console.error Clipboard read failed: {}",
            failure.name
        ));
    }

    fn is_secure_context(&self) -> bool {
        self.env.secure
    }

    fn clipboard_can_read(&self) -> bool {
        matches!(self.env.clipboard, Clipboard::Ok | Clipboard::Throws)
    }

    fn platform_key_is_meta(&self) -> bool {
        detect_platform(self.env.platform, self.env.user_agent) == Platform::Mac
    }

    fn has_panel(&self) -> bool {
        self.found("code-paste-panel")
    }

    fn has_dialog(&self) -> bool {
        self.found("code-paste-panel") && self.found("code-paste-textarea")
    }

    fn dialog_is_open(&self) -> bool {
        self.classes.borrow().contains("show")
    }

    fn show_dialog(&self) {
        self.note("code-paste-panel.class remove hidden".to_owned());
        self.classes.borrow_mut().remove("hidden");
        self.note("code-paste-panel.class add show".to_owned());
        self.classes.borrow_mut().insert("show".to_owned());
    }

    fn hide_dialog(&self) {
        self.note("code-paste-panel.class remove show".to_owned());
        self.classes.borrow_mut().remove("show");
        self.note("code-paste-panel.class add hidden".to_owned());
        self.classes.borrow_mut().insert("hidden".to_owned());
    }

    fn dialog_text(&self) -> String {
        if self.found("code-paste-textarea") {
            self.dialog.borrow().clone()
        } else {
            String::new()
        }
    }

    fn set_dialog_text(&self, text: &str) {
        if self.found("code-paste-textarea") {
            self.note(format!(
                "code-paste-textarea.value={}",
                serde_json::to_string(text).expect("json")
            ));
            *self.dialog.borrow_mut() = text.to_owned();
        }
    }

    fn set_hint(&self, key: &str, text: &str) {
        if self.found("code-paste-hint") {
            self.note(format!("code-paste-hint.attr data-i18n={key}"));
            *self.hint_key.borrow_mut() = Some(key.to_owned());
            *self.hint_text.borrow_mut() = text.to_owned();
        }
    }

    fn set_background_inert(&self, on: bool) {
        let panel = self.found("code-paste-panel").then_some("code-paste-panel");
        for id in aiia_ui_core::code_paste::inert_targets(self, panel.as_ref()) {
            self.note(format!("{id}.inert={on}"));
            if on {
                self.inert.borrow_mut().insert(id);
            } else {
                self.inert.borrow_mut().remove(id);
            }
        }
    }

    fn focus_dialog_textarea(&self) -> bool {
        // The elements are the ones that the dialog found when it opened.
        if !self.in_document("code-paste-panel") || !self.in_document("code-paste-textarea") {
            return false;
        }
        self.focus_element(&"code-paste-textarea")
    }

    fn active_element(&self) -> Option<&'static str> {
        self.active.get()
    }

    fn is_in_document(&self, element: &&'static str) -> bool {
        self.in_document(element)
    }

    fn focus_element(&self, element: &&'static str) -> bool {
        self.note(format!("focus {element} preventScroll"));
        if self.in_document(element) {
            self.active.set(Some(element));
        }
        true
    }

    fn focus_answer(&self) -> bool {
        if !self.found("feedback-text") {
            return false;
        }
        self.focus_element(&"feedback-text")
    }

    fn answer_cursor(&self) -> Option<AnswerCursor> {
        if !self.found("feedback-text") {
            return None;
        }
        Some(answer_cursor_of(&self.answer.borrow(), self.caret.get()))
    }

    fn insert_into_answer(&self, plan: &InsertPlan) {
        let after = apply_plan(&self.answer.borrow(), plan);
        *self.answer.borrow_mut() = after;
        let at = plan.new_cursor();
        self.note(format!("feedback-text.select {at},{at}"));
        self.caret.set(at);
        self.note("focus feedback-text".to_owned());
        if self.in_document("feedback-text") {
            self.active.set(Some("feedback-text"));
        }
        self.note("feedback-text.dispatch input bubbles=true".to_owned());
    }

    fn start_read_timer(&self, read: &Read, ms: u32) {
        self.note(format!("timer.start {ms}"));
        self.timers.borrow_mut().push(Timer {
            kind: TimerKind::Read(read.clone()),
            ms,
        });
    }

    fn cancel_read_timer(&self, read: &Read) {
        let mut timers = self.timers.borrow_mut();
        let at = timers.iter().position(
            |timer| matches!(&timer.kind, TimerKind::Read(other) if other.id() == read.id()),
        );
        if let Some(at) = at {
            self.note(format!("timer.clear {}", timers[at].ms));
            timers.remove(at);
        }
    }

    fn start_focus_timer(&self) {
        self.note("timer.start 0".to_owned());
        self.timers.borrow_mut().push(Timer {
            kind: TimerKind::Focus,
            ms: 0,
        });
    }

    fn cancel_focus_timer(&self) {
        let mut timers = self.timers.borrow_mut();
        if let Some(at) = timers
            .iter()
            .position(|timer| matches!(timer.kind, TimerKind::Focus))
        {
            self.note(format!("timer.clear {}", timers[at].ms));
            timers.remove(at);
        }
    }

    fn set_keydown_listener(&self, on: bool) {
        if on {
            self.note("doc.listen keydown".to_owned());
            self.keydown.set(self.keydown.get() + 1);
        } else {
            self.note("doc.unlisten keydown".to_owned());
            self.keydown.set(self.keydown.get().saturating_sub(1));
        }
    }
}

// ---- the scenarios -----------------------------------------------------------------------

fn failure_of(spec: &Value) -> Option<ReadFailure> {
    if spec.is_null() {
        return None;
    }
    Some(ReadFailure::new(
        spec["name"].as_str().unwrap_or(""),
        spec["message"].as_str().unwrap_or(""),
    ))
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
    let flow = CodePaste::new(&model);
    // The read whose promise the scenario resolves: the latest one that was started.
    let mut pending: Option<Read> = None;
    let mut out = vec![record(&model, "load", vec![])];
    for step in steps {
        let op = step["op"].as_str().expect("op");
        let flag = |key: &str| step[key].as_bool().unwrap_or(false);
        let extra = match op {
            "insert" => {
                if let Some(read) = flow.begin_read() {
                    model.note("clipboard.read".to_owned());
                    if model.env.clipboard == Clipboard::Throws {
                        flow.on_read_result(
                            &read,
                            Err(ReadFailure::new("NotAllowedError", "denied")),
                        );
                    } else {
                        pending = Some(read);
                    }
                }
                vec![]
            }
            "resolve" => match pending.take() {
                None => vec![("skipped", json!(true))],
                Some(read) => {
                    flow.on_read_result(&read, Ok(text(&step["text"])));
                    vec![]
                }
            },
            "reject" => match pending.take() {
                None => vec![("skipped", json!(true))],
                Some(read) => {
                    let failure = ReadFailure::new(
                        step["name"].as_str().expect("name"),
                        step["message"].as_str().unwrap_or(""),
                    );
                    flow.on_read_result(&read, Err(failure));
                    vec![]
                }
            },
            "fire" => {
                let ms = step["ms"].as_u64().expect("ms") as u32;
                let timer = {
                    let mut timers = model.timers.borrow_mut();
                    timers
                        .iter()
                        .position(|timer| timer.ms == ms)
                        .map(|at| timers.remove(at))
                };
                match timer {
                    None => vec![("skipped", json!(true))],
                    Some(Timer {
                        kind: TimerKind::Read(read),
                        ..
                    }) => {
                        flow.on_read_timeout(&read);
                        vec![]
                    }
                    Some(Timer {
                        kind: TimerKind::Focus,
                        ..
                    }) => {
                        flow.on_focus_timer();
                        vec![]
                    }
                }
            }
            "open" => {
                flow.open_dialog(failure_of(&step["error"]).as_ref());
                vec![]
            }
            "close" => {
                flow.close_dialog();
                vec![]
            }
            "key" => {
                let key = step["key"].as_str().expect("key");
                let facts = KeyFacts {
                    key,
                    key_code: step["keyCode"].as_u64().unwrap_or(0) as u32,
                    is_composing: flag("isComposing"),
                    meta: flag("metaKey"),
                    ctrl: flag("ctrlKey"),
                    repeat: flag("repeat"),
                };
                let mut prevented = false;
                if model.keydown.get() > 0 {
                    let outcome = flow.on_keydown(&facts);
                    prevented = outcome.prevent_default;
                    if outcome.trap_tab {
                        model.note(format!("trap {key}"));
                    }
                }
                vec![("prevented", json!(prevented))]
            }
            "insert_click" => {
                let returned = flow.on_insert_click();
                vec![("returned", json!(returned))]
            }
            "backdrop" => {
                // The click lands on the panel or on the box in it. The page compares it with the
                // panel that it finds now.
                flow.on_backdrop_click(flag("on_panel") && model.found("code-paste-panel"));
                vec![]
            }
            "type" => {
                *model.dialog.borrow_mut() = text(&step["text"]);
                vec![]
            }
            "answer" => {
                *model.answer.borrow_mut() = text(&step["value"]).encode_utf16().collect();
                model
                    .caret
                    .set(step["caret"].as_u64().expect("caret") as usize);
                vec![]
            }
            "active" => {
                let id = step["id"]
                    .as_str()
                    .filter(|id| model.in_registry(id))
                    .map(id_of);
                model.active.set(id);
                vec![]
            }
            "detach" => {
                let id = step["id"].as_str().expect("id");
                if model.in_registry(id) {
                    model.detached.borrow_mut().insert(id_of(id));
                    vec![]
                } else {
                    vec![("skipped", json!(true))]
                }
            }
            "settle" => vec![],
            other => panic!("unknown step {other}"),
        };
        out.push(record(&model, op, extra));
    }
    out
}

#[test]
fn the_flow_does_what_the_page_does_on_every_scenario() {
    let data = load();
    let mut replay = Replay::new();
    let scenarios = cases(&data, "scenarios");
    assert!(scenarios.len() > 200, "the scenarios are missing");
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
    replay.finish("ui_code_paste scenarios");
}
