//! The retraction ledger for Bark pushes: which task pushed to which server, and what to delete
//! when the task ends. Port of `bark_retract.py`.
//!
//! The Bark app deletes a delivered notification when the server gets a silent push with the
//! same `id` and `delete=1`. A push that asks the user to answer is stale once the task has an
//! answer, times out or is cancelled. The ledger keeps the state and sends nothing. Three orders
//! of events must not go wrong:
//!
//! - The task ends while a push is still in flight. A delete sent now could reach the server
//!   first, the push would arrive after it, and the notification would stay. The ledger records
//!   "retract" and the sender deletes after its push returns, in the same task.
//! - The task ended before a push began (a retry timer, an event still queued). It is not
//!   sent. Nobody waits for the task, so the notification would be stale from the start.
//! - Sends of one task overlap. A count, not a flag, lets the last one to return trigger the
//!   delete.
//!
//! A send also records its own target. Config can change mid-task, so a retract deletes at each
//! target that may have got a push, not only at the newest one.
//!
//! Memory is bounded. Nothing is written to disk, so device keys stay in memory.

use std::fmt;
use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use sha2::{Digest, Sha256};

use crate::clock::Clock;

/// The start of every push `id`: easy to tell from an `id` that the user sends through Bark.
pub const PUSH_ID_PREFIX: &str = "aiia-";
/// The hex digits of the digest in the push `id`. With the prefix that is 37 bytes, well under
/// the 64 bytes that APNs allows for a collapse id.
pub const PUSH_ID_DIGITS: usize = 32;
/// How many tasks the ledger remembers at once. The oldest go first. Their pushes stay on the
/// phone and that is all.
pub const SENT_MAX: usize = 256;
/// How many ended task ids are remembered.
pub const ENDED_MAX: usize = 512;
/// How long an ended task id is remembered, in seconds. It only has to outlast a retry timer.
pub const ENDED_TTL_S: f64 = 600.0;

/// The `id` of the push for a task. The task id may come from outside, with any length and
/// characters. The digest is fixed, so the sender and the retractor get the same `id` without
/// talking to each other.
pub fn push_id(task_id: &str) -> String {
    let digest = Sha256::digest(task_id.as_bytes());
    let mut id = String::from(PUSH_ID_PREFIX);
    for byte in digest.iter().take(PUSH_ID_DIGITS / 2) {
        id.push_str(&format!("{byte:02x}"));
    }
    id
}

/// Where a push went: the push address of a Bark server and the device key.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Target {
    pub url: String,
    pub device_key: String,
}

impl Target {
    pub fn new(url: impl Into<String>, device_key: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            device_key: device_key.into(),
        }
    }
}

impl fmt::Debug for Target {
    /// The device key is a secret, so it stays out of logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Target").field("url", &self.url).finish()
    }
}

/// The limits of the ledger. The defaults are the constants above.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub sent_max: usize,
    pub ended_max: usize,
    pub ended_ttl_s: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            sent_max: SENT_MAX,
            ended_max: ENDED_MAX,
            ended_ttl_s: ENDED_TTL_S,
        }
    }
}

/// The pushes of one task: where they went, which may have arrived, how many are in flight.
#[derive(Debug, Default)]
struct Sent {
    /// In the order that the targets were first used.
    reached: Vec<(Target, bool)>,
    sending: u64,
    retract_requested: bool,
}

impl Sent {
    fn targets_to_delete(&self) -> Vec<Target> {
        self.reached
            .iter()
            .filter(|(_, reached)| *reached)
            .map(|(target, _)| target.clone())
            .collect()
    }
}

#[derive(Debug, Default)]
struct State {
    sent: IndexMap<String, Sent>,
    ended: IndexMap<String, f64>,
}

/// The ledger. All methods take `&self` and only change memory. They do no I/O.
pub struct RetractionLedger {
    clock: Arc<dyn Clock>,
    limits: Limits,
    state: Mutex<State>,
}

impl RetractionLedger {
    /// A ledger with the default limits. Ended tasks age on the monotonic reading of `clock`.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self::with_limits(clock, Limits::default())
    }

    /// A ledger with other limits. The ledger always keeps at least one task, as a ledger that
    /// keeps none could not hold the one that is being sent.
    pub fn with_limits(clock: Arc<dyn Clock>, limits: Limits) -> Self {
        Self {
            clock,
            limits: Limits {
                sent_max: limits.sent_max.max(1),
                ..limits
            },
            state: Mutex::new(State::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Forget the oldest ended tasks while there are too many or the oldest is too old.
    fn forget_stale(&self, state: &mut State, now: f64) {
        while let Some((_, ended_at)) = state.ended.first() {
            if state.ended.len() <= self.limits.ended_max
                && now - ended_at < self.limits.ended_ttl_s
            {
                return;
            }
            state.ended.shift_remove_index(0);
        }
    }

    /// Call before a send starts. `false` means the task has ended and nothing should be sent.
    pub fn begin(&self, task_id: &str, target: &Target) -> bool {
        let mut state = self.lock();
        self.forget_stale(&mut state, self.clock.monotonic_seconds());
        if state.ended.contains_key(task_id) {
            return false;
        }
        // A task that is used again moves to the newest end, so the oldest one goes first.
        let mut entry = match state.sent.shift_remove(task_id) {
            Some(entry) => entry,
            None => {
                while state.sent.len() >= self.limits.sent_max {
                    state.sent.shift_remove_index(0);
                }
                Sent::default()
            }
        };
        entry.sending += 1;
        if !entry.reached.iter().any(|(known, _)| known == target) {
            entry.reached.push((target.clone(), false));
        }
        state.sent.insert(task_id.to_owned(), entry);
        true
    }

    /// Call after a send returned. `reached` is true when the push may be on the phone: it
    /// succeeded, or the outcome is unknown.
    ///
    /// The result is the targets to delete now. It is not empty when the task ended while this
    /// send was in flight and this was the last one in flight.
    pub fn finish(&self, task_id: &str, target: &Target, reached: bool) -> Vec<Target> {
        let mut state = self.lock();
        let Some(entry) = state.sent.get_mut(task_id) else {
            return Vec::new();
        };
        entry.sending = entry.sending.saturating_sub(1);
        if reached {
            match entry.reached.iter_mut().find(|(known, _)| known == target) {
                Some((_, flag)) => *flag = true,
                None => entry.reached.push((target.clone(), true)),
            }
        }
        if entry.sending > 0 || !entry.retract_requested {
            return Vec::new();
        }
        state
            .sent
            .shift_remove(task_id)
            .map_or_else(Vec::new, |entry| entry.targets_to_delete())
    }

    /// Call when the task ends: answered, timed out, cancelled or exiting.
    ///
    /// The result is the targets to delete now. It is empty while a send is in flight. The last
    /// `finish` hands the targets over. A task that never pushed is recorded as ended too, so
    /// that a send queued behind it is stopped by `begin`. Calling it again is safe and
    /// hands the targets over once.
    pub fn retract(&self, task_id: &str) -> Vec<Target> {
        let mut state = self.lock();
        let now = self.clock.monotonic_seconds();
        state.ended.shift_remove(task_id);
        state.ended.insert(task_id.to_owned(), now);
        self.forget_stale(&mut state, now);
        let Some(entry) = state.sent.get_mut(task_id) else {
            return Vec::new();
        };
        if entry.sending > 0 {
            entry.retract_requested = true;
            return Vec::new();
        }
        state
            .sent
            .shift_remove(task_id)
            .map_or_else(Vec::new, |entry| entry.targets_to_delete())
    }
}
