//! What the submit routes write to the log when a request holds no answer or carries a file that
//! is left out.
//!
//! A wire cannot show a log line, so these are Rust tests. Each one names the Python test that it
//! locks and makes the same assertion on what the line says: how many lines there are, which
//! fields and names they list, how far a name or a content type is cut, and that no text of the
//! request gets in. The Python lines are in Chinese and the Rust lines are in English, so a test
//! looks for the English words that carry the same fact, and for the structured fields of the
//! image reader, which carry a `reason`.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use ai_intervention_agent::tasks::NewTask;
use ai_intervention_agent::web::{self, AppState};
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const TASK: &str = "r1071-task";
const BOUNDARY: &str = "----aiiaLogBoundary";
const FORM: &str = "application/x-www-form-urlencoded";
const REFUSAL: &str = "holds no answer";
const SECRET: &str = "R912-PRIVATE hunter2 \u{5bc6}\u{7801}\u{1f600}";
const FILE_SECRET: &[u8] = b"R1071-FILE-CONTENT-hunter2";
const SECRET_NAME: &str = "R1071-SECRET-FILENAME.png";

/// One line of the log: the level, the text, and the fields that came with it.
#[derive(Clone)]
struct Line {
    level: Level,
    text: String,
    fields: BTreeMap<String, String>,
}

impl Line {
    /// The text and every field, one string, for a search for a word that must not appear.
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

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.fields
            .insert(field.name().to_owned(), value.to_string());
    }
}

static LINES: Mutex<Vec<Line>> = Mutex::new(Vec::new());
static INSTALL: Once = Once::new();
/// The log is one list for the whole process, so the tests take turns.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn lines() -> MutexGuard<'static, Vec<Line>> {
    LINES.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Capture;

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut collect = Collect::default();
        event.record(&mut collect);
        lines().push(Line {
            level: *event.metadata().level(),
            text: collect.text,
            fields: collect.fields,
        });
    }
}

/// Installs the capture once. The handler does part of its work on the blocking pool, so a
/// subscriber of one thread would miss those lines.
fn install() {
    INSTALL.call_once(|| {
        let subscriber = tracing_subscriber::registry().with(Capture);
        tracing::subscriber::set_global_default(subscriber).expect("no other subscriber is set");
    });
}

/// A router with one open task, and an empty log.
async fn setup() -> (tokio::sync::MutexGuard<'static, ()>, axum::Router) {
    install();
    let turn = TURN.lock().await;
    let state = AppState::for_tests();
    state
        .tasks
        .add_task(NewTask::new(TASK, "p"))
        .expect("the queue takes the task");
    lines().clear();
    (turn, web::app(state))
}

async fn post(app: &axum::Router, path: &str, content_type: Option<&str>, body: Vec<u8>) -> u16 {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "127.0.0.1:8081")
        .header("accept-language", "en");
    if let Some(content_type) = content_type {
        builder = builder.header("content-type", content_type);
    }
    if !body.is_empty() {
        builder = builder.header("content-length", body.len().to_string());
    }
    let mut request = builder.body(Body::from(body)).expect("request");
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let response = app.clone().oneshot(request).await.expect("served");
    let status = response.status().as_u16();
    to_bytes(response.into_body(), 1 << 20).await.expect("body");
    status
}

fn multipart(fields: &[(&str, &str)], files: &[(&str, &str, &[u8])]) -> (String, Vec<u8>) {
    let mut body: Vec<u8> = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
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
    (format!("multipart/form-data; boundary={BOUNDARY}"), body)
}

fn png() -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
    data.extend_from_slice(&[0; 64]);
    data
}

async fn post_files(
    app: &axum::Router,
    path: &str,
    fields: &[(&str, &str)],
    names: &[String],
) -> u16 {
    let picture = png();
    let files: Vec<(&str, &str, &[u8])> = names
        .iter()
        .map(|name| (name.as_str(), "shot.png", picture.as_slice()))
        .collect();
    let (content_type, body) = multipart(fields, &files);
    post(app, path, Some(&content_type), body).await
}

fn task_path() -> String {
    format!("/api/tasks/{TASK}/submit")
}

fn one(name: &str) -> Vec<String> {
    vec![name.to_owned()]
}

/// The warnings whose text has `marker`.
fn warnings(marker: &str) -> Vec<Line> {
    lines()
        .iter()
        .filter(|line| line.level == Level::WARN && line.text.contains(marker))
        .cloned()
        .collect()
}

/// The warnings of the image reader that list ignored fields.
fn ignored_warnings() -> Vec<Line> {
    lines()
        .iter()
        .filter(|line| {
            line.level == Level::WARN
                && line.fields.get("reason").map(String::as_str) == Some("ignored_fields")
        })
        .cloned()
        .collect()
}

fn the_only(mut found: Vec<Line>, what: &str) -> Line {
    assert_eq!(found.len(), 1, "exactly one line for {what}");
    found.remove(0)
}

// tests/test_files_need_an_image_field_to_count_r1071.py::TestTheLog

#[tokio::test]
async fn the_refusal_names_the_field_the_file_was_in() {
    let (_turn, app) = setup().await;
    post_files(&app, &task_path(), &[], &one("photo")).await;
    let refusal = the_only(warnings(REFUSAL), "the refusal");
    assert!(
        refusal.text.contains(r#"file_fields=["photo"]"#),
        "{}",
        refusal.text
    );
}

#[tokio::test]
async fn the_legacy_refusal_names_it_too() {
    let (_turn, app) = setup().await;
    post_files(&app, "/api/submit", &[], &one("images")).await;
    let refusal = the_only(warnings(REFUSAL), "the refusal");
    assert!(
        refusal.text.contains(r#"file_fields=["images"]"#),
        "{}",
        refusal.text
    );
}

#[tokio::test]
async fn a_request_without_files_logs_an_empty_list() {
    let (_turn, app) = setup().await;
    let (content_type, body) = multipart(&[("user_input", "x")], &[]);
    post(&app, &task_path(), Some(&content_type), body).await;
    let refusal = the_only(warnings(REFUSAL), "the refusal");
    assert!(refusal.text.contains("file_fields=[]"), "{}", refusal.text);
}

#[tokio::test]
async fn an_ignored_file_next_to_an_answer_is_warned_about_once() {
    let (_turn, app) = setup().await;
    let names = vec!["photo".to_owned(), "images".to_owned()];
    let status = post_files(&app, &task_path(), &[("feedback_text", "hello")], &names).await;
    assert_eq!(status, 200);
    let warning = the_only(ignored_warnings(), "the ignored files");
    assert!(warning.text.contains("image_"), "{}", warning.text);
    assert_eq!(warning.fields.get("count").map(String::as_str), Some("2"));
    let listed = &warning.fields["names"];
    assert!(
        listed.contains("\"photo\"") && listed.contains("\"images\""),
        "{listed}"
    );
}

#[tokio::test]
async fn the_legacy_route_warns_about_it_as_well() {
    let (_turn, app) = setup().await;
    let status = post_files(
        &app,
        "/api/submit",
        &[("task_id", TASK), ("feedback_text", "hello")],
        &one("photo"),
    )
    .await;
    assert_eq!(status, 200);
    let warning = the_only(ignored_warnings(), "the ignored files");
    assert!(
        warning.fields["names"].contains("\"photo\""),
        "{:?}",
        warning.fields
    );
}

#[tokio::test]
async fn image_fields_alone_cause_no_such_warning() {
    let (_turn, app) = setup().await;
    let names = vec!["image_0".to_owned(), "image_1".to_owned()];
    post_files(&app, &task_path(), &[], &names).await;
    assert!(ignored_warnings().is_empty());
}

fn long_names() -> Vec<String> {
    (0..8)
        .map(|index| format!("{index}-{}", "n".repeat(100)))
        .collect()
}

#[tokio::test]
async fn only_five_names_are_listed_and_each_is_cut() {
    let (_turn, app) = setup().await;
    let status = post_files(&app, &task_path(), &[("feedback_text", "x")], &long_names()).await;
    assert_eq!(status, 200);
    let warning = the_only(ignored_warnings(), "the ignored files");
    assert_eq!(warning.fields.get("count").map(String::as_str), Some("8"));
    let listed = &warning.fields["names"];
    assert_eq!(
        listed.matches(&format!("-{}", "n".repeat(38))).count(),
        5,
        "{listed}"
    );
    assert!(!listed.contains(&"n".repeat(60)), "{listed}");
}

#[tokio::test]
async fn the_refusal_lists_at_most_five_names_each_cut() {
    let (_turn, app) = setup().await;
    let status = post_files(&app, &task_path(), &[], &long_names()).await;
    assert_eq!(status, 400);
    let refusal = the_only(warnings(REFUSAL), "the refusal");
    assert_eq!(
        refusal
            .text
            .matches(&format!("-{}", "n".repeat(38)))
            .count(),
        5,
        "{}",
        refusal.text
    );
    assert!(!refusal.text.contains(&"n".repeat(60)), "{}", refusal.text);
}

#[tokio::test]
async fn no_content_and_no_filename_of_the_file_gets_into_the_log() {
    let (_turn, app) = setup().await;
    let (content_type, body) = multipart(&[], &[("photo", SECRET_NAME, FILE_SECRET)]);
    let refused = post(&app, &task_path(), Some(&content_type), body).await;
    assert_eq!(refused, 400);
    let (content_type, body) = multipart(
        &[("feedback_text", "hello")],
        &[("photo", SECRET_NAME, FILE_SECRET)],
    );
    let answered = post(&app, &task_path(), Some(&content_type), body).await;
    assert_eq!(answered, 200);
    assert!(!warnings(REFUSAL).is_empty() && !ignored_warnings().is_empty());
    for line in lines().iter() {
        let all = line.everything();
        for marker in ["hunter2", "R1071-FILE-CONTENT", SECRET_NAME] {
            assert!(!all.contains(marker), "{}: {all}", line.level);
        }
    }
}

// tests/test_task_submit_needs_an_answer_r912.py::TestTheRefusalIsLoggedWithoutTheText

#[tokio::test]
async fn the_task_route_warns_once_and_names_the_task_and_the_kind_of_request() {
    let (_turn, app) = setup().await;
    let body = serde_json::json!({ "feedback_text": SECRET })
        .to_string()
        .into_bytes();
    post(&app, &task_path(), Some("application/json"), body).await;
    let refusal = the_only(warnings(REFUSAL), "the refusal");
    assert!(refusal.text.contains(TASK), "{}", refusal.text);
    assert!(
        refusal.text.contains("application/json"),
        "{}",
        refusal.text
    );
    assert!(refusal.text.contains("content_length="), "{}", refusal.text);
}

fn user_input_form() -> Vec<u8> {
    let encoded = utf8_percent_encode(SECRET, NON_ALPHANUMERIC);
    format!("user_input={encoded}").into_bytes()
}

#[tokio::test]
async fn the_legacy_route_warns_once_without_a_task() {
    let (_turn, app) = setup().await;
    post(&app, "/api/submit", Some(FORM), user_input_form()).await;
    let refusal = the_only(warnings(REFUSAL), "the refusal");
    assert!(
        refusal.text.contains("x-www-form-urlencoded"),
        "{}",
        refusal.text
    );
    assert!(!refusal.text.contains("task "), "{}", refusal.text);
}

#[tokio::test]
async fn no_text_of_the_request_gets_into_the_log_of_the_task_route() {
    let (_turn, app) = setup().await;
    post(&app, &task_path(), Some(FORM), user_input_form()).await;
    assert!(!warnings(REFUSAL).is_empty());
    nothing_private_in_the_log();
}

#[tokio::test]
async fn no_text_of_the_request_gets_into_the_log_of_the_legacy_route() {
    let (_turn, app) = setup().await;
    post(&app, "/api/submit", Some(FORM), user_input_form()).await;
    assert!(!warnings(REFUSAL).is_empty());
    nothing_private_in_the_log();
}

fn nothing_private_in_the_log() {
    for line in lines().iter() {
        let all = line.everything();
        for marker in ["R912-PRIVATE", "hunter2", "\u{5bc6}\u{7801}"] {
            assert!(!all.contains(marker), "{}: {all}", line.level);
        }
    }
}

#[tokio::test]
async fn a_long_content_type_is_cut_where_the_log_line_keeps_it_short() {
    let (_turn, app) = setup().await;
    let content_type = format!("multipart/form-data; boundary={}", "b".repeat(300));
    post(&app, &task_path(), Some(&content_type), Vec::new()).await;
    let refusal = the_only(warnings(REFUSAL), "the refusal");
    assert!(refusal.text.contains(&"b".repeat(40)), "{}", refusal.text);
    assert!(!refusal.text.contains(&"b".repeat(100)), "{}", refusal.text);
}
