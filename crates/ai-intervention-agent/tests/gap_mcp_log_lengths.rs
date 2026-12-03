//! Mirror of `tests/test_log_lines_carry_lengths_not_text_r832.py`: a log line at INFO or above
//! says how long a prompt, an answer or an option is, and never what it says.
//!
//! Python replaces `EnhancedLogger.log` and reads every call of the process. Here one `tracing`
//! layer is the global subscriber of this test binary and keeps every event of every thread, so a
//! line that the blocking pool writes is seen too. The list of lines is one for the whole
//! process, so the tests take turns.
//!
//! Most Python lines are Chinese and Rust keeps their text. The line of the submit route is
//! English in Rust and has no user agent and no referer (decision `fidelity` of `tasks-write`), so
//! its tests look for the English words that carry the same facts.
//!
//! Python cases that have no separate form here, and why:
//!
//! - `TestTheDeprecatedLauncher::test_the_line_has_the_length_and_not_the_text`: `launch_feedback_ui`
//!   is folded into `FeedbackService::run` (`api/mcp.md`). Rust has no line "启动反馈界面". The line
//!   that `run` writes is the one `the_tool_line_has_the_length_and_not_the_text` reads, and the
//!   phrase "启动反馈界面" keeps its level in `the_three_lines_keep_their_level`.
//! - `TestNoLoggerCallCutsAPrefixOffAText`, 18 cases: `test_the_package` scans the source of the
//!   Python package, and the other 17 test the scan itself. The property that the scan protects
//!   is what the tests of this file show on the lines that the code writes.

mod gap_mcp_support;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use ai_intervention_agent::logging::{DEBUG, INFO, effective_level};
use ai_intervention_agent::mcp::options::{MAX_OPTION_LENGTH, validate_input_with_defaults};
use ai_intervention_agent::tasks::NewTask;
use ai_intervention_agent::web::single_task::SingleTask;
use ai_intervention_agent::web::{self, AppState};
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use gap_mcp_support::{Rig, Tasks};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const TASK: &str = "r832-task";

/// The text of each secret starts with a marker, so a cut of its first characters carries it, and
/// mixes ASCII, CJK and an emoji, so that a length in bytes is told apart from one in characters.
fn prompt() -> String {
    format!("R832-PRIVATE-PROMPT 提示词😀 {}", "p".repeat(300))
}

fn answer() -> String {
    format!(
        "R832-PRIVATE-ANSWER the password is hunter2 密码😀 {}",
        "a".repeat(200)
    )
}

fn option() -> String {
    format!(
        "R832-PRIVATE-OPTION 选项😀 {}",
        "o".repeat(MAX_OPTION_LENGTH + 50)
    )
}

const MARKERS: [&str; 5] = ["R832-PRIVATE", "hunter2", "提示词", "密码", "选项😀"];

/// Python `len`: characters, not bytes.
fn length(text: &str) -> usize {
    text.chars().count()
}

// ---------------------------------------------------------------------------------------------
// The log of the process
// ---------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Line {
    level: Level,
    text: String,
    fields: BTreeMap<String, String>,
}

impl Line {
    /// The text and every field, in one string, for a search for a word that must not appear.
    fn everything(&self) -> String {
        let fields: Vec<String> = self.fields.values().cloned().collect();
        format!("{} {}", self.text, fields.join(" "))
    }
}

#[derive(Default)]
struct Collect {
    text: String,
    fields: BTreeMap<String, String>,
}

impl Visit for Collect {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.text = format!("{value:?}");
        } else {
            self.fields
                .insert(field.name().to_owned(), format!("{value:?}"));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.text = value.to_owned();
        } else {
            self.fields
                .insert(field.name().to_owned(), value.to_owned());
        }
    }
}

static LINES: Mutex<Vec<Line>> = Mutex::new(Vec::new());
static INSTALL: Once = Once::new();
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn kept() -> MutexGuard<'static, Vec<Line>> {
    LINES.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Capture;

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut collect = Collect::default();
        event.record(&mut collect);
        kept().push(Line {
            level: *event.metadata().level(),
            text: collect.text,
            fields: collect.fields,
        });
    }
}

/// Takes the turn and empties the log. The turn is let go when the test ends.
async fn begin() -> tokio::sync::MutexGuard<'static, ()> {
    INSTALL.call_once(|| {
        let subscriber = tracing_subscriber::registry().with(Capture);
        tracing::subscriber::set_global_default(subscriber).expect("no other subscriber is set");
    });
    let turn = TURN.lock().await;
    kept().clear();
    turn
}

fn lines() -> Vec<Line> {
    kept().clone()
}

fn with(lines: &[Line], phrase: &str) -> Vec<Line> {
    lines
        .iter()
        .filter(|line| line.text.contains(phrase))
        .cloned()
        .collect()
}

fn the_one(lines: &[Line], phrase: &str) -> Line {
    let found = with(lines, phrase);
    assert_eq!(
        found.len(),
        1,
        "exactly one line with {phrase:?}: {:?}",
        lines.iter().map(|line| &line.text).collect::<Vec<_>>()
    );
    found[0].clone()
}

fn assert_nothing_private(lines: &[Line]) {
    assert!(
        !lines.is_empty(),
        "nothing was logged: the check would pass for the wrong reason"
    );
    for line in lines {
        let all = line.everything();
        for marker in MARKERS {
            assert!(
                !all.contains(marker),
                "{}: {}",
                line.level,
                line.text.as_str()
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// A. Each call site, run for real
// ---------------------------------------------------------------------------------------------

// TestTheWebUiContentUpdate

#[tokio::test]
async fn the_content_update_line_has_the_length_and_not_the_text() {
    let _turn = begin().await;
    let page = SingleTask::default();
    page.update_content(
        &prompt(),
        Some(vec!["a".to_owned()]),
        Some("r832-update".to_owned()),
    );
    let seen = lines();
    assert_nothing_private(&seen);
    let line = the_one(&seen, "内容已更新");
    assert_eq!(line.level, Level::INFO);
    assert!(
        line.text
            .contains(&format!("prompt_len: {}", length(&prompt()))),
        "{}",
        line.text
    );
    assert!(line.text.contains("task_id: r832-update"), "{}", line.text);
}

#[tokio::test]
async fn the_content_is_updated_as_before() {
    let _turn = begin().await;
    let page = SingleTask::default();
    page.update_content(
        &prompt(),
        Some(vec!["a".to_owned()]),
        Some("r832-update".to_owned()),
    );
    let state = page.snapshot();
    assert_eq!(state.prompt, prompt());
    assert_eq!(state.options, vec!["a".to_owned()]);
    assert_eq!(state.task_id.as_deref(), Some("r832-update"));
    assert!(state.has_content);
}

#[tokio::test]
async fn clearing_the_content_is_still_said_in_words() {
    let _turn = begin().await;
    let page = SingleTask::default();
    page.update_content("", None, None);
    let texts: Vec<String> = lines().into_iter().map(|line| line.text).collect();
    assert_eq!(texts, vec!["内容已清空，显示无有效内容页面".to_owned()]);
}

// TestTheSubmitRoute

/// A router with one open task, and an empty log.
async fn setup() -> (tokio::sync::MutexGuard<'static, ()>, axum::Router, AppState) {
    let turn = begin().await;
    let state = AppState::for_tests();
    state
        .tasks
        .add_task(NewTask::new(TASK, "p"))
        .expect("the queue takes the task");
    kept().clear();
    (turn, web::app(state.clone()), state)
}

async fn submit(app: &axum::Router, text: &str) -> (u16, Value) {
    let body = format!(
        "feedback_text={}&selected_options={}",
        utf8_percent_encode(text, NON_ALPHANUMERIC),
        utf8_percent_encode(r#"["x"]"#, NON_ALPHANUMERIC)
    );
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/api/tasks/{TASK}/submit"))
        .header("host", "127.0.0.1:8081")
        .header("accept-language", "en")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("content-length", body.len().to_string())
        .body(Body::from(body))
        .expect("request");
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let response = app.clone().oneshot(request).await.expect("served");
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn the_submit_line_has_the_length_and_not_the_answer() {
    let (_turn, app, _) = setup().await;
    assert_eq!(submit(&app, &answer()).await.0, 200);
    let line = the_one(&lines(), "submitted");
    assert_eq!(line.level, Level::INFO);
    assert!(
        line.text
            .contains(&format!("text_len={}", length(&answer()))),
        "{}",
        line.text
    );
    for marker in MARKERS {
        assert!(!line.text.contains(marker), "{}", line.text);
    }
}

#[tokio::test]
async fn nothing_the_route_logs_has_the_answer() {
    let (_turn, app, _) = setup().await;
    submit(&app, &answer()).await;
    assert_nothing_private(&lines());
}

#[tokio::test]
async fn the_rest_of_the_submit_line_is_what_it_was() {
    // Python also lists `ua` and `referer`. Rust leaves both out on purpose, see the module doc.
    let (_turn, app, _) = setup().await;
    submit(&app, &answer()).await;
    let line = the_one(&lines(), "submitted");
    assert!(
        line.text
            .starts_with(&format!("answer of task {TASK} submitted | ")),
        "{}",
        line.text
    );
    assert!(line.text.contains("opts=1 imgs=0 "), "{}", line.text);
}

#[tokio::test]
async fn the_answer_still_reaches_the_task() {
    let (_turn, app, state) = setup().await;
    let (status, body) = submit(&app, &answer()).await;
    assert_eq!(status, 200);
    assert_eq!(body["success"], json!(true));
    let task = state.tasks.get_task(TASK).expect("the task is still there");
    let result = task.result.as_ref().expect("the task holds an answer");
    assert_eq!(result["user_input"], json!(answer()));
    assert_eq!(result["selected_options"], json!(["x"]));
}

#[tokio::test]
async fn an_empty_answer_has_length_zero() {
    let (_turn, app, _) = setup().await;
    submit(&app, "").await;
    let line = the_one(&lines(), "submitted");
    assert!(line.text.contains("text_len=0"), "{}", line.text);
}

// TestTheMcpTool, and TestTheDeprecatedLauncher through the function that replaced it

async fn ask(message: &str) {
    let rig = Rig::new().await;
    rig.ui.tasks_are(Tasks::Completed(
        json!({"user_input": "done", "selected_options": []}),
    ));
    rig.call_with(json!({"message": message}))
        .await
        .expect("the call returned content");
}

#[tokio::test]
async fn the_tool_line_has_the_length_and_not_the_text() {
    let _turn = begin().await;
    ask(&prompt()).await;
    let seen = lines();
    assert_nothing_private(&seen);
    let line = the_one(&seen, "收到反馈请求");
    assert!(
        line.text
            .contains(&format!("prompt_len={}", length(&prompt()))),
        "{}",
        line.text
    );
    assert!(line.text.contains("(自动生成task_id: "), "{}", line.text);
}

#[tokio::test]
async fn the_diagnostic_event_is_untouched() {
    let _turn = begin().await;
    ask(&prompt()).await;
    let created = with(&lines(), "event=task.created");
    assert!(!created.is_empty(), "no task.created event");
    assert!(
        created[0]
            .text
            .contains(&format!("message_len={}", length(&prompt()))),
        "{}",
        created[0].text
    );
}

// TestAnOptionThatIsTooLong

fn clean(options: &[String]) -> (String, Vec<String>) {
    let options: Vec<Value> = options.iter().map(|text| json!(text)).collect();
    let cleaned =
        validate_input_with_defaults(&json!("hello"), Some(&options)).expect("the input is valid");
    (cleaned.message, cleaned.options)
}

#[tokio::test]
async fn the_long_option_warning_has_the_length_and_not_the_text() {
    let _turn = begin().await;
    let (message, _) = clean(&[option()]);
    let seen = lines();
    assert_nothing_private(&seen);
    let line = the_one(&seen, "选项过长");
    assert_eq!(line.level, Level::WARN);
    assert!(
        line.text.contains(&format!("{} 字符", length(&option()))),
        "{}",
        line.text
    );
    assert!(
        line.text.contains(&MAX_OPTION_LENGTH.to_string()),
        "{}",
        line.text
    );
    assert_eq!(message, "hello");
}

#[tokio::test]
async fn the_long_option_is_cut_as_before() {
    let _turn = begin().await;
    let (_, options) = clean(&[option()]);
    let cut: String = option().chars().take(MAX_OPTION_LENGTH).collect();
    assert_eq!(options, vec![format!("{cut}...")]);
}

#[tokio::test]
async fn an_option_within_the_limit_logs_nothing() {
    let _turn = begin().await;
    let (_, options) = clean(&["short".to_owned()]);
    assert_eq!(options, vec!["short".to_owned()]);
    let texts: Vec<String> = lines().into_iter().map(|line| line.text).collect();
    assert!(texts.is_empty(), "{texts:?}");
}

// ---------------------------------------------------------------------------------------------
// B. The phrases the level mapping looks for are still there
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_three_lines_keep_their_level() {
    let _turn = begin().await;
    SingleTask::default().update_content(&prompt(), None, Some("r832-update".to_owned()));
    ask(&prompt()).await;
    let seen = lines();
    let expected = [("内容已更新", INFO), ("收到反馈请求", DEBUG)];
    for (phrase, level) in expected {
        let line = the_one(&seen, phrase);
        assert_eq!(effective_level(&line.text, INFO), level, "{}", line.text);
    }
    // Rust writes no line of the launcher, so the phrase is read from a line of Python's shape.
    assert_eq!(
        effective_level("启动反馈界面: prompt_len=3 (自动生成task_id: t-1)", INFO),
        DEBUG
    );
}
