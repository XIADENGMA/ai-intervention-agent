//! Replays the scenarios of `contract/vectors/logging_pipeline.json.gz` that `tracing` can
//! express, through real `tracing` events and real `log` records and the layer.
//!
//! `tracing` has four levels where Python has more, so the recorder marks the scenarios that use
//! only DEBUG to ERROR. Every other step of a library line takes the `log` crate, the rest take
//! `tracing`. A `warning_once` has no `log` form, so it always takes `tracing`.

mod common;

use ai_intervention_agent::logging::{Logging, warning_once};
use aiia_contract::vectors::{self, Replay};
use common::{Harness, text};
use serde_json::Value;
use tracing_log::LogTracer;
use tracing_log::log::{self, Log};
use tracing_subscriber::layer::SubscriberExt;

/// Calls the `tracing` macro of `level` for a target. Macros need the target as a literal.
macro_rules! event_at {
    ($target:literal, $level:expr, $message:expr) => {
        match $level {
            10 => tracing::debug!(target: $target, "{}", $message),
            20 => tracing::info!(target: $target, "{}", $message),
            30 => tracing::warn!(target: $target, "{}", $message),
            40 => tracing::error!(target: $target, "{}", $message),
            other => panic!("level {other} is not a tracing level"),
        }
    };
}

fn emit_with_tracing(logger: &str, level: i64, message: &str) {
    match logger {
        "ai_intervention_agent.app" => {
            event_at!("ai_intervention_agent::app", level, message)
        }
        "ai_intervention_agent.app.web" => {
            event_at!("ai_intervention_agent::app::web", level, message)
        }
        "ai_intervention_agent.app.web.routes" => {
            event_at!("ai_intervention_agent::app::web::routes", level, message)
        }
        "ai_intervention_agent.svc" => {
            event_at!("ai_intervention_agent::svc", level, message)
        }
        "lib" => event_at!("lib", level, message),
        "lib.client" => event_at!("lib::client", level, message),
        "lib.client.pool" => event_at!("lib::client::pool", level, message),
        "hyper.util" => event_at!("hyper::util", level, message),
        other => panic!("no target for {other}"),
    }
}

fn emit_with_log_crate(logger: &str, level: i64, message: &str) {
    let level = match level {
        10 => log::Level::Debug,
        20 => log::Level::Info,
        30 => log::Level::Warn,
        40 => log::Level::Error,
        other => panic!("level {other} is not a log level"),
    };
    let target = logger.replace('.', "::");
    // `LogTracer::new()` does not raise the global maximum that `LogTracer::init()` does.
    log::set_max_level(log::LevelFilter::Trace);
    LogTracer::new().log(
        &log::Record::builder()
            .level(level)
            .target(&target)
            .args(format_args!("{message}"))
            .build(),
    );
}

fn emit_once(logger: &str, cause: &str, message: &str) {
    macro_rules! once_at {
        ($target:literal) => {
            warning_once!(target: $target, cause, "{}", message)
        };
    }
    match logger {
        "ai_intervention_agent.app" => once_at!("ai_intervention_agent::app"),
        "ai_intervention_agent.app.web" => once_at!("ai_intervention_agent::app::web"),
        "ai_intervention_agent.app.web.routes" => {
            once_at!("ai_intervention_agent::app::web::routes")
        }
        "ai_intervention_agent.svc" => once_at!("ai_intervention_agent::svc"),
        other => panic!("no target for {other}"),
    }
}

fn emit(index: usize, step: &Value) {
    let (logger, message) = (text(step, "logger"), text(step, "message"));
    if text(step, "op") == "once" {
        return emit_once(logger, text(step, "cause"), message);
    }
    let level = step["level"].as_i64().expect("a level");
    if text(step, "op") == "library" && index % 2 == 1 {
        emit_with_log_crate(logger, level, message);
    } else {
        emit_with_tracing(logger, level, message);
    }
}

#[test]
fn layer_matches_python() {
    let data = vectors::load("logging_pipeline").expect("load vectors");
    let mut replay = Replay::new();
    let mut scenarios = 0;
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        if scenario["tracing"] != true {
            continue;
        }
        scenarios += 1;
        let harness = Harness::new(scenario);
        let steps = scenario["ops"].as_array().expect("steps");
        let want = scenario["out"].as_array().expect("results");
        let subscriber = tracing_subscriber::registry().with(harness.logging.layer());
        let got: Vec<Value> = tracing::subscriber::with_default(subscriber, || {
            steps
                .iter()
                .enumerate()
                .map(|(index, step)| harness.step(step, |_: &Logging, step| emit(index, step)))
                .collect()
        });
        for (index, ((step, got), want)) in steps.iter().zip(&got).zip(want).enumerate() {
            let what = format!("layer, {} step {index}", scenario["name"]);
            replay.check(&what, step, got, want);
        }
    }
    assert!(
        scenarios > 100,
        "only {scenarios} scenarios can use tracing"
    );
    replay.finish("logging_layer");
}
