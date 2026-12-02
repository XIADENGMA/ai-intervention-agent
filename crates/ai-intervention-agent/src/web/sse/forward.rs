//! `task_changed`: the changes of the task queue, as events on the bus.
//!
//! Python registers `_on_task_status_change` with the queue, and the queue calls it from the
//! thread that made the change. The queue of the port announces its changes on a channel
//! instead, so the bus runs a task that reads the channel and emits the events. The task belongs
//! to the bus and ends with it.

use std::sync::{Arc, PoisonError, Weak};

use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::tasks::{TaskEvent, TaskQueue};

use super::bus::{EventBus, Inner};

/// The name of the event for a change of a task.
pub const TASK_CHANGED: &str = "task_changed";

/// A request to [`EventBus::settle`]. The task answers when the channel is empty.
type Settle = oneshot::Sender<()>;

/// The running task and the way to ask it to catch up.
pub(super) struct Forwarder {
    task: JoinHandle<()>,
    settle: mpsc::UnboundedSender<Settle>,
}

impl Forwarder {
    pub(super) fn stop(self) {
        self.task.abort();
    }

    #[cfg(test)]
    pub(super) fn abort_handle(&self) -> tokio::task::AbortHandle {
        self.task.abort_handle()
    }
}

impl EventBus {
    /// `_ensure_sse_callback_registered`: from now on each change of a task is a `task_changed`
    /// event. Calling it again does nothing.
    ///
    /// Python does this at the first `GET /api/events` and not at start. A change before that
    /// never reaches the bus: it takes no id and does not count. The route calls this function
    /// at the same moment. It must run inside the Tokio runtime.
    pub fn ensure_task_forwarding(&self, tasks: &TaskQueue) {
        let mut slot = self
            .0
            .forwarder
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return;
        }
        let events = tasks.subscribe();
        let (settle, requests) = mpsc::unbounded_channel();
        let task = tokio::spawn(forward(Arc::downgrade(&self.0), events, requests));
        *slot = Some(Forwarder { task, settle });
        tracing::info!("SSE event bus registered with the task queue");
    }

    /// Wait until every change that the queue had announced before this call is on the bus.
    ///
    /// Python emits inside the call that changes the task, so an answer that follows the change
    /// finds its event on the bus. The channel is a step slower than that. The routes that read
    /// the bus call this first, so that they see what Python shows. With no forwarder it returns
    /// at once.
    pub async fn settle(&self) {
        let settle = self
            .0
            .forwarder
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|forwarder| forwarder.settle.clone());
        let Some(settle) = settle else { return };
        let (done, answered) = oneshot::channel();
        if settle.send(done).is_ok() {
            let _ = answered.await;
        }
    }
}

/// `_on_task_status_change`: the payload names the task, both states and the counts.
fn publish(bus: &Weak<Inner>, event: &TaskEvent) -> bool {
    let Some(inner) = bus.upgrade() else {
        return false;
    };
    EventBus(inner).emit(TASK_CHANGED, &event.payload());
    true
}

async fn forward(
    bus: Weak<Inner>,
    mut events: broadcast::Receiver<TaskEvent>,
    mut requests: mpsc::UnboundedReceiver<Settle>,
) {
    loop {
        tokio::select! {
            biased;
            request = requests.recv() => {
                let Some(answer) = request else { return };
                loop {
                    match events.try_recv() {
                        Ok(event) => {
                            if !publish(&bus, &event) {
                                return;
                            }
                        }
                        Err(TryRecvError::Lagged(missed)) => log_lag(missed),
                        Err(TryRecvError::Empty | TryRecvError::Closed) => break,
                    }
                }
                let _ = answer.send(());
            }
            event = events.recv() => match event {
                Ok(event) => {
                    if !publish(&bus, &event) {
                        return;
                    }
                }
                Err(RecvError::Lagged(missed)) => log_lag(missed),
                Err(RecvError::Closed) => return,
            },
        }
    }
}

fn log_lag(missed: u64) {
    tracing::warn!("the SSE bus fell behind the task queue and missed {missed} task events");
}
