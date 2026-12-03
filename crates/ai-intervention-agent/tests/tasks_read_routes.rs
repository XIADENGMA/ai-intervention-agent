//! The task read routes against the Flask app, in process.
//!
//! `tools/golden/vectors/tasks_read_routes.py` plays scripts on `WebFeedbackUI` and records the
//! status, the headers and the body of every request. This test plays the same scripts on the
//! router of the crate, with a queue that it fills through the queue API, and compares the same
//! three things. A body is compared as text, so the key order of a body counts.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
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
use serde_json::{Value, json};
use tower::ServiceExt;

const PORT: u16 = 8081;
const KEPT_HEADERS: [&str; 4] = [
    "content-type",
    "content-disposition",
    "cache-control",
    "allow",
];
const LIMIT_HEADERS: [&str; 2] = ["x-ratelimit-limit", "x-ratelimit-remaining"];

/// The queue and the clock of a scenario, and the app that serves them.
///
/// The recorder turns the rate limiter off. The router has no such switch, so a scenario without
/// `limiter` gets a new app for each request. The app holds the counters, and the queue and the
/// clock live on outside it.
struct Rig {
    clock: Arc<ManualClock>,
    queue: Arc<TaskQueue>,
    limiter: bool,
    app: Router,
}

impl Rig {
    fn new(scenario: &Value) -> Self {
        let clock = Arc::new(ManualClock::new(
            scenario["start"].as_f64().expect("start time"),
        ));
        let max_tasks = scenario["max_tasks"].as_u64().expect("max_tasks") as usize;
        let queue = Arc::new(TaskQueue::new(max_tasks, None, clock.clone()));
        let app = app_on(&clock, &queue);
        Self {
            clock,
            queue,
            limiter: scenario["limiter"].as_bool().unwrap_or(false),
            app,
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
            "advance" => self.clock.advance(op["seconds"].as_f64().expect("seconds")),
            other => panic!("unknown op {other}"),
        }
    }

    async fn request(&mut self, step: &Value) -> Value {
        if !self.limiter {
            self.app = app_on(&self.clock, &self.queue);
        }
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
        let mut request = builder.body(Body::empty()).expect("request");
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
        let mut headers = serde_json::Map::new();
        for name in names {
            if let Some(value) = parts.headers.get(name) {
                headers.insert(name.to_owned(), json!(value.to_str().expect("header text")));
            }
        }
        let body = match String::from_utf8(bytes.to_vec()) {
            Ok(text) => json!(text),
            Err(error) => json!({"b64": STANDARD.encode(error.into_bytes())}),
        };
        json!({
            "id": step["id"],
            "status": parts.status.as_u16(),
            "headers": headers,
            "body": body,
        })
    }
}

fn app_on(clock: &Arc<ManualClock>, queue: &Arc<TaskQueue>) -> Router {
    web::app(AppState::with_parts(
        "127.0.0.1".to_owned(),
        PORT,
        Arc::new(ConfigHandle::new(Config::default())),
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards::default()),
        Arc::clone(queue),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock.clone(),
            None,
        )),
    ))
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

fn new_task(op: &Value) -> NewTask {
    let mut task = NewTask::new(
        op["task_id"].as_str().expect("task_id"),
        op["prompt"].as_str().unwrap_or_default(),
    );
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
                        data: vec![0; spec["size"].as_u64().expect("size") as usize],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    task
}

/// Where two answers part, for a failure message. A body of 100 KB would hide it otherwise.
fn difference(got: &Value, want: &Value) -> String {
    for key in ["status", "headers"] {
        if got[key] != want[key] {
            return format!("{key}: rust {} python {}", got[key], want[key]);
        }
    }
    let (got_body, want_body) = (got["body"].to_string(), want["body"].to_string());
    let at = got_body
        .chars()
        .zip(want_body.chars())
        .take_while(|(left, right)| left == right)
        .count();
    let window = |text: &str| {
        text.chars()
            .skip(at.saturating_sub(30))
            .take(90)
            .collect::<String>()
    };
    format!(
        "body differs at char {at}: rust {:?} python {:?}",
        window(&got_body),
        window(&want_body)
    )
}

#[tokio::test]
async fn the_routes_answer_like_the_flask_app() {
    let data = vectors::load("tasks_read_routes").expect("load vectors");
    let mut replay = Replay::new();
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        let name = scenario["name"].as_str().expect("scenario name");
        let input = &scenario["input"];
        let mut rig = Rig::new(input);
        let mut want = scenario["output"].as_array().expect("output").iter();
        for step in input["steps"].as_array().expect("steps") {
            if step["op"] != "request" {
                rig.apply(step);
                continue;
            }
            let want = want.next().expect("an answer for each request");
            let got = rig.request(step).await;
            let (got_text, want_text) = (got.to_string(), want.to_string());
            let label = if got_text == want_text {
                String::new()
            } else {
                difference(&got, want)
            };
            replay.check(
                &format!("{name}: {} ({label})", step["id"].as_str().expect("id")),
                &json!({"method": step["method"], "path": step["path"], "headers": step["headers"]}),
                &got,
                want,
            );
        }
        assert!(want.next().is_none(), "{name}: answers left over");
    }
    replay.finish("tasks_read_routes");
}
