//! When the MCP process registers the web, sound and desktop channels.
//!
//! Python makes `NotificationManager()` when the module is imported, and from then on it holds
//! the Bark channel if `bark_enabled` is on. The other channels do not exist until
//! `initialize_notification_system` runs. Its only caller is `_start_web_service_locked` in
//! `service_manager.py`, the code that starts a Web UI. A process that attaches to a Web UI that
//! somebody else started therefore has the Bark channel only, and `skip_unavailable` drops the
//! desktop and sound channels from its sends. This copies that: [`RegistersChannels`] registers
//! the channels once this process started a Web UI.
//!
//! The provider of the service client has no hook for a start, so the wrapper looks at the
//! processes that the provider keeps after each `ensure_running`. A process id that it has not
//! seen means a start, and Python registers the channels again at each start too.

use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use serde_json::Value;

use super::notifier::ManagerNotifier;
use super::web_client::Target;
use super::webui::{WebUiError, WebUiProvider};
use crate::service::manager::ManagedWebUi;

/// A provider that can say which Web UIs this process started.
pub trait StartsWebUi: WebUiProvider {
    /// The process ids of the Web UIs that this process started and still keeps track of.
    fn started(&self) -> BoxFuture<'_, Vec<u32>>;
}

impl StartsWebUi for ManagedWebUi {
    fn started(&self) -> BoxFuture<'_, Vec<u32>> {
        Box::pin(async move {
            self.status()
                .await
                .into_iter()
                .map(|process| process.pid)
                .collect()
        })
    }
}

/// A Web UI provider that registers the notification channels when it starts a Web UI.
pub struct RegistersChannels<P> {
    inner: P,
    notifier: Arc<ManagerNotifier>,
    /// The processes that the channels were registered for.
    registered_for: Mutex<Vec<u32>>,
}

impl<P: StartsWebUi> RegistersChannels<P> {
    pub fn new(inner: P, notifier: Arc<ManagerNotifier>) -> Self {
        Self {
            inner,
            notifier,
            registered_for: Mutex::new(Vec::new()),
        }
    }

    /// Register the channels if the provider started a Web UI that they were not registered for.
    async fn register_after_start(&self) {
        let started = self.inner.started().await;
        if started.is_empty() {
            return;
        }
        {
            let mut known = self
                .registered_for
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if *known == started {
                return;
            }
            *known = started;
        }
        self.notifier.register_channels();
    }
}

impl<P: StartsWebUi> WebUiProvider for RegistersChannels<P> {
    fn target(&self) -> Result<Target, WebUiError> {
        self.inner.target()
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        Box::pin(async move {
            let outcome = self.inner.ensure_running().await;
            // Python registers before it spawns, so a failed start has registered them too.
            self.register_after_start().await;
            outcome
        })
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        self.inner.release_lease()
    }

    fn cleanup(&self) -> BoxFuture<'_, ()> {
        self.inner.cleanup()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::clock::SystemClock;
    use crate::config::{Config, ConfigHandle};
    use crate::notify::models::{NotificationEvent, NotificationType};
    use crate::notify::providers::{Delivery, NotificationProvider, ProviderError};

    /// A provider whose started Web UIs the test sets.
    struct Scripted {
        started: Mutex<Vec<u32>>,
        fails: bool,
    }

    impl Scripted {
        fn new(fails: bool) -> Self {
            Self {
                started: Mutex::new(Vec::new()),
                fails,
            }
        }

        fn start(&self, pids: &[u32]) {
            *self.started.lock().unwrap_or_else(PoisonError::into_inner) = pids.to_vec();
        }
    }

    fn target() -> Target {
        Target {
            host: "127.0.0.1".to_owned(),
            target_host: "127.0.0.1".to_owned(),
            port: 8080,
            base_url: "http://127.0.0.1:8080".to_owned(),
            token: None,
            timeout: Duration::from_secs(30),
            max_retries: 0,
        }
    }

    impl WebUiProvider for Scripted {
        fn target(&self) -> Result<Target, WebUiError> {
            Ok(target())
        }

        fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
            Box::pin(async move {
                if self.fails {
                    Err(WebUiError {
                        class: None,
                        message: "the Web UI did not start".to_owned(),
                    })
                } else {
                    Ok(target())
                }
            })
        }

        fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
            Box::pin(async { Some(Value::from("released")) })
        }
    }

    impl StartsWebUi for Scripted {
        fn started(&self) -> BoxFuture<'_, Vec<u32>> {
            let started = self
                .started
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            Box::pin(async move { started })
        }
    }

    /// A sound channel that counts how often it was closed, which is what a new registration
    /// does to the one that was there.
    struct Counting(Arc<AtomicUsize>);

    impl NotificationProvider for Counting {
        fn notification_type(&self) -> NotificationType {
            NotificationType::Sound
        }

        fn send<'a>(
            &'a self,
            _event: &'a NotificationEvent,
        ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
            Box::pin(std::future::ready(Ok(Delivery::sent())))
        }

        fn close(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn notifier() -> Arc<ManagerNotifier> {
        let config = Arc::new(ConfigHandle::new(Config::default()));
        Arc::new(ManagerNotifier::for_process(
            &config,
            Arc::new(SystemClock::new()),
            tokio::runtime::Handle::current(),
        ))
    }

    fn providers(notifier: &ManagerNotifier) -> Vec<String> {
        notifier.manager().get_status()["providers"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|name| name.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Put a counting channel in the place of the sound channel.
    fn watch_sound(notifier: &ManagerNotifier) -> Arc<AtomicUsize> {
        let closed = Arc::new(AtomicUsize::new(0));
        notifier.manager().register_provider(
            NotificationType::Sound,
            Arc::new(Counting(Arc::clone(&closed))),
        );
        closed
    }

    #[tokio::test]
    async fn a_process_that_only_attaches_keeps_no_channel_but_bark() {
        let notifier = notifier();
        let provider = RegistersChannels::new(Scripted::new(false), Arc::clone(&notifier));
        assert!(provider.ensure_running().await.is_ok());
        assert!(provider.ensure_running().await.is_ok());
        assert!(providers(&notifier).is_empty());
    }

    #[tokio::test]
    async fn a_process_that_started_a_web_ui_registers_the_channels() {
        let notifier = notifier();
        let scripted = Scripted::new(false);
        scripted.start(&[4001]);
        let provider = RegistersChannels::new(scripted, Arc::clone(&notifier));
        assert!(provider.ensure_running().await.is_ok());
        let names = providers(&notifier);
        assert!(names.contains(&"web".to_owned()), "{names:?}");
        assert!(names.contains(&"sound".to_owned()), "{names:?}");
    }

    #[tokio::test]
    async fn the_channels_are_not_made_again_for_the_same_web_ui() {
        let notifier = notifier();
        let scripted = Scripted::new(false);
        scripted.start(&[4001]);
        let provider = RegistersChannels::new(scripted, Arc::clone(&notifier));
        provider
            .ensure_running()
            .await
            .expect("the Web UI is there");
        let closed = watch_sound(&notifier);
        provider
            .ensure_running()
            .await
            .expect("the Web UI is there");
        assert_eq!(closed.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_second_start_registers_the_channels_again_as_python_does() {
        let notifier = notifier();
        let scripted = Scripted::new(false);
        scripted.start(&[4001]);
        let provider = RegistersChannels::new(scripted, Arc::clone(&notifier));
        provider
            .ensure_running()
            .await
            .expect("the Web UI is there");
        let closed = watch_sound(&notifier);
        provider.inner.start(&[4002]);
        provider
            .ensure_running()
            .await
            .expect("the Web UI is there");
        assert_eq!(closed.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_start_that_failed_still_registers_and_the_failure_is_passed_on() {
        let notifier = notifier();
        let scripted = Scripted::new(true);
        scripted.start(&[4001]);
        let provider = RegistersChannels::new(scripted, Arc::clone(&notifier));
        let outcome = provider.ensure_running().await;
        assert_eq!(
            outcome.expect_err("the start fails").message,
            "the Web UI did not start"
        );
        assert!(providers(&notifier).contains(&"sound".to_owned()));
    }

    #[tokio::test]
    async fn the_rest_of_the_provider_is_passed_through() {
        let notifier = notifier();
        let provider = RegistersChannels::new(Scripted::new(false), notifier);
        assert_eq!(provider.target().expect("a target"), target());
        assert_eq!(
            provider.release_lease().await,
            Some(Value::from("released"))
        );
        provider.cleanup().await;
    }
}
