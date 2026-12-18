//! Mirrors of the cases of `tests/test_server_functions.py` that a Rust program can run.
//!
//! The Python file calls the functions of `server.py` with mocks in place of the HTTP client, the
//! service manager and the notifier. Here the Web UI is a real socket on a loopback port, and
//! the tool service is the one that the binary uses. Each test names the Python cases that it
//! locks. The assertion is the same or stronger.
//!
//! Where the cases are locked elsewhere:
//!
//! - `TestWaitForTaskCompletionExtended::test_task_completed` and `test_task_404_returns_resubmit`
//!   are `a_completed_task_is_returned_after_one_request` and
//!   `a_404_returns_the_resubmit_prompt_after_one_request` in `gap_mcp_wait.rs`.
//! - The answer shapes, the images and the message cleaning are recorded against Python in the
//!   vectors `mcp_options`, `mcp_response` and `mcp_prompts`. The tests here run the Python
//!   inputs of the file through the same functions.
//! - The service manager, its port checks, its start and stop, and `update_web_content` are
//!   locked by `service_manager.rs`, `service_client.rs`, `service_real.rs`, `gap_mcp_service.rs`
//!   and the vectors `service_client` and `service_spawn`.
//! - The notifier cases are locked by the scenarios `mcp_notify_*` and the vector `mcp_notifier`.
//!
//! Python cases that have no Rust form:
//!
//! - The six cases that only look whether a name exists, can be called, or is the logger:
//!   `test_wait_for_task_completion_exists`, `test_ensure_web_ui_running_exists`,
//!   `test_launch_feedback_ui_exists`, `test_logger_exists`, `test_ensure_web_ui_running_callable`
//!   and `test_wait_for_task_completion_callable`. The binary would not link without the
//!   functions. The seventh, `test_interactive_feedback_exists`, is locked by the scenario
//!   `mcp_tools_list`, which lists the tool.
//! - `FeedbackServiceContext`, the singleton of `ServiceManager`, the cached HTTP clients, the
//!   cached configuration and its callbacks, and the global task queue are dropped.
//!   `api/service-client.md` and `api/tasks.md` say why.
//! - `launch_feedback_ui` is folded into `FeedbackService::run`. The tests below go through the
//!   tool call instead, which is the only way in.
//! - `TestMain::test_retry_then_exit`: the retry loop of `main` is not ported (`api/mcp.md`).
//! - `test_close_orphan_helper_reraises_cancelled_error` calls a private helper. A cancelled call
//!   is locked by `cancelling_the_call_closes_the_task_and_answers_nothing` in
//!   `mcp_feedback_flow.rs`.

mod gap_mcp_support;

use ai_intervention_agent::config::Config;
use ai_intervention_agent::mcp::feedback::{Interrupt, Timings, ToolFailure};
use ai_intervention_agent::mcp::options::{
    InputError, MAX_MESSAGE_LENGTH, MAX_OPTION_LENGTH, validate_input_with_defaults,
};
use ai_intervention_agent::mcp::response::{
    ContentBlock, SuffixSettings, parse_structured_response,
};
use ai_intervention_agent::mcp::settings::FeedbackSettings;
use ai_intervention_agent::mcp::urls::get_target_host;
use ai_intervention_agent::mcp::webui::WebUiError;
use gap_mcp_support::{
    Built, Events, FakeUi, Get, Reply, Rig, Step, Tasks, build, closed_port, fast, text,
};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

// ---------------------------------------------------------------------------------------------
// validate_input
// ---------------------------------------------------------------------------------------------

fn validate(message: &str, options: &[Value]) -> (String, Vec<String>) {
    let cleaned =
        validate_input_with_defaults(&json!(message), Some(options)).expect("the input is valid");
    (cleaned.message, cleaned.options)
}

#[test]
fn a_normal_message_and_its_options_pass_unchanged() {
    // TestValidateInput::test_validate_normal_message
    let (message, options) = validate("正常消息", &[json!("选项1"), json!("选项2")]);
    assert_eq!(message, "正常消息");
    assert_eq!(options, ["选项1", "选项2"]);
}

#[test]
fn an_empty_message_is_valid() {
    // TestValidateInput::test_validate_empty_message
    let (message, options) = validate("", &[]);
    assert_eq!(message, "");
    assert!(options.is_empty());
}

#[test]
fn a_message_over_the_limit_is_cut() {
    // TestValidateInput::test_validate_long_message_truncation. Python only asks for a shorter
    // text. The cut is at the limit, then the mark.
    let long = "测".repeat(MAX_MESSAGE_LENGTH + 1000);
    let (message, _) = validate(&long, &[]);
    assert!(message.chars().count() < MAX_MESSAGE_LENGTH + 1000);
    assert!(message.starts_with(&"测".repeat(MAX_MESSAGE_LENGTH)));
}

#[test]
fn options_that_are_not_text_are_dropped_and_the_order_stays() {
    // TestValidateInput::test_validate_options_filtering
    let mixed = [
        json!("有效选项"),
        json!(123),
        Value::Null,
        json!("另一个选项"),
    ];
    let (_, options) = validate("消息", &mixed);
    assert_eq!(options, ["有效选项", "另一个选项"]);
}

#[test]
fn an_option_over_the_limit_is_cut() {
    // TestValidateInput::test_validate_long_option_truncation. Python checks the length only when
    // an option is left. One must be left.
    let long = "x".repeat(MAX_OPTION_LENGTH + 500);
    let (_, options) = validate("msg", &[json!(long)]);
    assert_eq!(options.len(), 1);
    assert!(options[0].chars().count() < MAX_OPTION_LENGTH + 500);
}

#[test]
fn the_limits_are_positive_numbers() {
    // TestServerConstants::test_max_message_length and test_max_option_length, with the values
    // of `server_config.py`.
    assert_eq!(MAX_MESSAGE_LENGTH, 1_000_000);
    assert_eq!(MAX_OPTION_LENGTH, 10_000);
}

#[test]
fn unicode_text_is_kept() {
    // TestServerFinalPush::test_validate_input_unicode
    let message = "中文 日本語 한국어 العربية";
    let options = [json!("选项 🎉"), json!("オプション 💡")];
    let (cleaned, kept) = validate(message, &options);
    assert!(cleaned.contains("中文"));
    assert_eq!(cleaned, message);
    assert_eq!(kept, ["选项 🎉", "オプション 💡"]);
}

#[test]
fn no_options_stay_no_options() {
    // TestServerValidateInputAdvanced::test_validate_with_empty_options
    let (_, options) = validate("消息", &[]);
    assert!(options.is_empty());
}

#[test]
fn a_missing_message_is_refused() {
    // TestServerValidateInputAdvanced::test_validate_with_none_message. Python raises
    // `ValueError`.
    let refused = validate_input_with_defaults(&Value::Null, Some(&[]));
    assert_eq!(refused.unwrap_err(), InputError::MessageRequired);
}

#[test]
fn numbers_are_not_options() {
    // TestServerValidateInputAdvanced::test_validate_with_numeric_option. They are dropped, not
    // turned into text.
    let (_, options) = validate("消息", &[json!(123), json!(456)]);
    assert!(options.is_empty());
}

#[test]
fn special_characters_pass_as_text() {
    // TestServerAsyncFunctions::test_validate_input_with_special_chars
    let message = "测试 <script>alert('xss')</script> & 特殊字符";
    let options = [json!("选项 <b>粗体</b>"), json!("选项 &amp;")];
    let (cleaned, kept) = validate(message, &options);
    assert_eq!(cleaned, message);
    assert_eq!(kept.len(), 2);
}

// ---------------------------------------------------------------------------------------------
// parse_structured_response
// ---------------------------------------------------------------------------------------------

/// The suffix of the default configuration, as Python reads it when it parses an answer.
fn suffix() -> SuffixSettings {
    let settings = FeedbackSettings::from_config(&Config::default().feedback);
    SuffixSettings {
        default: settings.prompt_suffix,
        presets: settings.prompt_suffix_presets,
    }
}

fn parse(response: Value) -> Vec<ContentBlock> {
    parse_structured_response(&response, &suffix(), None, None).expect("the answer is parsed")
}

fn texts(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text(text) => Some(text.as_str()),
            ContentBlock::Image { .. } => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn has_text(blocks: &[ContentBlock]) -> bool {
    blocks
        .iter()
        .any(|block| matches!(block, ContentBlock::Text(_)))
}

#[test]
fn a_standard_answer_gives_text() {
    // TestParseStructuredResponse::test_parse_standard_response
    let blocks = parse(json!({
        "user_input": "用户输入内容",
        "selected_options": ["选项A", "选项B"],
        "images": [],
    }));
    assert!(!blocks.is_empty());
    assert!(has_text(&blocks));
    let all = texts(&blocks);
    assert!(all.contains("用户输入内容"));
    assert!(all.contains("选项A") && all.contains("选项B"));
}

#[test]
fn an_answer_with_options_only_gives_text() {
    // TestParseStructuredResponse::test_parse_response_with_options_only, and
    // TestServerFinalPush::test_parse_response_only_options
    let blocks = parse(json!({"user_input": "", "selected_options": ["确认"], "images": []}));
    assert!(texts(&blocks).contains("确认"));
    let blocks = parse(json!({
        "user_input": "",
        "selected_options": ["选项1", "选项2", "选项3"],
        "images": [],
    }));
    assert!(!blocks.is_empty());
    let all = texts(&blocks);
    assert!(all.contains("选项1") && all.contains("选项2") && all.contains("选项3"));
}

#[test]
fn an_answer_with_an_image_gives_the_image_and_text() {
    // TestParseStructuredResponse::test_parse_response_with_images
    let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let blocks = parse(json!({
        "user_input": "带图片的反馈",
        "selected_options": [],
        "images": [{"data": data, "mimeType": "image/png"}],
    }));
    assert!(!blocks.is_empty());
    assert!(has_text(&blocks));
    let image = blocks
        .iter()
        .find_map(|block| match block {
            ContentBlock::Image { data, mime_type } => Some((data.as_str(), mime_type.as_str())),
            ContentBlock::Text(_) => None,
        })
        .expect("an image block");
    assert_eq!(image.1, "image/png");
    assert_eq!(image.0, data);
}

#[test]
fn an_empty_answer_is_still_parsed() {
    // TestParseStructuredResponse::test_parse_empty_response, and
    // TestServerAsyncFunctions::test_parse_structured_response_empty_input
    let blocks = parse(json!({"user_input": "", "selected_options": [], "images": []}));
    assert!(
        blocks
            .iter()
            .all(|block| matches!(block, ContentBlock::Text(_)))
    );
}

#[test]
fn an_answer_in_the_old_format_gives_its_text() {
    // TestParseStructuredResponse::test_parse_legacy_response
    let blocks = parse(json!({"interactive_feedback": "旧格式的反馈内容"}));
    assert!(texts(&blocks).contains("旧格式的反馈内容"));
}

#[test]
fn newlines_tabs_and_mixed_text_are_kept() {
    // TestServerParseResponseAdvanced: test_parse_with_newlines, test_parse_with_tabs and
    // test_parse_mixed_content
    let blocks = parse(json!({
        "user_input": "第一行\n第二行\n第三行",
        "selected_options": [],
        "images": [],
    }));
    assert!(texts(&blocks).contains("第一行\n第二行\n第三行"));
    let blocks =
        parse(json!({"user_input": "列1\t列2\t列3", "selected_options": [], "images": []}));
    assert!(texts(&blocks).contains("列1\t列2\t列3"));
    let blocks = parse(json!({
        "user_input": "Text with 中文 and émojis 🎉",
        "selected_options": ["Option 选项"],
        "images": [],
    }));
    let all = texts(&blocks);
    assert!(all.contains("Text with 中文 and émojis 🎉") && all.contains("Option 选项"));
}

#[test]
fn several_options_are_all_in_the_text() {
    // TestServerAsyncFunctions::test_parse_structured_response_with_multiple_options
    let blocks = parse(json!({
        "user_input": "测试多选项",
        "selected_options": ["选项1", "选项2", "选项3"],
        "images": [],
    }));
    assert!(texts(&blocks).contains("选项"));
}

// ---------------------------------------------------------------------------------------------
// get_target_host, the prompts and the content blocks
// ---------------------------------------------------------------------------------------------

#[test]
fn a_wildcard_address_is_reached_through_localhost() {
    // TestGetTargetHost: test_ipv4_any_to_localhost and test_ipv6_any_to_localhost
    assert_eq!(get_target_host("0.0.0.0"), "localhost");
    assert_eq!(get_target_host("::"), "localhost");
}

#[test]
fn an_ordinary_address_stays() {
    // TestGetTargetHost::test_normal_host_unchanged
    assert_eq!(get_target_host("127.0.0.1"), "127.0.0.1");
}

#[test]
fn the_default_prompts_tell_the_ai_what_to_do() {
    // TestServerAsyncFunctions::test_get_feedback_prompts. The oracle's default resubmit_prompt
    // named the tool. The default of this server is the text of the owner's own configuration:
    // the resubmit_prompt says that the user is away and the work goes on, and the prompt_suffix
    // that goes after every answer names the MCP server through which the AI asks.
    // `config_template_defaults.rs` checks that the template says the same.
    let settings = FeedbackSettings::from_config(&Config::default().feedback);
    assert!(settings.resubmit_prompt.contains("不要结束任务"));
    assert!(settings.prompt_suffix.contains("ai-intervention-agent"));
    assert!(settings.prompt_suffix.contains("禁止使用子代理"));
}

#[test]
fn the_blocks_are_what_the_protocol_calls_text_and_image() {
    // TestContentTypes: test_text_content_creation and test_image_content_creation
    let block = ContentBlock::Text("测试文本".to_owned());
    assert_eq!(
        block.to_value(),
        json!({"type": "text", "text": "测试文本"})
    );
    let block = ContentBlock::Image {
        data: "base64data".to_owned(),
        mime_type: "image/png".to_owned(),
    };
    assert_eq!(
        block.to_value(),
        json!({"type": "image", "data": "base64data", "mimeType": "image/png"})
    );
}

// ---------------------------------------------------------------------------------------------
// wait_for_task_completion
// ---------------------------------------------------------------------------------------------

/// A Web UI that refuses the event stream, so that the wait has the poll only. The Python tests
/// make `stream` raise for the same reason.
async fn polled(timings: Timings) -> (FakeUi, Built) {
    let ui = FakeUi::start().await;
    let built = build(ui.port, timings, |_| {});
    ui.events_are(Events::Status(500));
    (ui, built)
}

async fn finished(wait: JoinHandle<Result<Value, Interrupt>>) -> Value {
    wait.await
        .expect("the wait did not panic")
        .expect("the wait ended")
}

fn recovered() -> Value {
    json!({"user_input": "recovered"})
}

#[tokio::test]
async fn a_request_that_breaks_does_not_end_the_wait() {
    // TestWaitForTaskCompletionExtended::test_request_exception_continues. Python raises a
    // `ConnectError` on the first request. Here the first answer breaks off in its body.
    let (ui, built) = polled(fast()).await;
    ui.script_gets([Get::Broken]);
    ui.tasks_are(Tasks::Completed(recovered()));
    let result = finished(built.spawn_wait("t-flaky", 10)).await;
    assert_eq!(result["user_input"], "recovered");
    assert!(ui.hits("GET", "/api/tasks/t-flaky") >= 2);
}

#[tokio::test]
async fn an_answer_with_another_status_does_not_end_the_wait() {
    // TestWaitForTaskCompletionExtended::test_non_200_continues
    let (ui, built) = polled(fast()).await;
    ui.script_gets([Get::Reply(Reply::Json(500, json!({"success": false})))]);
    ui.tasks_are(Tasks::Completed(json!({"user_input": "ok"})));
    let result = finished(built.spawn_wait("t-retry", 10)).await;
    assert_eq!(result["user_input"], "ok");
    assert!(ui.hits("GET", "/api/tasks/t-retry") >= 2);
}

#[tokio::test]
async fn an_answer_that_is_not_json_does_not_end_the_wait() {
    // TestWaitForTaskCompletionExtended::test_invalid_json_continues
    let (ui, built) = polled(fast()).await;
    ui.script_gets([Get::Reply(Reply::Text(200, "not json".to_owned()))]);
    ui.tasks_are(Tasks::Completed(json!({"user_input": "ok"})));
    let result = finished(built.spawn_wait("t-json", 10)).await;
    assert_eq!(result["user_input"], "ok");
    assert!(ui.hits("GET", "/api/tasks/t-json") >= 2);
}

#[tokio::test]
async fn an_answer_that_is_not_an_object_does_not_end_the_wait() {
    // TestWaitForTaskCompletionExtended::test_non_dict_response_continues
    let (ui, built) = polled(fast()).await;
    ui.script_gets([Get::Reply(Reply::Json(200, json!("string response")))]);
    ui.tasks_are(Tasks::Completed(json!({"user_input": "ok"})));
    let result = finished(built.spawn_wait("t-type", 10)).await;
    assert_eq!(result["user_input"], "ok");
    assert!(ui.hits("GET", "/api/tasks/t-type") >= 2);
}

#[tokio::test]
async fn a_wait_that_runs_out_returns_the_resubmit_text_and_closes_the_task_once() {
    // TestWaitForTaskCompletionExtended::test_timeout_returns_resubmit, and
    // TestGhostTaskCleanupOnTimeout::test_timeout_path_calls_close_endpoint. Python asks for at
    // least one close. The docstring says once.
    let (ui, built) = polled(fast()).await;
    ui.tasks_are(Tasks::Pending);
    let result = finished(built.spawn_wait("t-orphan", 2)).await;
    assert!(result.get("text").is_some(), "{result}");
    assert_eq!(ui.hits("POST", "/api/tasks/t-orphan/close"), 1);
    assert_eq!(ui.closed(), ["t-orphan"]);
}

#[tokio::test]
async fn a_task_that_was_answered_is_not_closed() {
    // TestGhostTaskCleanupOnTimeout::test_completed_path_does_not_call_close. Closing it would
    // race with the answer.
    let (ui, built) = polled(fast()).await;
    ui.tasks_are(Tasks::Completed(
        json!({"user_input": "done", "selected_options": []}),
    ));
    let result = finished(built.spawn_wait("t-done", 5)).await;
    assert_eq!(result["user_input"], "done");
    assert_eq!(ui.hits("POST", "/api/tasks"), 0);
    assert!(ui.closed().is_empty());
}

#[tokio::test]
async fn a_task_that_the_web_ui_lost_is_not_closed() {
    // TestGhostTaskCleanupOnTimeout::test_404_path_does_not_call_close
    let (ui, built) = polled(fast()).await;
    ui.tasks_are(Tasks::Missing);
    let result = finished(built.spawn_wait("t-gone", 5)).await;
    assert!(result.get("text").is_some(), "{result}");
    assert_eq!(ui.hits("POST", "/api/tasks"), 0);
}

#[tokio::test]
async fn a_close_that_fails_does_not_change_what_the_wait_returns() {
    // TestGhostTaskCleanupOnTimeout::test_close_endpoint_failure_does_not_propagate. Python
    // raises a `ConnectError` in the close. Here the answer to the close breaks off in its body.
    let (ui, built) = polled(fast()).await;
    ui.tasks_are(Tasks::Pending);
    ui.answer("POST", "/api/tasks/", Reply::Broken);
    let result = finished(built.spawn_wait("t-down", 2)).await;
    assert!(result.get("text").is_some(), "{result}");
    assert!(ui.hits("POST", "/api/tasks/t-down/close") >= 1);
}

#[tokio::test]
async fn a_503_while_polling_does_not_close_a_task_that_is_answered_next() {
    // TestRetryFetchBeforeClose::test_transient_503_does_not_close_a_completed_task
    let (ui, built) = polled(fast()).await;
    let answer = json!({"user_input": "辛辛苦苦填的反馈", "selected_options": ["yes"]});
    ui.script_gets([Get::Reply(Reply::Text(503, "bad gateway".to_owned()))]);
    ui.tasks_are(Tasks::Completed(answer.clone()));
    let result = finished(built.spawn_wait("t-jitter", 3)).await;
    assert_eq!(result, answer);
    assert_eq!(ui.hits("POST", "/api/tasks"), 0);
    assert!(ui.hits("GET", "/api/tasks/t-jitter") >= 2);
}

#[tokio::test]
async fn a_retry_that_still_finds_no_answer_closes_the_task() {
    // TestRetryFetchBeforeClose::test_retry_still_failing_falls_back_to_close
    let mut timings = fast();
    timings.fetch_retry_backoff = vec![0.0];
    let (ui, built) = polled(timings).await;
    ui.tasks_are(Tasks::Pending);
    let result = finished(built.spawn_wait("t-still-pending", 2)).await;
    assert!(result.get("text").is_some(), "{result}");
    assert_eq!(ui.closed(), ["t-still-pending"]);
}

#[tokio::test]
async fn an_answer_that_is_there_at_once_is_fetched_once_and_nothing_is_retried() {
    // TestRetryFetchBeforeClose::test_retry_does_not_fire_when_result_already_present
    let (ui, built) = polled(fast()).await;
    let answer = json!({"user_input": "first", "selected_options": []});
    ui.tasks_are(Tasks::Completed(answer.clone()));
    let result = finished(built.spawn_wait("t-done", 5)).await;
    assert_eq!(result, answer);
    assert_eq!(ui.hits("POST", "/api/tasks"), 0);
    assert_eq!(ui.hits("GET", "/api/tasks/t-done"), 1);
}

#[tokio::test]
async fn an_answer_that_comes_back_during_the_retries_is_returned_and_the_task_stays() {
    // TestRetryBackoffSequence::test_retry_recovers_after_multiple_jitters. Python lets three
    // requests fail (two polls and the probe at the deadline), and the first retry gets the
    // answer. The poll of this wait is faster, so the Web UI fails every request until the
    // deadline is past, and the last of five retries finds the answer. The task is not closed.
    let mut timings = fast();
    timings.fetch_retry_backoff = vec![0.0, 0.0, 0.0, 0.0, 0.6];
    let (ui, built) = polled(timings).await;
    let answer = json!({"user_input": "持续抖动后救回的反馈", "selected_options": []});
    ui.answer(
        "GET",
        "/api/tasks/",
        Reply::Text(503, "transient jitter".to_owned()),
    );
    let started = ui.seconds();
    let wait = built.spawn_wait("t-r165-jitter", 3);
    ui.until("the deadline is past", |ui| ui.seconds() >= started + 3.2)
        .await;
    ui.forget_answers();
    ui.tasks_are(Tasks::Completed(answer.clone()));
    let result = finished(wait).await;
    assert_eq!(result, answer);
    assert_eq!(ui.hits("POST", "/api/tasks"), 0);
    assert!(ui.closed().is_empty());
    assert!(ui.hits("GET", "/api/tasks/t-r165-jitter") >= 4);
}

#[test]
fn the_pauses_before_the_retries_start_at_zero_and_grow() {
    // TestRetryBackoffSequence::test_backoff_sequence_starts_with_zero, on the real values.
    let pauses = Timings::default().fetch_retry_backoff;
    assert!(!pauses.is_empty());
    assert_eq!(pauses[0], 0.0);
    assert!(pauses.len() >= 3);
    for pair in pauses.windows(2) {
        assert!(pair[1] > pair[0], "{pauses:?}");
    }
    assert_eq!(pauses, [0.0, 0.1, 0.25, 0.5, 1.0]);
}

// ---------------------------------------------------------------------------------------------
// interactive_feedback and launch_feedback_ui
// ---------------------------------------------------------------------------------------------

fn message() -> Value {
    json!({"message": "test prompt"})
}

#[tokio::test]
async fn an_answer_with_text_and_options_comes_back_as_text() {
    // TestInteractiveFeedback::test_success_structured_response, and
    // TestLaunchFeedbackUIExtended::test_success_flow
    let rig = Rig::new().await;
    let blocks = rig
        .answered(json!({"user_input": "hello", "selected_options": ["A"]}))
        .await;
    assert!(has_text(&blocks));
    let all = texts(&blocks);
    assert!(all.contains("hello") && all.contains('A'));
}

#[tokio::test]
async fn an_answer_that_is_only_text_is_shown_as_it_is() {
    // TestInteractiveFeedback::test_success_text_only_result
    let rig = Rig::new().await;
    let blocks = rig.answered(json!({"text": "请重新调用工具"})).await;
    assert!(!blocks.is_empty());
    match &blocks[0] {
        // Python only asks that the text is in the block. It is the whole block.
        ContentBlock::Text(shown) => assert_eq!(shown, "请重新调用工具"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_answer_in_the_old_format_is_shown() {
    // TestInteractiveFeedback::test_success_legacy_format
    let rig = Rig::new().await;
    let blocks = rig
        .answered(json!({"interactive_feedback": "old response"}))
        .await;
    match &blocks[0] {
        // Python only asks that the text is in the block. The old text leads it, and a dict that
        // was printed as a whole would not.
        ContentBlock::Text(shown) => assert!(shown.starts_with("old response"), "{shown}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_answer_with_unknown_keys_is_still_text() {
    // TestInteractiveFeedback::test_success_fallback_dict, and test_fallback_dict_with_text_field
    // Python only asks for a text block. The first is the dict as Python prints it, and the
    // second is its `text` field, each followed by the suffix.
    let rig = Rig::new().await;
    let blocks = rig.answered(json!({"unknown_key": "value"})).await;
    match &blocks[0] {
        ContentBlock::Text(shown) => {
            assert!(shown.starts_with("{'unknown_key': 'value'}"), "{shown}");
        }
        other => panic!("{other:?}"),
    }
    let blocks = rig
        .answered(json!({"text": "fallback", "extra": true}))
        .await;
    assert!(!blocks.is_empty());
    match &blocks[0] {
        ContentBlock::Text(shown) => assert!(shown.starts_with("fallback"), "{shown}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_answer_that_is_a_string_is_still_text() {
    // TestInteractiveFeedback::test_success_string_result
    let rig = Rig::new().await;
    let blocks = rig.answered(json!("simple string")).await;
    match &blocks[0] {
        ContentBlock::Text(shown) => assert!(shown.starts_with("simple string"), "{shown}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_answer_with_an_image_gives_the_image_first_and_one_text() {
    // TestInteractiveFeedback::test_success_with_images
    let one_pixel_png = concat!(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGA",
        "WjR9awAAAABJRU5ErkJggg=="
    );
    let rig = Rig::new().await;
    let blocks = rig
        .answered(json!({
            "user_input": "see image",
            "selected_options": [],
            "images": [{"data": one_pixel_png, "mimeType": "image/png"}],
        }))
        .await;
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    match &blocks[0] {
        ContentBlock::Image { data, mime_type } => {
            assert_eq!(mime_type, "image/png");
            assert_eq!(data, one_pixel_png);
        }
        other => panic!("{other:?}"),
    }
    match &blocks[1] {
        ContentBlock::Text(shown) => assert!(shown.contains("用户输入: see image"), "{shown}"),
        other => panic!("{other:?}"),
    }
}

/// The text that the first failed call of a process shows: the resubmit sentence, as before.
async fn first_failure(rig: &Rig) -> Vec<ContentBlock> {
    rig.call_with(message())
        .await
        .expect("the call returned content")
}

#[tokio::test]
async fn a_refused_task_gives_the_resubmit_text_whatever_the_body_says() {
    // TestInteractiveFeedback: test_add_task_non_200, test_add_task_non_200_invalid_json_with_text,
    // test_add_task_non_200_non_dict_json and test_add_task_non_200_invalid_json_text_fail.
    // TestLaunchFeedbackUIExtended: test_api_non_200_dict_json, test_api_non_200_non_dict_json,
    // test_api_non_200_invalid_json and test_api_non_200_invalid_json_no_text. A body that
    // cannot be read is an answer that breaks off.
    let bodies = [
        Reply::Json(500, json!({"error": "server down"})),
        Reply::Text(500, "Internal Error".to_owned()),
        Reply::Json(500, json!("string payload")),
        Reply::Broken,
    ];
    for reply in bodies {
        let rig = Rig::new().await;
        rig.ui.answer("POST", "/api/tasks", reply.clone());
        let blocks = first_failure(&rig).await;
        assert_eq!(text(&blocks), rig.resubmit_prompt(), "{reply:?}");
    }
}

#[tokio::test]
async fn a_web_ui_that_cannot_be_reached_gives_the_resubmit_text() {
    // TestInteractiveFeedback::test_add_task_connection_error, and
    // TestLaunchFeedbackUIExtended::test_api_connection_error
    let rig = Rig::new().await;
    rig.point_at(closed_port());
    let blocks = first_failure(&rig).await;
    assert_eq!(text(&blocks), rig.resubmit_prompt());
}

#[tokio::test]
async fn a_web_ui_that_cannot_be_started_gives_the_resubmit_text() {
    // TestInteractiveFeedback::test_generic_exception_returns_resubmit. Python makes
    // `ensure_web_ui_running` raise `RuntimeError("crash")`.
    let rig = Rig::new().await;
    rig.provider.set(Step::Fail(WebUiError {
        class: Some("RuntimeError"),
        message: "crash".to_owned(),
    }));
    let blocks = first_failure(&rig).await;
    assert_eq!(text(&blocks), rig.resubmit_prompt());
}

#[tokio::test]
async fn an_answer_that_is_an_error_gives_the_resubmit_text() {
    // TestInteractiveFeedback::test_task_error_returns_resubmit, and
    // TestLaunchFeedbackUIExtended::test_task_error_result
    let rig = Rig::new().await;
    let blocks = rig.answered(json!({"error": "timeout"})).await;
    assert_eq!(text(&blocks), rig.resubmit_prompt());
}

#[tokio::test]
async fn a_message_that_is_not_text_is_refused() {
    // TestLaunchFeedbackUIExtended::test_value_error. Python raises `ValidationError` for a
    // number. The tool call is refused before a task exists.
    let rig = Rig::new().await;
    let refused = rig.call_with(json!({"message": 123})).await;
    assert!(
        matches!(refused, Err(ToolFailure::Invalid(_))),
        "{refused:?}"
    );
    assert!(rig.ui.posted().is_empty());
}

#[tokio::test]
async fn a_call_asks_the_provider_once_and_posts_the_task_once() {
    // TestInteractiveFeedback::test_reuses_async_client_for_health_check_and_task_post. Python
    // hands one HTTP client to the check of the Web UI and to the post of the task, and counts
    // how often it is created. The service has one client for good, so what is left to show is
    // that a call makes one request to the provider and one post.
    let rig = Rig::new().await;
    rig.answered(json!({"user_input": "ok"})).await;
    assert_eq!(rig.provider.ensured(), 1);
    assert_eq!(rig.ui.posted().len(), 1);
}
