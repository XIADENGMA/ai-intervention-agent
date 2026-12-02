//! The channels that carry a notification: web, sound, Bark and the desktop.
//!
//! A channel gets a read-only view of the event and answers with a [`Delivery`]: whether the
//! notification went out, and the metadata keys that Python writes into `event.metadata` on the
//! way. The manager applies those keys. A channel that fails in an unexpected way returns a
//! [`ProviderError`], which the manager records as `TypeName: message` like Python does for an
//! exception that escapes `send`.

pub mod bark;
pub mod sound;
pub mod system;
pub mod web;

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use serde_json::Value;

use super::models::{NotificationEvent, NotificationType};
use super::settings::SettingsHandle;
use crate::clock::Clock;

/// The result of one `send`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Delivery {
    /// The value that Python's `send` returns.
    pub ok: bool,
    /// Keys to set on `event.metadata`, in order. A key that exists keeps its place.
    pub metadata: Vec<(String, Value)>,
}

impl Delivery {
    pub fn sent() -> Self {
        Self {
            ok: true,
            metadata: Vec::new(),
        }
    }

    pub fn failed() -> Self {
        Self::default()
    }

    /// A delivery that also sets one metadata key.
    pub fn with_metadata(ok: bool, key: &str, value: Value) -> Self {
        Self {
            ok,
            metadata: vec![(key.to_owned(), value)],
        }
    }
}

/// An exception that escapes `send` in Python. `type_name` is the class name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{type_name}: {message}")]
pub struct ProviderError {
    pub type_name: String,
    pub message: String,
}

/// A channel. Python calls `send` from a pool thread, so a channel may be asked to send two
/// events at once.
pub trait NotificationProvider: Send + Sync {
    /// The channel that this provider serves.
    fn notification_type(&self) -> NotificationType;

    /// Send `event`. A channel reports an ordinary failure as `Delivery::failed()`.
    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>>;

    /// Release what the channel holds. The manager calls it when it drops a provider.
    fn close(&self) {}

    /// Withdraw the push of a finished task, without waiting. Only Bark has such a push. An
    /// error means that the withdrawal could not be started, which Python reports as a
    /// `RuntimeError`.
    fn retract_in_background(&self, _task_id: &str) -> Result<(), ProviderError> {
        Ok(())
    }

    /// Withdraw the push of a finished task now. With a `timeout`, each request waits at most
    /// that long. `true` when the server accepted a delete.
    fn retract<'a>(&'a self, _task_id: &'a str, _timeout: Option<Duration>) -> BoxFuture<'a, bool> {
        Box::pin(std::future::ready(true))
    }

    /// Wait until the background withdrawals are done, for at most `timeout`. `true` when none
    /// are left.
    fn wait_for_retractions(&self, _timeout: Duration) -> BoxFuture<'_, bool> {
        Box::pin(std::future::ready(true))
    }
}

/// Create the channels that the settings turn on: web, sound and Bark, in that order. The
/// desktop channel is created whenever this system can show a notification. Whether it is used
/// is `system_enabled`, which the manager checks for each event.
///
/// The map holds trait objects. A caller that needs the client list of the web channel builds
/// that channel itself and registers it.
pub fn create_notification_providers(
    settings: &SettingsHandle,
    clock: &Arc<dyn Clock>,
) -> IndexMap<NotificationType, Arc<dyn NotificationProvider>> {
    let config = settings.snapshot();
    let mut providers: IndexMap<NotificationType, Arc<dyn NotificationProvider>> = IndexMap::new();
    if config.web_enabled {
        providers.insert(
            NotificationType::Web,
            Arc::new(web::WebNotificationProvider::new(
                settings.clone(),
                Arc::clone(clock),
            )),
        );
        tracing::debug!("the web channel is created");
    }
    if config.sound_enabled {
        providers.insert(
            NotificationType::Sound,
            Arc::new(sound::SoundNotificationProvider::new(settings.clone())),
        );
        tracing::debug!("the sound channel is created");
    }
    if config.bark_enabled {
        providers.insert(
            NotificationType::Bark,
            Arc::new(bark::BarkNotificationProvider::new(
                settings.clone(),
                Arc::clone(clock),
            )),
        );
        tracing::debug!("the Bark channel is created");
    }
    let system = system::SystemNotificationProvider::new();
    if system.supported() {
        providers.insert(NotificationType::System, Arc::new(system));
        tracing::debug!("the system channel is created");
    } else if config.system_enabled {
        tracing::warn!(
            "system_enabled is on, but this environment cannot show a notification, so the channel is skipped"
        );
    }
    tracing::info!(
        count = providers.len(),
        "the notification channels are created"
    );
    providers
}
