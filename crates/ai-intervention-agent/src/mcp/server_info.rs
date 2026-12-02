//! The `aiia://server/info` resource.
//!
//! A JSON text for people who debug the setup: the counters of the tool calls, the failures that
//! the middleware counted, the state of the Web UI and the newest warnings of both processes.
//! The keys and their order are those of the Python server. Fields that only make sense in
//! Python keep their name and show what a Rust process knows.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::process_meta;

use super::config_file::ConfigSource;
use super::feedback::FeedbackService;
use super::logring::LogRing;
use super::protocol::{MIDDLEWARE, SERVER_NAME, SERVER_VERSION};
use super::pyjson;
use super::web_client::{Target, WebClient};
use super::webui::{EnvLookup, WebUiError, is_web_service_running, target_from};

const CACHE_TTL: Duration = Duration::from_secs(1);
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const TASKS_TIMEOUT: Duration = Duration::from_secs(1);
const RECENT_LIMIT: usize = 20;
/// Distinct failure keys that the statistics hold. A new key past this count goes to `<other>`.
const ERROR_KEYS_MAX: usize = 999;

/// The failures that the error middleware counted, by `ErrorType:method`.
#[derive(Default)]
pub struct ErrorStats {
    counts: Mutex<Vec<(String, u64)>>,
}

impl ErrorStats {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn record(&self, error_type: &str, method: &str) {
        let key = format!("{error_type}:{method}");
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = counts.iter_mut().find(|(name, _)| *name == key) {
            *count += 1;
        } else if counts.len() < ERROR_KEYS_MAX {
            counts.push((key, 1));
        } else if let Some((_, count)) = counts.iter_mut().find(|(name, _)| name == "<other>") {
            *count += 1;
        } else {
            counts.push(("<other>".to_owned(), 1));
        }
    }

    pub fn snapshot(&self) -> Map<String, Value> {
        self.counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(name, count)| (name.clone(), json!(count)))
            .collect()
    }
}

struct Cached {
    at: Instant,
    key: String,
    value: Map<String, Value>,
}

/// Everything the resource reads.
pub struct InfoSource {
    config: Arc<dyn ConfigSource>,
    env: EnvLookup,
    client: WebClient,
    feedback: Arc<FeedbackService>,
    ring: Arc<LogRing>,
    errors: Arc<ErrorStats>,
    sse_cache: Mutex<Option<Cached>>,
    logs_cache: Mutex<Option<Cached>>,
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn error_text(name: &str, message: &str) -> String {
    format!("{name}: {message}")
}

impl InfoSource {
    pub fn new(
        config: Arc<dyn ConfigSource>,
        env: EnvLookup,
        client: WebClient,
        feedback: Arc<FeedbackService>,
        ring: Arc<LogRing>,
        errors: Arc<ErrorStats>,
    ) -> Self {
        Self {
            config,
            env,
            client,
            feedback,
            ring,
            errors,
            sse_cache: Mutex::new(None),
            logs_cache: Mutex::new(None),
        }
    }

    /// The text of the resource.
    pub async fn read_text(&self) -> String {
        pyjson::dumps(&self.read().await, true)
    }

    pub async fn read(&self) -> Value {
        let mut info = Map::new();
        info.insert("name".into(), json!(SERVER_NAME));
        info.insert("version".into(), json!(SERVER_VERSION));
        info.insert("transport".into(), json!("stdio"));
        info.insert("error_stats".into(), Value::Object(self.errors.snapshot()));
        info.insert(
            "build".into(),
            serde_json::to_value(process_meta::resolve_build_info()).unwrap_or(Value::Null),
        );
        info.insert("runtime".into(), runtime());
        info.insert("process".into(), process());
        info.insert("fastmcp".into(), json!({"version": "unknown"}));
        info.insert("middleware".into(), json!(MIDDLEWARE));

        let target = target_from(self.config.as_ref(), self.env.as_ref());
        let (web_ui, running_target) = self.web_ui(target).await;
        info.insert("web_ui".into(), web_ui);
        info.insert(
            "task_queue".into(),
            self.task_queue(running_target.as_ref()).await,
        );
        let counters = self.feedback.counters().snapshot();
        info.insert(
            "interactive_feedback".into(),
            Value::Object(
                counters
                    .into_iter()
                    .map(|(name, count)| (name.to_owned(), json!(count)))
                    .collect(),
            ),
        );
        info.insert(
            "sse_bus".into(),
            self.sse_bus(running_target.as_ref()).await,
        );
        info.insert(
            "recent_logs".into(),
            self.recent_logs(running_target.as_ref()).await,
        );
        Value::Object(info)
    }

    async fn web_ui(&self, target: Result<Target, WebUiError>) -> (Value, Option<Target>) {
        match target {
            Err(err) => (
                json!({"error": error_text(err.class.unwrap_or("WebUiError"), &err.message)}),
                None,
            ),
            Ok(target) => {
                let running = is_web_service_running(&target.target_host, target.port).await;
                let info = json!({
                    "host": target.target_host,
                    "port": target.port,
                    "running": running,
                });
                (info, running.then_some(target))
            }
        }
    }

    async fn task_queue(&self, target: Option<&Target>) -> Value {
        let mut info = Map::new();
        info.insert("held_by".into(), json!("web_ui"));
        if let Some(target) = target {
            info.extend(self.task_counts(target).await);
        }
        Value::Object(info)
    }

    async fn task_counts(&self, target: &Target) -> Map<String, Value> {
        let probe_error = |text: String| {
            let mut map = Map::new();
            map.insert("probe_error".into(), json!(text));
            map
        };
        let reply = match self
            .client
            .get(target, "/api/tasks", Some(TASKS_TIMEOUT))
            .await
        {
            Ok(reply) => reply,
            Err(err) => return probe_error(WebClient::describe(&err)),
        };
        if reply.status != 200 {
            return probe_error(format!("HTTP {}", reply.status));
        }
        let Some(body) = reply.json() else {
            return probe_error("ValueError: the answer is not JSON".to_owned());
        };
        let counts: Map<String, Value> = ["total", "pending", "active"]
            .into_iter()
            .filter_map(|key| {
                let value = body.pointer(&format!("/stats/{key}"))?;
                (value.is_i64() || value.is_u64()).then(|| (key.to_owned(), value.clone()))
            })
            .collect();
        if counts.is_empty() {
            probe_error("no task counts in the answer".to_owned())
        } else {
            counts
        }
    }

    async fn sse_bus(&self, target: Option<&Target>) -> Value {
        let Some(target) = target else {
            return json!({"available": false, "reason": "web_ui not running"});
        };
        if target.port <= 0 {
            return json!({
                "error": format!(
                    "web_ui host/port not usable: host='{}' port={}",
                    target.target_host, target.port
                ),
            });
        }
        if let Some(hit) = take_cached(&self.sse_cache, "") {
            return Value::Object(hit);
        }
        let fetched = self.fetch_sse_stats(target).await;
        if fetched.get("error").is_none() {
            store_cached(&self.sse_cache, "", &fetched);
        }
        Value::Object(fetched)
    }

    async fn fetch_sse_stats(&self, target: &Target) -> Map<String, Value> {
        let mut result = Map::new();
        let reply = match self
            .client
            .get(target, "/api/system/sse-stats", Some(PROBE_TIMEOUT))
            .await
        {
            Ok(reply) => reply,
            Err(err) => {
                result.insert("error".into(), json!(WebClient::describe(&err)));
                return result;
            }
        };
        if reply.status != 200 {
            result.insert(
                "error".into(),
                json!(format!("sse-stats HTTP {}", reply.status)),
            );
            return result;
        }
        let Some(body) = reply.json() else {
            result.insert(
                "error".into(),
                json!("json decode failed: the answer is not JSON"),
            );
            return result;
        };
        if body.get("success").is_some_and(truthy) {
            for key in [
                "emit_total",
                "latest_event_id",
                "gap_warnings_emitted",
                "backpressure_discards",
                "subscriber_count",
                "history_size",
                "heartbeat_total",
                "oversize_drops",
                "emit_by_type",
            ] {
                if let Some(value) = body.get(key) {
                    result.insert(key.to_owned(), value.clone());
                }
            }
        } else {
            result.insert(
                "error".into(),
                json!(format!(
                    "sse-stats response not success: {}",
                    super::pyrepr::repr(&body)
                )),
            );
        }
        result
    }

    async fn recent_logs(&self, target: Option<&Target>) -> Value {
        let mut info = Map::new();
        let mut entries: Vec<Map<String, Value>> = self
            .ring
            .recent(RECENT_LIMIT)
            .iter()
            .map(|entry| {
                let mut map = entry.to_value();
                map.insert("source".into(), json!("mcp"));
                map
            })
            .collect();
        info.insert("mcp_count".into(), json!(entries.len()));

        let mut web_ui_entries: Vec<Map<String, Value>> = Vec::new();
        let mut meta = Map::new();
        if let Some(target) = target {
            let key = format!("limit={RECENT_LIMIT}");
            let (fetched, cached) = match take_cached(&self.logs_cache, &key) {
                Some(hit) => (hit, true),
                None => {
                    let fetched = self.fetch_recent_logs(target, &key).await;
                    if fetched.get("error").is_none() {
                        store_cached(&self.logs_cache, &key, &fetched);
                    }
                    (fetched, false)
                }
            };
            if let Some(Value::Array(items)) = fetched.get("entries") {
                for item in items {
                    if let Value::Object(map) = item {
                        let mut tagged = map.clone();
                        tagged.insert("source".into(), json!("web_ui"));
                        web_ui_entries.push(tagged);
                    }
                }
            }
            if let Some(error) = fetched.get("error") {
                meta.insert("error".into(), error.clone());
            }
            if cached {
                meta.insert("cached".into(), json!(true));
            }
        } else {
            meta.insert("available".into(), json!(false));
            meta.insert("reason".into(), json!("web_ui not running"));
        }
        info.insert("web_ui_count".into(), json!(web_ui_entries.len()));
        if !meta.is_empty() {
            info.insert("web_ui_meta".into(), Value::Object(meta));
        }
        entries.extend(web_ui_entries);
        entries.sort_by(|a, b| entry_time(a).total_cmp(&entry_time(b)));
        info.insert("count".into(), json!(entries.len()));
        info.insert(
            "entries".into(),
            Value::Array(entries.into_iter().map(Value::Object).collect()),
        );
        Value::Object(info)
    }

    async fn fetch_recent_logs(&self, target: &Target, key: &str) -> Map<String, Value> {
        let mut result = Map::new();
        let path = format!("/api/system/recent-logs?{key}");
        let reply = match self.client.get(target, &path, Some(PROBE_TIMEOUT)).await {
            Ok(reply) => reply,
            Err(err) => {
                result.insert("error".into(), json!(WebClient::describe(&err)));
                return result;
            }
        };
        if reply.status != 200 {
            result.insert(
                "error".into(),
                json!(format!("recent-logs HTTP {}", reply.status)),
            );
            return result;
        }
        let Some(body) = reply.json() else {
            result.insert(
                "error".into(),
                json!("json decode failed: the answer is not JSON"),
            );
            return result;
        };
        if body.get("success").is_some_and(truthy) {
            let entries = match body.get("entries") {
                Some(Value::Array(items)) => items.clone(),
                _ => Vec::new(),
            };
            let count = entries.len();
            result.insert("entries".into(), Value::Array(entries));
            result.insert("count".into(), json!(count));
        } else {
            result.insert(
                "error".into(),
                json!(format!(
                    "recent-logs response not success: {}",
                    super::pyrepr::repr(&body)
                )),
            );
        }
        result
    }
}

fn truthy(value: &Value) -> bool {
    super::pyrepr::truthy(value)
}

/// The `ts_unix` of an entry, or 0 when it is missing or not a finite number.
fn entry_time(entry: &Map<String, Value>) -> f64 {
    match entry.get("ts_unix") {
        Some(Value::Number(number)) => number.as_f64().filter(|v| v.is_finite()).unwrap_or(0.0),
        _ => 0.0,
    }
}

fn take_cached(cache: &Mutex<Option<Cached>>, key: &str) -> Option<Map<String, Value>> {
    let guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
    let cached = guard.as_ref()?;
    let age = cached.at.elapsed();
    if cached.key != key || age >= CACHE_TTL {
        return None;
    }
    let mut copy = cached.value.clone();
    copy.insert("cached".into(), json!(true));
    copy.insert("cache_age_s".into(), json!(round3(age.as_secs_f64())));
    Some(copy)
}

fn store_cached(cache: &Mutex<Option<Cached>>, key: &str, value: &Map<String, Value>) {
    *cache.lock().unwrap_or_else(PoisonError::into_inner) = Some(Cached {
        at: Instant::now(),
        key: key.to_owned(),
        value: value.clone(),
    });
}

fn uname(flag: &str) -> String {
    std::process::Command::new("uname")
        .arg(flag)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn runtime() -> Value {
    let started = process_meta::process_started_at_unix();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64());
    json!({
        "python_version": "n/a",
        "python_executable": std::env::current_exe()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        "platform": format!("{} {} ({})", uname("-s"), uname("-r"), uname("-m")),
        "python_implementation": "Rust",
        "started_at_unix": round3(started),
        "uptime_seconds": round3(now - started),
    })
}

fn process() -> Value {
    let mut info = Map::new();
    info.insert("pid".into(), json!(std::process::id()));
    info.insert("thread_count".into(), json!(thread_count()));
    match usage() {
        Some((peak_rss, user, system)) => {
            info.insert("peak_rss_bytes".into(), json!(peak_rss));
            info.insert("user_cpu_seconds".into(), json!(round3(user)));
            info.insert("sys_cpu_seconds".into(), json!(round3(system)));
        }
        None => {
            info.insert(
                "resource_error".into(),
                json!("OSError: process usage is read from /proc on Linux only"),
            );
        }
    }
    let open_fds = std::fs::read_dir("/proc/self/fd")
        .ok()
        .and_then(|entries| i64::try_from(entries.count()).ok())
        .unwrap_or(-1);
    info.insert("open_fds".into(), json!(open_fds));
    Value::Object(info)
}

fn thread_count() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("Threads:"))
                .and_then(|rest| rest.trim().parse().ok())
        })
        .unwrap_or(1)
}

/// Peak resident bytes, user and system CPU seconds of this process.
fn usage() -> Option<(u64, f64, f64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let peak_kib: u64 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let after_name = stat.rsplit_once(')')?.1;
    let fields: Vec<&str> = after_name.split_whitespace().collect();
    // Fields 14 and 15 of the line are utime and stime; the split starts at field 3.
    let ticks_per_second = 100.0;
    let user: f64 = fields.get(11)?.parse().ok()?;
    let system: f64 = fields.get(12)?.parse().ok()?;
    Some((
        peak_kib * 1024,
        user / ticks_per_second,
        system / ticks_per_second,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_counted_in_the_order_of_their_first_appearance() {
        let stats = ErrorStats::new();
        stats.record("ToolError", "tools/call");
        stats.record("NotFoundError", "tools/call");
        stats.record("ToolError", "tools/call");
        let snapshot = Value::Object(stats.snapshot());
        assert_eq!(
            serde_json::to_string(&snapshot).expect("json"),
            r#"{"ToolError:tools/call":2,"NotFoundError:tools/call":1}"#
        );
    }

    #[test]
    fn a_thousandth_distinct_key_goes_to_the_other_bucket() {
        let stats = ErrorStats::new();
        for index in 0..999 {
            stats.record("E", &format!("m{index}"));
        }
        stats.record("E", "late");
        stats.record("E", "later");
        stats.record("E", "m0");
        let snapshot = stats.snapshot();
        assert_eq!(snapshot.len(), 1000);
        assert_eq!(snapshot["<other>"], 2);
        assert_eq!(snapshot["E:m0"], 2);
    }

    #[test]
    fn an_entry_without_a_finite_time_sorts_first() {
        let with = |value: Value| {
            let mut map = Map::new();
            map.insert("ts_unix".into(), value);
            map
        };
        assert_eq!(entry_time(&with(json!(5))), 5.0);
        assert_eq!(entry_time(&with(json!(2.5))), 2.5);
        assert_eq!(entry_time(&with(json!("5"))), 0.0);
        assert_eq!(entry_time(&with(json!(true))), 0.0);
        assert_eq!(entry_time(&Map::new()), 0.0);
    }

    #[test]
    fn the_cache_answers_for_one_second_and_marks_the_copy() {
        let cache = Mutex::new(None);
        assert!(take_cached(&cache, "k").is_none());
        let mut value = Map::new();
        value.insert("a".into(), json!(1));
        store_cached(&cache, "k", &value);
        let hit = take_cached(&cache, "k").expect("hit");
        assert_eq!(hit["a"], 1);
        assert_eq!(hit["cached"], true);
        assert!(hit.contains_key("cache_age_s"));
        assert!(take_cached(&cache, "other").is_none());
    }
}
