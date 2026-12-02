//! The sound channel. Port of `SoundNotificationProvider`.
//!
//! Like the web channel, it writes data for the page: `event.metadata["sound_notification_data"]`
//! names the file to play and the volume. A muted setting sends nothing and still counts as sent.

use futures_util::future::BoxFuture;
use serde_json::json;

use super::{Delivery, NotificationProvider, ProviderError};
use crate::notify::models::{NotificationEvent, NotificationType};
use crate::notify::settings::SettingsHandle;

/// The sound files by setting value. An unknown value plays the default file.
const SOUND_FILES: [(&str, &str); 2] = [("default", "deng[噔].mp3"), ("deng", "deng[噔].mp3")];

pub struct SoundNotificationProvider {
    settings: SettingsHandle,
}

impl SoundNotificationProvider {
    pub fn new(settings: SettingsHandle) -> Self {
        Self { settings }
    }

    fn deliver(&self, event: &NotificationEvent) -> Delivery {
        let config = self.settings.snapshot();
        if config.sound_mute {
            tracing::debug!("sound notification is muted; nothing to play");
            return Delivery::sent();
        }
        let file = SOUND_FILES
            .iter()
            .find(|(name, _)| *name == config.sound_file)
            .map_or(SOUND_FILES[0].1, |(_, file)| *file);
        // The setting is a percent. The runtime model of Python keeps a fraction.
        let volume = (config.sound_volume as f64 / 100.0).clamp(0.0, 1.0);
        let data = json!({
            "id": event.id,
            "type": "sound",
            "file": file,
            "volume": volume,
            "timestamp": event.timestamp,
            // As in the web channel, the copy is taken before the key is written.
            "metadata": event.metadata,
        });
        tracing::debug!(event = %event.id, file, volume, "sound notification data prepared");
        Delivery::with_metadata(true, "sound_notification_data", data)
    }
}

impl NotificationProvider for SoundNotificationProvider {
    fn notification_type(&self) -> NotificationType {
        NotificationType::Sound
    }

    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(std::future::ready(Ok(self.deliver(event))))
    }
}
