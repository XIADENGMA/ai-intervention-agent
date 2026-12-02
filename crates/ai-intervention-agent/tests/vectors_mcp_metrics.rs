//! Replays `contract/vectors/mcp_metrics.json`: the counters and the latency histograms of the
//! tool calls, after every step of a script of calls, resets and cancelled calls.
//!
//! The registry is global, so one test runs all the scripts one after the other.

use std::time::Duration;

use ai_intervention_agent::mcp::metrics::{self, LATENCY_BUCKETS, Status};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// What the two readers return, in the shape the recorder wrote.
fn state() -> Value {
    let stats: Vec<Value> = metrics::tool_call_stats()
        .into_iter()
        .map(|(tool, counts)| {
            json!([tool, {
                "success": counts.success,
                "failure": counts.failure,
                "total": counts.total,
            }])
        })
        .collect();
    let latency: Vec<Value> = metrics::latency_snapshot()
        .into_iter()
        .map(|row| {
            json!({
                "tool": row.tool,
                "status": row.status.as_str(),
                "count": row.count,
                "sum_ns": (row.sum_seconds * 1e9).round() as i64,
                "buckets": row.buckets,
                // The `+Inf` bucket holds every call.
                "inf": row.count,
            })
        })
        .collect();
    json!({"stats": stats, "latency": latency})
}

fn apply(op: &Value) {
    match op[0].as_str().expect("op name") {
        "reset" => metrics::reset(),
        "call" => {
            let status = match op[2].as_str().expect("outcome") {
                "success" => Status::Success,
                "failure" => Status::Failure,
                // A cancelled call is neither: the middleware sees no result and no error.
                "cancel" => return,
                other => panic!("unknown outcome {other}"),
            };
            metrics::record_call(
                op[1].as_str().expect("tool"),
                status,
                Duration::from_nanos(op[3].as_u64().expect("nanoseconds")),
            );
        }
        other => panic!("unknown op {other}"),
    }
}

#[test]
fn counts_and_histograms_match_python_after_every_step() {
    let data = vectors::load("mcp_metrics").expect("load vectors");
    let bounds: Vec<f64> = data["bounds"]
        .as_array()
        .expect("bounds")
        .iter()
        .map(|bound| bound.as_f64().expect("bound"))
        .collect();
    assert_eq!(bounds, LATENCY_BUCKETS);

    let mut replay = Replay::new();
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        metrics::reset();
        let ops = scenario["ops"].as_array().expect("ops");
        let states = scenario["states"].as_array().expect("states");
        for (index, (op, expected)) in ops.iter().zip(states).enumerate() {
            apply(op);
            let input = json!({"script": ops[..=index], "last": op});
            replay.check("step", &input, &state(), expected);
        }
    }
    metrics::reset();
    replay.finish("mcp_metrics");
}
