//! Replays the notification manager against `notification-manager.js`.
//!
//! The recorder is `tools/golden/js/ui_notify.mjs`. It loads the real script in a vm with a fake
//! browser (`_notify_world.mjs`), plays a list of steps, and writes the lines that the browser saw
//! after each step: permission prompts, listeners, notifications, audio, the title, storage
//! writes, console messages. This test builds the same world from the doubles of `aiia-ui-web` and
//! `aiia-ui`, plays the same steps, and compares the lines step by step.
//!
//! A line carries `t`, the milliseconds since the scenario began. Time moves one millisecond at a
//! time on both sides.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::notifications::doubles::Fakes;
use aiia_ui::notifications::{
    ConfigUpdate, Dispatched, NoticeOptions, Notifications, SavedSound, SoundError,
};
use aiia_ui::seams::{
    Args, LocalFuture, NewTaskHint, Notifier, NotifyEvent, Seams, Status, Translate,
};
use aiia_ui::state::TaskId;
use aiia_ui::{AppCtx, Env, Handles};
use aiia_ui_core::lang::Lang;
use aiia_ui_core::notify::{ChannelResult, json_number};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::audio::doubles::{Decoded, Element, FakeFile, Resume};
use aiia_ui_web::notify::Permission;
use aiia_ui_web::notify::doubles::{Listing, Prompt, Trace, Vibration};
use aiia_ui_web::spawn::Spawner;
use aiia_ui_web::storage::{MemoryStore, Store};
use leptos::reactive::owner::Owner;
use serde_json::{Map, Value, json};

/// `localStorage`, with a line in the trace for each change that went through. A limit stands for
/// a quota: a value of more UTF-16 units than the limit is refused.
struct TraceStore {
    inner: Rc<MemoryStore>,
    trace: Trace,
    limit: Rc<Cell<Option<usize>>>,
}

impl Store for TraceStore {
    fn get(&self, key: &str) -> Option<String> {
        self.inner.get(key)
    }

    fn set(&self, key: &str, value: &str) -> bool {
        if self
            .limit
            .get()
            .is_some_and(|limit| value.encode_utf16().count() > limit)
        {
            return false;
        }
        let stored = self.inner.set(key, value);
        if stored {
            self.trace
                .push(json!({"e": "storage", "op": "set", "key": key, "value": value}));
        }
        stored
    }

    fn remove(&self, key: &str) -> bool {
        let removed = self.inner.remove(key);
        if removed {
            self.trace
                .push(json!({"e": "storage", "op": "remove", "key": key}));
        }
        removed
    }
}

struct TraceStatus(Trace);

impl Status for TraceStatus {
    fn status(&self, message: &str, kind: StatusKind) {
        self.0
            .push(json!({"e": "status", "message": message, "kind": kind.as_str()}));
    }
}

/// The page's own hint for new tasks, which the manager calls when the tab is in front.
struct TraceHint {
    trace: Trace,
    present: Rc<Cell<bool>>,
}

impl NewTaskHint for TraceHint {
    fn show(&self, _count: usize, _ids: &[TaskId], _summary: &str) {}

    fn visual(&self, count: usize) -> bool {
        if !self.present.get() {
            return false;
        }
        self.trace.push(json!({"e": "hint", "count": count}));
        true
    }
}

/// `AIIA_I18N.t` of the world: the text of a key, with `{name}` places filled in, or the key.
struct TableTranslate {
    texts: Rc<RefCell<HashMap<String, String>>>,
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn interpolate(text: &str, args: Option<&Args>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let name_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        let name = &after[..name_len];
        let closed = after[name_len..].starts_with('}');
        match args.and_then(|args| args.get(name)) {
            Some(value) if closed && !name.is_empty() => {
                out.push_str(&text_of(value));
                rest = &after[name_len + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

impl Translate for TableTranslate {
    fn lang(&self) -> Lang {
        Lang::DEFAULT
    }

    fn t(&self, key: &str, args: Option<&Args>) -> String {
        match self.texts.borrow().get(key) {
            Some(text) => interpolate(text, args),
            None => key.to_owned(),
        }
    }
}

fn string_of(value: &Value) -> Option<String> {
    value.as_str().map(ToOwned::to_owned)
}

/// A number of a spec. JSON has no `NaN` or `Infinity`, so a spec writes them as text. `null`
/// stands for a value that is not a number at all, which the script treats like `NaN`.
fn number_of(value: &Value) -> f64 {
    match value {
        Value::String(text) if text == "Infinity" => f64::INFINITY,
        Value::String(text) if text == "-Infinity" => f64::NEG_INFINITY,
        Value::String(text) if text == "NaN" => f64::NAN,
        Value::Null => f64::NAN,
        other => other.as_f64().expect("a number"),
    }
}

fn config_update(config: &Value) -> ConfigUpdate {
    let mut update = ConfigUpdate::default();
    for (key, value) in config.as_object().expect("a config object") {
        match key.as_str() {
            "enabled" => update.enabled = value.as_bool(),
            "webEnabled" => update.web_enabled = value.as_bool(),
            "soundEnabled" => update.sound_enabled = value.as_bool(),
            "soundVolume" => update.sound_volume = Some(number_of(value)),
            "soundMute" => update.sound_mute = value.as_bool(),
            "autoRequestPermission" => update.auto_request_permission = value.as_bool(),
            "timeout" => update.timeout = Some(number_of(value)),
            "icon" => update.icon = string_of(value),
            "mobileOptimized" => update.mobile_optimized = value.as_bool(),
            "mobileVibrate" => update.mobile_vibrate = value.as_bool(),
            other => panic!("unknown config key {other}"),
        }
    }
    update
}

fn decode_script(script: &Value) -> Vec<Decoded> {
    script
        .as_array()
        .expect("a decode script")
        .iter()
        .map(|answer| match answer.get("fails") {
            Some(message) => Decoded::Fails(string_of(message).expect("a message")),
            None => Decoded::Seconds(answer["seconds"].as_f64().expect("seconds")),
        })
        .collect()
}

fn channels(results: &[ChannelResult]) -> Value {
    Value::Array(
        results
            .iter()
            .map(|entry| {
                let mut line = Map::new();
                line.insert("type".into(), entry.channel.code().into());
                line.insert("success".into(), entry.success.into());
                if let Some(reason) = entry.reason {
                    line.insert("reason".into(), reason.code().into());
                }
                if let Some(hint) = &entry.hint {
                    line.insert("hint".into(), hint.clone().into());
                }
                Value::Object(line)
            })
            .collect(),
    )
}

fn dispatched(result: Option<Dispatched>) -> Value {
    match result {
        None => Value::Null,
        Some(done) => json!({
            "title": done.title,
            "message": done.message,
            "count": json_number(done.count),
            "taskIds": done.task_ids,
        }),
    }
}

fn saved(result: Result<SavedSound, SoundError>) -> Value {
    match result {
        Ok(sound) => json!({
            "success": true,
            "meta": {
                "name": sound.meta.name,
                "mime": sound.meta.mime,
                "size": json_number(sound.meta.size),
            },
        }),
        Err(error) => {
            let mut line = Map::new();
            line.insert("success".into(), false.into());
            line.insert("error".into(), error.code().into());
            match error {
                SoundError::InvalidMime { mime } => {
                    line.insert("mime".into(), mime.into());
                }
                SoundError::TooLarge { size, max_bytes } => {
                    line.insert("size".into(), json_number(size));
                    line.insert("maxBytes".into(), json_number(max_bytes));
                }
                SoundError::DecodeFailed {
                    detail: Some(detail),
                } => {
                    line.insert("detail".into(), detail.into());
                }
                SoundError::DurationTooLong {
                    duration,
                    max_duration,
                } => {
                    line.insert("duration".into(), json_number(duration));
                    line.insert("maxDuration".into(), json_number(max_duration));
                }
                SoundError::ReadFailed
                | SoundError::StorageFailed
                | SoundError::DecodeFailed { detail: None } => {}
            }
            Value::Object(line)
        }
    }
}

/// The doubles that a spec sets, and the spec as it stands.
struct Parts {
    fakes: Fakes,
    local: Rc<MemoryStore>,
    limit: Rc<Cell<Option<usize>>>,
    texts: Rc<RefCell<HashMap<String, String>>>,
    hint: Rc<Cell<bool>>,
    spec: Map<String, Value>,
}

impl Parts {
    /// Apply the keys of `fragment`. At the start the fragment is the whole spec, and the keys
    /// that the page reads once are set too.
    fn apply(&mut self, fragment: &Map<String, Value>, initial: bool) {
        for (key, value) in fragment {
            self.spec.insert(key.clone(), value.clone());
        }
        let has = |name: &str| fragment.contains_key(name);
        let spec = &self.spec;
        let (page, system, audio) = (&self.fakes.page, &self.fakes.system, &self.fakes.audio);

        if initial {
            match spec["notification"].as_str() {
                None => system.api.set(false),
                Some(permission) => system.permission.set(Permission::parse(permission)),
            }
            system.worker_api.set(spec["serviceWorker"] == json!(true));
            *page.title.borrow_mut() = spec["title"].as_str().expect("a title").to_owned();
            if let Some(state) = spec["audio"].as_str() {
                audio.with_context(state);
            }
            if let Some(items) = spec["storage"].as_object() {
                for (key, value) in items {
                    self.local.set(key, value.as_str().expect("text"));
                }
            }
        }

        if has("secure") {
            page.secure.set(spec["secure"].as_bool());
        }
        if has("activation") {
            page.activation.set(match &spec["activation"] {
                Value::Null => None,
                found => Some((
                    found["active"].as_bool().expect("active"),
                    found["been"].as_bool().expect("been"),
                )),
            });
        }
        if has("away") {
            page.away.set(spec["away"] != json!("no"));
        }
        if has("userAgent") {
            *page.user_agent.borrow_mut() = string_of(&spec["userAgent"]).expect("text");
        }
        if has("href") {
            *page.href.borrow_mut() = string_of(&spec["href"]).expect("text");
        }
        if has("prompt") || has("promptMessage") {
            *system.prompt.borrow_mut() = match spec["prompt"].as_str().expect("a prompt") {
                "throws" => Prompt::Throws(string_of(&spec["promptMessage"]).expect("text")),
                "open" => Prompt::Open,
                answer => Prompt::Answer(Permission::parse(answer)),
            };
        }
        if has("swRegisterError") {
            *system.worker.register_error.borrow_mut() = string_of(&spec["swRegisterError"]);
        }
        if has("swShowError") {
            *system.worker.show_error.borrow_mut() = string_of(&spec["swShowError"]);
        }
        if has("swListing") {
            system.worker.listing.set(match spec["swListing"].as_str() {
                Some("dropped") => Listing::Dropped,
                Some("throws") => Listing::Throws,
                Some("missing") => Listing::Missing,
                _ => Listing::Shown,
            });
        }
        if has("openError") {
            *system.open_error.borrow_mut() = string_of(&spec["openError"]);
        }
        if has("vibrate") || has("vibrateMessage") {
            page.vibration.set(match spec["vibrate"].as_str() {
                Some("absent") => Vibration::Absent,
                Some("throws") => Vibration::Throws,
                _ => Vibration::Works,
            });
            *page.vibrate_message.borrow_mut() = string_of(&spec["vibrateMessage"]).expect("text");
        }
        if has("audioCreateError") || has("audio") {
            // A browser without Web Audio has no constructor to throw.
            *audio.create_error.borrow_mut() =
                string_of(&spec["audioCreateError"]).filter(|_| !spec["audio"].is_null());
        }
        if has("fetchError") {
            *audio.fetch.borrow_mut() = match string_of(&spec["fetchError"]) {
                Some(message) => Err(message),
                None => Ok(vec![0; 4]),
            };
        }
        if has("element") || has("elementMessage") {
            let message = string_of(&spec["elementMessage"]).expect("text");
            *audio.element.borrow_mut() = match spec["element"].as_str() {
                Some("throws") => Element::Throws(message),
                Some("rejects") => Element::Rejects(message),
                _ => Element::Plays,
            };
        }
        let context = audio.context.borrow().clone();
        if let Some(context) = context {
            if has("sampleRate") {
                context.sample_rate.set(number_of(&spec["sampleRate"]));
            }
            if has("resume") || has("resumeMessage") {
                let message = string_of(&spec["resumeMessage"]).expect("text");
                *context.resume.borrow_mut() = match spec["resume"].as_str() {
                    Some("stays") => Resume::Stays,
                    Some("throws") => Resume::Throws(message),
                    Some("hangs") => Resume::Hangs,
                    _ => Resume::Runs,
                };
            }
            if has("decode") {
                *context.decode.borrow_mut() = decode_script(&spec["decode"]).into();
            }
            if has("bufferError") {
                *context.create_error.borrow_mut() = string_of(&spec["bufferError"]);
            }
            if has("startError") {
                *context.start_error.borrow_mut() = string_of(&spec["startError"]);
            }
        }
        if has("storageFull") {
            self.local.set_full(spec["storageFull"] == json!(true));
        }
        if has("storageLimit") {
            self.limit
                .set(spec["storageLimit"].as_u64().map(|limit| limit as usize));
        }
        if has("texts") {
            *self.texts.borrow_mut() = spec["texts"]
                .as_object()
                .expect("texts")
                .iter()
                .map(|(key, text)| (key.clone(), string_of(text).expect("text")))
                .collect();
        }
        if has("hint") {
            self.hint.set(spec["hint"] == json!(true));
        }
    }
}

struct Player {
    parts: Parts,
    handles: Handles,
    manager: Notifications,
    trace: Trace,
    /// Milliseconds since the scenario began.
    now: u32,
    lines: Vec<Value>,
    stamped: usize,
    /// The page has made its audio context, which the fake host hands out from the start.
    context_made: bool,
    _owner: Owner,
}

impl Player {
    fn new(defaults: &Map<String, Value>, overrides: &Map<String, Value>) -> Self {
        let mut spec = defaults.clone();
        for (key, value) in overrides {
            spec.insert(key.clone(), value.clone());
        }
        let trace = Trace::default();
        let local = Rc::new(if spec["storageBlocked"] == json!(true) {
            MemoryStore::blocked()
        } else {
            MemoryStore::new()
        });
        let mut parts = Parts {
            fakes: Fakes::with_trace(trace.clone()),
            local: Rc::clone(&local),
            limit: Rc::default(),
            texts: Rc::default(),
            hint: Rc::new(Cell::new(true)),
            spec: Map::new(),
        };
        parts.apply(&spec, true);

        let (mut env, handles) = Env::doubles();
        env.local = Rc::new(TraceStore {
            inner: local,
            trace: trace.clone(),
            limit: Rc::clone(&parts.limit),
        });
        let mut seams = Seams::doubles();
        seams.status = Rc::new(TraceStatus(trace.clone()));
        seams.translate = Rc::new(TableTranslate {
            texts: Rc::clone(&parts.texts),
        });
        seams.new_task_hint = Rc::new(TraceHint {
            trace: trace.clone(),
            present: Rc::clone(&parts.hint),
        });
        let owner = Owner::new();
        let ctx = owner.with(|| AppCtx::new(env, seams));
        let manager = Notifications::new(ctx, parts.fakes.hosts());
        ctx.update_seams(|seams| seams.notifier = Rc::new(manager.clone()));
        Self {
            parts,
            handles,
            manager,
            trace,
            now: 0,
            lines: Vec::new(),
            stamped: 0,
            context_made: false,
            _owner: owner,
        }
    }

    /// Give the lines that came since the last stamp the current time.
    fn stamp(&mut self) {
        for mut line in self.trace.since(self.stamped) {
            if line["e"] == json!("audio") && line["op"] == json!("create") {
                self.context_made = true;
            }
            if let Some(fields) = line.as_object_mut() {
                fields.insert("t".into(), self.now.into());
            }
            self.lines.push(line);
        }
        self.stamped = self.trace.len();
    }

    /// Run the tasks until they have nothing left to do. A pass of the spawner that finishes no
    /// task may still have moved one on, so one call is not enough.
    fn settle(&self) {
        let mut quiet = 0;
        while quiet < QUIET_PASSES {
            let before = (self.trace.len(), self.handles.spawner.pending());
            self.handles.settle();
            let after = (self.trace.len(), self.handles.spawner.pending());
            quiet = if before == after { quiet + 1 } else { 0 };
        }
    }

    /// A line that says what a call answered, once it has.
    fn answer(&self, op: &'static str, answer: LocalFuture<Value>) {
        let trace = self.trace.clone();
        self.handles.spawner.spawn(Box::pin(async move {
            let value = answer.await;
            trace.push(json!({"e": "result", "op": op, "value": value}));
        }));
    }

    fn ids(step: &Value) -> Vec<String> {
        step["ids"]
            .as_array()
            .map(|ids| ids.iter().filter_map(string_of).collect())
            .unwrap_or_default()
    }

    fn play(&mut self, step: &Value) {
        let op = step["op"].as_str().expect("an op");
        let text = |key: &str| string_of(&step[key]).unwrap_or_default();
        let manager = self.manager.clone();
        let fakes = &self.parts.fakes;
        match op {
            "init" => drop(manager.init()),
            "config" => manager.update_config(&config_update(&step["config"])),
            "fire" => fakes.page.fire(&text("type")),
            "permission" => fakes
                .system
                .permission
                .set(Permission::parse(&text("value"))),
            "audio_state" => {
                // The browser changes the state of a context that the page has made, with the
                // `statechange` event unless the step says it leaves the event out.
                let context = fakes.audio.context.borrow().clone();
                if let (true, Some(context)) = (self.context_made, context) {
                    if step["silent"] == json!(true) {
                        *context.state.borrow_mut() = text("value");
                    } else {
                        context.set_state(&text("value"));
                    }
                }
            }
            "send" => {
                let options = &step["options"];
                let options = NoticeOptions {
                    tag: string_of(&options["tag"]),
                    require_interaction: options["requireInteraction"] == json!(true),
                    sound: string_of(&options["sound"]),
                };
                let sent = manager.send(&text("title"), &text("message"), &options);
                self.answer("send", Box::pin(async move { channels(&sent.await) }));
            }
            "play" => {
                let name = string_of(&step["name"]);
                let played = manager.play_sound(name.as_deref());
                self.answer("play", Box::pin(async move { json!(played.await) }));
            }
            "new_tasks" => {
                let done = manager.notify_new_tasks(
                    number_of(&step["count"]),
                    &Self::ids(step),
                    &text("summary"),
                );
                self.answer("new_tasks", Box::pin(async move { dispatched(done.await) }));
            }
            "dispatch_new_tasks" => manager.dispatch(&NotifyEvent::NewTasks {
                count: number_of(&step["count"]),
                task_ids: Self::ids(step).into_iter().map(TaskId::new).collect(),
                summary: text("summary"),
            }),
            "dispatch_message" => manager.dispatch(&NotifyEvent::Message {
                title: text("title"),
                message: text("message"),
            }),
            "test" => manager.run_test(),
            "request_permission" => {
                let granted = manager.request_permission();
                self.answer(
                    "request_permission",
                    Box::pin(async move { json!(granted.await) }),
                );
            }
            "save_sound" => {
                let file = &step["file"];
                let file = FakeFile {
                    name: string_of(&file["name"]).unwrap_or_default(),
                    mime: string_of(&file["type"]).unwrap_or_default(),
                    size: number_of(&file["size"]),
                    data_uri: match string_of(&file["readError"]) {
                        Some(message) => Err(message),
                        None => Ok(string_of(&file["dataUri"]).unwrap_or_default()),
                    },
                };
                let result = manager.save_custom_sound(Rc::new(file));
                self.answer("save_sound", Box::pin(async move { saved(result.await) }));
            }
            "clear_sound" => manager.clear_custom_sound(),
            "meta" => {
                let meta = manager.custom_sound_meta().map_or(Value::Null, |meta| {
                    json!({
                        "name": meta.name,
                        "mime": meta.mime,
                        "size": json_number(meta.size),
                    })
                });
                self.trace
                    .push(json!({"e": "result", "op": "meta", "value": meta}));
            }
            "status" => {
                let status = manager.status();
                self.trace.push(json!({
                    "e": "result",
                    "op": "status",
                    "value": {
                        "supported": status.supported,
                        "permission": status.permission.as_str(),
                        "serviceWorkerRegistered": status.service_worker_registered,
                        "audioContext": status.audio_state.unwrap_or_else(|| "unavailable".to_owned()),
                    },
                }));
            }
            "click_notification" => fakes.system.click_notification(),
            "click_close" => fakes.view.click_close(),
            "answer_prompt" => fakes
                .system
                .answer_prompt(Permission::parse(&text("value"))),
            "title" => *fakes.page.title.borrow_mut() = text("value"),
            "world" => {
                let fragment = step["set"].as_object().expect("a spec fragment").clone();
                self.parts.apply(&fragment, false);
            }
            other => panic!("unknown step {other}"),
        }
    }

    /// Run one step and return the lines that it left.
    fn step(&mut self, step: &Value) -> Vec<Value> {
        let from = self.lines.len();
        if step["op"] == json!("advance") {
            for _ in 0..step["ms"].as_u64().expect("milliseconds") {
                self.handles.advance(1);
                self.settle();
                self.now += 1;
                self.stamp();
            }
        } else {
            self.play(step);
            self.settle();
            self.stamp();
        }
        self.lines[from..].to_vec()
    }
}

const LOG_KEY: &str = "ai-intervention-fallback-events";

/// How many passes of the spawner in a row may change nothing before `settle` stops. A double
/// answers on its second poll, so a pass can move a task on without a line or a finished task.
/// The manager never awaits more than this many doubles in a row without a line in between.
const QUIET_PASSES: usize = 4;

fn is_log_write(line: &Value) -> bool {
    line["e"] == json!("storage") && line["op"] == json!("set") && line["key"] == json!(LOG_KEY)
}

/// Read each write of the log of fallback events as a set: its events sorted. Two flows that
/// record at once do so in an order that depends on how they interleave, and the log keeps that
/// order.
fn log_as_set(lines: &mut [Value]) {
    for line in lines.iter_mut().filter(|line| is_log_write(line)) {
        let Some(text) = line["value"].as_str() else {
            continue;
        };
        if let Ok(Value::Array(mut events)) = serde_json::from_str::<Value>(text) {
            events.sort_by_cached_key(Value::to_string);
            line["value"] = json!(Value::Array(events).to_string());
        }
    }
}

/// The lines of a step that starts two flows at once, in an order that does not depend on how
/// the two interleave. A JavaScript `await` takes more turns of the microtask queue than a Rust
/// `await` does, so inside one millisecond the flows take their turns in another order. The lines
/// are sorted by time and text, and each write of the log is read as the last write of the step,
/// because which event came first depends on the order.
fn unordered(mut lines: Vec<Value>) -> Vec<Value> {
    log_as_set(&mut lines);
    let last = lines
        .iter()
        .rev()
        .find(|line| is_log_write(line))
        .map(|line| line["value"].clone());
    if let Some(last) = last {
        for line in lines.iter_mut().filter(|line| is_log_write(line)) {
            line["value"] = last.clone();
        }
    }
    lines.sort_by_cached_key(|line| (line["t"].as_u64(), line.to_string()));
    lines
}

fn play(scenario: &Value, defaults: &Map<String, Value>) -> Vec<Vec<Value>> {
    let overrides = scenario["spec"].as_object().cloned().unwrap_or_default();
    let mut player = Player::new(defaults, &overrides);
    scenario["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .map(|step| player.step(step))
        .collect()
}

#[test]
fn every_line_after_every_step_matches_the_script() {
    replay_scenarios("ui_notify", 100);
}

/// The exact inputs of the Python page tests of notifications and sound, recorded by
/// `tools/golden/js/ui_gap_page_b.mjs` on the same fake browser. `crates/aiia-ui/tests/` holds no
/// other replay of it, so the names of the Python files are in that recorder.
#[test]
fn the_inputs_of_the_python_page_tests_match_the_script() {
    replay_scenarios("ui_gap_page_b", 100);
}

fn replay_scenarios(stem: &str, at_least: usize) {
    let mut vectors = load(stem).unwrap();
    let defaults = vectors["defaults"].as_object().unwrap().clone();
    let rewrite = std::env::var_os("AIIA_NOTIFY_REWRITE").is_some();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= at_least, "the recording is not a stub");
    let mut replay = Replay::new();
    let mut rewritten: Vec<Value> = Vec::new();
    for scenario in scenarios {
        let name = scenario["name"].as_str().unwrap();
        let steps = scenario["steps"].as_array().unwrap();
        let want = scenario["lines"].as_array().unwrap();
        let got = play(scenario, &defaults);
        if rewrite {
            let mut next = scenario.clone();
            next["lines"] = Value::Array(got.iter().cloned().map(Value::Array).collect());
            rewritten.push(next);
            continue;
        }
        assert_eq!(got.len(), want.len(), "{name}");
        // After a step with two flows the log has its events in an order of its own, which the
        // later steps then write again: the whole scenario reads the log as a set.
        let mixed = steps.iter().any(|step| step["unordered"] == json!(true));
        for (n, (mut got, want)) in got.into_iter().zip(want).enumerate() {
            let mut want = want.as_array().unwrap().clone();
            if steps[n]["unordered"] == json!(true) {
                got = unordered(got);
                want = unordered(want);
            } else if mixed {
                log_as_set(&mut got);
                log_as_set(&mut want);
            }
            // Name the first line that differs, because a step can leave many.
            let first = got
                .iter()
                .zip(&want)
                .position(|(got, want)| got != want)
                .or_else(|| (got.len() != want.len()).then_some(got.len().min(want.len())));
            if let (Some(first), Ok(show)) = (first, std::env::var("AIIA_NOTIFY_SHOW")) {
                if show == "list" {
                    eprintln!(
                        "{name} step {n} {} first difference at {first}",
                        steps[n]["op"]
                    );
                } else if show == name {
                    eprintln!(
                        "{name} step {n}: {}\n  spec: {}",
                        steps[n], scenario["spec"]
                    );
                    for (rust, script) in got.iter().zip(&want) {
                        let same = rust == script;
                        eprintln!("  {} {rust}", if same { "=" } else { "R" });
                        if !same {
                            eprintln!("  S {script}");
                        }
                    }
                    eprintln!("  rust has {} lines, the script {}", got.len(), want.len());
                    for extra in want.iter().skip(got.len()) {
                        eprintln!("  S+ {extra}");
                    }
                    for extra in got.iter().skip(want.len()) {
                        eprintln!("  R+ {extra}");
                    }
                }
            }
            let input = json!({
                "scenario": name,
                "step": n,
                "op": &steps[n],
                "first_difference": first,
                "rust_line": first.and_then(|i| got.get(i)),
                "script_line": first.and_then(|i| want.get(i)),
            });
            replay.check("notify", &input, &Value::Array(got), &Value::Array(want));
        }
    }
    if rewrite {
        vectors["scenarios"] = Value::Array(rewritten);
        write_notify_vectors(stem, &vectors);
        return;
    }
    replay.finish(&format!("{stem} scenarios"));
}

fn write_notify_vectors(stem: &str, vectors: &Value) {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let path = root.join(format!("contract/vectors/{stem}.json.gz"));
    let raw = serde_json::to_vec(vectors).expect("serialize notify vectors");
    let status = std::process::Command::new("python3")
        .args([
            "-c",
            "import gzip,sys; f=gzip.GzipFile(sys.argv[1], 'wb', mtime=0); f.write(sys.stdin.buffer.read()); f.close()",
            path.to_str().unwrap(),
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.as_mut().unwrap().write_all(&raw)?;
            child.wait()
        })
        .expect("gzip notify vectors through python3");
    assert!(
        status.success(),
        "python3 gzip failed for {}",
        path.display()
    );
    eprintln!("rewrote {}", path.display());
}

/// Kinds of lines that the recording must reach: the code that makes them is then compared.
const KINDS: &[&str] = &[
    "listen add",
    "listen remove",
    "sw register",
    "sw ready",
    "sw show",
    "sw query",
    "notification new",
    "notification close",
    "permission request",
    "audio create",
    "audio on_state_change",
    "audio resume",
    "audio decode",
    "audio create_buffer",
    "audio start",
    "audio element",
    "audio play",
    "fetch",
    "inpage create",
    "inpage style",
    "inpage remove",
    "console warn",
    "console error",
    "title",
    "focus",
    "vibrate",
    "window_event",
    "status",
    "hint",
    "storage set",
    "storage remove",
    "result",
];

/// The start of each message that the manager writes to the console.
const MESSAGES: &[&str] = &[
    "Notification service worker registration failed:",
    "Audio file load failed default:",
    "Audio system initialization failed:",
    "Custom sound decode failed:",
    "Custom sound localStorage entry not valid JSON; clearing",
    "Audio context not initialized; trying fallback",
    "Resume audio context failed:",
    "Audio file not found: ",
    "Play sound failed:",
    "Synth notification sound failed:",
    "Vibration alert failed:",
    "Service worker notification was silently dropped",
    "Failed to show notification via service worker; falling back to page Notification:",
    "Page Notification creation failed:",
    "Request notification permission failed:",
    "Cannot record fallback event:",
    "localStorage event records are large: ",
    "localStorage pruning failed:",
    "Cannot clear localStorage:",
];

#[test]
fn the_recording_reaches_every_kind_of_line() {
    // A recording that never reaches a rule would pass any code that skips the rule.
    let vectors = load("ui_notify").unwrap();
    let mut kinds = BTreeSet::new();
    let mut messages = BTreeSet::new();
    for scenario in vectors["scenarios"].as_array().unwrap() {
        for step in scenario["lines"].as_array().unwrap() {
            for line in step.as_array().unwrap() {
                let mut kind = line["e"].as_str().unwrap().to_owned();
                for key in ["op", "level"] {
                    if let Some(word) = line[key].as_str() {
                        kind.push(' ');
                        kind.push_str(word);
                    }
                }
                kinds.insert(kind);
                if let Some(message) = line["msg"].as_str() {
                    messages.insert(message.to_owned());
                }
            }
        }
    }
    for kind in KINDS {
        let found = kinds
            .iter()
            .any(|seen| seen == kind || seen.starts_with(&format!("{kind} ")));
        assert!(found, "no scenario reaches the line: {kind}");
    }
    for start in MESSAGES {
        let found = messages.iter().any(|seen| seen.starts_with(start));
        assert!(found, "no scenario reaches the message: {start}");
    }
}
