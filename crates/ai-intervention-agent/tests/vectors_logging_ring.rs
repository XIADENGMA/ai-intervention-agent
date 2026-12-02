//! Replays `contract/vectors/logging_ring.json.gz`, recorded from `enhanced_logging.py`.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::logging::{
    LogEntry, Logging, RING_ENDPOINT_DEFAULT_LIMIT, RING_MAXLEN, RING_MESSAGE_MAXLEN,
    RING_SERVER_INFO_LIMIT, Zone,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// A clock that shows the time that a step sets.
struct SetClock(Mutex<f64>);

impl SetClock {
    fn set(&self, seconds: f64) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = seconds;
    }
}

impl Clock for SetClock {
    fn unix_seconds(&self) -> f64 {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn monotonic_seconds(&self) -> f64 {
        0.0
    }
}

fn run_scenario(scenario: &Value) -> Vec<Value> {
    let clock = Arc::new(SetClock(Mutex::new(0.0)));
    let logging = Logging::new(clock.clone(), Box::new(io::sink()), Zone::Fixed(0));
    let mut out = Vec::new();
    for step in scenario["ops"].as_array().expect("steps") {
        match step["op"].as_str().expect("an op") {
            "record" => {
                clock.set(step["now"].as_f64().expect("now"));
                logging.record_to_ring(
                    step["level"].as_i64().expect("level"),
                    step["name"].as_str().expect("name"),
                    step["message"].as_str().expect("message"),
                );
            }
            "recent" => {
                let entries = logging.recent_logs(step["limit"].as_i64());
                out.push(if step["view"] == "messages" {
                    let messages: Vec<&str> = entries
                        .iter()
                        .map(|e: &LogEntry| e.message.as_str())
                        .collect();
                    json!(messages)
                } else {
                    json!(entries)
                });
            }
            "stats" => {
                let (errors, total) =
                    logging.recent_error_stats(step["cutoff"].as_f64().expect("cutoff"));
                out.push(json!([errors, total]));
            }
            "clear" => logging.clear_recent_logs(),
            other => panic!("unknown step {other}"),
        }
    }
    out
}

#[test]
fn ring_matches_python() {
    let data = vectors::load("logging_ring").expect("load vectors");
    let mut replay = Replay::new();
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        let got = Value::Array(run_scenario(scenario));
        replay.check("Logging ring", &scenario["name"], &got, &scenario["out"]);
    }
    replay.finish("logging_ring");
}

#[test]
fn ring_sizes_match_python() {
    let data = vectors::load("logging_ring").expect("load vectors");
    let constants = &data["constants"];
    assert_eq!(constants["maxlen"], json!(RING_MAXLEN));
    assert_eq!(constants["message_maxlen"], json!(RING_MESSAGE_MAXLEN));
    assert_eq!(
        constants["server_info_limit"],
        json!(RING_SERVER_INFO_LIMIT)
    );
    assert_eq!(
        constants["endpoint_default_limit"],
        json!(RING_ENDPOINT_DEFAULT_LIMIT)
    );
}
