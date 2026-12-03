//! The locks of `tests/test_user_text_newlines_are_normalized_r1020.py` that a recorded request
//! cannot hold: the helper `normalize_line_breaks`, and the answer that the agent reads.
//!
//! The 24 route cases of the file replay in `submit_routes.rs` from
//! `contract/vectors/submit_lines.json`. They show that the queue keeps `\n` only on both routes.
//! The cases here post the same bodies and read the stored answer the way the MCP tool does.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::response::{
    ContentBlock, SuffixSettings, parse_structured_response,
};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use ai_intervention_agent::web::body::normalize_line_breaks;
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use regex::Regex;
use serde_json::Value;
use tower::ServiceExt;

const BOUNDARY: &str = "r1020boundary";
const TASK: &str = "r1020-task";

/// The header of a PNG and 64 zero bytes: a small picture that the route accepts.
fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend([0u8; 64]);
    bytes
}

/// `TestTheHelper::test_the_table`: one row per parameter of the Python test.
#[test]
fn the_helper_turns_every_break_into_lf_like_python() {
    let separators = "a\u{2028}b\u{2029}c\u{0085}d\x0be\x0cf";
    let table = [
        ("", ""),
        ("no line break", "no line break"),
        ("a\nb", "a\nb"),
        ("a\r\nb", "a\nb"),
        ("a\rb", "a\nb"),
        ("a\r\n\r\nb", "a\n\nb"),
        ("a\r\rb", "a\n\nb"),
        ("a\r\r\nb", "a\n\nb"),
        ("a\n\rb", "a\n\nb"),
        ("\r", "\n"),
        ("\r\n", "\n"),
        ("\r\n\r", "\n\n"),
        (separators, separators),
    ];
    for (raw, expected) in table {
        assert_eq!(normalize_line_breaks(raw), expected, "{raw:?}");
    }
}

/// `TestTheHelper::test_whatever_the_mix_no_cr_is_left_and_every_break_counts_once`: every text
/// of up to seven characters from CR, LF, a letter and a space, checked against a regular
/// expression and not against the implementation's own replaces.
#[test]
fn whatever_the_mix_no_cr_is_left_and_every_break_counts_once() {
    let one_break = Regex::new(r"\r\n|\r|\n").expect("pattern");
    let alphabet = ['\r', '\n', 'x', ' '];
    for length in 0..8u32 {
        for index in 0..4usize.pow(length) {
            let raw: String = (0..length)
                .map(|place| alphabet[(index / 4usize.pow(place)) % 4])
                .collect();
            let out = normalize_line_breaks(&raw);
            assert!(!out.contains('\r'), "{raw:?}");
            assert_eq!(out, one_break.replace_all(&raw, "\n"), "{raw:?}");
            assert_eq!(
                out.matches('\n').count(),
                one_break.find_iter(&raw).count(),
                "{raw:?}"
            );
            assert_eq!(
                out.replace('\n', ""),
                one_break.replace_all(&raw, ""),
                "{raw:?}"
            );
            assert_eq!(normalize_line_breaks(&out), out, "{raw:?}");
        }
    }
}

/// The router on a queue that holds one question to answer.
struct Rig {
    queue: Arc<TaskQueue>,
    app: Router,
}

impl Rig {
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.25));
        let queue = Arc::new(TaskQueue::new(10, None, clock.clone()));
        let mut task = NewTask::new(TASK, "p");
        task.auto_resubmit_timeout = 0;
        queue.add_task(task).expect("the question is queued");
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            8081,
            Arc::new(ConfigHandle::new(Config::default())),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::clone(&queue),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock,
                None,
            )),
        );
        Self {
            queue,
            app: web::app(state),
        }
    }

    /// The multipart form of a browser: the text fields, then the files.
    async fn answer(&self, fields: &[(&str, &str)], files: &[(&str, &str, &[u8])]) {
        let mut body = Vec::new();
        for (name, value) in fields {
            body.extend_from_slice(
                format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n")
                    .as_bytes(),
            );
            body.extend_from_slice(value.as_bytes());
            body.extend_from_slice(b"\r\n");
        }
        for (name, filename, data) in files {
            body.extend_from_slice(
                format!(
                    "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"; \
                     filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(data);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());

        let mut request = Request::builder()
            .method("POST")
            .uri(format!("/api/tasks/{TASK}/submit"))
            .header("host", "127.0.0.1:8081")
            .header("accept-language", "en")
            .header(
                "content-type",
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .header("content-length", body.len().to_string())
            .body(Body::from(body))
            .expect("a request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 20).await.expect("a body");
        assert_eq!(
            parts.status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
    }

    /// What the agent reads: the last block of the answer that the queue kept, with no suffix
    /// configured.
    fn last_block(&self) -> String {
        let task = self.queue.get_task(TASK).expect("the task");
        let result = task.result.clone().expect("the question was answered");
        let blocks = parse_structured_response(
            &Value::Object(result),
            &SuffixSettings::default(),
            None,
            None,
        )
        .expect("the answer is read");
        match blocks.last() {
            Some(ContentBlock::Text(text)) => text.clone(),
            other => panic!("the last block is not text: {other:?}"),
        }
    }
}

/// `TestTheAgentReadsPlainLineBreaks::test_the_text_block_of_a_two_line_answer_has_no_cr`.
#[tokio::test]
async fn the_text_block_of_a_two_line_answer_has_no_cr() {
    let rig = Rig::new();
    rig.answer(
        &[
            ("feedback_text", "first\r\nsecond\r\n\r\nfourth"),
            ("selected_options", "[]"),
        ],
        &[],
    )
    .await;
    let text = rig.last_block();
    assert_eq!(text, "用户输入: first\nsecond\n\nfourth");
    assert!(!text.contains('\r'));
}

/// `TestTheAgentReadsPlainLineBreaks::test_ticks_text_and_a_picture_in_one_block_have_no_cr`.
#[tokio::test]
async fn ticks_text_and_a_picture_in_one_block_have_no_cr() {
    let rig = Rig::new();
    rig.answer(
        &[
            ("feedback_text", "first\r\nsecond"),
            ("selected_options", r#"["a", "b"]"#),
        ],
        &[("image_0", "shot.png", &png())],
    )
    .await;
    let text = rig.last_block();
    assert!(text.contains("选择的选项:\n- a\n- b"), "{text:?}");
    assert!(text.contains("用户输入: first\nsecond"), "{text:?}");
    assert!(!text.contains('\r'));
}

/// `TestTheAgentReadsPlainLineBreaks::test_control_the_layout_of_the_block_is_what_it_was`.
#[tokio::test]
async fn the_layout_of_the_block_is_what_it_was() {
    let rig = Rig::new();
    rig.answer(
        &[
            ("feedback_text", "one line"),
            ("selected_options", r#"["a"]"#),
        ],
        &[],
    )
    .await;
    assert_eq!(rig.last_block(), "选择的选项:\n- a\n\n用户输入: one line");
}
