//! The `tracing` layer that feeds events into the pipeline, and the setup of the process.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::subscriber::Interest;
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_log::NormalizeEvent;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

use crate::clock::SystemClock;
use crate::pycompat::float_repr;

use super::engine::{LogEvent, Logging, Source};
use super::event::render_str;
use super::level::{DEBUG, ERROR, INFO, WARNING};
use super::timestamp::Zone;

/// The crate path whose events get the full pipeline. Other crates are libraries.
const APP_TARGET_ROOT: &str = "ai_intervention_agent";

/// Logs a WARNING the first time a logger sees `cause`, and a DEBUG line after that.
///
/// The cause names the kind of failure and the place, so that a new path warns again. It goes to
/// the layer in the reserved `once_cause` field, which is not part of the line.
///
/// ```
/// use ai_intervention_agent::warning_once;
///
/// let path = std::path::Path::new("/var/log");
/// warning_once!("log dir read-only: /var/log", "cannot write to {}", path.display());
/// ```
///
/// Like the `tracing` macros, it takes `target: "name",` first to name the target.
#[macro_export]
macro_rules! warning_once {
    (target: $target:expr, $cause:expr, $($arg:tt)+) => {
        ::tracing::warn!(target: $target, once_cause = %$cause, $($arg)+)
    };
    ($cause:expr, $($arg:tt)+) => {
        ::tracing::warn!(once_cause = %$cause, $($arg)+)
    };
}

/// Why [`init`] could not install the subscriber.
#[derive(Debug, thiserror::Error)]
pub enum InitError {
    #[error("a global tracing subscriber is already installed")]
    SubscriberAlreadySet,
}

/// The layer of one [`Logging`]. Add it to a `tracing_subscriber::Registry`, or let
/// [`Logging::install`] do it.
pub struct LoggingLayer {
    logging: Logging,
}

impl Logging {
    pub fn layer(&self) -> LoggingLayer {
        LoggingLayer {
            logging: self.clone(),
        }
    }

    /// Installs the layer as the global `tracing` subscriber and routes the `log` crate to it,
    /// so that libraries that use either one reach stderr in the same format.
    ///
    /// Python replaces the root handler of the standard library in the same way. If another
    /// `log` logger is already set, records of the `log` crate keep going there.
    pub fn install(&self) -> Result<(), InitError> {
        let subscriber = tracing_subscriber::registry().with(self.layer());
        tracing::subscriber::set_global_default(subscriber)
            .map_err(|_| InitError::SubscriberAlreadySet)?;
        let _ = tracing_log::LogTracer::init();
        Ok(())
    }
}

static GLOBAL: OnceLock<Logging> = OnceLock::new();
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// The logging state of this process. It writes to stderr in local time.
pub fn global() -> &'static Logging {
    GLOBAL.get_or_init(|| {
        Logging::new(
            Arc::new(SystemClock::new()),
            Box::new(io::stderr()),
            Zone::Local,
        )
    })
}

/// Installs the process-wide subscriber. Calling it again does nothing. It fails when some other
/// code installed a subscriber first.
pub fn init() -> Result<(), InitError> {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    global().install().inspect_err(|_| {
        INSTALLED.store(false, Ordering::SeqCst);
    })
}

/// The Python logger name for a `tracing` target: `a::b::c` becomes `a.b.c`.
fn logger_name(target: &str) -> String {
    target.replace("::", ".")
}

fn is_app_target(target: &str) -> bool {
    target == APP_TARGET_ROOT
        || target
            .strip_prefix(APP_TARGET_ROOT)
            .is_some_and(|rest| rest.starts_with("::"))
}

/// TRACE is below everything that Python's log sink writes, so it has no number here.
fn python_level(level: &Level) -> Option<i64> {
    match *level {
        Level::ERROR => Some(ERROR),
        Level::WARN => Some(WARNING),
        Level::INFO => Some(INFO),
        Level::DEBUG => Some(DEBUG),
        Level::TRACE => None,
    }
}

/// The parts of an event: the message, the cause of a `warning_once`, and the other fields.
#[derive(Default)]
struct Fields {
    message: Option<String>,
    once_cause: Option<String>,
    extras: Vec<(String, String)>,
}

impl Fields {
    fn put(&mut self, field: &Field, text: String) {
        match field.name() {
            "message" => self.message = Some(text),
            "once_cause" => self.once_cause = Some(text),
            // The `log` crate's source location. It is not part of the message.
            name if name.starts_with("log.") => {}
            name => self.extras.push((name.to_owned(), text)),
        }
    }

    /// The message, then ` name=value` for every other field.
    fn line(&self) -> String {
        let mut line = self.message.clone().unwrap_or_default();
        for (name, value) in &self.extras {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(name);
            line.push('=');
            line.push_str(value);
        }
        line
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        let text = if matches!(field.name(), "message" | "once_cause") {
            value.to_owned()
        } else {
            render_str(value)
        };
        self.put(field, text);
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.put(field, String::from(if value { "True" } else { "False" }));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.put(field, float_repr(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.put(field, format!("{value:?}"));
    }
}

impl<S: Subscriber> Layer<S> for LoggingLayer {
    /// The level can change while the process runs, so no callsite may be cached as on or off.
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if metadata.is_event() && python_level(metadata.level()).is_some() {
            Interest::sometimes()
        } else {
            Interest::never()
        }
    }

    /// A cheap check ahead of the event. A line of this application always goes on, because its
    /// level can depend on its text. A line of a library is judged here.
    fn enabled(&self, metadata: &Metadata<'_>, _ctx: Context<'_, S>) -> bool {
        if !metadata.is_event() {
            return false;
        }
        let Some(level) = python_level(metadata.level()) else {
            return false;
        };
        if is_app_target(metadata.target()) {
            return true;
        }
        level >= self.logging.handler_level()
            && self
                .logging
                .library_enabled(&logger_name(metadata.target()), level)
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::DEBUG)
    }

    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let normalized = event.normalized_metadata();
        let metadata = normalized.as_ref().unwrap_or_else(|| event.metadata());
        let Some(level) = python_level(metadata.level()) else {
            return;
        };
        let mut fields = Fields::default();
        event.record(&mut fields);
        let message = fields.line();
        let target = metadata.target();
        let source = match fields.once_cause.as_deref() {
            _ if !is_app_target(target) => Source::Library,
            Some(cause) => Source::AppOnce(cause),
            None => Source::App,
        };
        self.logging.log(&LogEvent {
            logger: &logger_name(target),
            level,
            message: &message,
            source,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use tracing_log::LogTracer;
    use tracing_log::log::{self, Log};
    use tracing_subscriber::layer::SubscriberExt;

    use crate::clock::ManualClock;

    use super::*;

    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// What `emit` writes at the root level `root`, as `logger - LEVEL - message`. The time at
    /// the start of each line is cut off.
    fn written(root: &str, emit: impl FnOnce()) -> Vec<String> {
        written_with(
            root,
            |layer| tracing_subscriber::registry().with(layer),
            emit,
        )
    }

    /// Like `written`, with a subscriber of the test's own making around the layer.
    fn written_with<S>(
        root: &str,
        subscriber: impl FnOnce(LoggingLayer) -> S,
        emit: impl FnOnce(),
    ) -> Vec<String>
    where
        S: Subscriber + Send + Sync + 'static,
    {
        let sink = Sink::default();
        let logging = Logging::new(
            Arc::new(ManualClock::new(1_700_000_000.0)),
            Box::new(sink.clone()),
            Zone::Fixed(0),
        );
        logging.set_runtime_level(root).unwrap();
        sink.0.lock().unwrap().clear();
        tracing::subscriber::with_default(subscriber(logging.layer()), emit);
        let bytes = sink.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| {
                line.chars()
                    .skip("2023-11-14 22:13:20,000 - ".len())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_new_sink_takes_the_lines_that_follow_and_the_ring_keeps_filling() {
        let first = Sink::default();
        let second = Sink::default();
        let logging = Logging::new(
            Arc::new(ManualClock::new(1_700_000_000.0)),
            Box::new(first.clone()),
            Zone::Fixed(0),
        );
        logging.set_runtime_level("INFO").unwrap();
        let first_len = first.0.lock().unwrap().len();
        assert!(first_len > 0, "the switch to INFO is a line of its own");

        logging.set_sink(Box::new(second.clone()));
        logging.set_runtime_level("DEBUG").unwrap();
        let line = LogEvent {
            logger: "ai_intervention_agent.t",
            level: WARNING,
            message: "after the swap",
            source: Source::App,
        };
        assert!(logging.log(&line));

        assert_eq!(
            first.0.lock().unwrap().len(),
            first_len,
            "the old sink is done"
        );
        let text = String::from_utf8(second.0.lock().unwrap().clone()).unwrap();
        assert!(text.contains("INFO -> DEBUG"), "{text}");
        assert!(text.contains("WARNING - after the swap"), "{text}");
        let ring = logging.recent_logs(None);
        assert_eq!(ring.len(), 1, "{ring:?}");
        assert!(ring[0].message.contains("after the swap"), "{ring:?}");
    }

    #[test]
    fn fields_follow_the_message_in_python_style() {
        type Case = (&'static str, fn(), &'static [&'static str]);
        let cases: [Case; 10] = [
            (
                "scalars",
                || {
                    tracing::warn!(
                        target: "ai_intervention_agent::t",
                        id = "a b", ok = true, count = 5u32, ratio = 0.5, "hello"
                    );
                },
                &["ai_intervention_agent.t - WARNING - hello id='a b' ok=True count=5 ratio=0.5"],
            ),
            (
                "a float that Python prints with an exponent",
                || tracing::warn!(target: "ai_intervention_agent::t", big = 1e16, "x"),
                &["ai_intervention_agent.t - WARNING - x big=1e+16"],
            ),
            (
                "a message given as a field is not quoted",
                || tracing::warn!(target: "ai_intervention_agent::t", message = "a b"),
                &["ai_intervention_agent.t - WARNING - a b"],
            ),
            (
                "no message",
                || tracing::warn!(target: "ai_intervention_agent::t", id = 7),
                &["ai_intervention_agent.t - WARNING - id=7"],
            ),
            (
                "quotes",
                || tracing::warn!(target: "ai_intervention_agent::t", name = "it's", "x"),
                &["ai_intervention_agent.t - WARNING - x name=\"it's\""],
            ),
            (
                "empty string",
                || tracing::warn!(target: "ai_intervention_agent::t", name = "", "x"),
                &["ai_intervention_agent.t - WARNING - x name=''"],
            ),
            (
                "display and debug",
                || {
                    tracing::warn!(
                        target: "ai_intervention_agent::t",
                        path = %"/a b", list = ?[1, 2], "x"
                    );
                },
                &["ai_intervention_agent.t - WARNING - x path=/a b list=[1, 2]"],
            ),
            (
                "a line break in a field is escaped",
                || tracing::warn!(target: "ai_intervention_agent::t", note = "a\nb", "x"),
                &["ai_intervention_agent.t - WARNING - x note='a\\nb'"],
            ),
            (
                "a line break in the message is escaped",
                || tracing::warn!(target: "ai_intervention_agent::t", "a\nb"),
                &["ai_intervention_agent.t - WARNING - a\\nb"],
            ),
            (
                "a secret in a field",
                || {
                    tracing::warn!(
                        target: "ai_intervention_agent::t",
                        note = "password=hunter22", "x"
                    );
                },
                &["ai_intervention_agent.t - WARNING - x note='***REDACTED***"],
            ),
        ];
        for (label, emit, want) in cases {
            assert_eq!(written("WARNING", emit), want, "{label}");
        }
    }

    #[test]
    fn event_macro_logs_at_info_with_its_context() {
        let lines = written("INFO", || {
            crate::event!("task.created", task_id = "t 1", count = 3usize, ok = false);
        });
        assert_eq!(
            lines,
            [
                "ai_intervention_agent.logging.layer.tests - INFO - event=task.created task_id='t 1' count=3 ok=False"
            ]
        );
        assert!(written("WARNING", || crate::event!("task.created")).is_empty());
    }

    #[test]
    fn warning_once_warns_once_per_cause() {
        // The texts differ, because a line that repeats within five seconds is dropped whatever
        // its level.
        let emit: fn() = || {
            for (cause, text) in [("disk", "first"), ("disk", "second"), ("dir", "third")] {
                crate::warning_once!(cause, "{} failure", text);
            }
        };
        let name = "ai_intervention_agent.logging.layer.tests";
        assert_eq!(
            written("WARNING", emit),
            [
                format!("{name} - WARNING - first failure"),
                format!("{name} - WARNING - third failure"),
            ]
        );
        assert_eq!(
            written("DEBUG", emit),
            [
                format!("{name} - WARNING - first failure"),
                format!("{name} - DEBUG - second failure"),
                format!("{name} - WARNING - third failure"),
            ]
        );
    }

    /// One record of the `log` crate, as a library that uses it would make.
    fn log_record(level: log::Level, target: &str) {
        // `LogTracer::new()` does not raise the global maximum that `LogTracer::init()` does.
        log::set_max_level(log::LevelFilter::Trace);
        LogTracer::new().log(
            &log::Record::builder()
                .level(level)
                .target(target)
                .module_path(Some(target))
                .file(Some("client.rs"))
                .line(Some(42))
                .args(format_args!("connection lost"))
                .build(),
        );
    }

    /// A layer that asks for every level and does nothing else.
    struct WantsEverything;

    impl<S: Subscriber> Layer<S> for WantsEverything {
        fn max_level_hint(&self) -> Option<LevelFilter> {
            Some(LevelFilter::TRACE)
        }
    }

    #[test]
    fn trace_events_are_dropped_at_every_level() {
        // On its own the layer says that DEBUG is the most it wants, and `tracing` then skips a
        // TRACE event before the layer sees it. A program with another layer that wants more
        // gets TRACE events through, and the layer must drop them by its own rule.
        let emitters: [(&str, fn()); 4] = [
            (
                "tracing, app",
                || tracing::trace!(target: "ai_intervention_agent::t", "x"),
            ),
            (
                "tracing, library",
                || tracing::trace!(target: "hyper::client", "x"),
            ),
            ("log, app", || {
                log_record(log::Level::Trace, "ai_intervention_agent::t")
            }),
            ("log, library", || {
                log_record(log::Level::Trace, "lib::client")
            }),
        ];
        for (label, emit) in emitters {
            let lines = written_with(
                "DEBUG",
                |layer| {
                    tracing_subscriber::registry()
                        .with(layer)
                        .with(WantsEverything)
                },
                emit,
            );
            assert!(lines.is_empty(), "{label}: {lines:?}");
        }
    }

    #[test]
    fn only_this_crate_gets_the_duplicate_check() {
        let cases: [(&str, fn(), usize); 5] = [
            (
                "the crate itself",
                || {
                    tracing::warn!(target: "ai_intervention_agent", "same");
                    tracing::warn!(target: "ai_intervention_agent", "same");
                },
                1,
            ),
            (
                "a module of the crate",
                || {
                    tracing::warn!(target: "ai_intervention_agent::web", "same");
                    tracing::warn!(target: "ai_intervention_agent::web", "same");
                },
                1,
            ),
            (
                "a crate with the same start",
                || {
                    tracing::warn!(target: "ai_intervention_agent_extra", "same");
                    tracing::warn!(target: "ai_intervention_agent_extra", "same");
                },
                2,
            ),
            (
                "the name deeper down",
                || {
                    tracing::warn!(target: "other::ai_intervention_agent", "same");
                    tracing::warn!(target: "other::ai_intervention_agent", "same");
                },
                2,
            ),
            (
                "a library",
                || {
                    tracing::warn!(target: "hyper::client", "same");
                    tracing::warn!(target: "hyper::client", "same");
                },
                2,
            ),
        ];
        for (label, emit, count) in cases {
            assert_eq!(written("WARNING", emit).len(), count, "{label}");
        }
    }

    #[test]
    fn source_location_of_a_log_record_is_not_part_of_the_line() {
        let lines = written("WARNING", || log_record(log::Level::Warn, "lib::client"));
        assert_eq!(lines, ["lib.client - WARNING - connection lost"]);
    }
}
