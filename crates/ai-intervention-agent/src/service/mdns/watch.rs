//! The loop that watches the network and asks for a new publication, ported from
//! `watch_network` of `web_ui_mdns_utils.py`.
//!
//! The loop knows nothing about mDNS. It sees three things through [`Look`]: a picture of the
//! network now, what the publisher is doing, and a way to ask for a refresh. It sees time
//! through a [`Clock`] and waits through [`Stop`], so a test moves both by hand.

use std::future::Future;
use std::time::Duration;

use thiserror::Error;
use tokio::sync::watch;
use tracing::{debug, warn};

use super::utils::{
    MDNS_FROZEN_GAP_SECONDS, MDNS_MIN_REFRESH_SPACING_SECONDS, MDNS_QUIET_AFTER_FAILURES,
    MDNS_RETRY_FIRST_SECONDS, MDNS_RETRY_MAX_SECONDS, MdnsOutcome, MdnsPhase, NetworkSnapshot,
};
use crate::clock::Clock;

/// Why the loop asks for a refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshReason {
    /// The service is published, and the network now is not the one it was published on.
    Network,
    /// The computer slept. Neighbors dropped the record and the card may have reconnected.
    Wake,
    /// The last try failed, there is an IPv4 address now, and the wait is over.
    Retry,
}

impl RefreshReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Wake => "wake",
            Self::Retry => "retry",
        }
    }

    /// The words that the log uses for the reason.
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Network => "网络变了",
            Self::Wake => "电脑睡醒了",
            Self::Retry => "上一次没发布成",
        }
    }
}

/// A look or a refresh that failed. Python logs `type(exc).__name__: message`, so the text
/// already has the kind in front.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct Failure(pub String);

/// What the loop looks at and calls.
pub trait Look: Send + Sync {
    /// The network now.
    fn snapshot(&self) -> impl Future<Output = Result<NetworkSnapshot, Failure>> + Send;

    /// What the publisher is doing, and the picture of the network that it relies on.
    fn phase(&self) -> impl Future<Output = (MdnsPhase, Option<NetworkSnapshot>)> + Send;

    /// Publish again.
    fn refresh(
        &self,
        reason: RefreshReason,
    ) -> impl Future<Output = Result<MdnsOutcome, Failure>> + Send;
}

/// The pause between two looks, and the way out of the loop.
pub trait Stop: Send {
    /// Wait `interval` seconds, or until stopped. `true` means stopped.
    fn wait(&mut self, interval: f64) -> impl Future<Output = bool> + Send;
}

/// A flag that one side sets and the other side waits for, like `threading.Event`. Clones
/// share the flag.
#[derive(Debug, Clone)]
pub struct StopSignal {
    sender: std::sync::Arc<watch::Sender<bool>>,
    receiver: watch::Receiver<bool>,
}

impl StopSignal {
    pub fn new() -> Self {
        let (sender, receiver) = watch::channel(false);
        Self {
            sender: std::sync::Arc::new(sender),
            receiver,
        }
    }

    pub fn set(&self) {
        self.sender.send_replace(true);
    }

    pub fn is_set(&self) -> bool {
        *self.receiver.borrow()
    }

    /// Wait until the flag is set.
    pub async fn wait_set(&self) {
        let mut receiver = self.receiver.clone();
        // The sender lives in `self`, so the channel cannot close while this waits.
        let _ = receiver.wait_for(|set| *set).await;
    }

    /// Wait until the flag is set or `seconds` pass. Returns the flag.
    pub async fn wait_timeout(&self, seconds: f64) -> bool {
        let limit = Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(Duration::MAX);
        let _ = tokio::time::timeout(limit, self.wait_set()).await;
        self.is_set()
    }
}

impl Default for StopSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl Stop for StopSignal {
    fn wait(&mut self, interval: f64) -> impl Future<Output = bool> + Send {
        let signal = self.clone();
        async move { signal.wait_timeout(interval).await }
    }
}

/// The wait after a failed refresh: when the next try may start, how many failures in a row,
/// and on which picture of the network the last one failed.
#[derive(Debug, Clone, PartialEq)]
pub struct Backoff {
    pub retry_at: f64,
    pub delay: f64,
    pub failures: u32,
    pub failed_on: Option<NetworkSnapshot>,
}

impl Backoff {
    pub fn new() -> Self {
        Self {
            retry_at: 0.0,
            delay: MDNS_RETRY_FIRST_SECONDS,
            failures: 0,
            failed_on: None,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn failed(&mut self, now: f64, network: &NetworkSnapshot) {
        self.failures = self.failures.saturating_add(1);
        self.failed_on = Some(network.clone());
        self.retry_at = now + self.delay;
        self.delay = f64::min(self.delay * 2.0, MDNS_RETRY_MAX_SECONDS);
    }

    /// Still waiting for the time of the next try.
    pub fn waiting(&self, now: f64) -> bool {
        now < self.retry_at
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

/// Watch the network and call `look.refresh(reason)` when it is time. Returns when `stop` is
/// set, or when a refresh answers [`MdnsOutcome::Off`].
///
/// Every `interval` seconds the loop takes a picture of the network and asks what the publisher
/// is doing. Some rules keep it from rebuilding the responder while the network flaps, and from
/// filling the log while a publication does not work:
///
/// - The same picture must show twice in a row before the loop acts. A card that is coming up
///   changes the picture between two looks.
/// - Two refreshes are at least `MDNS_MIN_REFRESH_SPACING_SECONDS` apart.
/// - After a failed refresh the wait for the next try starts at `MDNS_RETRY_FIRST_SECONDS` and
///   doubles up to `MDNS_RETRY_MAX_SECONDS`. There is no cap on the number of tries.
/// - After `MDNS_QUIET_AFTER_FAILURES` failures in a row the loop warns once that it goes on,
///   and then says nothing.
/// - A new picture of the network, or a wake, wipes out the failures. The next try is at once.
///
/// A wake is a gap between two looks of more than `MDNS_FROZEN_GAP_SECONDS` on either clock.
/// The monotonic clock stops during sleep on macOS and Linux. The wall clock does not.
pub async fn watch_network<L: Look, S: Stop>(
    look: &L,
    stop: &mut S,
    clock: &dyn Clock,
    interval: f64,
) {
    let mut last_look = clock.monotonic_seconds();
    let mut last_wall = clock.unix_seconds();
    let mut last_refresh = last_look - MDNS_MIN_REFRESH_SPACING_SECONDS;
    let mut backoff = Backoff::new();
    let mut seen: Option<NetworkSnapshot> = None;
    let mut woke = false;

    while !stop.wait(interval).await {
        let now = clock.monotonic_seconds();
        let wall = clock.unix_seconds();
        if f64::max(now - last_look, wall - last_wall) > MDNS_FROZEN_GAP_SECONDS {
            woke = true;
        }
        last_look = now;
        last_wall = wall;

        let current = match look.snapshot().await {
            Ok(snapshot) => snapshot,
            Err(failure) => {
                debug!("读取网络快照失败，本轮跳过：{failure}");
                continue;
            }
        };

        let (kind, basis) = look.phase().await;
        if kind == MdnsPhase::Idle || (kind == MdnsPhase::Published && basis.is_none()) {
            seen = None;
            continue;
        }
        if woke
            || backoff
                .failed_on
                .as_ref()
                .is_some_and(|failed_on| *failed_on != current)
        {
            backoff.reset();
        }

        let mut reason = None;
        if !backoff.waiting(now) {
            if woke && current.publish_ip.is_some() {
                reason = Some(RefreshReason::Wake);
            } else if kind == MdnsPhase::Published {
                if basis.as_ref() != Some(&current) {
                    reason = Some(RefreshReason::Network);
                }
            } else if current.publish_ip.is_some() {
                reason = Some(RefreshReason::Retry);
            }
        }

        let Some(reason) = reason else {
            seen = None;
            continue;
        };
        if seen.as_ref() != Some(&current) {
            seen = Some(current);
            continue;
        }
        if now - last_refresh < MDNS_MIN_REFRESH_SPACING_SECONDS {
            continue;
        }

        seen = None;
        woke = false;
        let outcome = match look.refresh(reason).await {
            Ok(outcome) => outcome,
            Err(failure) => {
                let said = format!(
                    "mDNS 刷新抛出异常（{}），稍后重试：{failure}",
                    reason.as_str()
                );
                if backoff.failures >= MDNS_QUIET_AFTER_FAILURES {
                    debug!("{said}");
                } else {
                    warn!("{said}");
                }
                MdnsOutcome::Retry
            }
        };
        // A refresh takes seconds. They are not a sleep, and the next look must not say so.
        last_refresh = clock.monotonic_seconds();
        last_look = last_refresh;
        last_wall = clock.unix_seconds();
        match outcome {
            MdnsOutcome::Off => return,
            MdnsOutcome::Published => {
                backoff.reset();
                continue;
            }
            MdnsOutcome::Retry => {}
        }
        backoff.failed(last_refresh, &current);
        if backoff.failures == MDNS_QUIET_AFTER_FAILURES {
            warn!(
                "mDNS 连续 {} 次没发布成。还会继续试，间隔最长 {} 分钟，直到发布成功；这期间不再提示。网络变了或电脑睡醒后会马上再试。",
                backoff.failures,
                MDNS_RETRY_MAX_SECONDS / 60.0
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_signal_is_clear_and_its_clones_share_the_flag() {
        let signal = StopSignal::new();
        let clone = signal.clone();
        assert!(!signal.is_set());
        clone.set();
        assert!(signal.is_set());
        assert!(clone.is_set());
    }

    #[tokio::test]
    async fn a_wait_that_runs_out_says_the_flag_is_clear() {
        assert!(!StopSignal::new().wait_timeout(0.01).await);
    }

    /// A wait that does not end must fail the test, not hang the run.
    async fn promptly<T>(wait: impl Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(5), wait)
            .await
            .expect("the wait ended in time")
    }

    #[tokio::test]
    async fn a_wait_on_a_set_flag_returns_at_once() {
        let signal = StopSignal::new();
        signal.set();
        assert!(promptly(signal.wait_timeout(3600.0)).await);
    }

    #[tokio::test]
    async fn a_negative_wait_does_not_wait() {
        assert!(!promptly(StopSignal::new().wait_timeout(-5.0)).await);
        assert!(!promptly(StopSignal::new().wait_timeout(f64::NAN)).await);
    }

    #[tokio::test]
    async fn a_flag_set_during_the_wait_ends_it_early() {
        let signal = StopSignal::new();
        let waiter = tokio::spawn({
            let signal = signal.clone();
            async move { signal.wait_timeout(f64::INFINITY).await }
        });
        tokio::task::yield_now().await;
        signal.set();
        assert!(promptly(waiter).await.expect("the waiting task ends"));
    }

    #[tokio::test]
    async fn the_stop_trait_waits_on_the_same_flag() {
        let mut signal = StopSignal::new();
        assert!(!Stop::wait(&mut signal, 0.01).await);
        signal.set();
        assert!(Stop::wait(&mut signal, 0.01).await);
    }
}
