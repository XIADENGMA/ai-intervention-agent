//! Mirror of `tests/test_diagnostic_event_log_r40.py`: the `event=name key=value` lines of the
//! tool call, and the way an event line travels through the log pipeline.
//!
//! Python patches the logger of `server_feedback` and reads the calls of `event`. Here the lines
//! are `tracing` events, and a test reads them with the scoped capture of `gap_mcp_support`.
//!
//! Python cases that other locks hold, or that have no Rust form:
//!
//! - The ten cases of `TestEnhancedLoggerFormatEventValue` and the three of
//!   `TestEnhancedLoggerEventMethod` that read the text of a line are held by the vector
//!   `logging_event` (values, lines and every code point), which replays in
//!   `vectors_logging_event.rs`. `test_complex_object_uses_repr` prints a Python dict, and a Rust
//!   event takes no such value.
//! - `TestServerBootBanner::test_main_emits_server_boot_event_with_required_fields` reads the one
//!   warning of `main()`. The recorded MCP scenario `mcp_resources_read_info` holds that line,
//!   because the info resource lists it as the only entry of the log ring, at level 30. The
//!   harness strips ` python=...` from the text, and the Rust line has no such field, because no
//!   Python runs.
//!
//! The two cases of `TestInteractiveFeedbackEventLog` and the one of the pipeline are below. The
//! tests of the two events of the wait stage (`reason=timeout_or_task_lost` and the cut error)
//! have no Python test. They lock lines that Python writes, which the Rust tool did not write
//! until this slice added them.

mod gap_mcp_support;

use std::io;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::logging::{
    DEDUP_WINDOW_SECONDS, INFO, LogEvent, Logging, Source, Zone, format_event,
};
use gap_mcp_support::{Line, Log, Rig, Tasks};
use serde_json::json;

fn events(log: &Log) -> Vec<Line> {
    log.lines()
        .into_iter()
        .filter(|line| line.text.starts_with("event="))
        .collect()
}

/// `task.created` of `event=task.created task_id=...`.
fn name_of(line: &Line) -> &str {
    let first = line.text.split_whitespace().next().unwrap_or_default();
    first.strip_prefix("event=").unwrap_or(first)
}

/// The value of a key that has a plain value. A quoted value with a space in it is not read here.
fn field<'a>(line: &'a Line, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    line.text
        .split_whitespace()
        .skip(1)
        .find_map(|pair| pair.strip_prefix(prefix.as_str()))
}

fn only<'a>(seen: &'a [Line], name: &str) -> &'a Line {
    let found: Vec<&Line> = seen.iter().filter(|line| name_of(line) == name).collect();
    assert_eq!(
        found.len(),
        1,
        "exactly one {name}: {:?}",
        seen.iter().map(|line| &line.text).collect::<Vec<_>>()
    );
    found[0]
}

fn position(seen: &[Line], name: &str) -> usize {
    seen.iter()
        .position(|line| name_of(line) == name)
        .unwrap_or_else(|| {
            panic!(
                "no {name}: {:?}",
                seen.iter().map(|line| &line.text).collect::<Vec<_>>()
            )
        })
}

// TestInteractiveFeedbackEventLog::test_happy_path_emits_created_notified_completed

#[tokio::test]
async fn an_answered_call_logs_created_notified_and_completed_in_order() {
    let log = Log::capture();
    let rig = Rig::new().await;
    rig.ui.tasks_are(Tasks::Completed(
        json!({"user_input": "ok", "selected_options": []}),
    ));
    rig.call_with(json!({
        "message": "hello world test prompt",
        "predefined_options": ["A", "B"],
    }))
    .await
    .expect("the call returned content");

    let seen = events(&log);
    // The order contract: created, then notified, then completed.
    assert!(position(&seen, "task.created") < position(&seen, "task.notified"));
    assert!(position(&seen, "task.notified") < position(&seen, "task.completed"));

    let created = only(&seen, "task.created");
    assert!(field(created, "task_id").is_some(), "{}", created.text);
    assert_eq!(
        field(created, "message_len"),
        Some("23"),
        "{}",
        created.text
    );
    assert_eq!(field(created, "options_count"), Some("2"));

    let notified = only(&seen, "task.notified");
    assert_eq!(field(notified, "host"), Some("127.0.0.1"));
    assert_eq!(
        field(notified, "port"),
        Some(rig.ui.port.to_string().as_str())
    );

    let completed = only(&seen, "task.completed");
    let duration = field(completed, "duration_ms").expect("a duration");
    assert!(
        duration.parse::<u64>().is_ok(),
        "an integer of milliseconds: {}",
        completed.text
    );
}

// TestInteractiveFeedbackEventLog::test_http_error_emits_task_failed_with_stage_notify

#[tokio::test]
async fn a_refused_task_logs_one_failed_event_with_stage_notify() {
    let log = Log::capture();
    let rig = Rig::new().await;
    rig.ui.reply_to_post(503, json!({"error": "service down"}));
    rig.call_with(json!({"message": "quick test"}))
        .await
        .expect("the call returned content");

    let seen = events(&log);
    let failed = only(&seen, "task.failed");
    assert_eq!(field(failed, "stage"), Some("notify"), "{}", failed.text);
    assert_eq!(field(failed, "reason"), Some("http_503"), "{}", failed.text);
    // The task never reached the Web UI, so nothing says it was notified or completed.
    assert!(seen.iter().all(|line| name_of(line) != "task.notified"));
    assert!(seen.iter().all(|line| name_of(line) != "task.completed"));
}

#[tokio::test]
async fn a_web_ui_that_is_gone_logs_the_class_of_the_error() {
    let log = Log::capture();
    let rig = Rig::new().await;
    rig.ui.kill().await;
    rig.call_with(json!({"message": "quick test"}))
        .await
        .expect("the call returned content");

    let seen = events(&log);
    let failed = only(&seen, "task.failed");
    assert_eq!(field(failed, "stage"), Some("notify"), "{}", failed.text);
    assert_eq!(
        field(failed, "reason"),
        Some("httpx_error:ConnectError"),
        "{}",
        failed.text
    );
}

// The two events of the wait stage

#[tokio::test]
async fn a_task_that_times_out_or_is_lost_logs_a_wait_failure() {
    let log = Log::capture();
    let rig = Rig::new().await;
    // The Web UI forgets the task, which the wait reports as a task that is lost.
    rig.ui.tasks_are(Tasks::Missing);
    rig.call_with(json!({"message": "quick test"}))
        .await
        .expect("the call returned content");

    let seen = events(&log);
    let failed = only(&seen, "task.failed");
    assert_eq!(field(failed, "stage"), Some("wait"), "{}", failed.text);
    assert_eq!(
        field(failed, "reason"),
        Some("timeout_or_task_lost"),
        "{}",
        failed.text
    );
    let duration = field(failed, "duration_ms").expect("a duration");
    assert!(duration.parse::<u64>().is_ok(), "{}", failed.text);
    assert!(position(&seen, "task.notified") < position(&seen, "task.failed"));
    assert!(seen.iter().all(|line| name_of(line) != "task.completed"));
}

#[tokio::test]
async fn an_answer_that_holds_an_error_logs_its_first_eighty_characters() {
    let log = Log::capture();
    let rig = Rig::new().await;
    let error = format!("the web ui said no: {}", "x".repeat(100));
    rig.ui
        .tasks_are(Tasks::Completed(json!({ "error": error })));
    rig.call_with(json!({"message": "quick test"}))
        .await
        .expect("the call returned content");

    let seen = events(&log);
    let failed = only(&seen, "task.failed");
    // The text has white space, so the line quotes it, as Python's `repr` does.
    let cut: String = error.chars().take(80).collect();
    assert_eq!(cut.chars().count(), 80);
    assert!(
        failed.text.contains(&format!("stage=wait reason='{cut}' ")),
        "{}",
        failed.text
    );
    let duration = failed
        .text
        .rsplit("duration_ms=")
        .next()
        .expect("a duration");
    assert!(duration.parse::<u64>().is_ok(), "{}", failed.text);
    assert!(seen.iter().all(|line| name_of(line) != "task.completed"));
}

// TestEnhancedLoggerEventMethod::test_event_routes_through_info_and_dedup_pipeline

#[test]
fn an_event_line_is_a_line_at_info_and_the_duplicate_check_sees_it() {
    let clock = Arc::new(ManualClock::new(1_700_000_000.0));
    let logging = Logging::new(clock.clone(), Box::new(io::sink()), Zone::Fixed(0));
    let line = format_event("test.evt", &[("a", &1_i64)]);
    assert_eq!(line, "event=test.evt a=1");
    let event = LogEvent {
        logger: "test.diagnostic_events_r40",
        level: INFO,
        message: &line,
        source: Source::App,
    };

    // A new logger starts at WARNING, so an INFO line is dropped before the duplicate check.
    assert!(!logging.log(&event), "dropped by the level");

    logging.set_runtime_level("INFO").expect("a valid level");
    assert!(logging.log(&event), "written once the level allows INFO");
    assert!(
        !logging.log(&event),
        "the same line within the window is dropped"
    );
    clock.advance(DEDUP_WINDOW_SECONDS + 1.0);
    assert!(logging.log(&event), "written again after the window");
}
