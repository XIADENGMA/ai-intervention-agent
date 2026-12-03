//! Replays `contract/vectors/tasks_gap_sse.json.gz`: the latency ring of the event bus and the
//! counter of schema violations, with the readings and the events of the Python tests.
//!
//! Locks `tests/test_sse_emit_to_deliver_latency_r134.py` and
//! `tests/test_sse_schema_violation_metric_r207.py`.

use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::web::prometheus::{Sources, render};
use ai_intervention_agent::web::sse::{EventBus, SchemaMode};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

const METRIC: &str = "aiia_sse_schema_violation_total";

fn bus(mode: SchemaMode) -> (EventBus, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(1_700_000_000.0));
    (EventBus::with_mode(clock.clone(), mode), clock)
}

#[test]
fn the_readings_give_the_percentiles_of_python() {
    let data = vectors::load("tasks_gap_sse").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["latency"].as_array().expect("latency cases") {
        let (bus, _clock) = bus(SchemaMode::Off);
        for reading in case["readings"].as_array().expect("readings") {
            bus.record_latency_ns(reading.as_i64().expect("a reading"));
        }
        let got = bus.stats_snapshot().to_json()["latency_ms"].clone();
        replay.check("readings", &case["readings"], &got, &case["stats"]);
        replay.check(
            "readings (compute)",
            &case["readings"],
            &got,
            &case["snapshot"],
        );
    }
    replay.finish("tasks_gap_sse latency");
}

#[test]
fn an_emit_stamps_the_event_and_a_fresh_bus_has_every_counter() {
    let data = vectors::load("tasks_gap_sse").expect("load vectors");
    let (bus, clock) = bus(SchemaMode::Off);
    // The monotonic clock of a process is never at zero.
    clock.advance(5.0);
    bus.emit("task_changed", &json!({"task_id": "t-r134"}));
    let history = bus.history_snapshot();
    let stamp = history.first().and_then(|event| event.emit_ns);
    let got = json!({
        "history": history.len(),
        "has_stamp": stamp.is_some(),
        "positive": stamp.is_some_and(|ns| ns > 0),
        "after_one_emit": bus.stats_snapshot().to_json(),
        "fresh": fresh_snapshot(),
    });
    let mut replay = Replay::new();
    replay.check("emit", &json!("task_changed"), &got, &data["emit_stamp"]);
    replay.finish("tasks_gap_sse emit");
}

fn fresh_snapshot() -> Value {
    bus(SchemaMode::Off).0.stats_snapshot().to_json()
}

#[test]
fn the_violation_counter_and_its_metric_follow_the_mode() {
    let data = vectors::load("tasks_gap_sse").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["violations"].as_array().expect("violation cases") {
        let mode = SchemaMode::parse(case["mode"].as_str().unwrap_or(""));
        let (bus, _clock) = bus(mode);
        for event in case["emits"].as_array().expect("emits") {
            bus.emit(event[0].as_str().expect("event type"), &event[1]);
        }
        let snapshot = bus.stats_snapshot();
        let text = render(&Sources {
            sse: Some(snapshot.clone()),
            ..Sources::default()
        });
        let lines: Vec<&str> = text.lines().filter(|line| line.contains(METRIC)).collect();
        let got = json!({
            "mode": case["mode"],
            "emits": case["emits"],
            "validate_mode": snapshot.schema_validate_mode.as_str(),
            "total": snapshot.schema_violation_total,
            "lines": lines,
        });
        replay.check(
            "violations",
            &json!([case["mode"], case["emits"]]),
            &got,
            case,
        );
    }
    replay.finish("tasks_gap_sse violations");
}
