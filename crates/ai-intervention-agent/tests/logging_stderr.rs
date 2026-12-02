//! The real subscriber in a real process, against what the Python baseline wrote to stderr.
//!
//! The parent test starts this test binary again with `CHILD_ENV` set. The child installs the
//! global subscriber with `logging::init()` and makes the calls of
//! `contract/vectors/logging_stderr.json` through real `tracing` macros and real `log` records.
//! The parent compares what the child wrote to its stderr, byte for byte, once the time at the
//! start of each line is masked. It runs the child in three time zones, because the time of a
//! line is local time and must follow `TZ`.
//!
//! A second child sets the level with `configure_logging_from_config` from the environment
//! variable and a config value that the parent hands it. That one needs a real process, because
//! the test code cannot set an environment variable.

use std::path::Path;
use std::process::Command;

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::logging::{self, InitError, LOG_LEVEL_ENV_VAR, event, warning_once};
use aiia_contract::vectors;
use chrono::NaiveDateTime;
use serde_json::Value;
use tracing_log::log;

const CHILD_ENV: &str = "AIIA_LOGGING_STDERR_CHILD";
const CHILD_TEST: &str = "child_makes_the_calls";
const CONFIG_LEVEL_ENV: &str = "AIIA_LOGGING_CONFIG_LEVEL";
const CONFIGURE_TEST: &str = "child_configures_the_level";
const TIME_LEN: usize = "2023-11-14 22:13:20,000".len();

fn text<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key]
        .as_str()
        .unwrap_or_else(|| panic!("no text {key}"))
}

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

fn app(logger: &str, level: i64, message: &str) {
    match logger {
        "ai_intervention_agent.child" => event_at!("ai_intervention_agent::child", level, message),
        "ai_intervention_agent.child.sub" => {
            event_at!("ai_intervention_agent::child::sub", level, message)
        }
        other => panic!("no target for {other}"),
    }
}

fn once(logger: &str, cause: &str, message: &str) {
    match logger {
        "ai_intervention_agent.child" => {
            warning_once!(target: "ai_intervention_agent::child", cause, "{}", message)
        }
        other => panic!("no target for {other}"),
    }
}

fn library(logger: &str, level: i64, message: &str) {
    match logger {
        "hyper.util" => event_at!("hyper::util", level, message),
        "lib.client" => {
            let level = match level {
                10 => log::Level::Debug,
                20 => log::Level::Info,
                30 => log::Level::Warn,
                40 => log::Level::Error,
                other => panic!("level {other} is not a log level"),
            };
            log::log!(target: "lib::client", level, "{}", message);
        }
        other => panic!("no target for {other}"),
    }
}

/// The child half. Without `CHILD_ENV` it does nothing, so a plain test run passes through it.
#[test]
fn child_makes_the_calls() {
    if std::env::var_os(CHILD_ENV).is_none() {
        return;
    }
    logging::init().expect("install the subscriber");
    logging::init().expect("a second call does nothing");
    let data = vectors::load("logging_stderr").expect("load vectors");
    for op in data["ops"].as_array().expect("ops") {
        let level = || op["level"].as_i64().expect("a level");
        match text(op, "op") {
            "level" => {
                // A level that is not valid is part of the scenario. It writes nothing.
                let _ = logging::set_runtime_level(text(op, "level"));
            }
            "app" => app(text(op, "logger"), level(), text(op, "message")),
            "once" => once(text(op, "logger"), text(op, "cause"), text(op, "message")),
            "event" => {
                assert_eq!(text(op, "name"), "task.created");
                event!(
                    target: "ai_intervention_agent::child",
                    "task.created",
                    task_id = "t 1",
                    count = 3u32,
                    ok = true,
                    ratio = 0.5,
                    nothing = None::<u8>
                );
            }
            "library" => library(text(op, "logger"), level(), text(op, "message")),
            other => panic!("unknown step {other}"),
        }
    }
}

/// The child half of the level test. It does nothing unless the parent hands it a config value.
#[test]
fn child_configures_the_level() {
    let Some(config_level) = std::env::var_os(CONFIG_LEVEL_ENV) else {
        return;
    };
    logging::init().expect("install the subscriber");
    let mut config = Config::default();
    config.web_ui.log_level = config_level.to_string_lossy().into_owned();
    logging::configure_logging_from_config(&ConfigHandle::new(config));
    let data = vectors::load("logging_stderr").expect("load vectors");
    for line in data["configure_lines"].as_array().expect("lines") {
        let level = line["level"].as_i64().expect("a level");
        app("ai_intervention_agent.child", level, text(line, "message"));
    }
}

/// What the test `test` of this binary wrote to stderr in a child process, in time zone `zone`.
/// An environment variable with `None` is removed from the child.
fn run_child(test: &str, zone: &str, envs: &[(&str, Option<&str>)]) -> String {
    let mut command = Command::new(std::env::current_exe().expect("path of the test binary"));
    command
        .args(["--exact", test, "--nocapture", "--test-threads", "1"])
        .env("TZ", zone);
    for (name, value) in envs {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let output = command.output().expect("start the child");
    assert!(
        output.status.success(),
        "the child failed in {zone}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stderr).expect("stderr is UTF-8")
}

/// The time at the start of a line, and the line from there on.
fn split_time(line: &str) -> (NaiveDateTime, &str) {
    let time = line
        .get(..TIME_LEN)
        .unwrap_or_else(|| panic!("no time at the start of {line:?}"));
    let millis = &time[TIME_LEN - 3..];
    assert!(
        time.as_bytes()[TIME_LEN - 4] == b',' && millis.bytes().all(|byte| byte.is_ascii_digit()),
        "a bad time in {line:?}"
    );
    let seconds = NaiveDateTime::parse_from_str(&time[..TIME_LEN - 4], "%Y-%m-%d %H:%M:%S")
        .unwrap_or_else(|error| panic!("a bad time in {line:?}: {error}"));
    (seconds, &line[TIME_LEN..])
}

/// The output with `<time>` for the time of every line, and the time of the first line if there
/// is one.
fn mask_times(stderr: &str) -> (String, Option<NaiveDateTime>) {
    let mut first = None;
    let masked = stderr
        .split_inclusive('\n')
        .map(|line| {
            let (time, rest) = split_time(line);
            first.get_or_insert(time);
            format!("<time>{rest}")
        })
        .collect();
    (masked, first)
}

/// The parent process never installs the logging itself, so it can stand for a program whose
/// other code got the global subscriber first.
#[test]
fn init_reports_a_subscriber_that_is_already_installed() {
    tracing::subscriber::set_global_default(tracing_subscriber::registry())
        .expect("no subscriber yet");
    for _ in 0..2 {
        assert!(matches!(
            logging::init(),
            Err(InitError::SubscriberAlreadySet)
        ));
    }
}

#[test]
fn stderr_matches_python_in_every_time_zone() {
    let data = vectors::load("logging_stderr").expect("load vectors");
    let want = text(&data, "stderr");
    let calls = |zone| run_child(CHILD_TEST, zone, &[(CHILD_ENV, Some("1"))]);
    let (utc_output, utc_time) = mask_times(&calls("UTC"));
    let utc_time = utc_time.expect("the child wrote lines");
    assert_eq!(utc_output, want, "stderr in UTC");

    for (zone, seconds_ahead) in [("Asia/Tokyo", 9 * 3600), ("Asia/Kolkata", 5 * 3600 + 1800)] {
        if !Path::new("/usr/share/zoneinfo").join(zone).exists() {
            eprintln!("skipping {zone}: the system has no time zone data for it");
            continue;
        }
        let (output, time) = mask_times(&calls(zone));
        assert_eq!(output, want, "stderr in {zone}");
        let ahead = (time.expect("the child wrote lines") - utc_time).num_seconds();
        // The runs start a little apart, so allow for that.
        assert!(
            (ahead - seconds_ahead).abs() < 300,
            "{zone} is {ahead} s ahead of UTC, want about {seconds_ahead}"
        );
    }
}

#[test]
fn level_from_the_environment_and_the_config_matches_python() {
    let data = vectors::load("logging_stderr").expect("load vectors");
    let cases = data["configure"].as_array().expect("cases");
    assert!(cases.len() >= 10, "only {} cases", cases.len());
    for case in cases {
        let (env, config) = (case["env"].as_str(), text(case, "config"));
        let stderr = run_child(
            CONFIGURE_TEST,
            "UTC",
            &[(CONFIG_LEVEL_ENV, Some(config)), (LOG_LEVEL_ENV_VAR, env)],
        );
        assert_eq!(
            mask_times(&stderr).0,
            text(case, "stderr"),
            "variable {env:?}, config {config:?}"
        );
    }
}
