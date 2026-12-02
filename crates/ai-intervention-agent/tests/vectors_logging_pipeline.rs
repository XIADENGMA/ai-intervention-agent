//! Replays `contract/vectors/logging_pipeline.json.gz`, recorded from `enhanced_logging.py`.
//!
//! A scenario is a run of log calls with a clock that only moves when it says so. Each step
//! gives the lines that it wrote to stderr and, for the steps that ask a question, the answer.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::logging::{LogEvent, LogLevel, Logging, Source, Zone};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

/// The wall clock and the monotonic clock start apart and move together, as in the recorder.
struct TestClock {
    unix: Mutex<f64>,
    monotonic: Mutex<f64>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TestClock {
    fn advance(&self, seconds: f64) {
        *locked(&self.unix) += seconds;
        *locked(&self.monotonic) += seconds;
    }

    fn set_unix(&self, seconds: f64) {
        *locked(&self.unix) = seconds;
    }
}

impl Clock for TestClock {
    fn unix_seconds(&self) -> f64 {
        *locked(&self.unix)
    }

    fn monotonic_seconds(&self) -> f64 {
        *locked(&self.monotonic)
    }
}

/// A sink that keeps what is written to it.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        locked(&self.0).extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Captured {
    /// The lines written since the last call. A line ends with a line feed and has no other.
    fn take_lines(&self) -> Vec<String> {
        let bytes = std::mem::take(&mut *locked(&self.0));
        let text = String::from_utf8(bytes).expect("the sink got UTF-8");
        let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        assert_eq!(
            lines.pop().as_deref(),
            Some(""),
            "a line ends with a line feed"
        );
        lines
    }
}

fn text<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().expect("a text field")
}

fn standard_level(number: i64) -> LogLevel {
    LogLevel::ALL
        .into_iter()
        .find(|level| level.number() == number)
        .expect("a standard level")
}

/// Runs one step and returns the answer it gives, if it gives one.
fn run_step(logging: &Logging, clock: &TestClock, step: &Value) -> Option<Value> {
    let event = |source| LogEvent {
        logger: text(step, "logger"),
        level: step["level"].as_i64().unwrap_or_default(),
        message: text(step, "message"),
        source,
    };
    match text(step, "op") {
        "advance" => clock.advance(step["seconds"].as_f64().expect("seconds")),
        "at" => clock.set_unix(step["unix"].as_f64().expect("unix")),
        "app" => {
            logging.log(&event(Source::App));
        }
        "once" => {
            logging.log(&event(Source::AppOnce(text(step, "cause"))));
        }
        "library" => {
            logging.log(&event(Source::Library));
        }
        "set_level" => {
            let answer = match logging.set_runtime_level(text(step, "level")) {
                Ok(change) => json!({"ok": change}),
                Err(error) => json!({"error": error.to_string()}),
            };
            return Some(answer);
        }
        "configure" => {
            logging.configure(step["env"].as_str(), text(step, "config"));
        }
        "logger_level" => match step["level"].as_i64() {
            Some(number) => logging.set_logger_level(text(step, "logger"), standard_level(number)),
            None => logging.clear_logger_level(text(step, "logger")),
        },
        "snapshot" => return Some(json!(logging.current_level())),
        "ring" => return Some(json!(logging.recent_logs(step["limit"].as_i64()))),
        "stats" => {
            let (errors, total) =
                logging.recent_error_stats(step["cutoff"].as_f64().expect("cutoff"));
            return Some(json!([errors, total]));
        }
        "clear_ring" => logging.clear_recent_logs(),
        other => panic!("unknown step {other}"),
    }
    None
}

fn run_scenario(scenario: &Value) -> Vec<Value> {
    let clock = Arc::new(TestClock {
        unix: Mutex::new(scenario["unix"].as_f64().expect("unix")),
        monotonic: Mutex::new(scenario["mono"].as_f64().expect("mono")),
    });
    let offset = i32::try_from(scenario["offset"].as_i64().expect("offset")).expect("offset fits");
    let captured = Captured::default();
    let logging = Logging::new(
        clock.clone(),
        Box::new(captured.clone()),
        Zone::Fixed(offset),
    );

    let mut results = Vec::new();
    for step in scenario["ops"].as_array().expect("steps") {
        let answer = run_step(&logging, &clock, step);
        let mut result = Map::new();
        result.insert("lines".to_owned(), json!(captured.take_lines()));
        if let Some(answer) = answer {
            result.insert("value".to_owned(), answer);
        }
        results.push(Value::Object(result));
    }
    results
}

#[test]
fn pipeline_matches_python() {
    let data = vectors::load("logging_pipeline").expect("load vectors");
    let mut replay = Replay::new();
    for scenario in data["scenarios"].as_array().expect("scenarios") {
        let got = run_scenario(scenario);
        let steps = scenario["ops"].as_array().expect("steps");
        let want = scenario["out"].as_array().expect("results");
        assert_eq!(got.len(), want.len(), "{}", scenario["name"]);
        for (index, ((step, got), want)) in steps.iter().zip(&got).zip(want).enumerate() {
            let what = format!("Logging, {} step {index}", scenario["name"]);
            replay.check(&what, step, got, want);
        }
    }
    replay.finish("logging_pipeline");
}
