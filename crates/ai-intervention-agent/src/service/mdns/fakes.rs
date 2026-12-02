//! Test doubles for the seams of this module.
//!
//! The tests of this module use them, and so can the tests of the code that starts the service.
//! Each one records what it was asked, or answers from a script that the test changes while it
//! runs.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::network::{Card, NetworkProbe, ProbeError};

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A network that a test sets up and changes. It counts how often it is read.
#[derive(Debug, Default)]
pub struct ScriptedNetwork {
    cards: Mutex<Vec<Card>>,
    route: Mutex<Option<String>>,
    /// The card list cannot be read from this read on (counting from 1), like a system whose
    /// list stops working.
    fail_from: Mutex<Option<usize>>,
    reads: AtomicUsize,
    calls: Mutex<Vec<&'static str>>,
}

impl ScriptedNetwork {
    pub fn new(cards: Vec<Card>, route: Option<String>) -> Self {
        Self {
            cards: Mutex::new(cards),
            route: Mutex::new(route),
            ..Self::default()
        }
    }

    pub fn set_cards(&self, cards: Vec<Card>) {
        *locked(&self.cards) = cards;
    }

    pub fn set_route(&self, route: Option<String>) {
        *locked(&self.route) = route;
    }

    pub fn fail_cards_from(&self, read: Option<usize>) {
        *locked(&self.fail_from) = read;
    }

    /// The reads so far, `"cards"` for a card list and `"route"` for a route lookup.
    pub fn calls(&self) -> Vec<&'static str> {
        locked(&self.calls).clone()
    }

    /// Forget the reads, so that `fail_cards_from` counts from the next one.
    pub fn reset_calls(&self) {
        locked(&self.calls).clear();
        self.reads.store(0, Ordering::SeqCst);
    }
}

impl NetworkProbe for ScriptedNetwork {
    fn cards(&self) -> Result<Vec<Card>, ProbeError> {
        locked(&self.calls).push("cards");
        let read = self.reads.fetch_add(1, Ordering::SeqCst) + 1;
        if locked(&self.fail_from).is_some_and(|from| read >= from) {
            return Err(ProbeError("the interface list cannot be read".to_owned()));
        }
        Ok(locked(&self.cards).clone())
    }

    fn route_source(&self) -> Option<String> {
        locked(&self.calls).push("route");
        locked(&self.route).clone()
    }
}
