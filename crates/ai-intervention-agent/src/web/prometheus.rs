//! The Prometheus 0.0.4 text of `GET /api/system/metrics`.
//!
//! Port of the renderer in `web_ui_routes/system.py`. It reads nothing. The route collects the
//! figures into [`Sources`], and [`render`] writes the text. A monitor compares the text byte
//! for byte between scrapes, so the order of the families, the HELP texts and the number
//! format are those of Python.
//!
//! A source that could not be read is `None`, and its families are left out. The scrape then
//! shows a gap and never a 5xx.

use crate::mcp::metrics::{LATENCY_BUCKETS, Latency as ToolLatency, ToolStats};
use crate::notify::stats::LatencySnapshot;
use crate::process_meta::BuildInfo;
use crate::pycompat::float_repr;
use crate::web::sse::SchemaMode;
use crate::web::sse::stats::StatsSnapshot;
use crate::web::system_health::{NotificationSummary, ProviderHealth};

/// The `Content-Type` of the route. Python sets the whole value, because `text/*` would get a
/// `charset` appended a second time.
pub const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// A figure of a sample, as Python types it: an `int` prints as it is, a `float` as `repr`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    Int(i128),
    Float(f64),
}

impl From<u64> for Number {
    fn from(value: u64) -> Self {
        Self::Int(i128::from(value))
    }
}

impl From<i64> for Number {
    fn from(value: i64) -> Self {
        Self::Int(i128::from(value))
    }
}

impl From<usize> for Number {
    fn from(value: usize) -> Self {
        Self::Int(value as i128)
    }
}

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

/// One line of a family: the labels in the order they print, and the figure.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub labels: Vec<(String, String)>,
    pub value: Number,
}

/// One histogram of a family: its labels, the upper bounds with their counts, the count and the
/// sum. A `+Inf` bound that is missing is added with the count as its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub labels: Vec<(String, String)>,
    pub buckets: Vec<(f64, u64)>,
    pub count: u64,
    pub sum_seconds: f64,
}

/// `\`, `"` and the line break are the three characters that a label value must escape.
pub fn escape_label_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    push_escaped(&mut out, value);
    out
}

fn push_escaped(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
}

/// `{k="v",k2="v2"}` in the given order, or nothing for no labels. The order is the one the
/// caller built, so that two scrapes of one state read the same.
pub fn format_labels<K: AsRef<str>, V: AsRef<str>>(labels: &[(K, V)]) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let mut out = String::from("{");
    for (index, (key, value)) in labels.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(key.as_ref());
        out.push_str("=\"");
        push_escaped(&mut out, value.as_ref());
        out.push('"');
    }
    out.push('}');
    out
}

/// The labels of a `_bucket` line: `le` first, then the labels of the histogram.
///
/// A histogram that carries a label named `le` of its own keeps it in the first place and
/// replaces the bound with its value. Python builds `{"le": bound, **labels}`, and a test of
/// Python holds that result. No route has such a label.
pub fn format_histogram_bucket_labels<K: AsRef<str>, V: AsRef<str>>(
    le: &str,
    base: &[(K, V)],
) -> String {
    let mut pairs: Vec<(&str, &str)> = Vec::with_capacity(base.len() + 1);
    let own_le = base.iter().find(|(key, _)| key.as_ref() == "le");
    match own_le {
        Some((_, value)) => pairs.push(("le", value.as_ref())),
        None => pairs.push(("le", le)),
    }
    pairs.extend(
        base.iter()
            .filter(|(key, _)| key.as_ref() != "le")
            .map(|(key, value)| (key.as_ref(), value.as_ref())),
    );
    format_labels(&pairs)
}

/// `_format_prom_value`: an `int` prints as it is. A `float` prints as its `repr`, and the three
/// values that `repr` writes in lower case are `NaN`, `+Inf` and `-Inf` here.
pub fn format_value(value: Number) -> String {
    match value {
        Number::Int(whole) => whole.to_string(),
        Number::Float(real) if real.is_nan() => "NaN".to_owned(),
        Number::Float(real) if real == f64::INFINITY => "+Inf".to_owned(),
        Number::Float(real) if real == f64::NEG_INFINITY => "-Inf".to_owned(),
        Number::Float(real) => float_repr(real),
    }
}

/// HELP, TYPE and one line, for a name that has only one sample.
pub fn format_metric<K: AsRef<str>, V: AsRef<str>>(
    name: &str,
    value: Number,
    help_text: &str,
    metric_type: &str,
    labels: &[(K, V)],
) -> String {
    format!(
        "# HELP {name} {help_text}\n# TYPE {name} {metric_type}\n{name}{} {}\n",
        format_labels(labels),
        format_value(value)
    )
}

/// HELP and TYPE once, then one line per sample. A strict parser refuses a second TYPE line for
/// the same name. No sample gives no text.
pub fn format_metric_family(
    name: &str,
    help_text: &str,
    metric_type: &str,
    samples: &[Sample],
) -> String {
    if samples.is_empty() {
        return String::new();
    }
    let mut out = format!("# HELP {name} {help_text}\n# TYPE {name} {metric_type}\n");
    for sample in samples {
        out.push_str(name);
        out.push_str(&format_labels(&sample.labels));
        out.push(' ');
        out.push_str(&format_value(sample.value));
        out.push('\n');
    }
    out
}

/// A histogram family: for each observation the buckets by bound, `_sum` and `_count`.
///
/// The bounds are sorted, and `+Inf` closes the list. When the buckets bring no `+Inf` of their
/// own, its line shows the count. When they bring one, its line shows their value, and
/// `_count` shows the count: nothing here makes the two agree. No observation gives no text.
pub fn format_histogram_family(
    name: &str,
    help_text: &str,
    observations: &[Observation],
) -> String {
    let mut out = String::new();
    for observation in observations {
        if out.is_empty() {
            out.push_str(&format!(
                "# HELP {name} {help_text}\n# TYPE {name} histogram\n"
            ));
        }
        let mut buckets = observation.buckets.clone();
        buckets.sort_by(|a, b| a.0.total_cmp(&b.0));
        if buckets
            .last()
            .is_none_or(|(bound, _)| *bound != f64::INFINITY)
        {
            buckets.push((f64::INFINITY, observation.count));
        }
        for (bound, value) in &buckets {
            let le = if *bound == f64::INFINITY {
                "+Inf".to_owned()
            } else {
                float_repr(*bound)
            };
            out.push_str(&format!(
                "{name}_bucket{} {}\n",
                format_histogram_bucket_labels(&le, &observation.labels),
                value
            ));
        }
        let labels = format_labels(&observation.labels);
        out.push_str(&format!(
            "{name}_sum{labels} {}\n",
            format_value(Number::Float(observation.sum_seconds))
        ));
        out.push_str(&format!("{name}_count{labels} {}\n", observation.count));
    }
    out
}

/// Everything the scrape shows, as the route read it.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub uptime_seconds: Option<f64>,
    /// `None` and the empty text are the same: no `version` label.
    pub version: Option<String>,
    pub build: Option<BuildInfo>,
    pub sse: Option<StatsSnapshot>,
    pub token_age_seconds: Option<i64>,
    pub task_queue: Option<TaskQueueFigures>,
    /// ERROR and CRITICAL lines of the last five minutes.
    pub recent_errors: Option<usize>,
    pub notification: Option<NotificationSummary>,
    /// One histogram for each channel that has sent, in the order of its first send.
    pub notification_latency: Vec<(String, LatencySnapshot)>,
    pub tool_calls: Vec<(String, ToolStats)>,
    pub tool_latency: Vec<ToolLatency>,
}

/// The two figures of the task queue that the scrape shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskQueueFigures {
    pub total: usize,
    pub max_tasks: usize,
}

const NO_LABELS: [(&str, &str); 0] = [];

fn counter(name: &str, value: impl Into<Number>, help: &str) -> String {
    format_metric(name, value.into(), help, "counter", &NO_LABELS)
}

fn gauge(name: &str, value: impl Into<Number>, help: &str) -> String {
    format_metric(name, value.into(), help, "gauge", &NO_LABELS)
}

fn pair(key: &str, value: &str) -> (String, String) {
    (key.to_owned(), value.to_owned())
}

/// A figure of the bus that prints as one line: the name, the help and the reader.
type SseFigure = (&'static str, &'static str, fn(&StatsSnapshot) -> Number);

const SSE_COUNTERS: [SseFigure; 5] = [
    ("aiia_sse_emit_total", "Total SSE events emitted.", |s| {
        Number::from(s.emit_total)
    }),
    (
        "aiia_sse_gap_warnings_total",
        "Total gap_warning events sent because the event ID that a client resumed from was older than the history window.",
        |s| Number::from(s.gap_warnings_emitted),
    ),
    (
        "aiia_sse_backpressure_discards_total",
        "Total times the server dropped a subscriber because its queue was full or its backlog went over the threshold.",
        |s| Number::from(s.backpressure_discards),
    ),
    (
        "aiia_sse_heartbeat_total",
        "Total SSE heartbeat events (\"event: heartbeat\") pushed to subscribers.",
        |s| Number::from(s.heartbeat_total),
    ),
    (
        "aiia_sse_oversize_drops_total",
        "Total events dropped because their serialized payload exceeded the per-event size cap.",
        |s| Number::from(s.oversize_drops),
    ),
];

const SSE_GAUGES: [SseFigure; 3] = [
    (
        "aiia_sse_subscriber_count",
        "Current active SSE subscribers (instantaneous).",
        |s| Number::from(s.subscriber_count),
    ),
    (
        "aiia_sse_history_size",
        "Number of events now in the SSE history buffer (instantaneous, at most 128).",
        |s| Number::from(s.history_size),
    ),
    (
        "aiia_sse_latest_event_id",
        "Monotonically increasing ID of the last SSE event emitted.",
        |s| Number::from(s.latest_event_id),
    ),
];

const SSE_EMIT_BY_TYPE_HELP: &str = "Total SSE events emitted, partitioned by event_type (sum of all event_type series equals aiia_sse_emit_total).";

const SSE_LATENCY_HELP: &str = "Latency from emit to delivery of an SSE event, in milliseconds. A gauge with a quantile label, from at most the last 512 samples.";

const SSE_SCHEMA_VIOLATION_HELP: &str = "Total SSE emit payload schema violations. The server counts them only when AIIA_SSE_SCHEMA_VALIDATE is warn or strict, and omits this metric when the toggle is off. Use an 'absent(...)' alert rule to tell 'monitoring off' from 'monitoring on with 0 violations'. Multi-field violations on one emit count as 1.";

const TOKEN_AGE_HELP: &str = "Seconds since the API token (network_security.api_token) was last rotated. It matches the age_seconds field of GET /api/system/api-token-info. The metric is absent when no token is set, or when api_token_rotated_at cannot be parsed or is in the future. Use it in alert rules such as 'aiia_token_age_seconds > 90 * 86400' to find a stale token (NIST SP 800-63B rotation guidance).";

/// One family of the notification channels. A channel that has no figure for it (a rate before
/// the first attempt) has no line.
struct ProviderFamily {
    /// The name after `aiia_notification_`.
    suffix: &'static str,
    help: &'static str,
    metric_type: &'static str,
    read: fn(&ProviderHealth) -> Option<Number>,
}

const PROVIDER_FAMILIES: [ProviderFamily; 7] = [
    ProviderFamily {
        suffix: "attempts_total",
        help: "Notification attempts per provider.",
        metric_type: "counter",
        read: |p| Some(Number::from(p.attempts)),
    },
    ProviderFamily {
        suffix: "success_total",
        help: "Notification successful deliveries per provider.",
        metric_type: "counter",
        read: |p| Some(Number::from(p.success)),
    },
    ProviderFamily {
        suffix: "failure_total",
        help: "Notification failed deliveries per provider.",
        metric_type: "counter",
        read: |p| Some(Number::from(p.failure)),
    },
    ProviderFamily {
        suffix: "success_rate",
        help: "Per-provider notification delivery success rate (0.0–1.0).",
        metric_type: "gauge",
        read: |p| p.success_rate.map(Number::Float),
    },
    ProviderFamily {
        suffix: "avg_latency_ms",
        help: "Per-provider average notification delivery latency in ms.",
        metric_type: "gauge",
        read: |p| p.avg_latency_ms.map(Number::Float),
    },
    ProviderFamily {
        suffix: "success_streak",
        help: "Consecutive successful deliveries per provider.",
        metric_type: "gauge",
        read: |p| Some(Number::from(p.success_streak)),
    },
    ProviderFamily {
        suffix: "failure_streak",
        help: "Consecutive failed deliveries per provider.",
        metric_type: "gauge",
        read: |p| Some(Number::from(p.failure_streak)),
    },
];

/// The scrape of one state.
pub fn render(sources: &Sources) -> String {
    let mut out = String::new();
    process_lines(sources, &mut out);
    if let Some(snapshot) = &sources.sse {
        sse_lines(snapshot, &mut out);
    }
    if let Some(age) = sources.token_age_seconds {
        out.push_str(&gauge("aiia_token_age_seconds", age, TOKEN_AGE_HELP));
    }
    if let Some(queue) = sources.task_queue {
        out.push_str(&gauge(
            "aiia_task_queue_size",
            queue.total,
            "Current number of tasks in the task queue (instantaneous). It counts pending, active and completed tasks that the server has not removed yet.",
        ));
        out.push_str(&gauge(
            "aiia_task_queue_max",
            queue.max_tasks,
            "Configured capacity of the task queue (max_tasks) for unanswered tasks. Answered tasks that wait for cleanup do not count.",
        ));
    }
    if let Some(errors) = sources.recent_errors {
        out.push_str(&gauge(
            "aiia_recent_errors_5min",
            errors,
            "Number of ERROR/CRITICAL log entries in the last 5 minutes (rolling).",
        ));
    }
    if let Some(summary) = &sources.notification {
        notification_lines(summary, &mut out);
    }
    notification_latency_lines(&sources.notification_latency, &mut out);
    tool_lines(&sources.tool_calls, &sources.tool_latency, &mut out);
    out
}

fn process_lines(sources: &Sources, out: &mut String) {
    if let Some(uptime) = sources.uptime_seconds {
        out.push_str(&gauge(
            "aiia_uptime_seconds",
            uptime,
            "Process uptime in seconds since the AI Intervention Agent server started.",
        ));
    }
    let version = sources.version.as_deref().filter(|text| !text.is_empty());
    if version.is_none() && sources.build.is_none() {
        return;
    }
    let mut labels: Vec<(String, String)> = Vec::new();
    if let Some(version) = version {
        labels.push(pair("version", version));
    }
    if let Some(build) = &sources.build {
        labels.push(pair("git_commit", &build.git_commit));
        labels.push(pair("git_branch", &build.git_branch));
        labels.push(pair("git_dirty", &build.git_dirty));
    }
    out.push_str(&format_metric(
        "aiia_build_info",
        Number::Int(1),
        "Static labels carrying build metadata; value is always 1 (info-style gauge).",
        "gauge",
        &labels,
    ));
}

fn sse_lines(snapshot: &StatsSnapshot, out: &mut String) {
    for (name, help, read) in SSE_COUNTERS {
        out.push_str(&counter(name, read(snapshot), help));
    }
    // Sorted by name, so that a scrape does not depend on which event came first.
    if !snapshot.emit_by_type.is_empty() {
        let mut kinds: Vec<(&String, &u64)> = snapshot.emit_by_type.iter().collect();
        kinds.sort_by(|a, b| a.0.cmp(b.0));
        let samples: Vec<Sample> = kinds
            .into_iter()
            .map(|(kind, count)| Sample {
                labels: vec![pair("event_type", kind)],
                value: Number::from(*count),
            })
            .collect();
        out.push_str(&format_metric_family(
            "aiia_sse_emit_by_type_total",
            SSE_EMIT_BY_TYPE_HELP,
            "counter",
            &samples,
        ));
    }
    for (name, help, read) in SSE_GAUGES {
        out.push_str(&gauge(name, read(snapshot), help));
    }
    // One metric call for each quantile, as Python does, so HELP and TYPE print twice. A strict
    // parser would refuse that. The scrape keeps it, because the text is what monitors know.
    for (quantile, reading) in [
        ("0.5", snapshot.latency_ms.p50_ms),
        ("0.95", snapshot.latency_ms.p95_ms),
    ] {
        if let Some(milliseconds) = reading {
            out.push_str(&format_metric(
                "aiia_sse_emit_to_deliver_ms",
                Number::Float(milliseconds),
                SSE_LATENCY_HELP,
                "gauge",
                &[("quantile", quantile)],
            ));
        }
    }
    if snapshot.schema_validate_mode != SchemaMode::Off {
        out.push_str(&counter(
            "aiia_sse_schema_violation_total",
            snapshot.schema_violation_total,
            SSE_SCHEMA_VIOLATION_HELP,
        ));
    }
}

fn notification_lines(summary: &NotificationSummary, out: &mut String) {
    out.push_str(&gauge(
        "aiia_notification_enabled",
        i64::from(summary.enabled),
        "Whether the notification subsystem is enabled (1) or disabled (0).",
    ));
    out.push_str(&gauge(
        "aiia_notification_queue_size",
        summary.queue_size,
        "Current backlog size of the notification delivery queue.",
    ));
    if let Some(rate) = summary.delivery_success_rate {
        out.push_str(&gauge(
            "aiia_notification_delivery_success_rate",
            rate,
            "Aggregated notification delivery success rate (0.0–1.0).",
        ));
    }
    out.push_str(&counter(
        "aiia_notification_events_finalized_total",
        summary.events_finalized,
        "Total notification events that have reached a terminal state (success or final failure).",
    ));
    out.push_str(&gauge(
        "aiia_notification_events_in_flight",
        summary.events_in_flight,
        "Notification events currently in flight (between submit and terminal state).",
    ));
    for family in &PROVIDER_FAMILIES {
        let samples: Vec<Sample> = summary
            .per_provider
            .iter()
            .filter_map(|(name, health)| {
                let value = (family.read)(health.as_ref()?)?;
                Some(Sample {
                    labels: vec![pair("provider", name)],
                    value,
                })
            })
            .collect();
        out.push_str(&format_metric_family(
            &format!("aiia_notification_{}", family.suffix),
            family.help,
            family.metric_type,
            &samples,
        ));
    }
}

fn notification_latency_lines(latencies: &[(String, LatencySnapshot)], out: &mut String) {
    let observations: Vec<Observation> = latencies
        .iter()
        .map(|(provider, snapshot)| Observation {
            labels: vec![pair("provider", provider)],
            buckets: snapshot.buckets.clone(),
            count: snapshot.count,
            sum_seconds: snapshot.sum_seconds,
        })
        .collect();
    out.push_str(&format_histogram_family(
        "aiia_notification_send_duration_seconds",
        "Notification send duration distribution per provider. Buckets run from 0.05s to 10s; the MCP tool duration histogram uses its own, longer buckets.",
        &observations,
    ));
}

fn tool_lines(calls: &[(String, ToolStats)], latencies: &[ToolLatency], out: &mut String) {
    let mut samples = Vec::with_capacity(calls.len() * 2);
    for (tool, stats) in calls {
        for (status, count) in [("success", stats.success), ("failure", stats.failure)] {
            samples.push(Sample {
                labels: vec![pair("tool", tool), pair("status", status)],
                value: Number::from(count),
            });
        }
    }
    out.push_str(&format_metric_family(
        "aiia_mcp_tool_calls_total",
        "Total MCP tool invocations by tool name and outcome. The outcome is failure when the tool raised an exception, and success when it returned normally.",
        "counter",
        &samples,
    ));
    let observations: Vec<Observation> = latencies
        .iter()
        .map(|row| Observation {
            labels: vec![pair("tool", &row.tool), pair("status", row.status.as_str())],
            buckets: LATENCY_BUCKETS
                .iter()
                .copied()
                .zip(row.buckets.iter().copied())
                .collect(),
            count: row.count,
            sum_seconds: row.sum_seconds,
        })
        .collect();
    out.push_str(&format_histogram_family(
        "aiia_mcp_tool_call_duration_seconds",
        "MCP tool invocation duration distribution by tool name and outcome. The buckets suit human-in-the-loop feedback latency: from 0.1s (instant) to 600s (a long research round).",
        &observations,
    ));
}
