//! The server sends Markdown text, never HTML: the two parts that no scenario reaches.
//!
//! The scenarios `routes_markdown_text` and `routes_markdown_text_update` play the HTTP half of
//! `tests/test_server_sends_markdown_text_not_html.py`: a Markdown prompt comes back from
//! `GET /api/config` and `POST /api/update` as it went in, with `prompt_html` empty, whatever the
//! `html` query says. The vector `misc_routes` holds the page bodies for the open task, the active
//! task, the single-task page and the page when every task is done.
//!
//! What is left is the error answer, which a state of the server cannot reach, and the rule that
//! the server has no Markdown renderer.

use std::collections::BTreeSet;
use std::sync::Arc;

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use aiia_contract::vectors;
use routes_support::{FailsOnCue, app_with, get};
use serde_json::Value;

mod routes_support;

const MARKDOWN: &str = "# Title\n\n- [x] done\n\n```python\nprint(1)\n```\n\n<b>raw</b>";

/// Locks `test_the_error_answer_has_no_html`. The Python test makes the queue raise. Here the
/// work of the route panics on a blocking thread: the active task needs the clock, and the clock
/// fails. The answer must be the empty page that Python sends, with `prompt_html` empty, and it
/// must not carry the prompt of the task.
#[tokio::test]
async fn the_error_answer_of_the_config_route_has_no_html() {
    let recorded = vectors::load("routes_markdown_text").expect("load vectors");
    let want = &recorded["config_error_answer"];
    let clock = Arc::new(FailsOnCue::new(1_700_000_000.0));
    let shared: Arc<dyn Clock> = clock.clone();
    let queue = Arc::new(TaskQueue::new(10, None, shared.clone()));
    queue
        .add_task(NewTask::new("first", MARKDOWN))
        .expect("an active task with a Markdown prompt");
    let app = app_with(
        shared,
        queue,
        Arc::new(ConfigHandle::new(Config::default())),
    );
    clock.arm();

    let answer = get(&app, "/api/config").await;

    assert_eq!(
        i64::from(answer.status),
        want["status"].as_i64().expect("status")
    );
    assert_eq!(
        answer.content_type,
        want["content_type"].as_str().expect("content type")
    );
    let body: Value = serde_json::from_str(&answer.text).expect("a JSON answer");
    assert_eq!(body, want["body"]);
    assert_eq!(body["prompt_html"], "");
    assert!(
        !answer.text.contains("Title"),
        "the error page carries a prompt: {}",
        answer.text
    );
}

/// The crates that turn Markdown into HTML or colour code. The Python test lists `markdown` and
/// `pygments`. The Rust page renderer (`aiia-ui-render`) uses `comrak`, in the browser side of
/// the port, and the server crate must not.
const RENDERERS: [&str; 5] = [
    "comrak",
    "pulldown-cmark",
    "markdown",
    "markdown-it",
    "syntect",
];

/// Locks `test_the_markdown_libraries_are_not_runtime_dependencies`: a server that renders
/// Markdown again needs a new decision, not a quiet new dependency.
#[test]
fn the_server_crate_has_no_markdown_renderer_dependency() {
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .expect("the manifest of the server crate");
    let document: toml_edit::DocumentMut = manifest.parse().expect("a TOML manifest");

    let mut names = BTreeSet::new();
    let mut collect = |table: Option<&toml_edit::Item>| {
        if let Some(table) = table.and_then(toml_edit::Item::as_table_like) {
            names.extend(table.iter().map(|(name, _)| name.to_owned()));
        }
    };
    collect(document.get("dependencies"));
    if let Some(targets) = document
        .get("target")
        .and_then(toml_edit::Item::as_table_like)
    {
        for (_, target) in targets.iter() {
            collect(target.get("dependencies"));
        }
    }

    assert!(names.contains("axum"), "the manifest was read: {names:?}");
    let found: Vec<&str> = RENDERERS
        .into_iter()
        .filter(|name| names.contains(*name))
        .collect();
    assert!(
        found.is_empty(),
        "the server crate depends on a Markdown renderer: {found:?}"
    );
}
