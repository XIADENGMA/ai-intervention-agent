//! The report of `GET /api/system/health`: what the notification subsystem tells a monitor, and
//! how the checks add up to one status.
//!
//! Port of the `_safe_*` and `_classify_*` helpers of `web_ui_routes/system.py` and of the body
//! of the `system_health` view. The route reads the sources and calls [`health_report`], so the
//! decisions of the report can be replayed against Python without a server.
//!
//! A check can fail in Python, and the status then becomes `unhealthy` with HTTP 503, so that a
//! probe stops sending traffic. The sources of the Rust server cannot fail, but the report keeps
//! the failed form of each check, and the tests drive it.

use axum::http::StatusCode;
use serde_json::{Map, Value, json};

use crate::config::pyint::parse_int;
use crate::config::pyrepr::{py_str, py_truthy};
use crate::process_meta::BuildInfo;
use crate::pycompat::{decimal_digit, is_space};

use super::system_common::round_digits;

/// The channels of the per-provider summary, in the order that the report lists them.
const PROVIDER_KEYS: [&str; 4] = ["bark", "web", "sound", "system"];

/// Words in an error text that point at the network. The text is lower case when they are
/// searched.
const NETWORK_KEYWORDS: [&str; 7] = [
    "connection refused",
    "connectionerror",
    "connecterror",
    "network",
    "dns",
    "name resolution",
    "unreachable",
];

/// The success rate under which a notifier counts as degraded, once it has finalized
/// [`DEGRADED_MIN_FINALIZED`] events.
const DEGRADED_RATE_BELOW: f64 = 0.8;
const DEGRADED_MIN_FINALIZED: i64 = 30;

// ------------------------------------------------------------------------- error classification

/// `_classify_last_error`: a stable class for the text of the last error of a channel.
///
/// The text itself is never shown, because it can carry a device key or a server address. The
/// classes are, in this order: `not_registered` (the fixed word `provider_not_registered`),
/// `server_error` and `client_error` (an HTTP status in the text), `timeout`, `network_error`,
/// and `unknown`. A missing or empty text has no class.
pub fn classify_last_error(last_error: Option<&str>) -> Option<&'static str> {
    let text = last_error.filter(|text| !text.is_empty())?;
    let lowered = text.to_lowercase();
    if lowered.contains("provider_not_registered") {
        return Some("not_registered");
    }
    let chars: Vec<char> = lowered.chars().collect();
    let status = status_code_in_text(&chars).or_else(|| status_code_at_start(&chars));
    match status {
        Some(500..=599) => return Some("server_error"),
        Some(400..=499) => return Some("client_error"),
        _ => {}
    }
    if lowered.contains("timeout") || lowered.contains("timed out") {
        return Some("timeout");
    }
    if NETWORK_KEYWORDS.iter().any(|word| lowered.contains(word)) {
        return Some("network_error");
    }
    Some("unknown")
}

/// `chars` after the word `literal`, when it starts with it.
fn after_word<'a>(chars: &'a [char], literal: &str) -> Option<&'a [char]> {
    let mut rest = chars;
    for expected in literal.chars() {
        let (first, tail) = rest.split_first()?;
        if *first != expected {
            return None;
        }
        rest = tail;
    }
    Some(rest)
}

/// `chars` after the longest run of characters that `member` accepts, and the run's length.
fn after_run(chars: &[char], member: impl Fn(char) -> bool) -> (&[char], usize) {
    let length = chars.iter().take_while(|c| member(**c)).count();
    (&chars[length..], length)
}

/// The value of three decimal digits of any script at the start of `chars` (`(\d{3})` and
/// `int()` of Python).
fn three_digits(chars: &[char]) -> Option<u32> {
    let mut value = 0;
    for c in chars.get(..3)? {
        value = value * 10 + u32::from(decimal_digit(*c)?);
    }
    Some(value)
}

/// `_LAST_ERROR_STATUS_RE.search`: `status_code: 502`, `http 404`, `http/1.1 500`. The leftmost
/// place where one of the three forms matches wins.
///
/// The classes of two neighbours never overlap, so each repeat can take all it finds and never
/// needs to give one back, as the engine of Python would.
fn status_code_in_text(chars: &[char]) -> Option<u32> {
    (0..chars.len()).find_map(|start| {
        let here = &chars[start..];
        status_word_form(here)
            .or_else(|| http_space_form(here))
            .or_else(|| http_version_form(here))
    })
}

/// `status[_\s]*code['":\s]+(\d{3})`.
fn status_word_form(chars: &[char]) -> Option<u32> {
    let rest = after_word(chars, "status")?;
    let (rest, _) = after_run(rest, |c| c == '_' || is_space(c));
    let rest = after_word(rest, "code")?;
    let (rest, run) = after_run(rest, |c| matches!(c, '\'' | '"' | ':') || is_space(c));
    if run == 0 {
        return None;
    }
    three_digits(rest)
}

/// `http\s+(\d{3})`.
fn http_space_form(chars: &[char]) -> Option<u32> {
    let rest = after_word(chars, "http")?;
    let (rest, run) = after_run(rest, is_space);
    if run == 0 {
        return None;
    }
    three_digits(rest)
}

/// `http/[\d.]+\s+(\d{3})`.
fn http_version_form(chars: &[char]) -> Option<u32> {
    let rest = after_word(chars, "http/")?;
    let (rest, version) = after_run(rest, |c| c == '.' || decimal_digit(c).is_some());
    if version == 0 {
        return None;
    }
    let (rest, run) = after_run(rest, is_space);
    if run == 0 {
        return None;
    }
    three_digits(rest)
}

/// `_LAST_ERROR_PREFIX_STATUS_RE.match`: a text that opens with `404 not found`. The first digit
/// is `4` or `5`, an ASCII digit, and a word of lower case letters and spaces follows.
fn status_code_at_start(chars: &[char]) -> Option<u32> {
    let (rest, _) = after_run(chars, is_space);
    let (first, rest) = rest.split_first()?;
    if !matches!(first, '4' | '5') {
        return None;
    }
    let code = three_digits(&[*first, *rest.first()?, *rest.get(1)?])?;
    let (rest, run) = after_run(&rest[2..], is_space);
    if run == 0 {
        return None;
    }
    let (letter, tail) = rest.split_first()?;
    let more = tail.first()?;
    (letter.is_ascii_lowercase() && (more.is_ascii_lowercase() || *more == ' ')).then_some(code)
}

// ------------------------------------------------------------------- the notification summary

/// What the report keeps of one channel. The text of the last error is not here.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderHealth {
    pub attempts: i64,
    pub success: i64,
    pub failure: i64,
    pub success_rate: Option<f64>,
    pub avg_latency_ms: Option<f64>,
    pub last_success_age_seconds: Option<f64>,
    pub last_failure_age_seconds: Option<f64>,
    pub last_error_present: bool,
    pub last_error_class: Option<&'static str>,
    pub success_streak: i64,
    pub failure_streak: i64,
}

impl ProviderHealth {
    fn to_json(&self) -> Value {
        json!({
            "attempts": self.attempts,
            "success": self.success,
            "failure": self.failure,
            "success_rate": self.success_rate,
            "avg_latency_ms": self.avg_latency_ms,
            "last_success_age_seconds": self.last_success_age_seconds,
            "last_failure_age_seconds": self.last_failure_age_seconds,
            "last_error_present": self.last_error_present,
            "last_error_class": self.last_error_class,
            "success_streak": self.success_streak,
            "failure_streak": self.failure_streak,
        })
    }
}

/// `_safe_notification_summary`: the figures of the notifier that a monitor may see.
#[derive(Debug, Clone, PartialEq)]
pub struct NotificationSummary {
    pub enabled: bool,
    pub providers_count: usize,
    pub queue_size: i64,
    pub delivery_success_rate: Option<f64>,
    pub events_finalized: i64,
    pub events_in_flight: i64,
    /// The four channels in the order of [`PROVIDER_KEYS`]. A channel that has not sent is `None`.
    pub per_provider: Vec<(&'static str, Option<ProviderHealth>)>,
}

impl NotificationSummary {
    /// The fields that the report lists under `checks.notification`, after `ok`.
    fn to_json(&self) -> Map<String, Value> {
        let per_provider: Map<String, Value> = self
            .per_provider
            .iter()
            .map(|(name, health)| {
                (
                    (*name).to_owned(),
                    health.as_ref().map_or(Value::Null, ProviderHealth::to_json),
                )
            })
            .collect();
        let mut map = Map::new();
        map.insert("enabled".into(), json!(self.enabled));
        map.insert("providers_count".into(), json!(self.providers_count));
        map.insert("queue_size".into(), json!(self.queue_size));
        map.insert(
            "delivery_success_rate".into(),
            json!(self.delivery_success_rate),
        );
        map.insert("events_finalized".into(), json!(self.events_finalized));
        map.insert("events_in_flight".into(), json!(self.events_in_flight));
        map.insert("per_provider".into(), Value::Object(per_provider));
        map
    }
}

/// `isinstance(value, int | float)` and then `float(value)`. A boolean is an `int` in Python.
fn as_float(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Value::Number(number) => number.as_f64(),
        _ => None,
    }
}

/// `int(value)` for a number or a boolean. A float is cut toward zero. A number outside `i64` has
/// no place here, so it stops at the end of the range.
fn number_to_int(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| {
                number
                    .as_u64()
                    .map(|big| i64::try_from(big).unwrap_or(i64::MAX))
            })
            .or_else(|| number.as_f64().map(|real| real as i64)),
        _ => None,
    }
}

/// `int(value or 0)`. `None` stands for the `ValueError` or `TypeError` of Python: text that is
/// no whole number, and a list or table that has something in it.
fn int_or_zero(value: Option<&Value>) -> Option<i64> {
    let Some(value) = value.filter(|value| py_truthy(value)) else {
        return Some(0);
    };
    match value {
        Value::String(text) => {
            let parsed = parse_int(text)?;
            Some(i64::try_from(parsed).unwrap_or(if parsed < 0 { i64::MIN } else { i64::MAX }))
        }
        Value::Bool(_) | Value::Number(_) => number_to_int(value),
        _ => None,
    }
}

/// `_safe_per_provider_snapshot`. `None` when a count is text that is no number, which makes the
/// whole summary unavailable in Python too.
fn per_provider_snapshot(
    providers_stats: &Map<String, Value>,
    now: f64,
) -> Option<Vec<(&'static str, Option<ProviderHealth>)>> {
    let mut out = Vec::with_capacity(PROVIDER_KEYS.len());
    for name in PROVIDER_KEYS {
        let Some(stats) = providers_stats.get(name).and_then(Value::as_object) else {
            out.push((name, None));
            continue;
        };
        let age = |key: &str| -> Option<f64> {
            let at = stats.get(key).filter(|value| py_truthy(value))?;
            let at = as_float(at)?;
            Some(round_digits((now - at).max(0.0), 2))
        };
        let last_error = match stats.get("last_error") {
            None | Some(Value::Null) => None,
            Some(other) => Some(py_str(other)),
        };
        out.push((
            name,
            Some(ProviderHealth {
                attempts: int_or_zero(stats.get("attempts"))?,
                success: int_or_zero(stats.get("success"))?,
                failure: int_or_zero(stats.get("failure"))?,
                success_rate: stats.get("success_rate").and_then(as_float),
                avg_latency_ms: stats.get("avg_latency_ms").and_then(as_float),
                last_success_age_seconds: age("last_success_at"),
                last_failure_age_seconds: age("last_failure_at"),
                last_error_present: last_error.as_deref().is_some_and(|text| !text.is_empty()),
                last_error_class: classify_last_error(last_error.as_deref()),
                // A streak that is not a number counts as zero. A count above is an error.
                success_streak: int_or_zero(stats.get("success_streak")).unwrap_or(0),
                failure_streak: int_or_zero(stats.get("failure_streak")).unwrap_or(0),
            }),
        ));
    }
    Some(out)
}

/// `_safe_notification_summary`, from what `NotificationManager::get_status` returns. `now` is the
/// wall time that the ages are counted from. `None` when the status has an unreadable count.
pub fn notification_summary(status: &Value, now: f64) -> Option<NotificationSummary> {
    let status = status.as_object()?;
    let no_stats = Map::new();
    let stats = status
        .get("stats")
        .and_then(Value::as_object)
        .unwrap_or(&no_stats);
    let no_providers = Map::new();
    let providers_stats = stats
        .get("providers")
        .and_then(Value::as_object)
        .unwrap_or(&no_providers);
    let per_provider = per_provider_snapshot(providers_stats, now)?;
    Some(NotificationSummary {
        enabled: status.get("enabled").is_some_and(py_truthy),
        providers_count: status
            .get("providers")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        queue_size: int_or_zero(status.get("queue_size"))?,
        delivery_success_rate: stats.get("delivery_success_rate").and_then(as_float),
        events_finalized: stats
            .get("events_finalized")
            .and_then(number_to_int)
            .unwrap_or(0),
        events_in_flight: stats
            .get("events_in_flight")
            .and_then(number_to_int)
            .unwrap_or(0),
        per_provider,
    })
}

// -------------------------------------------------------------------------------- the report

/// `checks.sse_bus` when it could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseBusCheck {
    pub subscriber_count: u64,
    pub backpressure_discards: u64,
    pub gap_warnings_emitted: u64,
}

/// `checks.task_queue` when it could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskQueueCheck {
    pub total: u64,
    pub max_tasks: u64,
}

/// `checks.recent_errors` when it could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecentErrorsCheck {
    pub count_last_5min: u64,
    pub buffer_total: u64,
}

/// The facts about this computer and this process. The first two are for every visitor. The other
/// three are shown to an authorized visitor only.
#[derive(Debug, Clone, PartialEq)]
pub struct HostDetails {
    pub version: Option<String>,
    pub uptime_seconds: Option<f64>,
    pub config_file_path: Option<String>,
    pub web_ui_env_overrides: Option<Map<String, Value>>,
    pub build: Option<BuildInfo>,
}

/// What one health request found. A check that failed holds its message.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthInputs {
    /// The wall time of the request.
    pub now: f64,
    pub sse_bus: Result<SseBusCheck, String>,
    pub task_queue: Result<TaskQueueCheck, String>,
    pub recent_errors: Result<RecentErrorsCheck, String>,
    pub notification: Option<NotificationSummary>,
    pub host: HostDetails,
    /// The visitor is on this computer or showed the API token.
    pub authorized: bool,
}

/// How well the server is. A monitor reads the word, and a probe reads the status code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    Healthy,
    Degraded,
    Unhealthy,
}

impl Health {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Unhealthy => "unhealthy",
        }
    }

    /// 503 for `unhealthy`, so that a readiness probe takes the instance out. 200 otherwise.
    pub fn status_code(self) -> StatusCode {
        match self {
            Self::Unhealthy => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::OK,
        }
    }
}

/// The status of the checks: `unhealthy` when one failed. `degraded` when a subscriber was
/// dropped for back pressure since the start, when an ERROR or CRITICAL line is in the last five
/// minutes, or when the notifier is on, has finalized 30 events and delivers under 80 percent.
pub fn decide_status(inputs: &HealthInputs) -> Health {
    let all_ok = inputs.sse_bus.is_ok()
        && inputs.task_queue.is_ok()
        && inputs.recent_errors.is_ok()
        && inputs.notification.is_some();
    if !all_ok {
        return Health::Unhealthy;
    }
    let back_pressure = inputs
        .sse_bus
        .as_ref()
        .map_or(0, |check| check.backpressure_discards);
    let recent_errors = inputs
        .recent_errors
        .as_ref()
        .map_or(0, |check| check.count_last_5min);
    let notifier_is_degraded = inputs.notification.as_ref().is_some_and(|summary| {
        summary.enabled
            && summary.events_finalized >= DEGRADED_MIN_FINALIZED
            && summary
                .delivery_success_rate
                .is_some_and(|rate| rate < DEGRADED_RATE_BELOW)
    });
    if back_pressure > 0 || recent_errors > 0 || notifier_is_degraded {
        Health::Degraded
    } else {
        Health::Healthy
    }
}

fn failed(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

/// The status code and the body of one health answer.
pub fn health_report(inputs: &HealthInputs) -> (StatusCode, Value) {
    let status = decide_status(inputs);
    let sse_bus = match &inputs.sse_bus {
        Ok(check) => json!({
            "ok": true,
            "subscriber_count": check.subscriber_count,
            "backpressure_discards": check.backpressure_discards,
            "gap_warnings_emitted": check.gap_warnings_emitted,
        }),
        Err(message) => failed(message),
    };
    let task_queue = match &inputs.task_queue {
        Ok(check) => json!({
            "ok": true,
            "total": check.total,
            "max_tasks": check.max_tasks,
        }),
        Err(message) => failed(message),
    };
    let recent_errors = match &inputs.recent_errors {
        Ok(check) => json!({
            "ok": true,
            "count_last_5min": check.count_last_5min,
            "buffer_total": check.buffer_total,
        }),
        Err(message) => failed(message),
    };
    let notification = match &inputs.notification {
        Some(summary) => {
            let mut map = Map::new();
            map.insert("ok".into(), Value::Bool(true));
            map.extend(summary.to_json());
            Value::Object(map)
        }
        None => failed("summary unavailable"),
    };
    let host = &inputs.host;
    let shown = inputs.authorized;
    let body = json!({
        "status": status.as_str(),
        // `int(now)`: the whole second, cut toward zero.
        "ts_unix": inputs.now as i64,
        "checks": {
            "sse_bus": sse_bus,
            "task_queue": task_queue,
            "recent_errors": recent_errors,
            "notification": notification,
        },
        "version": host.version,
        "uptime_seconds": host.uptime_seconds,
        "config_file_path": host.config_file_path.as_ref().filter(|_| shown),
        "web_ui_env_overrides": host.web_ui_env_overrides.as_ref().filter(|_| shown),
        "build": host.build.as_ref().filter(|_| shown).map(|build| json!({
            "git_commit": build.git_commit,
            "git_branch": build.git_branch,
            "git_dirty": build.git_dirty,
        })),
    });
    (status.status_code(), body)
}
