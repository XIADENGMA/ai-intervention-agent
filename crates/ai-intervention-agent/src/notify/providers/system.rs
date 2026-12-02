//! The desktop channel. Port of `SystemNotificationProvider`.
//!
//! Python calls `plyer`, which needs a backend and, on macOS, `pyobjus`. When the import fails the
//! channel is marked unsupported and skipped. Here the call goes through the `notify-rust` crate.
//! The channel starts as supported. The first time the system refuses a notification it logs
//! the reason, marks itself unsupported and skips every later send, which is what a missing
//! `plyer` does.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::future::BoxFuture;

use super::{Delivery, NotificationProvider, ProviderError};
use crate::notify::models::{NotificationEvent, NotificationType};

/// The name that the system shows with the notification.
const APP_NAME: &str = "AI Intervention Agent";
/// How long the notification stays on the screen.
const DISPLAY_DURATION: Duration = Duration::from_secs(10);

/// Shows one notification. A fake one stands in for the system in tests.
pub trait DesktopNotifier: Send + Sync {
    /// Show the notification. The error is the reason in words.
    fn show(
        &self,
        title: &str,
        message: &str,
        app_name: &str,
        timeout: Duration,
    ) -> Result<(), String>;
}

/// The notifications of the operating system, through `notify-rust`.
#[derive(Debug, Default)]
pub struct OsNotifier;

impl DesktopNotifier for OsNotifier {
    fn show(
        &self,
        title: &str,
        message: &str,
        app_name: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        notify_rust::Notification::new()
            .summary(title)
            .body(message)
            .appname(app_name)
            .timeout(notify_rust::Timeout::Milliseconds(millis))
            .show()
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

pub struct SystemNotificationProvider {
    notifier: Option<Arc<dyn DesktopNotifier>>,
    supported: AtomicBool,
}

impl SystemNotificationProvider {
    /// A provider that uses the notifications of this operating system.
    pub fn new() -> Self {
        Self::with_notifier(Some(Arc::new(OsNotifier)))
    }

    /// A provider that shows through `notifier`. `None` is an environment without a backend: the
    /// provider is unsupported from the start.
    pub fn with_notifier(notifier: Option<Arc<dyn DesktopNotifier>>) -> Self {
        let supported = AtomicBool::new(notifier.is_some());
        if notifier.is_none() {
            tracing::debug!("system notifications are not supported here");
        }
        Self {
            notifier,
            supported,
        }
    }

    /// Whether a send can still reach the system.
    pub fn supported(&self) -> bool {
        self.supported.load(Ordering::Relaxed)
    }
}

impl Default for SystemNotificationProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationProvider for SystemNotificationProvider {
    fn notification_type(&self) -> NotificationType {
        NotificationType::System
    }

    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(async move {
            let Some(notifier) = self.notifier.clone().filter(|_| self.supported()) else {
                tracing::debug!("system notifications are not supported; not sent");
                return Ok(Delivery::failed());
            };
            let (title, message) = (event.title.clone(), event.message.clone());
            // The call can block on the notification service, so it runs off the async threads.
            let shown = tokio::task::spawn_blocking(move || {
                notifier.show(&title, &message, APP_NAME, DISPLAY_DURATION)
            })
            .await;
            match shown {
                Ok(Ok(())) => {
                    tracing::debug!(event = %event.id, "system notification shown");
                    Ok(Delivery::sent())
                }
                Ok(Err(reason)) => {
                    tracing::error!(event = %event.id, %reason, "system notification failed; the channel is off");
                    self.supported.store(false, Ordering::Relaxed);
                    Ok(Delivery::failed())
                }
                Err(join_error) => {
                    tracing::error!(event = %event.id, %join_error, "system notification crashed; the channel is off");
                    self.supported.store(false, Ordering::Relaxed);
                    Ok(Delivery::failed())
                }
            }
        })
    }
}
