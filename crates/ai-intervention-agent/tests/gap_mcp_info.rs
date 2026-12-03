//! Locks for the two diagnostic blocks of the info resource: `sse_bus` and `recent_logs`.
//!
//! The Python tests mock `httpx` and call the cached fetchers by name. This file asks a real
//! `InfoSource` and counts the requests that arrive at a stand-in Web UI. It locks:
//!
//! * `tests/test_sse_stats_cache_r54a.py`: the cache of the sse stats.
//! * `tests/test_recent_logs_aggregation_r55.py`: the cache and the merge of the recent logs.
//! * `tests/test_server_info_sse_r50.py`: the `sse_bus` block and its failure modes. The debounce
//!   half of that file is locked by the vector `service_web_sync`.
//! * `tests/test_server_info_sorts_logs_with_a_bad_time.py`: the order of the merged lines.
//!
//! The cache lives one second, so a test that waits for it to end sleeps for real. The cache
//! reads `Instant::now()` and has no clock to inject. The sleeps run in parallel tests.

mod gap_mcp_support;

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::server_info::{ErrorStats, InfoSource};
use ai_intervention_agent::mcp::web_client::WebClient;
use gap_mcp_support::{FakeUi, Reply, build, closed_port, fast};
use serde_json::{Value, json};
use tracing::Level;

const STATS: &str = "/api/system/sse-stats";
const LOGS: &str = "/api/system/recent-logs";

/// An info source that reads from a stand-in Web UI, or from a port that nobody listens on.
struct Info {
    ui: Option<FakeUi>,
    source: Arc<InfoSource>,
    ring: Arc<LogRing>,
}

impl Info {
    /// A Web UI that answers both diagnostic routes with a success.
    async fn new() -> Self {
        let ui = FakeUi::start().await;
        ui.answer("GET", STATS, Reply::Json(200, stats()));
        ui.answer(
            "GET",
            LOGS,
            Reply::Json(200, logs(&[json!({"ts_unix": 1, "message": "a"})])),
        );
        let port = ui.port;
        Self::with(Some(ui), port)
    }

    /// No Web UI: the port is closed.
    fn offline() -> Self {
        Self::with(None, closed_port())
    }

    fn with(ui: Option<FakeUi>, port: u16) -> Self {
        let built = build(port, fast(), |_| {});
        let ring = LogRing::new();
        let source = Arc::new(InfoSource::new(
            Arc::clone(&built.config),
            Arc::new(|_: &str| None),
            WebClient::new().expect("a client"),
            Arc::clone(&built.service),
            Arc::clone(&ring),
            ErrorStats::new(),
        ));
        Self { ui, source, ring }
    }

    fn ui(&self) -> &FakeUi {
        self.ui.as_ref().expect("a Web UI")
    }

    fn stats_are(&self, reply: Reply) {
        self.ui().answer("GET", STATS, reply);
    }

    fn logs_are(&self, reply: Reply) {
        self.ui().answer("GET", LOGS, reply);
    }

    fn stats_asked(&self) -> usize {
        self.ui().hits("GET", STATS)
    }

    fn logs_asked(&self) -> usize {
        self.ui().hits("GET", LOGS)
    }

    async fn sse_bus(&self) -> Value {
        self.source.read().await["sse_bus"].clone()
    }

    async fn recent_logs(&self) -> Value {
        self.source.read().await["recent_logs"].clone()
    }
}

/// The counters that the Web UI of the Python test answers with.
fn stats() -> Value {
    json!({
        "success": true,
        "emit_total": 42,
        "latest_event_id": 42,
        "gap_warnings_emitted": 1,
        "backpressure_discards": 0,
        "subscriber_count": 3,
        "history_size": 42,
    })
}

fn logs(entries: &[Value]) -> Value {
    json!({"success": true, "entries": entries, "count": entries.len()})
}

fn pause(seconds: f64) -> impl std::future::Future<Output = ()> {
    tokio::time::sleep(Duration::from_secs_f64(seconds))
}

fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_secs_f64()
}

fn messages(logs: &Value) -> Vec<String> {
    logs["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| entry["message"].as_str().expect("a message").to_owned())
        .collect()
}

fn sources(logs: &Value) -> Vec<String> {
    logs["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| entry["source"].as_str().expect("a source").to_owned())
        .collect()
}

fn error_of(block: &Value) -> String {
    block["error"]
        .as_str()
        .unwrap_or_else(|| panic!("an error text in {block}"))
        .to_owned()
}

fn meta_error_of(logs: &Value) -> String {
    logs["web_ui_meta"]["error"]
        .as_str()
        .unwrap_or_else(|| panic!("an error text in the meta of {logs}"))
        .to_owned()
}

// ---------------------------------------------------------------------------------------------
// The cache of the sse stats. `test_sse_stats_cache_r54a.py`.
// ---------------------------------------------------------------------------------------------

/// `test_first_call_fires_http_request` and `test_server_info_resource_uses_cached_fetcher`: the
/// first read asks the Web UI once, gives the counters, and does not say that it is cached. The
/// block is part of the info resource, which asks for it once.
#[tokio::test]
async fn the_first_read_asks_the_web_ui_once() {
    let info = Info::new().await;
    let value = info.source.read().await;
    assert_eq!(info.stats_asked(), 1, "one request for the stats");
    let block = &value["sse_bus"];
    assert_eq!(block["emit_total"], json!(42), "the counters: {block}");
    assert!(block.get("cached").is_none(), "a fresh answer: {block}");
    assert!(block.get("error").is_none(), "no error: {block}");
}

/// `test_second_call_within_ttl_uses_cache`.
#[tokio::test]
async fn a_second_read_in_the_window_comes_from_the_cache() {
    let info = Info::new().await;
    info.sse_bus().await;
    let second = info.sse_bus().await;
    assert_eq!(info.stats_asked(), 1, "no second request");
    assert_eq!(second["cached"], json!(true), "marked as cached: {second}");
    assert!(
        second["cache_age_s"].as_f64().is_some_and(|age| age >= 0.0),
        "the age of the cache is given: {second}"
    );
    assert_eq!(
        second["emit_total"],
        json!(42),
        "the same counters: {second}"
    );
}

/// `test_call_after_ttl_expires_fires_http_again`.
#[tokio::test]
async fn a_read_after_the_window_asks_again() {
    let info = Info::new().await;
    info.sse_bus().await;
    pause(1.1).await;
    let later = info.sse_bus().await;
    assert_eq!(info.stats_asked(), 2, "the cache ended");
    assert!(later.get("cached").is_none(), "a fresh answer: {later}");
}

/// `test_ttl_constant_is_reasonable`: the window is at least half a second and under five. A
/// read at 0.55 seconds still hits the cache, and a read at 1.15 seconds does not.
#[tokio::test]
async fn the_window_of_the_stats_is_between_half_a_second_and_five() {
    let info = Info::new().await;
    info.sse_bus().await;
    pause(0.55).await;
    let inside = info.sse_bus().await;
    assert_eq!(inside["cached"], json!(true), "at 0.55 seconds: {inside}");
    assert_eq!(info.stats_asked(), 1);
    pause(0.6).await;
    let outside = info.sse_bus().await;
    assert!(
        outside.get("cached").is_none(),
        "at 1.15 seconds: {outside}"
    );
    assert_eq!(info.stats_asked(), 2);
}

/// `test_cache_returns_copy_not_reference`: a change to one answer does not reach the next.
#[tokio::test]
async fn an_answer_is_a_copy_of_the_cache() {
    let info = Info::new().await;
    let mut first = info.sse_bus().await;
    first["emit_total"] = json!(-1);
    first["poison"] = json!(true);
    let second = info.sse_bus().await;
    assert_eq!(
        second["emit_total"],
        json!(42),
        "the cache kept the counters"
    );
    assert!(second.get("poison").is_none(), "nothing leaked: {second}");
}

/// `test_network_exception_does_not_write_cache`.
#[tokio::test]
async fn a_broken_connection_is_not_cached() {
    let info = Info::new().await;
    info.stats_are(Reply::Broken);
    let first = info.sse_bus().await;
    let second = info.sse_bus().await;
    assert!(first.get("error").is_some(), "an error: {first}");
    assert!(second.get("error").is_some(), "an error again: {second}");
    assert!(
        second.get("cached").is_none(),
        "nothing was cached: {second}"
    );
    assert_eq!(info.stats_asked(), 2, "both reads asked");
}

/// `test_http_non_200_does_not_write_cache`.
#[tokio::test]
async fn an_http_error_is_not_cached() {
    let info = Info::new().await;
    info.stats_are(Reply::Json(429, json!({"error": "slow down"})));
    let first = info.sse_bus().await;
    assert!(error_of(&first).contains("HTTP 429"), "the status: {first}");
    info.sse_bus().await;
    assert_eq!(info.stats_asked(), 2, "both reads asked");
}

/// `test_json_decode_failure_does_not_write_cache`.
#[tokio::test]
async fn an_answer_that_is_not_json_is_not_cached() {
    let info = Info::new().await;
    info.stats_are(Reply::Text(200, "this is not json".to_owned()));
    let first = info.sse_bus().await;
    assert!(
        error_of(&first).to_lowercase().contains("json decode"),
        "the cause: {first}"
    );
    info.sse_bus().await;
    assert_eq!(info.stats_asked(), 2, "both reads asked");
}

/// `test_success_false_does_not_write_cache`.
#[tokio::test]
async fn an_answer_that_is_not_a_success_is_not_cached() {
    let info = Info::new().await;
    info.stats_are(Reply::Json(200, json!({"success": false})));
    let first = info.sse_bus().await;
    assert!(
        error_of(&first).contains("not success"),
        "the cause: {first}"
    );
    info.sse_bus().await;
    assert_eq!(info.stats_asked(), 2, "both reads asked");
}

/// `test_concurrent_fetches_only_one_http`: eight reads at once, after one that filled the
/// cache, ask nothing and all say that they are cached.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn eight_reads_at_once_in_the_window_ask_nothing() {
    let info = Info::new().await;
    info.sse_bus().await;
    let mut reads = Vec::new();
    for _ in 0..8 {
        let source = Arc::clone(&info.source);
        reads.push(tokio::spawn(async move {
            source.read().await["sse_bus"].clone()
        }));
    }
    for read in reads {
        let block = read.await.expect("a read");
        assert_eq!(block["cached"], json!(true), "from the cache: {block}");
    }
    assert_eq!(info.stats_asked(), 1, "the one request of the first read");
}

// ---------------------------------------------------------------------------------------------
// The cache and the merge of the recent logs. `test_recent_logs_aggregation_r55.py`.
// ---------------------------------------------------------------------------------------------

/// `test_first_call_hits_network`: one request, with the limit, and no sign of the cache.
#[tokio::test]
async fn the_first_read_asks_for_twenty_lines() {
    let info = Info::new().await;
    let logs = info.recent_logs().await;
    assert_eq!(info.logs_asked(), 1, "one request for the lines");
    assert_eq!(info.ui().queries("GET", LOGS), vec!["limit=20".to_owned()]);
    assert_eq!(logs["web_ui_count"], json!(1), "the line arrived: {logs}");
    assert!(
        logs.get("web_ui_meta").is_none(),
        "no cache, no error: {logs}"
    );
}

/// `test_second_call_within_ttl_hits_cache`.
#[tokio::test]
async fn a_second_read_of_the_lines_in_the_window_comes_from_the_cache() {
    let info = Info::new().await;
    info.recent_logs().await;
    let second = info.recent_logs().await;
    assert_eq!(info.logs_asked(), 1, "no second request");
    assert_eq!(second["web_ui_meta"]["cached"], json!(true), "{second}");
    assert_eq!(second["web_ui_count"], json!(1), "the same line: {second}");
}

/// `test_call_after_ttl_refetches`.
#[tokio::test]
async fn a_read_of_the_lines_after_the_window_asks_again() {
    let info = Info::new().await;
    info.recent_logs().await;
    pause(1.1).await;
    let later = info.recent_logs().await;
    assert_eq!(info.logs_asked(), 2, "the cache ended");
    assert!(
        later.get("web_ui_meta").is_none(),
        "a fresh answer: {later}"
    );
}

/// `test_ttl_constant_reasonable`: the same bounds as for the stats.
#[tokio::test]
async fn the_window_of_the_lines_is_between_half_a_second_and_five() {
    let info = Info::new().await;
    info.recent_logs().await;
    pause(0.55).await;
    let inside = info.recent_logs().await;
    assert_eq!(
        inside["web_ui_meta"]["cached"],
        json!(true),
        "at 0.55 seconds"
    );
    assert_eq!(info.logs_asked(), 1);
    pause(0.6).await;
    let outside = info.recent_logs().await;
    assert!(
        outside.get("web_ui_meta").is_none(),
        "at 1.15 seconds: {outside}"
    );
    assert_eq!(info.logs_asked(), 2);
}

/// `test_different_limit_invalidates_cache`: the limit is a constant here. Every request carries
/// `limit=20`, so no read can ask for another limit and the key of the cache never differs. The
/// rule has no form of its own, and this test locks the one request that there is.
#[tokio::test]
async fn every_request_for_lines_carries_the_same_limit() {
    let info = Info::new().await;
    info.recent_logs().await;
    pause(1.1).await;
    info.recent_logs().await;
    assert_eq!(
        info.ui().queries("GET", LOGS),
        vec!["limit=20".to_owned(), "limit=20".to_owned()]
    );
}

/// `test_cache_returns_copy_not_reference`.
#[tokio::test]
async fn the_lines_are_a_copy_of_the_cache() {
    let info = Info::new().await;
    let mut first = info.recent_logs().await;
    first["entries"][0]["message"] = json!("changed");
    first["web_ui_count"] = json!(99);
    let second = info.recent_logs().await;
    assert_eq!(messages(&second), vec!["a".to_owned()], "{second}");
    assert_eq!(second["web_ui_count"], json!(1), "{second}");
}

/// `test_network_exception_returns_error`: the error is told, and it is not cached.
#[tokio::test]
async fn a_broken_connection_for_the_lines_is_an_error_and_not_cached() {
    let info = Info::new().await;
    info.logs_are(Reply::Broken);
    let logs = info.recent_logs().await;
    assert!(!meta_error_of(&logs).is_empty(), "{logs}");
    assert_eq!(logs["web_ui_count"], json!(0), "{logs}");
    info.recent_logs().await;
    assert_eq!(info.logs_asked(), 2, "an error is not cached");
}

/// `test_http_non_200_returns_error`.
#[tokio::test]
async fn an_http_error_for_the_lines_is_an_error() {
    let info = Info::new().await;
    info.logs_are(Reply::Json(429, json!({"error": "slow down"})));
    let logs = info.recent_logs().await;
    assert!(meta_error_of(&logs).contains("429"), "{logs}");
    info.recent_logs().await;
    assert_eq!(info.logs_asked(), 2, "an error is not cached");
}

/// `test_json_decode_failure_returns_error`.
#[tokio::test]
async fn lines_that_are_not_json_are_an_error() {
    let info = Info::new().await;
    info.logs_are(Reply::Text(200, "this is not json".to_owned()));
    let logs = info.recent_logs().await;
    assert!(
        meta_error_of(&logs).to_lowercase().contains("json"),
        "the cause: {logs}"
    );
    info.recent_logs().await;
    assert_eq!(info.logs_asked(), 2, "an error is not cached");
}

/// `test_success_false_returns_error`.
#[tokio::test]
async fn lines_that_are_not_a_success_are_an_error() {
    let info = Info::new().await;
    info.logs_are(Reply::Json(200, json!({"success": false, "entries": []})));
    let logs = info.recent_logs().await;
    assert!(meta_error_of(&logs).contains("not success"), "{logs}");
    info.recent_logs().await;
    assert_eq!(info.logs_asked(), 2, "an error is not cached");
}

/// `test_mcp_only_when_web_ui_offline`.
#[tokio::test]
async fn without_a_web_ui_the_lines_are_those_of_this_process() {
    let info = Info::offline();
    info.ring
        .push(&Level::ERROR, "ai_intervention_agent.server", "own process");
    let logs = info.recent_logs().await;
    assert_eq!(logs["web_ui_meta"]["available"], json!(false), "{logs}");
    assert!(logs["web_ui_meta"]["reason"].is_string(), "{logs}");
    assert_eq!(sources(&logs), vec!["mcp".to_owned()], "{logs}");
    assert_eq!(logs["mcp_count"], json!(1), "{logs}");
    assert_eq!(logs["web_ui_count"], json!(0), "{logs}");
    assert_eq!(logs["count"], json!(1), "{logs}");
}

/// `test_merge_sorted_by_ts_with_source_tags`: the lines of both processes, oldest first, each
/// with its source. The line of this process is stamped now, so the lines of the Web UI come a
/// day before and a day after it.
#[tokio::test]
async fn the_lines_of_both_processes_are_merged_oldest_first() {
    let info = Info::new().await;
    let now = unix_now();
    info.logs_are(Reply::Json(
        200,
        logs(&[
            json!({"ts_unix": now + 86400.0, "message": "web late"}),
            json!({"ts_unix": now - 86400.0, "message": "web early"}),
        ]),
    ));
    info.ring
        .push(&Level::ERROR, "ai_intervention_agent.server", "own process");
    let merged = info.recent_logs().await;
    assert_eq!(
        messages(&merged),
        vec![
            "web early".to_owned(),
            "own process".to_owned(),
            "web late".to_owned()
        ],
        "{merged}"
    );
    assert_eq!(
        sources(&merged),
        vec!["web_ui".to_owned(), "mcp".to_owned(), "web_ui".to_owned()],
        "{merged}"
    );
    assert_eq!(merged["mcp_count"], json!(1), "{merged}");
    assert_eq!(merged["web_ui_count"], json!(2), "{merged}");
    assert_eq!(merged["count"], json!(3), "{merged}");
}

/// `test_web_ui_error_surfaced_and_mcp_still_returned`.
#[tokio::test]
async fn a_failed_fetch_of_the_lines_keeps_the_lines_of_this_process() {
    let info = Info::new().await;
    info.logs_are(Reply::Json(500, json!({"success": false})));
    info.ring
        .push(&Level::WARN, "ai_intervention_agent.server", "own process");
    let logs = info.recent_logs().await;
    assert!(meta_error_of(&logs).contains("500"), "{logs}");
    assert_eq!(messages(&logs), vec!["own process".to_owned()], "{logs}");
    assert_eq!(logs["mcp_count"], json!(1), "{logs}");
    assert_eq!(logs["web_ui_count"], json!(0), "{logs}");
}

// ---------------------------------------------------------------------------------------------
// The `sse_bus` block. `test_server_info_sse_r50.py`, part A.
// ---------------------------------------------------------------------------------------------

/// `test_sse_bus_key_present` and `test_sse_bus_block_is_dict`: the key is there, and holds an
/// object, with a Web UI and without one.
#[tokio::test]
async fn the_info_has_an_sse_bus_object() {
    let up = Info::new().await;
    let down = Info::offline();
    for info in [&up, &down] {
        let value = info.source.read().await;
        assert!(value["sse_bus"].is_object(), "an object in {value}");
    }
}

/// `test_unavailable_when_web_ui_not_running`.
#[tokio::test]
async fn without_a_web_ui_the_sse_bus_is_unavailable_and_says_why() {
    let info = Info::offline();
    let block = info.sse_bus().await;
    assert_eq!(block["available"], json!(false), "{block}");
    assert!(
        block["reason"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{block}"
    );
}

/// `test_counters_reflected_when_endpoint_returns_success`: the counters pass through, and the
/// `success` flag of the wrapper does not.
#[tokio::test]
async fn the_counters_pass_through_and_the_success_flag_does_not() {
    let info = Info::new().await;
    let block = info.sse_bus().await;
    assert_eq!(block["emit_total"], json!(42), "{block}");
    assert_eq!(block["gap_warnings_emitted"], json!(1), "{block}");
    assert_eq!(block["subscriber_count"], json!(3), "{block}");
    assert!(block.get("success").is_none(), "no success flag: {block}");
}

/// `test_http_500_falls_back_to_error`.
#[tokio::test]
async fn http_500_for_the_stats_is_an_error_with_the_status() {
    let info = Info::new().await;
    info.stats_are(Reply::Json(500, json!({"success": false})));
    let block = info.sse_bus().await;
    assert!(error_of(&block).contains("500"), "{block}");
}

/// `test_httpx_exception_falls_back_to_error`: the error names the class of the failure, as the
/// Python text names `RuntimeError`.
#[tokio::test]
async fn a_failed_connection_for_the_stats_is_an_error_with_the_class() {
    let info = Info::new().await;
    info.stats_are(Reply::Broken);
    let block = info.sse_bus().await;
    let text = error_of(&block);
    let class = text.split(':').next().unwrap_or_default();
    assert!(
        !class.is_empty()
            && class.chars().all(|c| c.is_ascii_alphanumeric())
            && class.ends_with("Error"),
        "a class name before the colon: {text:?}"
    );
}

/// `test_response_without_success_field_falls_back_to_error`.
#[tokio::test]
async fn an_answer_without_a_success_field_is_an_error() {
    let info = Info::new().await;
    info.stats_are(Reply::Json(200, json!({"foo": "bar"})));
    let block = info.sse_bus().await;
    assert!(block.get("error").is_some(), "{block}");
    assert!(block.get("emit_total").is_none(), "{block}");
}

// ---------------------------------------------------------------------------------------------
// The order of the merged lines. `test_server_info_sorts_logs_with_a_bad_time.py`.
// ---------------------------------------------------------------------------------------------

/// `test_lines_with_good_times_come_oldest_first`: a time with a fraction counts as it is.
#[tokio::test]
async fn lines_with_good_times_come_oldest_first() {
    let info = Info::new().await;
    let now = unix_now();
    info.logs_are(Reply::Json(
        200,
        logs(&[
            json!({"ts_unix": now + 300.5, "message": "late"}),
            json!({"ts_unix": now - 50.0, "message": "early"}),
        ]),
    ));
    info.ring
        .push(&Level::WARN, "ai_intervention_agent.server", "own process");
    let merged = info.recent_logs().await;
    assert!(merged.get("error").is_none(), "{merged}");
    assert_eq!(
        messages(&merged),
        vec![
            "early".to_owned(),
            "own process".to_owned(),
            "late".to_owned()
        ],
        "{merged}"
    );
}

/// `test_a_bad_time_sorts_first_and_costs_no_other_line`: a time that is missing, null, text or
/// a flag counts as zero, and the lines keep the order in which they came. `NaN` and `Infinity`
/// are not JSON, and the next test says what happens to them.
#[tokio::test]
async fn a_bad_time_sorts_first_and_costs_no_other_line() {
    let info = Info::new().await;
    let now = unix_now();
    info.logs_are(Reply::Json(
        200,
        logs(&[
            json!({"ts_unix": now + 100.0, "message": "good"}),
            json!({"ts_unix": null, "message": "none"}),
            json!({"ts_unix": "12", "message": "text"}),
            json!({"message": "missing"}),
            json!({"ts_unix": true, "message": "bool"}),
            json!({"ts_unix": [1], "message": "list"}),
            json!({"ts_unix": {"a": 1}, "message": "dict"}),
        ]),
    ));
    info.ring
        .push(&Level::WARN, "ai_intervention_agent.server", "own process");
    let merged = info.recent_logs().await;
    assert!(merged.get("error").is_none(), "{merged}");
    assert_eq!(
        messages(&merged),
        [
            "none",
            "text",
            "missing",
            "bool",
            "list",
            "dict",
            "own process",
            "good"
        ]
        .map(str::to_owned)
        .to_vec(),
        "{merged}"
    );
    assert_eq!(merged["count"], json!(8), "{merged}");
}

/// The Python test sorts a `NaN` and an `Infinity` to the front. The Web UI sends JSON, and
/// JSON has no such number: a body that holds the tokens is not decoded in Rust (decision D1 of
/// the web slices, and the same parser serves every body). The lines of this process stay, the
/// error is told, and nothing else is lost.
#[tokio::test]
async fn nan_and_infinity_make_the_lines_of_the_web_ui_undecodable() {
    let info = Info::new().await;
    info.logs_are(Reply::Text(
        200,
        r#"{"success": true, "entries": [{"ts_unix": NaN, "message": "nan"}, {"ts_unix": Infinity, "message": "inf"}]}"#
            .to_owned(),
    ));
    info.ring
        .push(&Level::WARN, "ai_intervention_agent.server", "own process");
    let merged = info.recent_logs().await;
    assert!(
        meta_error_of(&merged).to_lowercase().contains("json"),
        "{merged}"
    );
    assert_eq!(
        messages(&merged),
        vec!["own process".to_owned()],
        "{merged}"
    );
    assert_eq!(merged["web_ui_count"], json!(0), "{merged}");
}
