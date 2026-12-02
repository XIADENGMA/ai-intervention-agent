//! The web channel. Port of `WebNotificationProvider`.
//!
//! The server does not push to browsers. This channel writes the notification into
//! `event.metadata["web_notification_data"]`, and the page shows it when it asks for the data.
//! It also keeps the list of connected clients.

use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use super::{Delivery, NotificationProvider, ProviderError};
use crate::clock::Clock;
use crate::notify::models::{NotificationEvent, NotificationType};
use crate::notify::settings::SettingsHandle;
use crate::pycompat::strip;

pub struct WebNotificationProvider {
    settings: SettingsHandle,
    clock: Arc<dyn Clock>,
    clients: Mutex<IndexMap<String, Value>>,
}

impl WebNotificationProvider {
    pub fn new(settings: SettingsHandle, clock: Arc<dyn Clock>) -> Self {
        Self {
            settings,
            clock,
            clients: Mutex::new(IndexMap::new()),
        }
    }

    /// Record a connected client, or refresh the one with the same id.
    pub fn register_client(&self, client_id: &str, client_info: Map<String, Value>) {
        let entry = json!({"info": client_info, "last_seen": self.clock.unix_seconds()});
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(client_id.to_owned(), entry);
        tracing::debug!(client_id, "web client registered");
    }

    /// Forget a client. An unknown id is ignored.
    pub fn unregister_client(&self, client_id: &str) {
        let removed = self
            .clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shift_remove(client_id);
        if removed.is_some() {
            tracing::debug!(client_id, "web client unregistered");
        }
    }

    /// The recorded clients, as `{"info": ..., "last_seen": ...}` by id, in registration order.
    pub fn clients(&self) -> Map<String, Value> {
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(id, entry)| (id.clone(), entry.clone()))
            .collect()
    }

    fn deliver(&self, event: &NotificationEvent) -> Delivery {
        if strip(&event.title).is_empty() {
            tracing::warn!(event = %event.id, "web notification has no title; not sent");
            return Delivery::failed();
        }
        if strip(&event.message).is_empty() {
            tracing::warn!(event = %event.id, "web notification has no message; not sent");
            return Delivery::failed();
        }
        let config = self.settings.snapshot();
        let data = json!({
            "id": event.id,
            "type": "notification",
            "title": strip(&event.title),
            "message": strip(&event.message),
            "timestamp": event.timestamp,
            "config": {
                "icon": config.web_icon,
                "timeout": config.web_timeout.max(1),
                "auto_request_permission": config.auto_request_permission,
                "mobile_optimized": config.mobile_optimized,
                "mobile_vibrate": config.mobile_vibrate,
            },
            // The copy is taken before the key below is written, so a retry carries the data of
            // the first send inside the second one.
            "metadata": event.metadata,
        });
        tracing::debug!(event = %event.id, "web notification data prepared");
        Delivery::with_metadata(true, "web_notification_data", data)
    }
}

impl NotificationProvider for WebNotificationProvider {
    fn notification_type(&self) -> NotificationType {
        NotificationType::Web
    }

    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(std::future::ready(Ok(self.deliver(event))))
    }
}
