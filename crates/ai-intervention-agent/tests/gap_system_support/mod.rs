//! What the `gap_system_*` tests share when they touch the log ring, the log level or the lines
//! that the code logs.
//!
//! The ring of recent lines and the level of the logger belong to the process, so the tests of
//! one file must not run side by side. Each takes the same turn and starts with an empty ring.
//! The turn also puts the log level back when it ends, also when the test fails, so a test that
//! changes the level leaves the next one a process that logs as it did before.

// Every test target includes this module and uses a part of it, so each target sees the rest as
// unused. The items are all used by some target.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use ai_intervention_agent::logging;
use serde_json::Value;
use tokio::sync::{Mutex as AsyncMutex, MutexGuard};
use tracing::field::{Field, Visit};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

static TURN: AsyncMutex<()> = AsyncMutex::const_new(());

pub struct Turn {
    level: String,
    // Held until the level is back, because a field drops after the `Drop` of its owner ran.
    _guard: MutexGuard<'static, ()>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        // A level that was valid when the turn began is valid now. The error is of no use here.
        let _ = logging::set_runtime_level(&self.level);
    }
}

pub async fn turn() -> Turn {
    let guard = TURN.lock().await;
    // A test of this family may raise the level, and a switch to INFO or DEBUG writes a line to the
    // stderr of the process, which the report of a test run would show. The tests read the ring and
    // the lines of their own subscriber, never that stream.
    logging::global().set_sink(Box::new(std::io::sink()));
    logging::clear_recent_logs();
    Turn {
        level: logging::current_level().root_level,
        _guard: guard,
    }
}

/// The keys of an object in order.
pub fn sorted_keys(map: &serde_json::Map<String, Value>) -> Vec<&String> {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    keys
}

/// The same value with the keys of every object in order. Flask sorts the keys of an answer and
/// the Rust app writes them as its code lists them, and the order carries no meaning. A compare
/// with the vector of a recorder goes through this, because the compare of `Replay` is a compare
/// of text.
pub fn in_order(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            sorted_keys(map)
                .into_iter()
                .map(|key| (key.clone(), in_order(&map[key])))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(in_order).collect()),
        other => other.clone(),
    }
}

/// The lines that the code of the thread logged, with their levels.
#[derive(Clone, Default)]
pub struct Lines(Arc<Mutex<Vec<(Level, String)>>>);

impl Lines {
    /// The lines so far. The list starts again.
    pub fn take(&self) -> Vec<(Level, String)> {
        std::mem::take(&mut *self.0.lock().expect("log lock"))
    }
}

struct Capture(Lines);

struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0
            .0
            .lock()
            .expect("log lock")
            .push((*event.metadata().level(), message.0));
    }
}

/// Start to collect what the current thread logs. The collection stops when the guard drops. A
/// test that runs on a current-thread runtime sees the lines of the code that it awaits, but not
/// those of a blocking task, which runs on another thread.
pub fn capture() -> (Lines, DefaultGuard) {
    let lines = Lines::default();
    let guard = tracing::subscriber::set_default(
        tracing_subscriber::registry().with(Capture(lines.clone())),
    );
    (lines, guard)
}
