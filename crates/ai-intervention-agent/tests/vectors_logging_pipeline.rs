//! Replays `contract/vectors/logging_pipeline.json.gz`, recorded from `enhanced_logging.py`.
//!
//! A scenario is a run of log calls with a clock that only moves when it says so. Each step
//! gives the lines that it wrote to stderr and, for the steps that ask a question, the answer.
//! Here the lines go straight into the pipeline. `vectors_logging_layer.rs` sends them through
//! `tracing`.

mod common;

use ai_intervention_agent::logging::{LogEvent, Logging, Source};
use aiia_contract::vectors::{self, Replay};
use common::{Harness, text};
use serde_json::Value;

fn log_directly(logging: &Logging, step: &Value) {
    let source = match text(step, "op") {
        "once" => Source::AppOnce(text(step, "cause")),
        "library" => Source::Library,
        _ => Source::App,
    };
    logging.log(&LogEvent {
        logger: text(step, "logger"),
        level: step["level"].as_i64().unwrap_or_default(),
        message: text(step, "message"),
        source,
    });
}

#[test]
fn pipeline_matches_python() {
    let data = vectors::load("logging_pipeline").expect("load vectors");
    let mut replay = Replay::new();
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        let harness = Harness::new(scenario);
        let steps = scenario["ops"].as_array().expect("steps");
        let want = scenario["out"].as_array().expect("results");
        assert_eq!(steps.len(), want.len(), "{}", scenario["name"]);
        for (index, (step, want)) in steps.iter().zip(want).enumerate() {
            let got = harness.step(step, log_directly);
            let what = format!("Logging, {} step {index}", scenario["name"]);
            replay.check(&what, step, &got, want);
        }
    }
    replay.finish("logging_pipeline");
}
