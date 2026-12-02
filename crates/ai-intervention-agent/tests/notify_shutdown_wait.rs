//! A shutdown with `wait` while a round still has a send in line.
//!
//! A recorded scenario cannot ask for this, because a step never runs inside a round. The
//! numbers come from the baseline on a real pool with real threads: five sends of one second
//! on four threads, a Bark timeout of one second, and `shutdown(wait=True)` called after 0.2 s.
//! It returned after 0.8 s, when the sends that ran were done, and the round ended at 6.0 s,
//! the deadline, with the event counted as delivered.

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::manager::{NotificationManager, NotificationRequest};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::notify::settings::SettingsHandle;
use futures_util::future::BoxFuture;
use tokio::time::Instant;

/// A Bark channel that delivers after one second.
struct Slow;

impl NotificationProvider for Slow {
    fn notification_type(&self) -> NotificationType {
        NotificationType::Bark
    }

    fn send<'a>(
        &'a self,
        _event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            Ok(Delivery::sent())
        })
    }
}

#[test]
fn shutdown_with_wait_does_not_wait_for_the_deadline_of_the_round() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("paused runtime");
    runtime.block_on(async {
        let config = NotificationConfig {
            bark_timeout: 1,
            retry_count: 0,
            ..NotificationConfig::default()
        };
        let manager = NotificationManager::new(
            SettingsHandle::new(config),
            Arc::new(SystemClock::new()),
            None,
        );
        manager.register_provider(NotificationType::Bark, Arc::new(Slow));

        let origin = Instant::now();
        let round = tokio::spawn({
            let manager = manager.clone();
            async move {
                let mut request = NotificationRequest::new("title", "message");
                request.types = Some(vec![NotificationType::Bark; 5]);
                manager.send_notification(request).await;
                origin.elapsed()
            }
        });
        tokio::time::sleep(Duration::from_millis(250)).await;
        let called_at = origin.elapsed();
        manager.shutdown(true, Duration::ZERO).await;
        let waited = origin.elapsed() - called_at;
        let round_took = round.await.expect("the round ends");

        assert_eq!(waited, Duration::from_millis(750));
        assert_eq!(round_took, Duration::from_secs(6));
        let stats = &manager.get_status()["stats"];
        assert_eq!(stats["events_succeeded"], 1);
        assert_eq!(stats["events_failed"], 0);
    });
}
