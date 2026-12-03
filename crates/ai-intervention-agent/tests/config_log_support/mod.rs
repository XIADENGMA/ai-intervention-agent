//! Keeps the lines that the code under test logs, with their level and the name of each field.
//!
//! The Python tests read the records of a logger: the level, the text, and whether the record
//! carries a traceback (`exc_info`). The Rust code writes the traceback as a field named
//! `exc_info`, so a line here says whether it has one. The subscriber is set for the thread that
//! runs the closure, so tests that run side by side do not read each other's lines.

// Each test file that includes this module uses a part of it.
#![allow(dead_code)]

use std::fmt::Debug;
use std::sync::{Arc, Mutex, PoisonError};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

/// One logged line.
#[derive(Clone, Debug)]
pub struct Line {
    pub level: Level,
    pub text: String,
    /// The names of the fields besides the text.
    pub fields: Vec<String>,
}

impl Line {
    /// Whether the line carries what Python's `exc_info` carries.
    pub fn has_trace(&self) -> bool {
        self.fields.iter().any(|name| name == "exc_info")
    }
}

#[derive(Default)]
struct Reader {
    text: String,
    fields: Vec<String>,
}

impl Visit for Reader {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.text = format!("{value:?}");
        } else {
            self.fields.push(field.name().to_owned());
        }
    }
}

struct Keep(Arc<Mutex<Vec<Line>>>);

impl<S: Subscriber> Layer<S> for Keep {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut reader = Reader::default();
        event.record(&mut reader);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Line {
                level: *event.metadata().level(),
                text: reader.text,
                fields: reader.fields,
            });
    }
}

/// Runs `run` and gives back its value with every line that it logged on this thread.
pub fn capture<T>(run: impl FnOnce() -> T) -> (T, Vec<Line>) {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(Keep(kept.clone()));
    let value = tracing::subscriber::with_default(subscriber, run);
    let lines = std::mem::take(&mut *kept.lock().unwrap_or_else(PoisonError::into_inner));
    (value, lines)
}

/// The lines of one level, in the order they were logged.
pub fn of_level(lines: &[Line], level: Level) -> Vec<&Line> {
    lines.iter().filter(|line| line.level == level).collect()
}

/// The lines of one level whose text holds `part`.
pub fn said<'a>(lines: &'a [Line], level: Level, part: &str) -> Vec<&'a Line> {
    lines
        .iter()
        .filter(|line| line.level == level && line.text.contains(part))
        .collect()
}
