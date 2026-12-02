//! Suppression of the same log line within a short time.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use crate::clock::Clock;

/// How long a repeated line stays suppressed, in seconds.
pub const DEDUP_WINDOW_SECONDS: f64 = 5.0;

/// How many distinct lines one deduplicator remembers before it evicts the oldest quarter.
pub const DEDUP_MAX_CACHE_SIZE: usize = 1000;

/// A full sweep over the cache runs at most this often, unless a new line asks for one sooner.
const LAZY_CLEANUP_INTERVAL_SECONDS: f64 = 30.0;

#[derive(Debug, Clone, Copy)]
struct Entry {
    last_seen: f64,
    count: u64,
    /// When the line was first stored. Python's dict iterates in this order, and the sort that
    /// picks the oldest quarter is stable, so equal times fall back to it.
    order: u64,
}

/// Tells whether a line was already logged in the last `time_window` seconds.
///
/// Lines are remembered by a 64-bit hash, as Python does with `hash()`. Two different lines with
/// the same hash would count as one.
pub struct LogDeduplicator {
    clock: Arc<dyn Clock>,
    time_window: f64,
    max_cache_size: usize,
    cache: HashMap<u64, Entry>,
    hasher: RandomState,
    next_order: u64,
    last_cleanup: f64,
}

impl LogDeduplicator {
    pub fn new(clock: Arc<dyn Clock>, time_window: f64, max_cache_size: usize) -> Self {
        Self {
            clock,
            time_window,
            max_cache_size,
            cache: HashMap::new(),
            hasher: RandomState::new(),
            next_order: 0,
            last_cleanup: 0.0,
        }
    }

    /// `(true, None)` when the line should be written. `(false, Some(info))` when it repeats a
    /// line from the last `time_window` seconds, where `info` counts the repeats.
    pub fn should_log(&mut self, message: &str) -> (bool, Option<String>) {
        let now = self.clock.monotonic_seconds();
        let key = self.hasher.hash_one(message);

        if now - self.last_cleanup >= LAZY_CLEANUP_INTERVAL_SECONDS {
            self.cleanup(now);
            self.last_cleanup = now;
        }

        if let Some(entry) = self.cache.get_mut(&key) {
            let repeated = now - entry.last_seen <= self.time_window;
            entry.last_seen = now;
            if repeated {
                entry.count += 1;
                return (false, Some(format!("重复 {} 次", entry.count)));
            }
            entry.count = 1;
            return (true, None);
        }

        self.cache.insert(
            key,
            Entry {
                last_seen: now,
                count: 1,
                order: self.next_order,
            },
        );
        self.next_order += 1;
        if now - self.last_cleanup >= self.time_window || self.cache.len() > self.max_cache_size {
            self.cleanup(now);
            self.last_cleanup = now;
        }
        (true, None)
    }

    /// How many distinct lines are remembered.
    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    /// Whether the line is still remembered.
    pub fn contains(&self, message: &str) -> bool {
        self.cache.contains_key(&self.hasher.hash_one(message))
    }

    /// Drops the lines older than the window. If the cache is still over its limit, drops the
    /// oldest quarter.
    fn cleanup(&mut self, now: f64) {
        let window = self.time_window;
        self.cache
            .retain(|_, entry| now - entry.last_seen <= window);

        if self.cache.len() > self.max_cache_size {
            let mut by_age: Vec<(u64, Entry)> = self
                .cache
                .iter()
                .map(|(key, entry)| (*key, *entry))
                .collect();
            by_age.sort_by(|a, b| {
                a.1.last_seen
                    .total_cmp(&b.1.last_seen)
                    .then(a.1.order.cmp(&b.1.order))
            });
            let evict = by_age.len() / 4;
            for (key, _) in by_age.into_iter().take(evict) {
                self.cache.remove(&key);
            }
        }
    }
}
