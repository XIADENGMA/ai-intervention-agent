//! What the logging tests share: a clock that a test moves, a sink it can read, and a runner for
//! the steps of a recorded scenario.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::logging::{LogLevel, Logging, Zone};
use serde_json::{Map, Value, json};

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The wall clock and the monotonic clock start apart and move together, as in the recorder.
struct TestClock {
    unix: Mutex<f64>,
    monotonic: Mutex<f64>,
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

/// A text field of a recorded step.
pub fn text<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().expect("a text field")
}

fn standard_level(number: i64) -> LogLevel {
    LogLevel::ALL
        .into_iter()
        .find(|level| level.number() == number)
        .expect("a standard level")
}

/// One recorded scenario, ready to run: a [`Logging`] on a clock and a sink of the scenario's own.
pub struct Harness {
    pub logging: Logging,
    clock: Arc<TestClock>,
    captured: Captured,
}

impl Harness {
    pub fn new(scenario: &Value) -> Self {
        let clock = Arc::new(TestClock {
            unix: Mutex::new(scenario["unix"].as_f64().expect("unix")),
            monotonic: Mutex::new(scenario["mono"].as_f64().expect("mono")),
        });
        let offset =
            i32::try_from(scenario["offset"].as_i64().expect("offset")).expect("offset fits");
        let captured = Captured::default();
        let logging = Logging::new(
            clock.clone(),
            Box::new(captured.clone()),
            Zone::Fixed(offset),
        );
        Self {
            logging,
            clock,
            captured,
        }
    }

    /// Runs one step and returns what it wrote and, for a step that asks a question, the answer.
    /// The steps that log a line (`app`, `once` and `library`) are handed to `emit`.
    pub fn step(&self, step: &Value, emit: impl FnOnce(&Logging, &Value)) -> Value {
        let logging = &self.logging;
        let mut answer = None;
        match text(step, "op") {
            "advance" => {
                let seconds = step["seconds"].as_f64().expect("seconds");
                *locked(&self.clock.unix) += seconds;
                *locked(&self.clock.monotonic) += seconds;
            }
            "at" => *locked(&self.clock.unix) = step["unix"].as_f64().expect("unix"),
            "app" | "once" | "library" => emit(logging, step),
            "set_level" => {
                answer = Some(match logging.set_runtime_level(text(step, "level")) {
                    Ok(change) => json!({"ok": change}),
                    Err(error) => json!({"error": error.to_string()}),
                });
            }
            "configure" => {
                logging.configure(step["env"].as_str(), text(step, "config"));
            }
            "logger_level" => match step["level"].as_i64() {
                Some(number) => {
                    logging.set_logger_level(text(step, "logger"), standard_level(number));
                }
                None => logging.clear_logger_level(text(step, "logger")),
            },
            "snapshot" => answer = Some(json!(logging.current_level())),
            "ring" => answer = Some(json!(logging.recent_logs(step["limit"].as_i64()))),
            "stats" => {
                let (errors, total) =
                    logging.recent_error_stats(step["cutoff"].as_f64().expect("cutoff"));
                answer = Some(json!([errors, total]));
            }
            "clear_ring" => logging.clear_recent_logs(),
            other => panic!("unknown step {other}"),
        }
        let mut result = Map::new();
        result.insert("lines".to_owned(), json!(self.captured.take_lines()));
        if let Some(answer) = answer {
            result.insert("value".to_owned(), answer);
        }
        Value::Object(result)
    }
}
