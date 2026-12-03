//! Replays `contract/vectors/system_obs_render.json.gz`: the whole text of `GET /api/system/metrics`
//! for sources that the recorder scripted. A source can be absent, and then its families are
//! missing from the text of Python and from this one.

use ai_intervention_agent::mcp::metrics::{Latency as ToolLatency, Status, ToolStats};
use ai_intervention_agent::notify::stats::LatencySnapshot;
use ai_intervention_agent::process_meta::BuildInfo;
use ai_intervention_agent::web::prometheus::{Sources, TaskQueueFigures, render};
use ai_intervention_agent::web::sse::latency::Latency;
use ai_intervention_agent::web::sse::{SchemaMode, StatsSnapshot};
use ai_intervention_agent::web::system_health::notification_summary;
use aiia_contract::vectors::{self, Replay};
use serde_json::Value;

/// The summary reads the clock for ages that the metrics do not show.
const NOW: f64 = 1_700_000_000.0;

fn text(value: &Value) -> &str {
    value.as_str().expect("text")
}

fn count(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

fn float_of(text: &str) -> f64 {
    match text {
        "nan" => f64::NAN,
        "inf" => f64::INFINITY,
        "-inf" => f64::NEG_INFINITY,
        other => other.parse().expect("a float"),
    }
}

fn snapshot(value: &Value) -> StatsSnapshot {
    StatsSnapshot {
        emit_total: count(&value["emit_total"]),
        latest_event_id: count(&value["latest_event_id"]),
        gap_warnings_emitted: count(&value["gap_warnings_emitted"]),
        backpressure_discards: count(&value["backpressure_discards"]),
        subscriber_count: usize::try_from(count(&value["subscriber_count"])).expect("a size"),
        history_size: usize::try_from(count(&value["history_size"])).expect("a size"),
        heartbeat_total: count(&value["heartbeat_total"]),
        oversize_drops: count(&value["oversize_drops"]),
        emit_by_type: value["emit_by_type"]
            .as_object()
            .expect("emit_by_type")
            .iter()
            .map(|(kind, total)| (kind.clone(), count(total)))
            .collect(),
        latency_ms: Latency {
            p50_ms: value["latency_ms"]["p50_ms"].as_f64(),
            p95_ms: value["latency_ms"]["p95_ms"].as_f64(),
            count: usize::try_from(count(&value["latency_ms"]["count"])).expect("a size"),
        },
        schema_validate_mode: SchemaMode::parse(text(&value["schema_validate_mode"])),
        schema_violation_total: count(&value["schema_violation_total"]),
    }
}

/// The bounds with their counts, as the recorder wrote them: `[bound text, count]`.
fn buckets(value: &Value) -> Vec<(f64, u64)> {
    value
        .as_array()
        .expect("buckets")
        .iter()
        .map(|pair| (float_of(text(&pair[0])), count(&pair[1])))
        .collect()
}

fn sources(case: &Value) -> Sources {
    Sources {
        uptime_seconds: case["uptime"].as_f64(),
        version: case["version"].as_str().map(str::to_owned),
        build: case["build"].as_object().map(|build| BuildInfo {
            git_commit: text(&build["git_commit"]).to_owned(),
            git_branch: text(&build["git_branch"]).to_owned(),
            git_dirty: text(&build["git_dirty"]).to_owned(),
        }),
        sse: (!case["sse"].is_null()).then(|| snapshot(&case["sse"])),
        token_age_seconds: case["token_age"].as_i64(),
        task_queue: case["task_queue"]
            .as_object()
            .map(|queue| TaskQueueFigures {
                total: usize::try_from(count(&queue["total"])).expect("a size"),
                max_tasks: usize::try_from(count(&queue["max_tasks"])).expect("a size"),
            }),
        recent_errors: case["recent_errors"]
            .as_u64()
            .map(|errors| usize::try_from(errors).expect("a size")),
        notification: notification_summary(&case["notification"], NOW),
        notification_latency: case["notification_latency"]
            .as_array()
            .expect("notification_latency")
            .iter()
            .map(|row| {
                let state = &row[1];
                (
                    text(&row[0]).to_owned(),
                    LatencySnapshot {
                        count: count(&state["count"]),
                        sum_seconds: state["sum_seconds"].as_f64().expect("a sum"),
                        buckets: buckets(&state["buckets"]),
                    },
                )
            })
            .collect(),
        tool_calls: case["tool_stats"]
            .as_array()
            .expect("tool_stats")
            .iter()
            .map(|row| {
                (
                    text(&row[0]).to_owned(),
                    ToolStats {
                        success: count(&row[1]["success"]),
                        failure: count(&row[1]["failure"]),
                        total: count(&row[1]["total"]),
                    },
                )
            })
            .collect(),
        tool_latency: case["tool_latency"]
            .as_array()
            .expect("tool_latency")
            .iter()
            .map(|row| {
                let state = &row[2];
                let counts = buckets(&state["buckets"]);
                let mut fixed = [0; 8];
                // The last pair is `+Inf`, which the renderer fills in from the count.
                for (slot, (_, value)) in fixed.iter_mut().zip(&counts) {
                    *slot = *value;
                }
                ToolLatency {
                    tool: text(&row[0]).to_owned(),
                    status: match text(&row[1]) {
                        "success" => Status::Success,
                        "failure" => Status::Failure,
                        other => panic!("unknown status {other}"),
                    },
                    count: count(&state["count"]),
                    sum_seconds: state["sum_seconds"].as_f64().expect("a sum"),
                    buckets: fixed,
                }
            })
            .collect(),
    }
}

#[test]
fn the_metrics_text_matches_python_byte_for_byte() {
    let data = vectors::load("system_obs_render").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let got = Value::String(render(&sources(case)));
        let input = {
            let mut input = case.clone();
            if let Some(map) = input.as_object_mut() {
                map.remove("out");
            }
            input
        };
        replay.check("render", &input, &got, &case["out"]);
    }
    replay.finish("system_obs_render");
}
