//! The clock, as a trait, so that tests can move time.
//!
//! Code that waits, expires or stamps takes a [`Clock`] and never calls `SystemTime::now()` or
//! `Instant::now()` itself. Python reads two clocks: `time.time()` for wall time and
//! `time.monotonic()` for durations. Both are here.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync {
    /// Seconds since the Unix epoch, like `time.time()`.
    fn unix_seconds(&self) -> f64;
    /// Seconds from an arbitrary start that never goes back, like `time.monotonic()`.
    fn monotonic_seconds(&self) -> f64;
}

/// The real clock.
#[derive(Debug)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn unix_seconds(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |elapsed| elapsed.as_secs_f64())
    }

    fn monotonic_seconds(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
}

/// A clock that only moves when a test says so. Both readings advance together.
#[derive(Debug)]
pub struct ManualClock {
    unix: Mutex<f64>,
    monotonic_bits: AtomicU64,
}

impl ManualClock {
    pub fn new(unix_seconds: f64) -> Self {
        Self {
            unix: Mutex::new(unix_seconds),
            monotonic_bits: AtomicU64::new(0f64.to_bits()),
        }
    }

    pub fn advance(&self, seconds: f64) {
        if let Ok(mut unix) = self.unix.lock() {
            *unix += seconds;
        }
        let bits = self.monotonic_bits.load(Ordering::SeqCst);
        self.monotonic_bits
            .store((f64::from_bits(bits) + seconds).to_bits(), Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn unix_seconds(&self) -> f64 {
        self.unix.lock().map_or(0.0, |unix| *unix)
    }

    fn monotonic_seconds(&self) -> f64 {
        f64::from_bits(self.monotonic_bits.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_clock_moves_both_readings() {
        let clock = ManualClock::new(1_000.0);
        clock.advance(2.5);
        assert_eq!(clock.unix_seconds(), 1_002.5);
        assert_eq!(clock.monotonic_seconds(), 2.5);
    }

    #[test]
    fn system_clock_is_monotonic() {
        let clock = SystemClock::new();
        let first = clock.monotonic_seconds();
        assert!(clock.monotonic_seconds() >= first);
        assert!(clock.unix_seconds() > 1.7e9);
    }
}
