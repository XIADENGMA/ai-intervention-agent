//! Replays `contract/vectors/logging_level.json`, recorded from `enhanced_logging.py`.

use std::io;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::logging::{
    LOG_LEVEL_ENV_VAR, LogLevel, Logging, VALID_LOG_LEVELS, Zone, effective_level, level_name,
    resolve_log_level,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn level_names_match_python() {
    let data = vectors::load("logging_level").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["level_name"].as_array().expect("cases") {
        let number = case["in"].as_i64().expect("a number");
        replay.check(
            "level_name",
            &case["in"],
            &json!(level_name(number)),
            &case["out"],
        );
    }
    replay.finish("logging_level names");
}

#[test]
fn phrases_pick_the_level_like_python() {
    let data = vectors::load("logging_level").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["effective_level"].as_array().expect("cases") {
        let got = effective_level(
            case["message"].as_str().expect("a message"),
            case["level"].as_i64().expect("a level"),
        );
        let input = json!([case["message"], case["level"]]);
        replay.check("effective_level", &input, &json!(got), &case["out"]);
    }
    for pair in data["level_mapping"].as_array().expect("phrases") {
        let phrase = pair[0].as_str().expect("a phrase");
        let got = effective_level(phrase, 25);
        replay.check("phrase", &pair[0], &json!(got), &pair[1]);
    }
    replay.finish("logging_level phrases");
}

#[test]
fn config_and_environment_resolve_like_python() {
    let data = vectors::load("logging_level").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["resolve"].as_array().expect("cases") {
        let resolved = resolve_log_level(
            case["env"].as_str(),
            case["config"].as_str().expect("a config value"),
        );
        let notices: Vec<Value> = resolved
            .notices
            .iter()
            .map(|notice| json!([level_name(notice.level), notice.text]))
            .collect();
        let got = json!({"level": resolved.level.name(), "notices": notices});
        let input = json!([case["env"], case["config"]]);
        replay.check("resolve_log_level", &input, &got, &case["out"]);
    }
    replay.finish("logging_level resolve");
}

#[test]
fn runtime_level_follows_python() {
    let data = vectors::load("logging_level").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["runtime"].as_array().expect("sequences") {
        let logging = Logging::new(
            Arc::new(ManualClock::new(0.0)),
            Box::new(io::sink()),
            Zone::Fixed(0),
        );
        let mut got = Vec::new();
        for step in case["ops"].as_array().expect("steps") {
            got.push(match step["set"].as_str() {
                Some(name) => match logging.set_runtime_level(name) {
                    Ok(change) => json!({"ok": change}),
                    Err(error) => json!({"error": error.to_string()}),
                },
                None => json!(logging.current_level()),
            });
        }
        replay.check(
            "runtime level",
            &case["ops"],
            &Value::Array(got),
            &case["out"],
        );
    }
    replay.finish("logging_level runtime");
}

#[test]
fn constants_match_python() {
    let data = vectors::load("logging_level").expect("load vectors");
    let constants = &data["constants"];
    assert_eq!(constants["valid_log_levels"], json!(VALID_LOG_LEVELS));
    assert_eq!(constants["env_var"], json!(LOG_LEVEL_ENV_VAR));
    for level in LogLevel::ALL {
        assert_eq!(
            constants["log_level_map"][level.name()],
            json!(level.number()),
            "{level}"
        );
    }
}
