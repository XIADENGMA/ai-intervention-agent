//! The desktop channel. Port of `SystemNotificationProvider`.
//!
//! Python calls `plyer`, which needs a backend and, on macOS, `pyobjus`. When the import fails the
//! channel is marked unsupported and skipped. Here the call goes through the `notify-rust` crate.
//! The channel starts as supported. The first time the system refuses a notification it logs
//! the reason, marks itself unsupported and skips every later send, which is what a missing
//! `plyer` does.
//!
//! On macOS the refusal cannot be seen. `notify-rust` sends the banner when it drops the handle of
//! `show`, and it drops the error, so `show` returns `Ok` even when the notification service
//! turns the banner down. The comment of `MACOS_SENDER` says why that matters.

use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::future::BoxFuture;

use super::{Delivery, NotificationProvider, ProviderError};
use crate::notify::models::{NotificationEvent, NotificationType};

/// The name that a Linux desktop shows with the notification. macOS ignores it and shows the
/// sender that `MACOS_SENDER` names. Windows ignores it too: its toast carries the application
/// id of PowerShell (notify-rust 4.19.0).
const APP_NAME: &str = "AI Intervention Agent";
/// How long the notification stays on the screen, on the systems that let a program say so. A
/// Linux server may keep it that long. On Windows the toast is short below 25 seconds and long
/// from 25 seconds, so 10 seconds picks the short one (notify-rust 4.19.0). macOS ignores it, and
/// the user's settings decide there.
const DISPLAY_DURATION: Duration = Duration::from_secs(10);

/// The application that macOS names as the sender of a banner.
///
/// When the program names none, `notify-rust` asks macOS for the identifier of an application
/// called `use_default`, finds none, and sends the banner as Finder (`ensure_application_set`
/// and `get_bundle_identifier_or_default` in mac-notification-sys 0.6.15). `usernoted` turns
/// that down: "Legacy client com.apple.finder connecting to modern client. You can't mix modern
/// clients with legacy clients." (macOS 27.2.1, 2026-12-07). Nothing shows, and `show` still
/// returns `Ok`. Terminal is accepted as a legacy sender. When the user has not yet decided
/// whether Terminal may send notifications, the first banner that anything sends as Terminal
/// makes macOS ask once, for the user and not for the process, and the user answers in System
/// Settings. A user who decided before is not asked. On macOS 27.2.1 the first banner, sent while
/// the question was open, did not appear on the screen: macOS filed it in the history of the
/// notification center.
#[cfg(target_os = "macos")]
pub const MACOS_SENDER: &str = "com.apple.Terminal";

/// The answer of the first call of [`name_the_macos_sender`]. It is empty until that call.
#[cfg(target_os = "macos")]
static NAMED: OnceLock<Result<(), String>> = OnceLock::new();

/// Name [`MACOS_SENDER`] as the sender, once for the process. The crate takes one name, and it
/// must come before the first banner. The result of the first call is the result of every call.
/// No test sees which call this hands to [`name_the_macos_sender_through`], so a change to that
/// line needs a real banner, or a read of the main bundle identifier, to check.
///
/// # Errors
///
/// The reason in words: macOS has no application with that name, or the library cannot take a
/// name.
#[cfg(target_os = "macos")]
pub fn name_the_macos_sender() -> Result<(), String> {
    NAMED
        .get_or_init(|| name_the_macos_sender_through(notify_rust::set_application))
        .clone()
}

/// Give [`MACOS_SENDER`] to `set_application` and turn a refusal into words.
/// [`name_the_macos_sender`] passes the call of the library. A test passes a call of its own, to
/// see the name that the library would get and the words of a refusal, which a Mac that has
/// Terminal does not give in normal use.
///
/// # Errors
///
/// The reason in words: the sender that macOS did not take, and what the library said. The
/// library's own text ends with a default that this program does not use, so its words come last
/// and are marked as the library's.
#[cfg(target_os = "macos")]
pub fn name_the_macos_sender_through<F>(set_application: F) -> Result<(), String>
where
    F: FnOnce(&str) -> Result<(), notify_rust::error::MacOsError>,
{
    set_application(MACOS_SENDER).map_err(|error| {
        format!(
            "macOS did not take {MACOS_SENDER} as the sender of the banner, so no banner is sent. \
             The library says: {error}"
        )
    })
}

/// Whether a call has tried to name the sender in this process, with or without success. A test
/// uses it to see that a send names the sender before it hands the banner on.
#[cfg(target_os = "macos")]
pub fn macos_sender_was_tried() -> bool {
    NAMED.get().is_some()
}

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

impl OsNotifier {
    /// Build the notification and give it to `send`. On macOS the sender is named first, so the
    /// first banner of the process never goes out as Finder. [`DesktopNotifier::show`] passes the
    /// call that really sends. A test passes a call that sends nothing and checks what it gets
    /// and when.
    ///
    /// # Errors
    ///
    /// The reason in words: the sender that macOS did not take, or the error of `send`.
    pub fn show_through<F>(
        &self,
        title: &str,
        message: &str,
        app_name: &str,
        timeout: Duration,
        send: F,
    ) -> Result<(), String>
    where
        F: FnOnce(notify_rust::Notification) -> Result<(), String>,
    {
        #[cfg(target_os = "macos")]
        name_the_macos_sender()?;
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        let mut notification = notify_rust::Notification::new();
        notification
            .summary(title)
            .body(message)
            .appname(app_name)
            .timeout(notify_rust::Timeout::Milliseconds(millis));
        send(notification)
    }
}

impl DesktopNotifier for OsNotifier {
    fn show(
        &self,
        title: &str,
        message: &str,
        app_name: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.show_through(title, message, app_name, timeout, |notification| {
            notification
                .show()
                .map(drop)
                .map_err(|error| error.to_string())
        })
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
