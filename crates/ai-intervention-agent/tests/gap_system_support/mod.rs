//! What the `gap_system_*` tests share when they touch the log ring or the log level.
//!
//! The ring of recent lines and the level of the logger belong to the process, so the tests of
//! one file must not run side by side. Each takes the same turn and starts with an empty ring.
//! The turn also puts the log level back when it ends, also when the test fails, so a test that
//! changes the level leaves the next one a process that logs as it did before.

use ai_intervention_agent::logging;
use tokio::sync::{Mutex, MutexGuard};

static TURN: Mutex<()> = Mutex::const_new(());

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
    logging::clear_recent_logs();
    Turn {
        level: logging::current_level().root_level,
        _guard: guard,
    }
}
