//! A task is still created when the working directory is gone.
//!
//! Locks `tests/test_task_id_url_safe_r780.py::TestWithoutAWorkingDirectory`: a directory that
//! cannot be read gives the prefix `task`, and `interactive_feedback` posts its task all the same.
//! The Python tests patch `Path.cwd` for the first two causes and remove a real directory for the
//! third. Rust has one cause, a `current_dir` that fails. This file holds one test, because it
//! changes the directory of the whole process.

#![cfg(unix)]

mod fake_web_ui;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, Timings,
};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{NewTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::ContentBlock;
use ai_intervention_agent::mcp::taskid::{current_dir_name, generate};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup};
use fake_web_ui::MockWebUi;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

struct QuietPeer;

impl CallPeer for QuietPeer {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<std::path::PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

#[derive(Default)]
struct Notified(Mutex<Vec<String>>);

impl NewTaskNotifier for Notified {
    fn new_task(&self, task: &NewTask<'_>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(task.task_id.to_owned());
    }

    fn retract(&self, _task_id: &str, _timeout: Option<Duration>) {}

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

fn timings() -> Timings {
    Timings {
        poll_fast: ms(20),
        poll_safety_net: ms(30),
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

fn shape(task_id: &str) -> Option<&str> {
    let start = task_id.len().checked_sub(37)?;
    let (prefix, tail) = task_id.split_at_checked(start)?;
    let uuid = tail.strip_prefix('-')?;
    let groups: Vec<usize> = uuid.split('-').map(str::len).collect();
    (groups == [8, 4, 4, 4, 12]).then_some(prefix)
}

#[tokio::test]
async fn a_deleted_working_directory_still_gives_a_task_with_the_prefix_task() {
    let home = tempfile::tempdir().expect("temp dir");
    let doomed = home.path().join("doomed");
    std::fs::create_dir(&doomed).expect("create the directory");
    std::env::set_current_dir(&doomed).expect("enter the directory");
    std::fs::remove_dir(&doomed).expect("remove the directory under the process");
    assert!(
        std::env::current_dir().is_err(),
        "the working directory must be gone"
    );

    assert_eq!(current_dir_name(), None);
    assert_eq!(
        shape(&generate(current_dir_name().as_deref())),
        Some("task")
    );

    let web = MockWebUi::start().await;
    let mut config = Config::default();
    config.web_ui.port = i64::from(web.port);
    config.web_ui.http_max_retries = 0;
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    let config = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let http = WebClient::new().expect("client");
    let notifier = Arc::new(Notified::default());
    let service = FeedbackService::new(FeedbackParts {
        provider: Arc::new(
            AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider"),
        ),
        http,
        config,
        env,
        notifier: notifier.clone(),
        images: Arc::new(PassThrough),
        timings: timings(),
    });
    let context = CallContext {
        peer: Arc::new(QuietPeer),
        cancel: Cancel::never(),
    };
    let arguments = json!({"message": "Question"})
        .as_object()
        .cloned()
        .unwrap_or_default();
    let call = {
        let service = Arc::clone(&service);
        tokio::spawn(async move { service.interactive_feedback(&arguments, &context).await })
    };

    let task_id = web.first_task_id().await;
    assert_eq!(shape(&task_id), Some("task"), "{task_id}");
    web.complete(
        &task_id,
        &json!({"user_input": "the answer", "selected_options": [], "images": []}),
        false,
    );
    let content = call.await.expect("join").expect("content");
    match content.as_slice() {
        [ContentBlock::Text(text)] => assert!(text.contains("the answer"), "{text}"),
        other => panic!("expected one text block, got {other:?}"),
    }
    assert_eq!(web.posted().len(), 1);
    assert_eq!(
        *notifier.0.lock().unwrap_or_else(PoisonError::into_inner),
        [task_id]
    );
}
