//! The hook through which a new task reaches the notification providers.
//!
//! The tool tells the notifier when a task was created and when it ended. The providers (system
//! notification, sound, Bark) live in the `notify` slice. Until the lead wires them in,
//! [`NoNotifier`] does nothing.

use std::time::Duration;

use super::settings::WebUiSettings;

/// A task that was just created in the Web UI.
#[derive(Debug, Clone, Copy)]
pub struct NewTask<'a> {
    pub task_id: &'a str,
    /// The whole prompt, before any cut for the push text.
    pub message: &'a str,
    /// The Web UI settings of this call: language of the title, address for the link.
    pub web_ui: &'a WebUiSettings,
}

/// Sends the notifications of the tool and takes them back.
///
/// The methods may block. The tool calls them off the event loop.
pub trait NewTaskNotifier: Send + Sync {
    /// A task was created. Must not fail the call: a provider that cannot send logs the reason.
    fn new_task(&self, task: &NewTask<'_>);

    /// The task ended (answered, timed out, cancelled or at exit). Take back a push that is still
    /// on a phone. A `timeout` makes the call wait for the provider, as the exit path does.
    fn retract(&self, task_id: &str, timeout: Option<Duration>);

    /// Wait up to `timeout` for the retractions that run in the background. True when all ended.
    fn wait_for_retractions(&self, timeout: Duration) -> bool;
}

/// A notifier that sends nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoNotifier;

impl NewTaskNotifier for NoNotifier {
    fn new_task(&self, _task: &NewTask<'_>) {}

    fn retract(&self, _task_id: &str, _timeout: Option<Duration>) {}

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}
