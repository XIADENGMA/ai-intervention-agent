//! What the AI reads from `interactive_feedback`, against the Python server.
//!
//! `tools/golden/vectors/gap_page_c_flow.py` plays the 34 cases of section C of
//! `tests/test_prompt_switching_r1099.py` on `server_feedback.interactive_feedback`, and 150
//! scripts that a seeded generator makes from the same pieces. A script sets the five reply
//! settings, then runs rounds. A round ends in a timeout (here: a Web UI that lost the task), in an
//! answer (here: the result that the stand-in Web UI holds for the task), or in a change of the
//! settings. Each round gives one reply text, and the replay compares every text with Python.

mod fake_web_ui;

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, Timings,
};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup};
use aiia_contract::vectors::{self, Replay};
use fake_web_ui::MockWebUi;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

/// Short polls, so that a script of nine rounds takes a fraction of a second.
fn quick() -> Timings {
    Timings {
        poll_fast: ms(3),
        poll_safety_net: ms(6),
        keepalive: Duration::from_secs(20),
        fetch_retry_backoff: vec![0.0, 0.01],
        backend_min: 1,
        backend_buffer: 0,
        shutdown_close_budget: ms(1500),
        client_roots: Duration::from_secs(3),
        local_images: Duration::from_secs(20),
        post: Duration::from_secs(5),
        post_with_images: Duration::from_secs(15),
    }
}

struct QuietPeer;

impl CallPeer for QuietPeer {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<std::path::PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

struct QuietNotifier;

impl NewTaskNotifier for QuietNotifier {
    fn new_task(&self, _task: &NewTask<'_>) {}

    fn retract(&self, _task_id: &str, _timeout: Option<Duration>) {}

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

/// One MCP session against a stand-in Web UI. The service is new for each script, so both streaks
/// start at zero, as the fixtures of the Python suite reset them.
struct Session {
    web: MockWebUi,
    service: Arc<FeedbackService>,
    config: Arc<ConfigHandle>,
    rounds: usize,
}

/// The five keys of a script's settings, as the keys of the `[feedback]` section.
fn section_of(settings: &Value) -> Map<String, Value> {
    let mut changes = Map::new();
    for (from, to) in [
        ("prompt", "resubmit_prompt"),
        ("suffix", "prompt_suffix"),
        ("followups", "resubmit_followups"),
        ("mode", "resubmit_mode"),
        ("presets", "prompt_suffix_presets"),
    ] {
        changes.insert(to.to_owned(), settings[from].clone());
    }
    changes
}

impl Session {
    async fn start(settings: &Value) -> Self {
        let web = MockWebUi::start().await;
        let mut config = Config::default();
        config.web_ui.port = i64::from(web.port);
        config.web_ui.http_max_retries = 0;
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        let config = Arc::new(ConfigHandle::new(config));
        let env: EnvLookup = Arc::new(|_| None);
        let http = WebClient::new().expect("client");
        let provider =
            Arc::new(AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider"));
        let service = FeedbackService::new(FeedbackParts {
            provider,
            http,
            config: config.clone(),
            env,
            notifier: Arc::new(QuietNotifier),
            images: Arc::new(PassThrough),
            timings: quick(),
        });
        let session = Self {
            web,
            service,
            config,
            rounds: 0,
        };
        session.set(settings);
        session
    }

    fn set(&self, settings: &Value) {
        self.config
            .update("feedback", &section_of(settings))
            .expect("the settings of a script are valid");
    }

    fn lose_tasks(&self, lost: bool) {
        *self
            .web
            .shared
            .get_status
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = lost.then_some(404);
    }

    /// The reply text of one round, or what went wrong. A script is compared as a whole, so a
    /// failure shows up as a text that Python never gave.
    async fn round(&mut self, event: &Value) -> String {
        let mut arguments = Map::new();
        arguments.insert("message".to_owned(), json!("hello"));
        for key in ["header_label", "loop_phase"] {
            if let Some(value) = event["task"].get(key) {
                arguments.insert(key.to_owned(), value.clone());
            }
        }
        let lost = event["op"] == "timeout";
        self.lose_tasks(lost);
        let service = Arc::clone(&self.service);
        let ctx = CallContext {
            peer: Arc::new(QuietPeer),
            cancel: Cancel::never(),
        };
        let call =
            tokio::spawn(async move { service.interactive_feedback(&arguments, &ctx).await });
        if !lost {
            let task_id = self.next_task_id().await;
            self.web.complete(&task_id, &event["result"], false);
        }
        self.rounds += 1;
        // A result that is false (`{}`, `""`) never ends the wait, in Python or in Rust. The
        // scripts hold none, and this bound turns a mistake of that kind into a failure.
        let answered = tokio::time::timeout(Duration::from_secs(20), call)
            .await
            .expect("the round ends")
            .expect("the call does not panic");
        self.lose_tasks(false);
        match answered.as_deref() {
            Ok([ContentBlock::Text(text)]) => text.clone(),
            Ok(other) => format!("<unexpected blocks: {other:?}>"),
            Err(failure) => format!("<failed: {failure:?}>"),
        }
    }

    async fn next_task_id(&self) -> String {
        for _ in 0..3000 {
            if let Some(posted) = self.web.posted().get(self.rounds) {
                return posted["task_id"].as_str().expect("task id").to_owned();
            }
            tokio::time::sleep(ms(1)).await;
        }
        panic!("round {} never posted its task", self.rounds + 1);
    }
}

#[tokio::test]
async fn the_reply_of_each_round_is_what_python_gives() {
    let data = vectors::load("gap_page_c_flow").expect("load vectors");
    let mut replay = Replay::new();
    let scripts = data["scripts"].as_array().expect("scripts");
    assert!(
        scripts.len() > 150,
        "the literal cases and the generated ones"
    );
    for script in scripts {
        let mut session = Session::start(&script["settings"]).await;
        let mut replies = Vec::new();
        for event in script["events"].as_array().expect("events") {
            if event["op"] == "change" {
                session.set(&event["settings"]);
            } else {
                replies.push(session.round(event).await);
            }
        }
        session.web.stop();
        replay.check(
            script["name"].as_str().expect("name"),
            &script["events"],
            &json!(replies),
            &script["out"],
        );
    }
    replay.finish("gap_page_c_flow");
}
