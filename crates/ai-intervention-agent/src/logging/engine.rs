//! The pipeline behind every log line: level checks, duplicate suppression, the stderr line and
//! the ring.
//!
//! The stages are one function, not layers, so that the line on stderr and the entry in the
//! ring come from the same decision. Python's `EnhancedLogger.log` is the model.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use crate::clock::Clock;
use crate::pycompat;

use super::dedup::{DEDUP_MAX_CACHE_SIZE, DEDUP_WINDOW_SECONDS, LogDeduplicator};
use super::level::{
    DEBUG, INFO, LevelChange, LevelError, LevelNotice, LevelSnapshot, LogLevel, NOTSET,
    VALID_LOG_LEVELS, WARNING, effective_level, level_name, resolve_log_level,
};
use super::ring::{LogEntry, LogRing};
use super::sanitize::sanitize_log_text;
use super::timestamp::{Zone, format_timestamp};

/// The logger that this module's own lines are written under. Python writes them under
/// `ai_intervention_agent.enhanced_logging`.
const SELF_LOGGER: &str = "ai_intervention_agent.logging";

/// The logger that Python's `get_current_log_level` reports as the application's namespace.
const APP_LOGGER: &str = "ai_intervention_agent";

/// Where a log line comes from. The source decides which stages the line goes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source<'a> {
    /// A line of this application. It gets the level mapping, the duplicate check and the ring.
    App,
    /// A `warning_once` line. The cause is new to its logger: WARNING. Seen before: DEBUG.
    AppOnce(&'a str),
    /// A line from a library, by `tracing` or by the `log` crate. It is checked against the
    /// level, cleaned and written. Nothing else.
    Library,
}

/// One line to log.
#[derive(Debug, Clone, Copy)]
pub struct LogEvent<'a> {
    /// The dotted logger name, such as `ai_intervention_agent.web.routes`.
    pub logger: &'a str,
    /// A Python level number: 10 DEBUG, 20 INFO, 30 WARNING, 40 ERROR, 50 CRITICAL.
    pub level: i64,
    pub message: &'a str,
    pub source: Source<'a>,
}

/// What a logger remembers: the lines it wrote lately and the causes it warned about.
struct LoggerState {
    dedup: LogDeduplicator,
    once_causes: HashSet<String>,
}

struct Inner {
    clock: Arc<dyn Clock>,
    zone: Zone,
    sink: Mutex<Box<dyn Write + Send>>,
    /// The level of the root logger, as a Python level number.
    level: AtomicI64,
    /// The level of the root logger's handler. It stays at NOTSET until a level is applied
    /// for the first time, as it does in Python, and follows the root level from then on.
    handler_level: AtomicI64,
    /// Levels set on single loggers. They apply to the logger and the ones below it.
    logger_levels: RwLock<HashMap<String, i64>>,
    ring: Mutex<LogRing>,
    loggers: Mutex<HashMap<String, LoggerState>>,
}

/// The logging state of one process: the level, the ring and what the loggers remember.
///
/// Clones share the state. A process has one, which the `tracing` layer feeds. Tests make their
/// own with a clock they control and a sink they can read.
#[derive(Clone)]
pub struct Logging {
    inner: Arc<Inner>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Logging {
    /// The level starts at WARNING, which is what Python's root logger starts at.
    pub fn new(clock: Arc<dyn Clock>, sink: Box<dyn Write + Send>, zone: Zone) -> Self {
        Self {
            inner: Arc::new(Inner {
                clock,
                zone,
                sink: Mutex::new(sink),
                level: AtomicI64::new(WARNING),
                handler_level: AtomicI64::new(NOTSET),
                logger_levels: RwLock::new(HashMap::new()),
                ring: Mutex::new(LogRing::default()),
                loggers: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Replaces the writer that takes the lines. The process-wide state writes to stderr, which a
    /// test run cannot capture. A test that raises the level of that state calls this with a sink
    /// that discards, so that its lines stay out of the report of the run. The ring is not
    /// affected.
    pub fn set_sink(&self, sink: Box<dyn Write + Send>) {
        *locked(&self.inner.sink) = sink;
    }

    /// The level number of the root logger.
    pub fn level(&self) -> i64 {
        self.inner.level.load(Ordering::Relaxed)
    }

    /// The state that `GET /api/system/log-level` returns.
    pub fn current_level(&self) -> LevelSnapshot {
        LevelSnapshot {
            root_level: level_name(self.level()).into_owned(),
            aiia_level: level_name(self.threshold_for(APP_LOGGER)).into_owned(),
            valid_levels: VALID_LOG_LEVELS
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
        }
    }

    /// Switches the root level, as `POST /api/system/log-level` does. The name may be in any
    /// case and have white space around it.
    pub fn set_runtime_level(&self, level: &str) -> Result<LevelChange, LevelError> {
        let upper = pycompat::strip(level).to_uppercase();
        let new_level = LogLevel::from_name(&upper).ok_or_else(|| LevelError {
            given: level.to_owned(),
        })?;
        let old_name = level_name(self.level()).into_owned();
        self.apply_level(new_level);
        self.log_own(
            INFO,
            &format!("运行时日志级别已切换: {old_name} -> {upper}（运行时覆盖）"),
        );
        Ok(LevelChange {
            old_level: old_name,
            new_level: upper,
            logger: "root".to_owned(),
        })
    }

    /// Sets the level from the environment variable and the config value, as Python's
    /// `configure_logging_from_config` does, and says so at INFO.
    ///
    /// `env` is the raw value of `AI_INTERVENTION_AGENT_LOG_LEVEL`, if it is set.
    pub fn configure(&self, env: Option<&str>, config_level: &str) -> LogLevel {
        let resolved = resolve_log_level(env, config_level);
        for LevelNotice { level, text } in &resolved.notices {
            self.log_own(*level, text);
        }
        self.apply_level(resolved.level);
        self.log_own(
            INFO,
            &format!("日志级别已设置为: {}", resolved.level.name()),
        );
        resolved.level
    }

    /// Sets the level of one logger and the loggers below it, like `Logger.setLevel`.
    pub fn set_logger_level(&self, logger: &str, level: LogLevel) {
        self.inner
            .logger_levels
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(logger.to_owned(), level.number());
    }

    /// Takes a level off a logger again. The logger follows its parent.
    pub fn clear_logger_level(&self, logger: &str) {
        self.inner
            .logger_levels
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(logger);
    }

    /// The newest `limit` entries of the ring, oldest first. All of them when `limit` is absent
    /// or not positive.
    pub fn recent_logs(&self, limit: Option<i64>) -> Vec<LogEntry> {
        locked(&self.inner.ring).recent(limit)
    }

    /// `(entries of ERROR or above not older than cutoff, entries in the ring)`.
    pub fn recent_error_stats(&self, cutoff_ts_unix: f64) -> (usize, usize) {
        locked(&self.inner.ring).error_stats(cutoff_ts_unix)
    }

    pub fn clear_recent_logs(&self) {
        locked(&self.inner.ring).clear();
    }

    /// Puts a line into the ring if it is WARNING or above. [`Logging::log`] does this by
    /// itself. It is public for tests that fill the ring directly.
    pub fn record_to_ring(&self, level_no: i64, logger: &str, message: &str) {
        let ts_unix = self.inner.clock.unix_seconds() as i64;
        locked(&self.inner.ring).record(ts_unix, level_no, logger, message);
    }

    /// Sends a line through the pipeline. Returns whether it was written to the sink.
    pub fn log(&self, event: &LogEvent<'_>) -> bool {
        match event.source {
            Source::Library => self.log_library(event.logger, event.level, event.message),
            Source::App => self.log_app(event.logger, event.level, event.message),
            Source::AppOnce(cause) => {
                let level = if self.first_time(event.logger, cause) {
                    WARNING
                } else {
                    DEBUG
                };
                self.log_app(event.logger, level, event.message)
            }
        }
    }

    /// The level that the root handler passes. A line of a library below it is dropped whatever
    /// the level of its logger is.
    pub(crate) fn handler_level(&self) -> i64 {
        self.inner.handler_level.load(Ordering::Relaxed)
    }

    /// Whether a line of a library can pass, judged on the logger and level alone.
    pub(crate) fn library_enabled(&self, logger: &str, level: i64) -> bool {
        level >= self.threshold_for(logger) && level >= self.handler_level()
    }

    fn apply_level(&self, level: LogLevel) {
        self.inner.level.store(level.number(), Ordering::Relaxed);
        self.inner
            .handler_level
            .store(level.number(), Ordering::Relaxed);
    }

    /// The level that applies to a logger: its own, the nearest parent's, or the root's.
    fn threshold_for(&self, logger: &str) -> i64 {
        let levels = self
            .inner
            .logger_levels
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let mut name = logger;
        while !levels.is_empty() {
            if let Some(level) = levels.get(name) {
                return *level;
            }
            match name.rfind('.') {
                Some(dot) => name = &name[..dot],
                None => break,
            }
        }
        self.level()
    }

    fn log_own(&self, level: i64, message: &str) {
        self.log_app(SELF_LOGGER, level, message);
    }

    fn log_app(&self, logger: &str, requested: i64, message: &str) -> bool {
        let level = effective_level(message, requested);
        if level < self.threshold_for(logger) {
            return false;
        }
        if !self.is_new_line(logger, message) {
            return false;
        }
        self.write_line(logger, level, message);
        self.record_to_ring(level, logger, message);
        true
    }

    /// Python sends these lines to the root handler, which has a level of its own. The logger
    /// level alone is not enough.
    fn log_library(&self, logger: &str, level: i64, message: &str) -> bool {
        if !self.library_enabled(logger, level) {
            return false;
        }
        self.write_line(logger, level, message);
        true
    }

    fn state<R>(&self, logger: &str, use_state: impl FnOnce(&mut LoggerState) -> R) -> R {
        let mut loggers = locked(&self.inner.loggers);
        let state = loggers
            .entry(logger.to_owned())
            .or_insert_with(|| LoggerState {
                dedup: LogDeduplicator::new(
                    Arc::clone(&self.inner.clock),
                    DEDUP_WINDOW_SECONDS,
                    DEDUP_MAX_CACHE_SIZE,
                ),
                once_causes: HashSet::new(),
            });
        use_state(state)
    }

    fn is_new_line(&self, logger: &str, message: &str) -> bool {
        self.state(logger, |state| state.dedup.should_log(message).0)
    }

    /// Whether the logger has not seen the cause yet. The cause counts as seen from now on, even
    /// if the line is then dropped by the level.
    fn first_time(&self, logger: &str, cause: &str) -> bool {
        self.state(logger, |state| state.once_causes.insert(cause.to_owned()))
    }

    fn write_line(&self, logger: &str, level: i64, message: &str) {
        let line = format!(
            "{} - {} - {} - {}\n",
            format_timestamp(self.inner.clock.unix_seconds(), self.inner.zone),
            logger,
            level_name(level),
            sanitize_log_text(message),
        );
        let mut sink = locked(&self.inner.sink);
        let _ = sink.write_all(line.as_bytes());
        let _ = sink.flush();
    }
}
