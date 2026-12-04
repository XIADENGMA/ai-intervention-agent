//! Keeps the lines that the code under test logs, for tests that run side by side in one process.
//!
//! The Python tests read the records of a logger: the level, the text, and whether the record
//! carries a traceback (`exc_info`). The Rust code writes the traceback as a field named
//! `exc_info`, so a line here says whether it has one. A line also keeps the value of every field,
//! so that a test can look for a word anywhere that a reader of the log could see it.
//!
//! A subscriber that is set for one thread can miss the first line of a callsite when two tests
//! reach that callsite at the same moment, and the test that misses it sees an empty log. This
//! module sets one subscriber for the whole process, once, and gives each line to the sink of
//! the thread that logged it. A thread that has no sink drops its lines.

// Each test file that includes this module uses a part of it.
#![allow(dead_code)]

use std::cell::RefCell;
use std::fmt::Debug;
use std::sync::Once;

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
    /// The values of those fields, in the same order.
    pub values: Vec<String>,
}

impl Line {
    /// Whether the line carries what Python's `exc_info` carries.
    pub fn has_trace(&self) -> bool {
        self.fields.iter().any(|name| name == "exc_info")
    }

    /// The text and the value of each field. This is everything that a reader of the log can see.
    pub fn everything(&self) -> String {
        let mut all = self.text.clone();
        for (name, value) in self.fields.iter().zip(&self.values) {
            all.push_str(&format!(" {name}={value}"));
        }
        all
    }
}

#[derive(Default)]
struct Reader {
    text: String,
    fields: Vec<String>,
    values: Vec<String>,
}

impl Visit for Reader {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.text = format!("{value:?}");
        } else {
            self.fields.push(field.name().to_owned());
            self.values.push(format!("{value:?}"));
        }
    }
}

thread_local! {
    static SINK: RefCell<Option<Vec<Line>>> = const { RefCell::new(None) };
}

struct Route;

impl<S: Subscriber> Layer<S> for Route {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        SINK.with(|sink| {
            let Ok(mut sink) = sink.try_borrow_mut() else {
                return;
            };
            let Some(lines) = sink.as_mut() else {
                return;
            };
            let mut reader = Reader::default();
            event.record(&mut reader);
            lines.push(Line {
                level: *event.metadata().level(),
                text: reader.text,
                fields: reader.fields,
                values: reader.values,
            });
        });
    }
}

fn install() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let subscriber = tracing_subscriber::registry().with(Route);
        // An error means that a subscriber is set already. No test of this crate sets one.
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

/// Runs `run` and gives back its value with every line that it logged on this thread, at any
/// level.
pub fn capture<T>(run: impl FnOnce() -> T) -> (T, Vec<Line>) {
    install();
    SINK.with(|sink| *sink.borrow_mut() = Some(Vec::new()));
    let value = run();
    let lines = SINK
        .with(|sink| sink.borrow_mut().take())
        .unwrap_or_default();
    (value, lines)
}
