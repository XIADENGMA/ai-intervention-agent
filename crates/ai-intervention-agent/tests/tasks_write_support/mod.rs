//! Plays the recorded scripts of the write routes on the router, in process.
//!
//! `tools/golden/vectors/_tasks_write_play.py` plays a script on `WebFeedbackUI` and records,
//! after each request, the status, the headers that matter, the body, the tasks that changed, the
//! active task and the single-task page. This module plays the same script on the router of the
//! crate, with a queue that it fills through the queue API, and builds the same record. A body is
//! compared as text, so the key order of a body counts.
//!
//! The recorder turns the rate limiter off. The router has no such switch, so a scenario without
//! `limiter` gets a new app for each request, and the page moves from one app to the next. The
//! queue and the clock live on outside the app.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{NewTask, Task, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::single_task::SingleTaskState;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::vectors::{self, Replay};
use aiia_types::PromptImage;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const PORT: u16 = 8081;
const KEPT_HEADERS: [&str; 3] = ["content-type", "allow", "retry-after"];
const LIMIT_HEADERS: [&str; 3] = [
    "x-ratelimit-limit",
    "x-ratelimit-remaining",
    "x-ratelimit-reset",
];
const CLIP_ABOVE: usize = 4000;
const SHRINK_ABOVE: usize = 4000;
const EDGE_CHARS: usize = 200;

/// Replays every scenario of the vector file `name` and compares each request with Python.
pub async fn replay(name: &str) {
    let data = vectors::load(name).expect("load vectors");
    let mut replay = Replay::new();
    let stored_name = Regex::new(r"[0-9a-f]{32}(\.[a-z0-9]+)").expect("pattern");
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        let label = scenario["name"].as_str().expect("scenario name");
        let input = &scenario["input"];
        let mut rig = Rig::new(input);
        let mut want = scenario["output"].as_array().expect("output").iter();
        for step in input["steps"].as_array().expect("steps") {
            if step["op"] != "request" {
                rig.apply(step);
                continue;
            }
            let want = want.next().expect("an answer for each request");
            let (got, sent) = rig.request(step, &stored_name).await;
            let note = difference(&got, want);
            replay.check(
                &format!("{label}: {} ({note})", step["id"].as_str().expect("id")),
                &sent,
                &got,
                want,
            );
        }
        assert!(want.next().is_none(), "{label}: answers left over");
    }
    replay.finish(name);
}

/// The queue, the clock and the page of a scenario, and the app that serves them.
struct Rig {
    clock: Arc<ManualClock>,
    queue: Arc<TaskQueue>,
    config: Arc<ConfigHandle>,
    limiter: bool,
    page: SingleTaskState,
    state: AppState,
    app: Router,
    shown: BTreeMap<String, Value>,
}

impl Rig {
    fn new(scenario: &Value) -> Self {
        let clock = Arc::new(ManualClock::new(
            scenario["start"].as_f64().expect("start time"),
        ));
        let max_tasks = usize::try_from(scenario["max_tasks"].as_u64().expect("max_tasks"))
            .expect("max_tasks fits");
        let queue = Arc::new(TaskQueue::new(max_tasks, None, clock.clone()));
        let mut config = Config::default();
        if let Some(seconds) = scenario["frontend_countdown"].as_i64() {
            config.feedback.frontend_countdown = seconds;
        }
        let config = Arc::new(ConfigHandle::new(config));
        let page = page_of(&scenario["page"]);
        let state = state_on(&clock, &queue, &config, &page);
        let app = web::app(state.clone());
        Self {
            clock,
            queue,
            config,
            limiter: scenario["limiter"].as_bool().unwrap_or(false),
            page,
            state,
            app,
            shown: BTreeMap::new(),
        }
    }

    fn apply(&self, op: &Value) {
        let id = || op["task_id"].as_str().expect("task_id").to_owned();
        match op["op"].as_str().expect("op") {
            "add" => assert!(
                self.queue.add_task(new_task(op)).is_ok(),
                "the queue refused {op}"
            ),
            "activate" => assert!(self.queue.set_active_task(&id()).is_ok(), "{op}"),
            "complete" => {
                let result = op["result"].as_object().expect("result").clone();
                assert!(self.queue.complete_task(&id(), result).is_ok(), "{op}");
            }
            "remove" => assert!(self.queue.remove_task(&id()).is_ok(), "{op}"),
            "cleanup" => {
                self.queue
                    .cleanup_completed_tasks(op["age"].as_i64().expect("age"));
            }
            "advance" => self.clock.advance(op["seconds"].as_f64().expect("seconds")),
            other => panic!("unknown op {other}"),
        }
    }

    /// The answer in the recorded form, and what was sent, for a failure message.
    async fn request(&mut self, step: &Value, stored_name: &Regex) -> (Value, Value) {
        if !self.limiter {
            self.state = state_on(&self.clock, &self.queue, &self.config, &self.page);
            self.app = web::app(self.state.clone());
        }
        let body = render_body(&step["body"]);
        let method = step["method"].as_str().unwrap_or("GET");
        let target = encode_target(step["path"].as_str().expect("path"));
        let mut builder = Request::builder()
            .method(method)
            .uri(target)
            .header("host", format!("127.0.0.1:{PORT}"));
        if let Some(headers) = step["headers"].as_object() {
            for (name, value) in headers {
                builder = builder.header(name, value.as_str().expect("header value"));
            }
        }
        let length = step["length"]
            .as_u64()
            .or_else(|| (!body.is_empty()).then_some(body.len() as u64));
        if let Some(length) = length {
            builder = builder.header("content-length", length.to_string());
        }
        let preview = String::from_utf8_lossy(&body[..body.len().min(160)]).into_owned();
        let sent = json!({
            "method": step["method"],
            "path": step["path"],
            "headers": step["headers"],
            "body": preview,
        });
        let mut request = builder.body(Body::from(body)).expect("request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 24).await.expect("body");

        let mut names = KEPT_HEADERS.to_vec();
        if self.limiter {
            names.extend(LIMIT_HEADERS);
        }
        let mut headers = Map::new();
        for name in names {
            if let Some(value) = parts.headers.get(name) {
                let text = value.to_str().expect("header text");
                headers.insert(name.to_owned(), json!(header_value(name, text)));
            }
        }
        let body = match String::from_utf8(bytes.to_vec()) {
            Ok(text) => json!(text),
            Err(error) => json!({"b64": STANDARD.encode(error.into_bytes())}),
        };
        self.page = self.state.single_task.snapshot();

        let mut answer = Map::new();
        answer.insert("id".to_owned(), step["id"].clone());
        answer.insert("status".to_owned(), json!(parts.status.as_u16()));
        answer.insert("headers".to_owned(), Value::Object(headers));
        answer.insert("body".to_owned(), body);
        for (key, value) in self.show(step) {
            answer.insert(key, value);
        }
        answer.insert(
            "active".to_owned(),
            json!(
                self.queue
                    .get_active_task()
                    .map(|task| task.task_id.clone())
            ),
        );
        answer.insert("page".to_owned(), render_page(&self.page));
        (shrink(scrub(Value::Object(answer), stored_name)), sent)
    }

    /// `Shown.of`: the tasks that a `watch` step names, or the tasks that changed since the last
    /// request and the ids that are gone.
    fn show(&mut self, step: &Value) -> Vec<(String, Value)> {
        if let Some(watched) = step["watch"].as_array() {
            let tasks: Vec<Value> = watched
                .iter()
                .map(|id| {
                    self.queue
                        .get_task(id.as_str().expect("watched id"))
                        .map_or(Value::Null, |task| self.render_task(&task))
                })
                .collect();
            return vec![("tasks".to_owned(), Value::Array(tasks))];
        }
        let (tasks, _) = self.queue.get_all_tasks_with_stats();
        let now: BTreeMap<String, Value> = tasks
            .iter()
            .map(|task| (task.task_id.clone(), self.render_task(task)))
            .collect();
        let changed: Vec<Value> = now
            .iter()
            .filter(|(id, task)| self.shown.get(*id) != Some(*task))
            .map(|(id, task)| json!([id, task]))
            .collect();
        let removed: Vec<&String> = self
            .shown
            .keys()
            .filter(|id| !now.contains_key(*id))
            .collect();
        let removed = json!(removed);
        self.shown = now;
        vec![
            ("changed".to_owned(), Value::Array(changed)),
            ("removed".to_owned(), removed),
        ]
    }

    fn render_task(&self, task: &Task) -> Value {
        let now = self.clock.monotonic_seconds();
        let deadline = task.get_deadline_monotonic();
        json!({
            "task_id": task.task_id,
            "status": task.status,
            "prompt": clip(&task.prompt),
            "created_at": task.created_at.isoformat(),
            "created_at_monotonic": task.created_at_monotonic,
            "auto_resubmit_timeout": task.auto_resubmit_timeout,
            "explicit": task.auto_resubmit_timeout_explicit,
            "remaining_time": task.get_remaining_time(now),
            "expired": task.is_expired(now),
            "deadline_monotonic": deadline.is_finite().then_some(deadline),
            "extends_used": task.extends_used,
            "typing_extends_used": task.typing_extends_used,
            "predefined_options": task.predefined_options,
            "predefined_options_defaults": task.predefined_options_defaults,
            "feedback_placeholder": task.feedback_placeholder,
            "header_label": task.header_label,
            "loop_id": task.loop_id,
            "loop_objective": task.loop_objective,
            "loop_phase": task.loop_phase,
            "success_criteria": task.success_criteria,
            "iteration_label": task.iteration_label,
            "completed_at": task.completed_at.map(|moment| moment.isoformat()),
            "result": task.result,
            "images": task
                .prompt_images
                .iter()
                .map(|image| image.as_ref().map(|image| json!([image.mime_type, image.data.len()])))
                .collect::<Vec<_>>(),
        })
    }
}

/// An app on the queue and the clock of the scenario, with the page as it stands.
fn state_on(
    clock: &Arc<ManualClock>,
    queue: &Arc<TaskQueue>,
    config: &Arc<ConfigHandle>,
    page: &SingleTaskState,
) -> AppState {
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        PORT,
        Arc::clone(config),
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards::default()),
        Arc::clone(queue),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock.clone(),
            None,
        )),
    );
    *state.single_task.lock() = page.clone();
    state
}

/// `set_page`: the fields of `WebFeedbackUI.__init__` from the arguments it would get.
fn page_of(spec: &Value) -> SingleTaskState {
    let options: Vec<String> = spec["options"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().expect("option").to_owned())
                .collect()
        })
        .unwrap_or_default();
    let mut page = SingleTaskState::new(
        spec["prompt"].as_str().unwrap_or(""),
        &options,
        spec["task_id"].as_str(),
        spec["timeout"]
            .as_i64()
            .unwrap_or(AUTO_RESUBMIT_TIMEOUT_DEFAULT),
    );
    page.feedback_result = spec["feedback"].as_object().cloned();
    page
}

fn render_page(page: &SingleTaskState) -> Value {
    json!({
        "prompt": page.prompt,
        "options": page.options,
        "defaults": page.options_defaults,
        "task_id": page.task_id,
        "timeout": page.auto_resubmit_timeout,
        "explicit": page.timeout_explicit,
        "has_content": page.has_content,
        "initial_empty": page.initial_empty,
        "feedback": page.feedback_result,
    })
}

/// The bytes of a body from its chunks: text, `{"b64": ...}` or `{"repeat": [unit, count]}`.
fn render_body(chunks: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in chunks.as_array().into_iter().flatten() {
        if let Some(text) = chunk.as_str() {
            out.extend_from_slice(text.as_bytes());
        } else if let Some(data) = chunk["b64"].as_str() {
            out.extend(STANDARD.decode(data).expect("base64"));
        } else {
            let unit = chunk["repeat"][0].as_str().expect("unit").as_bytes();
            let count = chunk["repeat"][1].as_u64().expect("count");
            for _ in 0..count {
                out.extend_from_slice(unit);
            }
        }
    }
    out
}

/// A client writes a space or a non-ASCII character in a target as a percent escape. The test
/// client of Flask takes the raw text, and the server reads the same characters from either.
fn encode_target(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~:/?[]@!$&'()*+,;=%".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Flask lists the allowed methods in an order that changes from one process to the next, so the
/// recorder sorts them.
fn header_value(name: &str, value: &str) -> String {
    if name == "allow" {
        let mut parts: Vec<&str> = value.split(',').map(str::trim).collect();
        parts.sort_unstable();
        return parts.join(", ");
    }
    value.to_owned()
}

/// `scrub`: the stored name of an uploaded file is a random identifier and its extension.
fn scrub(value: Value, stored_name: &Regex) -> Value {
    match value {
        Value::String(text) => Value::String(stored_name.replace_all(&text, "<id>$1").into_owned()),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| scrub(item, stored_name))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, item)| (key, scrub(item, stored_name)))
                .collect(),
        ),
        other => other,
    }
}

/// `shrink`: a text over `SHRINK_ABOVE` characters as its length, its first and last 200
/// characters and the first 16 hex digits of its SHA-256.
fn shrink(value: Value) -> Value {
    match value {
        Value::String(text) => {
            let length = text.chars().count();
            if length <= SHRINK_ABOVE {
                return Value::String(text);
            }
            let head: String = text.chars().take(EDGE_CHARS).collect();
            let tail: String = text.chars().skip(length - EDGE_CHARS).collect();
            json!({"len": length, "head": head, "tail": tail, "sha": hex16(&text)})
        }
        Value::Array(items) => Value::Array(items.into_iter().map(shrink).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, item)| (key, shrink(item)))
                .collect(),
        ),
        other => other,
    }
}

fn hex16(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Long text as its length and both ends, as the queue recorder writes it.
fn clip(text: &str) -> Value {
    let length = text.chars().count();
    if length <= CLIP_ABOVE {
        return json!(text);
    }
    let head: String = text.chars().take(EDGE_CHARS).collect();
    let tail: String = text.chars().skip(length - EDGE_CHARS).collect();
    json!({"len": length, "head": head, "tail": tail})
}

fn new_task(op: &Value) -> NewTask {
    let prompt = match &op["prompt"] {
        Value::Object(spec) => {
            let repeat = spec["repeat"].as_array().expect("repeat");
            let unit = repeat[0].as_str().expect("unit");
            let count = usize::try_from(repeat[1].as_u64().expect("count")).expect("count fits");
            unit.repeat(count)
        }
        other => other.as_str().unwrap_or_default().to_owned(),
    };
    let mut task = NewTask::new(op["task_id"].as_str().expect("task_id"), prompt);
    task.predefined_options = op["options"].as_array().map(|items| {
        items
            .iter()
            .map(|item| item.as_str().expect("option").to_owned())
            .collect()
    });
    task.predefined_options_defaults = op["defaults"].as_array().map(|items| {
        items
            .iter()
            .map(|item| item.as_bool().expect("default"))
            .collect()
    });
    task.auto_resubmit_timeout = op["timeout"]
        .as_i64()
        .unwrap_or(AUTO_RESUBMIT_TIMEOUT_DEFAULT);
    task.auto_resubmit_timeout_explicit = op["explicit"].as_bool().unwrap_or(false);
    let text = |key: &str| op[key].as_str().map(str::to_owned);
    task.feedback_placeholder = text("placeholder");
    task.header_label = text("header");
    task.loop_id = text("loop_id");
    task.loop_objective = text("objective");
    task.loop_phase = text("phase");
    task.success_criteria = text("criteria");
    task.iteration_label = text("iteration");
    task.prompt_images = op["images"]
        .as_array()
        .map(|images| {
            images
                .iter()
                .map(|image| {
                    image.as_object().map(|spec| PromptImage {
                        mime_type: spec["mime"].as_str().expect("mime").to_owned(),
                        data: vec![
                            0;
                            usize::try_from(spec["size"].as_u64().expect("size"))
                                .expect("size fits")
                        ],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    task
}

/// Where two answers part, for a failure message, or nothing when they are the same text. A body
/// of 100 KB would hide the place otherwise.
fn difference(got: &Value, want: &Value) -> String {
    let (got_text, want_text) = (got.to_string(), want.to_string());
    if got_text == want_text {
        return String::new();
    }
    let at = got_text
        .chars()
        .zip(want_text.chars())
        .take_while(|(left, right)| left == right)
        .count();
    let window = |text: &str| {
        text.chars()
            .skip(at.saturating_sub(40))
            .take(110)
            .collect::<String>()
    };
    format!(
        "differs at char {at}: rust {:?} python {:?}",
        window(&got_text),
        window(&want_text)
    )
}
