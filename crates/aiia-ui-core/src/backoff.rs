//! Delays of the task poll and of the stream reconnect, and the rules of the health check.
//!
//! Time comes in as an argument. A caller that keeps timers turns each delay into one timer.

use serde::{Deserialize, Serialize};

use crate::js;

/// Poll interval while no stream is connected.
pub const POLL_BASE_MS: u64 = 2_000;
/// Longest poll interval after failed reads.
pub const POLL_MAX_MS: u64 = 30_000;
/// Poll interval while a stream is connected: the poll is only a safety net then.
pub const POLL_SSE_FALLBACK_MS: u64 = 30_000;
/// A task list read that takes longer than this is given up.
pub const POLL_TIMEOUT_MS: u64 = 6_000;
/// How often the health check looks at the page.
pub const HEALTH_CHECK_MS: u64 = 30_000;

/// The first delay before a stream is opened again.
pub const SSE_RECONNECT_BASE_MS: u64 = 1_000;
/// Longest delay while the server is unreachable. A server that is down refuses at once, so an
/// attempt every 5 s costs next to nothing and a new question reaches the page within seconds.
pub const SSE_RECONNECT_MAX_MS: u64 = 5_000;
/// Longest delay after a stream that was opened and then dropped: each attempt costs a stream and
/// a list read, so the old cap stays.
pub const SSE_RECONNECT_MAX_AFTER_DROP_MS: u64 = 30_000;
/// A stream that lived this long was a real connection, and the delay goes back to the base.
pub const SSE_STABLE_CONNECTION_MS: i64 = 10_000;
/// The status reads "disconnected" once the delay to the next attempt is this long.
pub const SSE_STATUS_DISCONNECTED_DELAY_MS: u64 = 5_000;

/// What the status pill shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SseStatus {
    Connected,
    Reconnecting,
    Disconnected,
}

/// The next poll interval after a failed read: 1.7 times the last one, at most 30 s, plus a jitter
/// of up to a tenth that is added after the cap, so the result may pass it. `random` is a number
/// in `[0, 1)`.
pub fn next_poll_backoff_ms(current_ms: u64, random: f64) -> u64 {
    let next = js::round(current_ms as f64 * 1.7).min(POLL_MAX_MS as f64);
    let jitter = js::round(next * 0.1 * random);
    (next + jitter) as u64
}

/// The poll interval to use after a read. A good read goes back to the base, or to the safety net
/// while a stream is connected. A failed read backs off.
pub fn poll_delay_after_read(
    read_ok: bool,
    sse_connected: bool,
    current_ms: u64,
    random: f64,
) -> u64 {
    if read_ok {
        poll_delay_when_idle(sse_connected)
    } else {
        next_poll_backoff_ms(current_ms, random)
    }
}

/// The interval at which polling starts and the one it returns to after a good read.
pub fn poll_delay_when_idle(sse_connected: bool) -> u64 {
    if sse_connected {
        POLL_SSE_FALLBACK_MS
    } else {
        POLL_BASE_MS
    }
}

/// What the page does about a stream that failed: when to try again and what the pill says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    pub delay_ms: u64,
    pub status: SseStatus,
}

/// The reconnect delay of a stream, and when the stream was last opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectBackoff {
    delay_ms: u64,
    opened_at_ms: i64,
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        Self::new()
    }
}

impl ReconnectBackoff {
    pub const fn new() -> Self {
        Self {
            delay_ms: SSE_RECONNECT_BASE_MS,
            opened_at_ms: 0,
        }
    }

    /// The delay that the next failure will use.
    pub const fn delay_ms(&self) -> u64 {
        self.delay_ms
    }

    /// When the stream opened, or 0 when no stream is open.
    pub const fn opened_at_ms(&self) -> i64 {
        self.opened_at_ms
    }

    /// A stream opened. The delay does not reset here: a server that accepts a stream and drops it
    /// at once would otherwise be tried every second.
    pub fn opened(&mut self, now_ms: i64) {
        self.opened_at_ms = now_ms;
    }

    /// The stream was closed on purpose, so a later failure does not count as a drop.
    pub fn forget_open(&mut self) {
        self.opened_at_ms = 0;
    }

    /// Another tab holds the stream and it is healthy, so the next failure starts over.
    pub fn reset_delay(&mut self) {
        self.delay_ms = SSE_RECONNECT_BASE_MS;
    }

    /// The stream failed. A stream that lived long enough starts the delay over. The delay that
    /// is returned is the one to wait now. The next one doubles up to 5 s, or up to 30 s after a
    /// stream that had been opened.
    pub fn dropped(&mut self, now_ms: i64) -> Retry {
        let stream_opened = self.opened_at_ms > 0;
        let opened_at = std::mem::take(&mut self.opened_at_ms);
        if opened_at > 0 && now_ms - opened_at >= SSE_STABLE_CONNECTION_MS {
            self.delay_ms = SSE_RECONNECT_BASE_MS;
        }
        let delay_ms = self.delay_ms;
        let status = if delay_ms >= SSE_STATUS_DISCONNECTED_DELAY_MS {
            SseStatus::Disconnected
        } else {
            SseStatus::Reconnecting
        };
        let cap = if stream_opened {
            SSE_RECONNECT_MAX_AFTER_DROP_MS
        } else {
            SSE_RECONNECT_MAX_MS
        };
        self.delay_ms = cap.min(delay_ms * 2);
        Retry { delay_ms, status }
    }
}

/// The health check starts polling again when the page is shown and no poll timer is set.
pub fn health_check_restarts_polling(hidden: bool, poll_timer_set: bool) -> bool {
    !hidden && !poll_timer_set
}

/// The health check opens the stream again when the page is shown, no stream is connected and no
/// reconnect timer is set. The caller asks after a restart of polling, which may have connected.
pub fn health_check_reconnects(
    hidden: bool,
    sse_connected: bool,
    reconnect_timer_set: bool,
) -> bool {
    !hidden && !sse_connected && !reconnect_timer_set
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_poll_delay_grows_by_seventy_percent_and_stops_at_the_cap() {
        assert_eq!(next_poll_backoff_ms(2_000, 0.0), 3_400);
        assert_eq!(next_poll_backoff_ms(3_400, 0.0), 5_780);
        assert_eq!(next_poll_backoff_ms(20_000, 0.0), 30_000);
        assert_eq!(next_poll_backoff_ms(30_000, 0.0), 30_000);
    }

    #[test]
    fn the_jitter_is_added_after_the_cap() {
        assert_eq!(next_poll_backoff_ms(30_000, 0.999_999), 33_000);
        assert_eq!(next_poll_backoff_ms(2_000, 0.5), 3_570);
    }

    #[test]
    fn a_half_rounds_up() {
        assert_eq!(next_poll_backoff_ms(5, 0.0), 9);
    }

    #[test]
    fn a_drop_after_a_failed_start_is_capped_at_five_seconds() {
        let mut backoff = ReconnectBackoff::new();
        let delays: Vec<u64> = (0..6).map(|_| backoff.dropped(0).delay_ms).collect();
        assert_eq!(delays, [1_000, 2_000, 4_000, 5_000, 5_000, 5_000]);
    }

    #[test]
    fn a_drop_after_an_open_stream_goes_on_to_thirty_seconds() {
        let mut backoff = ReconnectBackoff::new();
        let mut delays = Vec::new();
        for _ in 0..7 {
            backoff.opened(1);
            delays.push(backoff.dropped(2).delay_ms);
        }
        assert_eq!(delays, [1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000]);
    }

    #[test]
    fn a_stream_that_lived_ten_seconds_starts_the_delay_over() {
        let mut backoff = ReconnectBackoff::new();
        backoff.opened(1);
        backoff.dropped(2);
        backoff.opened(100);
        assert_eq!(backoff.dropped(10_100).delay_ms, 1_000);
        assert_eq!(backoff.delay_ms(), 2_000);
    }

    #[test]
    fn a_clock_set_back_never_counts_as_a_long_stream() {
        let mut backoff = ReconnectBackoff::new();
        backoff.opened(100_000);
        backoff.dropped(101_000);
        backoff.opened(500_000);
        assert_eq!(backoff.dropped(1_000).delay_ms, 2_000);
    }

    #[test]
    fn the_pill_says_disconnected_from_five_seconds() {
        let mut backoff = ReconnectBackoff::new();
        let states: Vec<SseStatus> = (0..4).map(|_| backoff.dropped(0).status).collect();
        assert_eq!(
            states,
            [
                SseStatus::Reconnecting,
                SseStatus::Reconnecting,
                SseStatus::Reconnecting,
                SseStatus::Disconnected
            ]
        );
    }

    #[test]
    fn the_health_check_does_nothing_in_a_hidden_page() {
        assert!(!health_check_restarts_polling(true, false));
        assert!(!health_check_reconnects(true, false, false));
        assert!(health_check_restarts_polling(false, false));
        assert!(!health_check_restarts_polling(false, true));
        assert!(health_check_reconnects(false, false, false));
        assert!(!health_check_reconnects(false, true, false));
        assert!(!health_check_reconnects(false, false, true));
    }
}
