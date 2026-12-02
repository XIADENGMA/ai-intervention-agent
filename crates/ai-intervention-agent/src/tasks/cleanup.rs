use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tracing::{debug, info};

use super::queue::TaskQueue;

/// How often the background cleanup runs.
pub const CLEANUP_PERIOD: Duration = Duration::from_secs(5);

/// How long an answered task stays, so that the agent can fetch its answer before the task
/// goes and the fetch gets a 404.
pub const CLEANUP_AGE_SECONDS: i64 = 10;

/// How rarely the task list routes run the cleanup themselves, as a safety net for a cleanup
/// task that is not running. It is the default of `cleanup_completed_tasks_throttled` in Python
/// and the number that both routes pass to it.
pub const HOTPATH_CLEANUP_THROTTLE_SECONDS: f64 = 30.0;

/// The background cleanup of a queue. It replaces the daemon thread of the Python class: the
/// owner of the queue starts it and stops it.
///
/// Dropping the handle aborts the task. [`CleanupHandle::stop`] lets a round that is under
/// way finish first.
#[derive(Debug)]
pub struct CleanupHandle {
    stop: Arc<Notify>,
    task: Option<JoinHandle<()>>,
}

pub(super) fn spawn(queue: Arc<TaskQueue>, period: Duration) -> CleanupHandle {
    let stop = Arc::new(Notify::new());
    let signal = Arc::clone(&stop);
    let task = tokio::spawn(async move {
        info!("task cleanup started");
        loop {
            tokio::select! {
                () = signal.notified() => break,
                () = tokio::time::sleep(period) => {
                    let cleaned = queue.cleanup_completed_tasks(CLEANUP_AGE_SECONDS);
                    if cleaned > 0 {
                        debug!("the cleanup removed {cleaned} answered tasks");
                    }
                }
            }
        }
        info!("task cleanup stopped");
    });
    CleanupHandle {
        stop,
        task: Some(task),
    }
}

impl CleanupHandle {
    /// Asks the cleanup to end and waits until it has.
    pub async fn stop(mut self) {
        self.stop.notify_one();
        if let Some(task) = self.task.take() {
            // The task has no panic path, and a cancelled join is the end we asked for.
            let _ = task.await;
        }
    }
}

impl Drop for CleanupHandle {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}
