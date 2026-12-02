//! Replays `contract/vectors/logging_dedup.json.gz`, recorded from `enhanced_logging.py`.

use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::logging::{DEDUP_MAX_CACHE_SIZE, DEDUP_WINDOW_SECONDS, LogDeduplicator};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn deduplicator_matches_python() {
    let data = vectors::load("logging_dedup").expect("load vectors");
    let mut replay = Replay::new();
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        let window = scenario["window"].as_f64().expect("window");
        let limit = scenario["limit"].as_u64().expect("limit");
        let clock = Arc::new(ManualClock::new(0.0));
        clock.advance(scenario["start"].as_f64().expect("start"));
        let mut dedup = LogDeduplicator::new(
            clock.clone(),
            window,
            usize::try_from(limit).expect("limit fits"),
        );

        let mut results = Vec::new();
        let mut universe: Vec<&str> = Vec::new();
        for step in scenario["steps"].as_array().expect("steps") {
            if let Some(seconds) = step["advance"].as_f64() {
                clock.advance(seconds);
                continue;
            }
            let message = step["log"].as_str().expect("a log step");
            if !universe.contains(&message) {
                universe.push(message);
            }
            let (should, info) = dedup.should_log(message);
            results.push(json!([should, info, dedup.len()]));
        }
        let present: Vec<bool> = universe.iter().map(|m| dedup.contains(m)).collect();

        let got = json!({"universe": universe, "results": results, "present": present});
        let input = json!([
            scenario["name"],
            scenario["window"],
            scenario["limit"],
            scenario["start"]
        ]);
        replay.check("LogDeduplicator", &input, &got, &scenario["out"]);
    }
    replay.finish("logging_dedup");
}

#[test]
fn defaults_match_python() {
    let data = vectors::load("logging_dedup").expect("load vectors");
    let constants = &data["constants"];
    assert_eq!(constants["time_window"], Value::from(DEDUP_WINDOW_SECONDS));
    assert_eq!(
        constants["max_cache_size"],
        Value::from(DEDUP_MAX_CACHE_SIZE)
    );
}
