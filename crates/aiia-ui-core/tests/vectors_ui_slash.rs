//! Replays `contract/vectors/ui_slash.json.gz`, recorded from `slash-commands.js` by
//! `tools/golden/js/ui_slash.mjs`.
//!
//! The scripts are played by a small stand-in for the browser. It holds the answer boxes, the
//! focus, the clock and the requests, and it calls the `Picker` the way the page calls its own
//! handlers. That keeps the document out of the crate and still checks every choice that the
//! file makes.

mod common;

use std::collections::VecDeque;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::slash::picker::{Fetch, Field, Key, LoadResult, Picker, PointerTarget};
use aiia_ui_core::slash::{self, Item, KIND_COMMAND_KEY, LIST_LABEL_KEY, Replacement};
use common::{canon, cases, decode_strings, text};
use serde_json::{Map, Value, json};

fn load() -> Value {
    vectors::load("ui_slash").expect("load vectors")
}

fn whole(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("a whole number")).expect("fits in usize")
}

fn flag(spec: &Value, name: &str) -> bool {
    spec[name].as_bool().unwrap_or(false)
}

fn item_json(item: &Item) -> Value {
    json!({
        "name": item.name,
        "insert": item.insert,
        "description": item.description,
        "kind": item.kind.as_str(),
        "source": item.source,
        "search_insert": item.search_insert(),
        "search_name": item.search_name(),
        "search_description": item.search_description(),
    })
}

#[test]
fn the_constants_are_the_ones_of_the_file() {
    let data = load();
    let c = &data["constants"];
    assert_eq!(c["ATTRIBUTE"], slash::ATTRIBUTE);
    assert_eq!(c["SKILLS_PATH"], slash::SKILLS_PATH);
    assert_eq!(c["ID_PREFIX"], slash::ID_PREFIX);
    assert_eq!(c["FRESH_MS"].as_f64(), Some(slash::FRESH_MS));
    assert_eq!(
        c["FAILURE_BACKOFF_MS"].as_f64(),
        Some(slash::FAILURE_BACKOFF_MS)
    );
    assert_eq!(
        c["FETCH_TIMEOUT_MS"].as_u64(),
        Some(u64::from(slash::FETCH_TIMEOUT_MS))
    );
    assert_eq!(whole(&c["MAX_QUERY_LENGTH"]), slash::MAX_QUERY_LENGTH);
    assert_eq!(whole(&c["MAX_ITEMS"]), slash::MAX_ITEMS);
    assert_eq!(whole(&c["MAX_ROWS"]), slash::MAX_ROWS);
    assert_eq!(slash::LISTBOX_ID, format!("{}listbox", slash::ID_PREFIX));
    // The English texts that the file falls back to.
    assert_eq!(
        c["FALLBACK_TEXT"][LIST_LABEL_KEY],
        slash::label_text(LIST_LABEL_KEY, None)
    );
    assert_eq!(
        c["FALLBACK_TEXT"][KIND_COMMAND_KEY],
        slash::label_text(KIND_COMMAND_KEY, None)
    );
    assert_eq!(c["fetch_init"]["cache"], "no-store");
    assert_eq!(c["fetch_init"]["credentials"], "same-origin");
}

#[test]
fn the_trigger_is_found_where_the_page_finds_it() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "trigger") {
        let value = text(&case["value"]);
        let caret = whole(&case["caret"]);
        let got = match slash::find_trigger(&value, caret) {
            None => Value::Null,
            Some(t) => json!({"start": t.start, "end": t.end, "query": t.query}),
        };
        replay.check(
            "find_trigger",
            &json!({"value": case["value"], "caret": caret}),
            &canon(&got),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_slash trigger");
}

#[test]
fn a_catalogue_becomes_the_items_of_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "normalize") {
        let raw = decode_strings(&case["raw"]);
        let got: Vec<Value> = slash::normalize_items(&raw).iter().map(item_json).collect();
        replay.check(
            "normalize_items",
            &case["raw"],
            &canon(&Value::Array(got)),
            &canon(&case["out"]),
        );
    }
    // The cap counts only the entries that were kept.
    for case in cases(&data, "normalize_cap") {
        let count = whole(&case["count"]);
        let every = whole(&case["every"]);
        let raw: Vec<Value> = (0..count)
            .map(|i| {
                if every > 0 && i % every == 0 {
                    json!({"insert": "bad name"})
                } else {
                    json!({"insert": format!("s{i}"), "kind": if i % 2 == 1 { "command" } else { "skill" }})
                }
            })
            .collect();
        let items = slash::normalize_items(&Value::Array(raw));
        let got = json!({
            "count": count,
            "every": every,
            "kept": items.len(),
            "first": items.first().map(|item| item.insert.clone()),
            "last": items.last().map(|item| item.insert.clone()),
        });
        replay.check(
            "normalize_items cap",
            &json!([count, every]),
            &canon(&got),
            &canon(case),
        );
    }
    replay.finish("ui_slash normalize");
}

#[test]
fn an_answer_of_the_server_gives_its_skills_only() {
    // `payload && payload.skills`: anything but an object with a list gives no items.
    let skills = json!([{"insert": "a"}, {"insert": "b c"}, 5]);
    assert_eq!(
        slash::items_from_payload(&json!({"skills": skills})).len(),
        1
    );
    for payload in [
        json!(null),
        json!([]),
        json!("skills"),
        json!(5),
        json!({}),
        json!({"skills": "x"}),
        json!({"skills": {"insert": "a"}}),
        json!({"Skills": [{"insert": "a"}]}),
    ] {
        assert!(slash::items_from_payload(&payload).is_empty(), "{payload}");
    }
}

#[test]
fn the_search_scores_and_orders_like_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "score") {
        let entry = decode_strings(&case["entry"]);
        let needle = text(&case["needle"]);
        let items = slash::normalize_items(&json!([entry]));
        let item = items.first().expect("a valid entry");
        replay.check(
            "score_item",
            &json!({"entry": case["entry"], "needle": case["needle"]}),
            &json!(slash::score_item(item, &needle)),
            &case["out"],
        );
    }
    for case in cases(&data, "subsequence") {
        let (needle, haystack) = (text(&case["needle"]), text(&case["haystack"]));
        replay.check(
            "is_subsequence",
            &json!([case["needle"], case["haystack"]]),
            &json!(slash::is_subsequence(&needle, &haystack)),
            &case["out"],
        );
    }
    for case in cases(&data, "boundary") {
        let (haystack, needle) = (text(&case["haystack"]), text(&case["needle"]));
        let got = slash::boundary_index(&haystack, &needle)
            .map_or(-1, |at| i64::try_from(at).expect("small"));
        replay.check(
            "boundary_index",
            &json!([case["haystack"], case["needle"]]),
            &json!(got),
            &case["out"],
        );
    }
    for case in cases(&data, "rank") {
        let items = slash::normalize_items(&decode_strings(&case["raw"]));
        let query = text(&case["query"]);
        // The page treats a limit that is missing or not above zero as 300. Zero stands for that.
        let limit = case["limit"]
            .as_i64()
            .map_or(0, |n| usize::try_from(n).unwrap_or(0));
        let ranked = slash::rank_items(&items, &query, limit);
        let order: Vec<usize> = ranked
            .iter()
            .map(|row| {
                items
                    .iter()
                    .position(|item| std::ptr::eq(item, *row))
                    .expect("a row is an item of the list")
            })
            .collect();
        replay.check(
            "rank_items",
            &json!({"raw": case["raw"], "query": case["query"], "limit": case["limit"]}),
            &json!(order),
            &case["order"],
        );
    }
    replay.finish("ui_slash search");
}

#[test]
fn the_address_of_the_catalogue_is_the_one_the_page_asks() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "endpoint") {
        let server = &case["server"];
        let url = server["url"].as_str().filter(|_| server["element"] == true);
        replay.check(
            "endpoint",
            server,
            &json!(slash::endpoint(url)),
            &case["url"],
        );
    }
    replay.finish("ui_slash endpoint");
}

/// What the stub of `AIIA_I18N` of a mode gives for a key. `None` is a stub that does not answer
/// with a text: no stub, no `t`, a `t` that throws, or a `t` that gives a number.
fn translated(mode: &str, key: &str) -> Option<String> {
    match mode {
        "echo" => Some(key.to_owned()),
        "translated" => Some(format!("T:{key}")),
        "empty" => Some(String::new()),
        "mixed" => Some(if key == LIST_LABEL_KEY {
            "Liste".to_owned()
        } else {
            key.to_owned()
        }),
        _ => None,
    }
}

#[test]
fn the_texts_fall_back_when_the_translation_is_empty_or_the_key() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "labels") {
        let mode = case["mode"].as_str().expect("mode");
        let list = slash::label_text(LIST_LABEL_KEY, translated(mode, LIST_LABEL_KEY).as_deref());
        replay.check("list label", &case["mode"], &json!(list), &case["list"]);
        let badge = slash::label_text(
            KIND_COMMAND_KEY,
            translated(mode, KIND_COMMAND_KEY).as_deref(),
        );
        for shown in case["badges"].as_array().expect("badges") {
            if !shown.is_null() {
                replay.check("badge", &case["mode"], &json!(badge), shown);
            }
        }
    }
    replay.finish("ui_slash labels");
}

// --- the stand-in for the browser

#[derive(Clone)]
struct TextField {
    slash: bool,
    disabled: bool,
    read_only: bool,
    value: String,
    start: usize,
    end: usize,
}

impl TextField {
    fn view(&self, id: usize) -> Field<'_> {
        Field {
            id: u32::try_from(id).expect("small id"),
            is_slash_textarea: self.slash,
            disabled: self.disabled,
            read_only: self.read_only,
            value: &self.value,
            selection_start: self.start,
            selection_end: self.end,
        }
    }
}

/// Who waits for a request, and what they do when it ends.
#[derive(Clone, Copy)]
enum Wait {
    /// Update the box again if it still has the focus.
    Load(usize),
    /// Update the box again if the list still belongs to it and it has the focus.
    Refresh(usize),
}

struct Request {
    /// How the request ends. `None` while it hangs.
    answer: Option<Value>,
    deadline: f64,
    waiting: Vec<Wait>,
    finished: bool,
}

struct World {
    picker: Picker,
    fields: Vec<TextField>,
    focused: Option<usize>,
    now: f64,
    popup_exists: bool,
    i18n: String,
    fetch_log: Vec<Value>,
    fetch_calls: usize,
    requests: Vec<Request>,
    ready: VecDeque<usize>,
    inflight: Option<usize>,
}

/// `value.slice(0, start) + text + value.slice(end)` over code units.
fn splice(value: &str, start: usize, end: usize, insert: &str) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    let from = start.min(units.len());
    let to = end.min(units.len()).max(from);
    let mut out = units[..from].to_vec();
    out.extend(insert.encode_utf16());
    out.extend_from_slice(&units[to..]);
    String::from_utf16_lossy(&out)
}

fn result_of(answer: &Value) -> LoadResult {
    match answer["kind"].as_str().expect("kind") {
        "ok" => LoadResult::Items(slash::items_from_payload(&decode_strings(
            &answer["payload"],
        ))),
        // A refused request, a network error, a text that is not JSON, and a `fetch` that throws.
        _ => LoadResult::Failed,
    }
}

impl World {
    fn new(script: &Value) -> Self {
        let config = &script["config"];
        let count = config["fields"].as_u64().map_or(1, |n| whole(&json!(n)));
        let plain: Vec<usize> = config["plain"]
            .as_array()
            .map(|list| list.iter().map(whole).collect())
            .unwrap_or_default();
        Self {
            picker: Picker::new(),
            fields: (0..count)
                .map(|i| TextField {
                    slash: !plain.contains(&i),
                    disabled: false,
                    read_only: false,
                    value: String::new(),
                    start: 0,
                    end: 0,
                })
                .collect(),
            focused: None,
            now: config["start"].as_f64().unwrap_or(1_000_000.0),
            popup_exists: false,
            i18n: config["i18n"].as_str().unwrap_or("absent").to_owned(),
            fetch_log: script["fetch_log"].as_array().expect("fetch_log").clone(),
            fetch_calls: 0,
            requests: Vec::new(),
            ready: VecDeque::new(),
            inflight: None,
        }
    }

    fn translated(&self, key: &str) -> Option<String> {
        translated(&self.i18n, key)
    }

    fn id(index: usize) -> u32 {
        u32::try_from(index).expect("small id")
    }

    /// `document.activeElement = field`, and the `focusout` that the field before it gets.
    fn focus(&mut self, index: usize) {
        if self.focused == Some(index) {
            return;
        }
        if let Some(before) = self.focused {
            self.picker.focus_out(Self::id(before));
        }
        self.focused = Some(index);
    }

    fn blur(&mut self, index: usize) {
        if self.focused != Some(index) {
            return;
        }
        self.picker.focus_out(Self::id(index));
        self.focused = None;
    }

    /// The `input` event: only a box with the attribute asks the list to look.
    fn on_input(&mut self, index: usize) {
        if self.fields[index].slash {
            self.update(index);
        }
    }

    fn update(&mut self, index: usize) {
        let view = self.fields[index].view(index);
        let outcome = self.picker.update(&view, self.now);
        if outcome.rebuilt {
            self.popup_exists = true;
        }
        match outcome.fetch {
            Some(Fetch::Load) => self.load(Wait::Load(index)),
            Some(Fetch::Refresh) => self.load(Wait::Refresh(index)),
            None => {}
        }
    }

    /// `loadItems().then(...)`: a new request, or a place in the line of the one on its way.
    fn load(&mut self, wait: Wait) {
        if !self.picker.start_load() {
            let id = self.inflight.expect("the picker and the stand-in agree");
            self.requests[id].waiting.push(wait);
            return;
        }
        let answer = self.fetch_log[self.fetch_calls].clone();
        self.fetch_calls += 1;
        let hangs = answer["kind"] == "hang";
        let id = self.requests.len();
        self.requests.push(Request {
            answer: (!hangs).then_some(answer),
            deadline: self.now + f64::from(slash::FETCH_TIMEOUT_MS),
            waiting: vec![wait],
            finished: false,
        });
        self.inflight = Some(id);
        if !hangs {
            self.ready.push_back(id);
        }
    }

    fn complete(&mut self, id: usize, result: LoadResult) {
        self.picker.finish_load(result, self.now);
        self.inflight = None;
        self.requests[id].finished = true;
        for wait in std::mem::take(&mut self.requests[id].waiting) {
            match wait {
                Wait::Load(index) if self.focused == Some(index) => self.update(index),
                Wait::Refresh(index)
                    if self.picker.attached() == Some(Self::id(index))
                        && self.focused == Some(index) =>
                {
                    self.update(index);
                }
                _ => {}
            }
        }
    }

    /// Lets every answer that is ready arrive, and whatever it starts.
    fn flush(&mut self) {
        while let Some(id) = self.ready.pop_front() {
            let result = result_of(self.requests[id].answer.as_ref().expect("an answer"));
            self.complete(id, result);
        }
    }

    /// The clock moves. A request that hangs is aborted when its time is up.
    fn advance(&mut self, ms: f64) {
        let target = self.now + ms;
        loop {
            let due = self
                .requests
                .iter()
                .enumerate()
                .filter(|(_, request)| {
                    !request.finished && request.answer.is_none() && request.deadline <= target
                })
                .min_by(|a, b| a.1.deadline.total_cmp(&b.1.deadline))
                .map(|(id, request)| (id, request.deadline));
            let Some((id, deadline)) = due else { break };
            self.now = self.now.max(deadline);
            self.complete(id, LoadResult::Failed);
            self.flush();
        }
        self.now = target;
    }

    /// `replaceRange`: focus, put the text in, and let the `input` event run.
    fn insert(&mut self, index: usize, edit: &Replacement) {
        self.focus(index);
        let field = &mut self.fields[index];
        field.value = splice(&field.value, edit.start, edit.end, &edit.text);
        let caret = edit.caret_after();
        field.start = caret;
        field.end = caret;
        self.on_input(index);
    }

    fn row_missing(&self, op: &Value) -> bool {
        !self.picker.is_open() || whole(&op["row"]) >= self.picker.rows().len()
    }

    fn perform(&mut self, op: &Value) -> Map<String, Value> {
        let mut result = Map::new();
        let index = op["field"].as_u64().map_or(0, |n| whole(&json!(n)));
        match op["op"].as_str().expect("op") {
            "type" => {
                self.focus(index);
                let start = whole(&op["start"]);
                let field = &mut self.fields[index];
                field.value = op["value"].as_str().expect("value").to_owned();
                field.start = start;
                field.end = op["end"].as_u64().map_or(start, |n| whole(&json!(n)));
                self.on_input(index);
            }
            "select" => {
                let start = whole(&op["start"]);
                let field = &mut self.fields[index];
                field.start = start;
                field.end = op["end"].as_u64().map_or(start, |n| whole(&json!(n)));
                // `keyup` and `click` both ask only when the list belongs to the box.
                if self.picker.attached() == Some(Self::id(index)) {
                    self.update(index);
                }
            }
            // A change that the page hears nothing of, as when a script sets the text.
            "silent" => {
                let start = whole(&op["start"]);
                let field = &mut self.fields[index];
                if let Some(value) = op["value"].as_str() {
                    field.value = value.to_owned();
                }
                field.start = start;
                field.end = op["end"].as_u64().map_or(start, |n| whole(&json!(n)));
            }
            "key" => {
                let key = Key {
                    key: op["key"].as_str().expect("key"),
                    shift: flag(op, "shift"),
                    alt: flag(op, "alt"),
                    ctrl: flag(op, "ctrl"),
                    meta: flag(op, "meta"),
                    is_composing: flag(op, "composing"),
                    key_code: op["key_code"]
                        .as_u64()
                        .map_or(0, |n| u32::try_from(n).expect("key code")),
                };
                let outcome = if op["target"] == "other" {
                    self.picker.key(&key, None)
                } else {
                    let view = self.fields[index].view(index);
                    self.picker.key(&key, Some(&view))
                };
                result.insert("prevented".into(), json!(outcome.consume));
                result.insert("stopped".into(), json!(outcome.consume));
                if let Some(edit) = outcome.replacement {
                    self.insert(index, &edit);
                }
            }
            "composition_end" => self.on_input(index),
            "focus" => self.focus(index),
            "blur" => self.blur(index),
            "set_flags" => {
                let field = &mut self.fields[index];
                field.disabled = flag(op, "disabled");
                field.read_only = flag(op, "read_only");
            }
            "pointer_down" => match op["on"].as_str().expect("target") {
                "field" => self
                    .picker
                    .document_pointer_down(PointerTarget::Field(Self::id(index))),
                "body" | "other" => self.picker.document_pointer_down(PointerTarget::Other),
                // The list itself, between its rows, or a row.
                "gap" if !self.picker.is_open() => {
                    result.insert("skipped".into(), json!(true));
                }
                "row" if self.row_missing(op) => {
                    result.insert("skipped".into(), json!(true));
                }
                _ => {
                    // The document sees it first, in the capture phase. Then the list does.
                    self.picker.document_pointer_down(PointerTarget::Popup);
                    self.picker.popup_pointer_down();
                }
            },
            "pointer_up" => self.picker.pointer_end(),
            "hover" => {
                if self.row_missing(op) {
                    result.insert("skipped".into(), json!(true));
                } else {
                    let x = op["x"].as_f64().expect("x");
                    let y = op["y"].as_f64().expect("y");
                    self.picker.hover(x, y, Some(whole(&op["row"])));
                }
            }
            "click_row" => {
                if self.row_missing(op) {
                    result.insert("skipped".into(), json!(true));
                } else {
                    let attached =
                        usize::try_from(self.picker.attached().expect("an open list is attached"))
                            .expect("small id");
                    let view = self.fields[attached].view(attached);
                    if let Some(edit) = self.picker.popup_click(Some(whole(&op["row"])), &view) {
                        self.insert(attached, &edit);
                    }
                }
            }
            "click_gap" => {
                if self.picker.is_open() {
                    let attached =
                        usize::try_from(self.picker.attached().expect("an open list is attached"))
                            .expect("small id");
                    let view = self.fields[attached].view(attached);
                    // No row was hit, so there is nothing to accept.
                    assert_eq!(self.picker.popup_click(None, &view), None);
                } else {
                    result.insert("skipped".into(), json!(true));
                }
            }
            "visibility" => {
                if op["state"] == "hidden" {
                    self.picker.page_hidden();
                }
            }
            "time" => self.advance(op["ms"].as_f64().expect("ms")),
            "settle" => {
                let waiting = self
                    .requests
                    .iter()
                    .position(|request| !request.finished && request.answer.is_none());
                match waiting {
                    None => {
                        result.insert("skipped".into(), json!(true));
                    }
                    Some(id) => {
                        self.requests[id].answer = Some(op["result"].clone());
                        self.ready.push_back(id);
                    }
                }
            }
            "open" => self.update(index),
            "reset" => {
                self.picker.reset();
                self.inflight = None;
            }
            other => panic!("unknown op {other}"),
        }
        result
    }

    fn snapshot(&self, detail: bool) -> Value {
        let open = self.picker.is_open();
        let active = self.picker.active_index();
        let rows = self.picker.rows();
        let attached = self.picker.attached();
        let badge = slash::label_text(
            KIND_COMMAND_KEY,
            self.translated(KIND_COMMAND_KEY).as_deref(),
        );
        let fields: Vec<Value> = self
            .fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let owner = attached == Some(Self::id(i));
                json!({
                    "value": field.value,
                    "start": field.start,
                    "end": field.end,
                    "focused": self.focused == Some(i),
                    "aria": {
                        "controls": owner.then_some(slash::LISTBOX_ID),
                        "activedescendant": owner.then(|| slash::option_id(active)),
                        "autocomplete": owner.then_some("list"),
                    },
                })
            })
            .collect();
        let label = self
            .popup_exists
            .then(|| slash::label_text(LIST_LABEL_KEY, self.translated(LIST_LABEL_KEY).as_deref()));
        let mut out = json!({
            "open": open,
            "active": active,
            "tokens": rows.iter().map(|item| format!("/{}", item.insert)).collect::<Vec<_>>(),
            "selected": if open { i64::try_from(active).expect("small") } else { -1 },
            "label": label,
            "fields": fields,
            "fetches": self.fetch_calls,
            "pending": self.requests.iter().filter(|r| !r.finished && r.answer.is_none()).count(),
            "now": self.now,
        });
        if detail {
            let views: Vec<Value> = rows
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let view = slash::row_view(item, i);
                    json!({
                        "id": view.id,
                        "selected": if i == active { "true" } else { "false" },
                        "title": view.title.unwrap_or_default(),
                        "token": view.token,
                        "label": view.label,
                        "badge": view.badge.then(|| badge.clone()),
                        "description": view.description,
                    })
                })
                .collect();
            out["rows"] = Value::Array(views);
        }
        out
    }
}

#[test]
fn scripts_of_typing_keys_pointer_and_time_match_the_page() {
    let data = load();
    let mut replay = Replay::new();
    let mut steps = 0;
    for script in cases(&data, "scripts") {
        let name = script["name"].as_str().expect("name");
        let detail = flag(&script["config"], "detail");
        let mut world = World::new(script);
        for (number, step) in script["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .enumerate()
        {
            let op = &step["op"];
            let result = world.perform(op);
            world.flush();
            let got = json!({"result": result, "after": world.snapshot(detail)});
            let mut want_result = Map::new();
            for key in ["prevented", "stopped", "skipped"] {
                if let Some(value) = step.get(key) {
                    want_result.insert(key.to_owned(), value.clone());
                }
            }
            let want = json!({"result": want_result, "after": step["after"]});
            replay.check(
                &format!("{name} step {number}"),
                op,
                &canon(&got),
                &canon(&want),
            );
            steps += 1;
        }
    }
    assert!(steps > 2000, "{steps} steps");
    replay.finish("ui_slash scripts");
}
