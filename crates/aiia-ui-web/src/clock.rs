//! Wall clock and monotonic clock behind a trait.
//!
//! `std::time` does not work on `wasm32-unknown-unknown`. Pure logic takes the time as an
//! argument. The code that reads the time takes a `&dyn Clock`, so a test can set it.

use std::cell::Cell;

pub trait Clock {
    /// Milliseconds since the Unix epoch, as `Date.now()`.
    fn now_ms(&self) -> f64;
    /// Milliseconds since the page started, as `performance.now()`. It never goes back.
    fn performance_now(&self) -> f64;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> f64 {
        js_sys::Date::now()
    }

    fn performance_now(&self) -> f64 {
        crate::dom::window()
            .ok()
            .and_then(|window| window.performance())
            .map_or(0.0, |performance| performance.now())
    }
}

/// A clock that a test moves by hand. The wall clock may jump in either direction, as the real
/// one does when the user changes the time. The monotonic clock only moves forward.
#[derive(Debug, Default)]
pub struct ManualClock {
    wall: Cell<f64>,
    monotonic: Cell<f64>,
}

impl ManualClock {
    pub fn new(wall_ms: f64) -> Self {
        Self {
            wall: Cell::new(wall_ms),
            monotonic: Cell::new(0.0),
        }
    }

    /// Move both clocks forward.
    pub fn advance(&self, ms: f64) {
        self.wall.set(self.wall.get() + ms);
        self.monotonic.set(self.monotonic.get() + ms.max(0.0));
    }

    /// Move the wall clock alone, as a change of the system time does.
    pub fn jump_wall(&self, to_ms: f64) {
        self.wall.set(to_ms);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> f64 {
        self.wall.get()
    }

    fn performance_now(&self) -> f64 {
        self.monotonic.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_clocks_advance_together() {
        let clock = ManualClock::new(1_000.0);
        clock.advance(250.0);
        assert_eq!(clock.now_ms(), 1_250.0);
        assert_eq!(clock.performance_now(), 250.0);
    }

    #[test]
    fn a_wall_clock_jump_leaves_the_monotonic_clock_alone() {
        let clock = ManualClock::new(1_000.0);
        clock.advance(10.0);
        clock.jump_wall(500.0);
        assert_eq!(clock.now_ms(), 500.0);
        assert_eq!(clock.performance_now(), 10.0);
    }

    #[test]
    fn the_monotonic_clock_never_goes_back() {
        let clock = ManualClock::new(0.0);
        clock.advance(100.0);
        clock.advance(-40.0);
        assert_eq!(clock.performance_now(), 100.0);
        assert_eq!(clock.now_ms(), 60.0);
    }
}
