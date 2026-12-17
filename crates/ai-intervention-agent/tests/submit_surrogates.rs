//! The locks of `tests/test_lone_surrogates_r845.py` that no recorded request can hold.
//!
//! A Rust `String` cannot hold a lone surrogate. The Python tests that give one to
//! `scrub_lone_surrogates` become tests of the readers that clean while they read: the text pass
//! over JSON, the code point cleaner and `loads_bounded`. The route half of the Python file is
//! locked by the vector `submit_json` and the scenario `submit_surrogates`. What is left is here:
//! the exact inputs of the reader tests, the snapshot file after a task or an answer that held
//! escapes, and the answer that the MCP tool fetches from a Web UI that sends escapes.
//!
//! Not ported, because they test Python and its libraries: `TestWhatTheInterpreterDoes` (three
//! tests of `json`, `pydantic_core` and the stdio writer), the identity and memory tests of
//! `TestScrub` (objects repaired in place, `tracemalloc`), `TestTheMeasurementIsTakenInACleanInterpreter`,
//! `TestStructure` and `test_that_serialisation_is_what_failed_before`.

use std::borrow::Cow;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{
    CallContext, CallPeer, Cancel, FeedbackParts, FeedbackService, Timings,
};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::{NewTask as PushedTask, NewTaskNotifier};
use ai_intervention_agent::mcp::response::{
    ContentBlock, SuffixSettings, parse_structured_response,
};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::json::{
    JsonError, MAX_JSON_NESTING, REPLACEMENT_CHARACTER, clean_code_points, loads_bounded,
    loads_bounded_str, scrub_lone_surrogates_in_json_text,
};
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use futures_util::future::BoxFuture;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Map, Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

const FFFD: &str = "\u{fffd}";
const SELECTED: &str = r#"["ok", "a\ud800b", "\ud83d\ude00", "\udfff"]"#;
const POISONED: &str = r#"{"user_input": "typed \ud800 here", "selected_options": ["ok", "a\udc00b"], "images": [{"data": "QUJD", "content_type": "image/png", "filename": "x\ud800.png"}]}"#;

fn selected_repaired() -> Value {
    json!(["ok", format!("a{FFFD}b"), "\u{1f600}", FFFD])
}

/// `'...'.encode("utf-16")`: a byte order mark and then little-endian units.
fn utf16_with_bom(text: &str) -> Vec<u8> {
    let mut out = vec![0xff, 0xfe];
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    out
}

/// `'...'.encode("utf-32")`.
fn utf32_with_bom(text: &str) -> Vec<u8> {
    let mut out = vec![0xff, 0xfe, 0, 0];
    out.extend(text.chars().flat_map(|c| u32::from(c).to_le_bytes()));
    out
}

/// One reader test of the Python file: its name, the body it reads and the value it expects.
struct Reading {
    python: &'static str,
    body: Vec<u8>,
    want: Value,
}

fn reading(python: &'static str, body: &[u8], want: Value) -> Reading {
    Reading {
        python,
        body: body.to_vec(),
        want,
    }
}

fn readings() -> Vec<Reading> {
    let escape: &[u8] = br#""a\ud800b""#;
    let repaired = json!(format!("a{FFFD}b"));
    let bom_then_escape = [&[0xef, 0xbb, 0xbf][..], escape].concat();
    vec![
        reading(
            "TestLoadsBounded::test_an_escape_becomes_a_replacement_character",
            escape,
            repaired.clone(),
        ),
        reading(
            "TestLoadsBounded::test_whatever_json_loads_accepts_as_bytes[utf8-escape]",
            escape,
            repaired.clone(),
        ),
        reading(
            "TestLoadsBounded::test_whatever_json_loads_accepts_as_bytes[cesu8-bytes]",
            b"\"a\xed\xa0\x80b\"",
            repaired.clone(),
        ),
        reading(
            "TestLoadsBounded::test_whatever_json_loads_accepts_as_bytes[utf16]",
            &utf16_with_bom(r#""a\ud800b""#),
            repaired.clone(),
        ),
        reading(
            "TestLoadsBounded::test_whatever_json_loads_accepts_as_bytes[utf32]",
            &utf32_with_bom(r#""a\ud800b""#),
            repaired.clone(),
        ),
        reading(
            "TestLoadsBounded::test_whatever_json_loads_accepts_as_bytes[utf8-bom]",
            &bom_then_escape,
            repaired.clone(),
        ),
        reading(
            "TestWhatTheInterpreterDoes::test_json_loads_of_bytes_decodes_with_surrogatepass",
            b"\"a\xed\xa0\x80b\"",
            repaired,
        ),
        reading(
            "TestLoadsBounded::test_a_pair_of_escapes_stays_one_character",
            br#""\ud83d\ude00""#,
            json!("\u{1f600}"),
        ),
        reading(
            "TestWhatTheInterpreterDoes::test_a_valid_pair_of_escapes_is_one_character",
            br#""\ud83d\ude00""#,
            json!("\u{1f600}"),
        ),
        reading(
            "TestLoadsBounded::test_a_pair_in_the_wrong_order_is_two_replacements",
            br#""\ude00\ud83d""#,
            json!(FFFD.repeat(2)),
        ),
        reading(
            "TestLoadsBounded::test_a_high_surrogate_before_a_plain_escape",
            br#""\ud83d\u0041""#,
            json!(format!("{FFFD}A")),
        ),
        reading(
            "TestLoadsBounded::test_an_escaped_backslash_is_not_an_escape",
            br#""\\ud800""#,
            json!("\\ud800"),
        ),
        reading(
            "TestLoadsBounded::test_keys_and_nested_values",
            br#"{"k\ud800": ["v\udc00", {"x": "\udfff"}]}"#,
            json!({format!("k{FFFD}"): [format!("v{FFFD}"), {"x": FFFD}]}),
        ),
        reading(
            "TestLoadsBounded::test_the_apps_provider_reads_with_it[list]",
            br#"["a\ud800"]"#,
            json!([format!("a{FFFD}")]),
        ),
        reading(
            "TestLoadsBounded::test_the_apps_provider_reads_with_it[bytes]",
            br#"{"k": "\udc00"}"#,
            json!({"k": FFFD}),
        ),
        reading(
            "TestScrub::test_two_surrogate_code_points_in_a_row_are_not_joined[cesu8 high low]",
            b"\"\xed\xa0\xbd\xed\xb8\x80\"",
            json!(FFFD.repeat(2)),
        ),
        reading(
            "TestScrub::test_two_surrogate_code_points_in_a_row_are_not_joined[cesu8 low high]",
            b"\"\xed\xb8\x80\xed\xa0\xbd\"",
            json!(FFFD.repeat(2)),
        ),
    ]
}

#[test]
fn the_reader_repairs_what_the_python_tests_give_it() {
    for case in readings() {
        assert_eq!(
            loads_bounded(&case.body),
            Ok(case.want.clone()),
            "{}",
            case.python
        );
        if let Ok(text) = std::str::from_utf8(&case.body)
            && !text.starts_with('\u{feff}')
        {
            assert_eq!(
                loads_bounded_str(text),
                Ok(case.want.clone()),
                "{} as text",
                case.python
            );
        }
    }
}

#[test]
fn every_surrogate_code_point_becomes_one_replacement_character() {
    // TestScrub::test_every_surrogate_code_point_becomes_one_replacement_character
    let mut count = 0;
    for point in 0xd800..=0xdfffu32 {
        count += 1;
        assert_eq!(
            clean_code_points(&[0x61, point, 0x62]),
            format!("a{FFFD}b"),
            "{point:#x}"
        );
        for escape in [format!("{point:04x}"), format!("{point:04X}")] {
            let text = format!(r#""a\u{escape}b""#);
            assert_eq!(
                loads_bounded_str(&text),
                Ok(json!(format!("a{FFFD}b"))),
                "{text}"
            );
        }
    }
    assert_eq!(count, 2048);
}

#[test]
fn the_neighbours_of_the_range_are_text() {
    // TestScrub::test_the_neighbours_of_the_range_are_text
    for point in [0xd7ff, 0xe000, 0xffff, 0x10ffff, 0x1f600u32] {
        let expected = char::from_u32(point).expect("a scalar value").to_string();
        assert_eq!(clean_code_points(&[point]), expected, "{point:#x}");
    }
    for (escape, expected) in [
        (r#""\ud7ff""#, "\u{d7ff}"),
        (r#""\ue000""#, "\u{e000}"),
        (r#""\uffff""#, "\u{ffff}"),
        (r#""\ud83d\ude00""#, "\u{1f600}"),
    ] {
        assert_eq!(loads_bounded_str(escape), Ok(json!(expected)), "{escape}");
    }
}

#[test]
fn each_lone_one_is_replaced_and_not_the_whole_run() {
    // TestScrub::test_each_one_is_replaced_not_the_whole_run
    let expected = format!("{FFFD}{FFFD}x{FFFD}");
    assert_eq!(clean_code_points(&[0xd800, 0xd800, 0x78, 0xdc00]), expected);
    assert_eq!(
        loads_bounded_str(r#""\ud800\ud800x\udc00""#),
        Ok(json!(expected))
    );
}

#[test]
fn two_surrogate_code_points_in_a_row_are_not_joined() {
    // TestScrub::test_two_surrogate_code_points_in_a_row_are_not_joined. The CESU-8 form of the
    // same test is in `readings`, because a pair of escapes is joined by every JSON reader.
    assert_eq!(clean_code_points(&[0xd83d, 0xde00]), FFFD.repeat(2));
    assert_eq!(clean_code_points(&[0xde00, 0xd83d]), FFFD.repeat(2));
}

#[test]
fn fine_text_is_not_copied() {
    // TestScrub::test_fine_text_comes_back_as_the_same_object. The Python object is the same
    // one when nothing was repaired. The text pass borrows its input in that case.
    for text in [
        "",
        "plain ascii",
        "中文 ünï ç ß",
        "emoji \u{1f600} \u{1f468}\u{200d}\u{1f469}",
        "\u{0}\n\t",
    ] {
        let literal = serde_json::to_string(text).expect("a JSON string");
        assert!(
            matches!(
                scrub_lone_surrogates_in_json_text(&literal),
                Ok(Cow::Borrowed(_))
            ),
            "{text:?}"
        );
    }
}

fn entries(value: &Value) -> Vec<(String, Value)> {
    value
        .as_object()
        .expect("an object")
        .iter()
        .map(|(key, item)| (key.clone(), item.clone()))
        .collect()
}

#[test]
fn keys_are_text_too_and_keep_their_order() {
    // TestScrub::test_keys_are_text_too_and_keep_their_order
    let value = loads_bounded_str(r#"{"first": 1, "k\ud800": 2, "last": 3}"#).expect("reads");
    assert_eq!(
        entries(&value),
        [
            ("first".to_owned(), json!(1)),
            (format!("k{FFFD}"), json!(2)),
            ("last".to_owned(), json!(3)),
        ]
    );
}

#[test]
fn two_keys_that_become_the_same_collapse_and_the_later_wins() {
    // TestScrub::test_two_keys_that_become_the_same_collapse_the_later_wins
    let value = loads_bounded_str(r#"{"\ud800": "one", "\ud801": "two"}"#).expect("reads");
    assert_eq!(entries(&value), [(FFFD.to_owned(), json!("two"))]);
}

#[test]
fn a_key_and_its_value_in_one_object_are_both_repaired() {
    // TestScrub::test_a_key_and_its_value_in_one_dict
    let value = loads_bounded_str(r#"{"k\ud800": "v\ud800"}"#).expect("reads");
    assert_eq!(
        entries(&value),
        [(format!("k{FFFD}"), json!(format!("v{FFFD}")))]
    );
}

#[test]
fn a_document_with_nothing_to_repair_is_equal_afterwards() {
    // TestScrub::test_a_document_with_nothing_to_repair_is_equal_afterwards
    let text = r#"{"a": ["x", {"b": "中文"}], "c": [[], {}], "d": null}"#;
    let plain: Value = serde_json::from_str(text).expect("plain JSON");
    assert_eq!(loads_bounded_str(text), Ok(plain));
}

#[test]
fn a_deep_document_costs_no_recursion() {
    // TestScrub::test_a_deep_document_costs_no_recursion. The text pass is a loop over the
    // bytes, so a document that is far deeper than the limit passes through it.
    let depth = 100_000;
    let document = format!(r#"{}"deep\ud800"{}"#, "[".repeat(depth), "]".repeat(depth));
    let repaired = scrub_lone_surrogates_in_json_text(&document).expect("scrubs");
    assert_eq!(repaired, document.replace(r"\ud800", r"\ufffd"));
}

#[test]
fn the_replacement_character_is_u_fffd() {
    // TestScrub::test_the_replacement_character_is_u_fffd
    assert_eq!(REPLACEMENT_CHARACTER, '\u{fffd}');
}

#[test]
fn the_depth_bound_and_the_errors_stay_what_they_were() {
    // TestLoadsBounded::test_the_depth_bound_is_still_there
    let over = MAX_JSON_NESTING + 1;
    let too_deep = format!("{}{}", "[".repeat(over), "]".repeat(over));
    assert_eq!(loads_bounded_str(&too_deep), Err(JsonError::TooDeep));
    let at_the_limit = format!(
        "{}{}",
        "[".repeat(MAX_JSON_NESTING),
        "]".repeat(MAX_JSON_NESTING)
    );
    assert!(loads_bounded_str(&at_the_limit).is_ok());

    // TestLoadsBounded::test_what_the_interpreter_cannot_read_is_a_valueerror_too
    let beyond = format!("{}{}", "[".repeat(3_000_000), "]".repeat(3_000_000));
    assert_eq!(loads_bounded_str(&beyond), Err(JsonError::TooDeep));

    // TestLoadsBounded::test_a_syntax_error_is_still_a_jsondecodeerror
    assert!(matches!(loads_bounded_str("{"), Err(JsonError::Syntax(_))));
}

const LOOPBACK: ([u8; 4], u16) = ([127, 0, 0, 1], 50_000);

/// The router on a queue that writes its snapshot to a file.
struct Rig {
    queue: Arc<TaskQueue>,
    app: Router,
    snapshot: PathBuf,
    _dir: TempDir,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let snapshot = dir.path().join("tasks.json");
        let clock = Arc::new(ManualClock::new(1_700_000_000.25));
        let queue = Arc::new(TaskQueue::new(10, Some(snapshot.clone()), clock.clone()));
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
            snapshot,
            _dir: dir,
        }
    }

    async fn post(&self, path: &str, content_type: &str, body: &[u8]) -> (StatusCode, String) {
        let mut request = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", "127.0.0.1:8081")
            .header("content-type", content_type)
            .header("content-length", body.len().to_string())
            .body(Body::from(body.to_vec()))
            .expect("a request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(LOOPBACK)));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 20).await.expect("a body");
        (parts.status, String::from_utf8_lossy(&bytes).into_owned())
    }

    fn snapshot(&self) -> Value {
        let text = std::fs::read_to_string(&self.snapshot).expect("the snapshot file");
        serde_json::from_str(&text).expect("the snapshot is JSON")
    }
}

#[tokio::test]
async fn a_task_created_by_json_is_stored_and_persisted_as_text() {
    // TestJsonBodies::test_a_task_created_by_json_is_stored_and_persisted_as_text
    let rig = Rig::new();
    let body = br#"{"task_id": "r845-created", "prompt": "a\ud800b \ud83d\ude00", "predefined_options": ["x\udfffy"], "header_label": "\ud800", "auto_resubmit_timeout": 0}"#;
    let (status, answer) = rig.post("/api/tasks", "application/json", body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let prompt = format!("a{FFFD}b \u{1f600}");
    let stored = rig.queue.get_task("r845-created").expect("the task");
    assert_eq!(stored.prompt, prompt);
    assert_eq!(
        json!(stored.predefined_options),
        json!([format!("x{FFFD}y")])
    );
    assert_eq!(stored.header_label.as_deref(), Some(FFFD));

    let snapshot = rig.snapshot();
    let on_disk = snapshot["tasks"]
        .as_array()
        .expect("tasks")
        .iter()
        .find(|entry| entry["task_id"] == "r845-created")
        .expect("the task is in the snapshot");
    assert_eq!(on_disk["prompt"], json!(prompt));
}

#[tokio::test]
async fn the_loop_ledger_keeps_being_persisted_after_a_submit_with_one() {
    // TestJsonBodies::test_the_loop_ledger_keeps_being_persisted_after_a_submit_with_one
    let rig = Rig::new();
    let mut task = NewTask::new("r845-loop-task", "p");
    task.predefined_options = Some(vec!["x".to_owned()]);
    task.auto_resubmit_timeout = 0;
    task.loop_id = Some("r845-loop".to_owned());
    task.iteration_label = Some("iter-1".to_owned());
    rig.queue.add_task(task).expect("the task is added");

    let form = format!(
        "feedback_text=t&selected_options={}",
        utf8_percent_encode(SELECTED, NON_ALPHANUMERIC)
    );
    let (status, answer) = rig
        .post(
            "/api/tasks/r845-loop-task/submit",
            "application/x-www-form-urlencoded",
            form.as_bytes(),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let snapshot = rig.snapshot();
    let rounds = snapshot["loop_history"]["r845-loop"]["rounds"]
        .as_array()
        .expect("the rounds of the loop");
    let last = rounds.last().expect("a round");
    assert_eq!(last["verdict"]["selected_options"], selected_repaired());
}

/// The Web UI that the tool waits on, reduced to what it asks: one task that is done, with the
/// text of the answer exactly as sent. A `serde_json::Value` cannot hold the escapes, so the
/// body is bytes.
async fn web_ui_that_answers(result: &str) -> u16 {
    let body =
        format!(r#"{{"success": true, "task": {{"status": "completed", "result": {result}}}}}"#);
    let router = Router::new()
        .route(
            "/api/health",
            get(|| async {
                axum::Json(json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")}))
            }),
        )
        .route(
            "/api/tasks/{id}",
            get(move || {
                let body = body.clone();
                async move { ([(header::CONTENT_TYPE, "application/json")], body) }
            }),
        )
        .route(
            "/api/events",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("an address").port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    port
}

struct Quiet;

impl CallPeer for Quiet {
    fn log_info(&self, _message: &str, _extra: Map<String, Value>) {}

    fn progress(&self, _progress: f64, _message: &str) {}

    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

struct NoPush;

impl NewTaskNotifier for NoPush {
    fn new_task(&self, _task: &PushedTask<'_>) {}

    fn retract(&self, _task_id: &str, _timeout: Option<Duration>) {}

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

fn quick() -> Timings {
    let ms = Duration::from_millis;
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

/// `_wait_for`: what `wait_for_task_completion` returns when the Web UI answers with `result`.
async fn wait_for(result: &str) -> Value {
    let port = web_ui_that_answers(result).await;
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.web_ui.http_max_retries = 0;
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    let config = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let http = WebClient::new().expect("an HTTP client");
    let service = FeedbackService::new(FeedbackParts {
        provider: Arc::new(
            AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("a provider"),
        ),
        http,
        config,
        env,
        notifier: Arc::new(NoPush),
        images: Arc::new(PassThrough),
        timings: quick(),
    });
    let ctx = CallContext {
        peer: Arc::new(Quiet),
        cancel: Cancel::never(),
    };
    service
        .wait_for_task_completion("r845", 5, &ctx)
        .await
        .unwrap_or_else(|_| panic!("the wait ends with the answer"))
}

#[tokio::test]
async fn the_result_the_wait_returns_can_be_encoded() {
    // TestTheToolResult::test_the_result_the_wait_returns_can_be_encoded
    let result = wait_for(POISONED).await;
    assert_eq!(result["user_input"], json!(format!("typed {FFFD} here")));
    assert_eq!(
        result["selected_options"],
        json!(["ok", format!("a{FFFD}b")])
    );
    assert_eq!(
        result["images"][0]["filename"],
        json!(format!("x{FFFD}.png"))
    );
    serde_json::to_vec(&result).expect("the result is written as UTF-8 JSON");
}

#[tokio::test]
async fn the_content_blocks_survive_the_serialisation_of_the_transport() {
    // TestTheToolResult::test_the_content_blocks_go_through_the_stdio_writers_serialisation
    let result = wait_for(POISONED).await;
    let settings = SuffixSettings {
        default: String::new(),
        presets: Vec::new(),
    };
    let blocks = parse_structured_response(&result, &settings, None, None)
        .unwrap_or_else(|_| panic!("the answer becomes content blocks"));
    let sent: Vec<Value> = blocks
        .iter()
        .map(|block| {
            let wire = serde_json::to_string(&block.to_value()).expect("a block is written");
            serde_json::from_str(&wire).expect("the written block is JSON")
        })
        .collect();
    let text = sent
        .iter()
        .find(|block| block["type"] == "text")
        .and_then(|block| block["text"].as_str())
        .expect("a text block");
    assert!(text.contains(&format!("- ok\n- a{FFFD}b")), "{text}");
    assert!(text.contains(&format!("typed {FFFD} here")), "{text}");
    assert!(text.contains(&format!("x{FFFD}.png")), "{text}");
    assert!(
        blocks
            .iter()
            .any(|block| matches!(block, ContentBlock::Image { .. }))
    );
}

#[tokio::test]
async fn a_result_without_any_is_returned_as_it_came() {
    // TestTheToolResult::test_a_result_without_any_is_returned_as_it_came
    let sent = r#"{"user_input": "中文 \ud83d\ude00", "selected_options": ["a"]}"#;
    let result = wait_for(sent).await;
    assert_eq!(
        result,
        json!({"user_input": "中文 \u{1f600}", "selected_options": ["a"]})
    );
}
