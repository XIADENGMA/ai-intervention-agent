//! What the `gap_system_*` tests share when they touch the log ring or the log level.
//!
//! The ring of recent lines and the level of the logger belong to the process, so the tests of
//! one file must not run side by side. Each takes the same turn and starts with an empty ring.

use ai_intervention_agent::logging;
use tokio::sync::{Mutex, MutexGuard};

static TURN: Mutex<()> = Mutex::const_new(());

pub async fn turn() -> MutexGuard<'static, ()> {
    let guard = TURN.lock().await;
    logging::clear_recent_logs();
    guard
}
