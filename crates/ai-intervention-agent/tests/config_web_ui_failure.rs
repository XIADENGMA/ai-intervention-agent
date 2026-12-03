//! `GET /api/config` when the work of the route fails.
//!
//! Locks `TestAPIRouteBranches::test_config_exception_returns_500` and
//! `TestApiConfigBranches::test_config_error_includes_empty_option_defaults` of
//! `tests/test_web_ui_config.py`. Python makes `get_task_queue` raise and answers `500` with the
//! empty page. `tools/golden/vectors/config_web_ui_failure.py` records that answer, for two
//! errors, one of them with a path in its text. The work of a Rust route cannot return an error,
//! so a clock that panics on its first reading stands for the exception. The answer must be the
//! recorded body and must not repeat what the failure said.

use std::sync::Arc;

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use aiia_contract::vectors;
use routes_support::{FailsOnCue, app_with, get};
use serde_json::Value;

mod routes_support;

const START: f64 = 1_700_000_000.0;

#[tokio::test]
async fn a_page_config_that_fails_answers_the_empty_page_with_a_500() {
    let recorded = vectors::load("config_web_ui_failure").expect("load the vector");
    let cases = recorded["page_config"].as_array().expect("recorded cases");
    assert!(!cases.is_empty(), "the vector holds no case");

    let clock = Arc::new(FailsOnCue::new(START));
    let shared: Arc<dyn Clock> = clock.clone();
    let queue = Arc::new(TaskQueue::new(10, None, shared.clone()));
    let config = Arc::new(ConfigHandle::new(Config::default()));
    let app = app_with(shared, queue.clone(), config);
    queue
        .add_task(NewTask::new("rt-001", "a question"))
        .expect("an active task, so that the route reads the monotonic clock");
    clock.arm();

    let answer = get(&app, "/api/config").await;

    for case in cases {
        assert_eq!(
            u64::from(answer.status),
            case["status"].as_u64().expect("status"),
            "{} gave {}",
            case["raises"],
            answer.text
        );
        assert_eq!(
            answer.kind,
            case["content_type"].as_str().expect("content type")
        );
        let body: Value = serde_json::from_str(&answer.text).expect("the answer is JSON");
        assert_eq!(body, case["body"], "after {}", case["raises"]);
    }
    for word in ["secret", "exploded", "config store"] {
        assert!(
            !answer.text.contains(word),
            "the answer repeats `{word}`: {}",
            answer.text
        );
    }
}
