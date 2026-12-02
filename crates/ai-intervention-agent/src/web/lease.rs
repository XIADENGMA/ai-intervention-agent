//! Leases: how the Web UI knows that an MCP process still uses it. Port of `web_ui_lease.py`.
//!
//! An MCP process takes a lease when it starts to use the Web UI, renews it every few seconds
//! and gives it back when it exits. A process that dies gives back nothing, so a lease also ends
//! by itself when nobody renews it in time. The book stays right after `kill -9`, after a crash
//! and when a host kills the whole process group.
//!
//! A Web UI that the MCP server starts with `--exit-when-unused` leaves when no lease is alive
//! any more. A Web UI that a person starts by hand never leaves by itself. The routes are in
//! `web::routes::lease`. [`watch_until_unused`] is the loop that applies the rule.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use thiserror::Error;

use crate::clock::Clock;
use crate::constants::{
    WEB_UI_EXIT_GRACE_SECONDS, WEB_UI_LEASE_TTL_SECONDS, WEB_UI_STARTUP_GRACE_SECONDS,
};
use crate::service::mdns::Stop;

/// Most leases alive at one time. The Web UI refuses a new holder beyond this.
pub const MAX_LEASES: usize = 256;

/// How often [`watch_until_unused`] applies the rule, in seconds.
pub const CHECK_INTERVAL_SECONDS: f64 = 2.0;

/// A silence between two checks that is longer than this means the process was frozen, not
/// idle. The watcher checks every [`CHECK_INTERVAL_SECONDS`], so a longer silence is a sleep of
/// the computer.
pub const FROZEN_GAP_SECONDS: f64 = 15.0;

/// The shortest and the longest holder name, in characters.
const HOLDER_LENGTHS: std::ops::RangeInclusive<usize> = 8..=64;

/// `HOLDER_PATTERN.fullmatch(text)`: what a holder name looks like. Each MCP process makes up a
/// random one from `A-Z`, `a-z`, `0-9`, `_` and `-`, between 8 and 64 characters long.
pub fn is_holder_name(text: &str) -> bool {
    // A name that holds a character outside the set fails below, so the byte length only
    // decides for names that are all ASCII, where it equals the number of characters.
    HOLDER_LENGTHS.contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The book holds [`MAX_LEASES`] live leases and the holder is new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("{MAX_LEASES} leases are alive")]
pub struct TooManyLeases;

/// What [`LeaseBook::release`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    /// The holder had a live lease.
    pub was_alive: bool,
    /// Leases that are alive after the call.
    pub left: usize,
}

/// How long the book may stay without a lease before [`LeaseBook::should_exit`] says so.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Graces {
    /// After the end of the last lease of a Web UI that had one.
    pub exit: f64,
    /// For a Web UI that never had one.
    pub startup: f64,
}

impl Default for Graces {
    fn default() -> Self {
        Self {
            exit: WEB_UI_EXIT_GRACE_SECONDS,
            startup: WEB_UI_STARTUP_GRACE_SECONDS,
        }
    }
}

struct Inner {
    /// Holder to the monotonic second at which its lease ends.
    alive_until: HashMap<String, f64>,
    /// The moment the book last had no live lease. Before the first lease, the moment the book
    /// was made.
    unused_since: f64,
    ever_leased: bool,
    last_check: f64,
}

impl Inner {
    /// Forget the leases that nobody renewed in time.
    fn drop_ended(&mut self, now: f64) {
        let mut last_end: Option<f64> = None;
        self.alive_until.retain(|_, until| {
            if *until > now {
                return true;
            }
            last_end = Some(last_end.map_or(*until, |seen| seen.max(*until)));
            false
        });
        if let Some(last_end) = last_end
            && self.alive_until.is_empty()
        {
            self.unused_since = self.unused_since.max(last_end);
        }
    }
}

/// The leases that MCP processes hold on this Web UI.
///
/// The clock must be monotonic. The wall clock jumps when a person changes the time, and a jump
/// must not end a lease. A sleep of the computer is a second kind of jump. The monotonic clock
/// stops during a sleep on macOS and Linux, and it runs on in Windows.
/// [`forgive_a_frozen_gap`](Self::forgive_a_frozen_gap) makes the Windows case behave like the
/// others: every process was frozen, so no process missed a renewal.
pub struct LeaseBook {
    ttl: f64,
    clock: Arc<dyn Clock>,
    inner: Mutex<Inner>,
}

impl LeaseBook {
    /// A book with leases of [`WEB_UI_LEASE_TTL_SECONDS`].
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self::with_ttl(clock, WEB_UI_LEASE_TTL_SECONDS)
    }

    pub fn with_ttl(clock: Arc<dyn Clock>, ttl: f64) -> Self {
        let now = clock.monotonic_seconds();
        Self {
            ttl,
            clock,
            inner: Mutex::new(Inner {
                alive_until: HashMap::new(),
                unused_since: now,
                ever_leased: false,
                last_check: now,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // The book is plain data and stays consistent after a panic elsewhere.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Start or extend the lease of `holder`. Returns how many leases are alive.
    ///
    /// A full book still forgets the leases that ended before it refuses a new holder.
    pub fn renew(&self, holder: &str) -> Result<usize, TooManyLeases> {
        let mut book = self.lock();
        let now = self.clock.monotonic_seconds();
        book.drop_ended(now);
        if !book.alive_until.contains_key(holder) && book.alive_until.len() >= MAX_LEASES {
            return Err(TooManyLeases);
        }
        book.alive_until.insert(holder.to_owned(), now + self.ttl);
        book.ever_leased = true;
        Ok(book.alive_until.len())
    }

    /// End the lease of `holder`.
    ///
    /// A holder that has no live lease changes nothing. Only a process that holds a lease can
    /// end it, and so only such a process can make the Web UI exit.
    pub fn release(&self, holder: &str) -> Release {
        let mut book = self.lock();
        let now = self.clock.monotonic_seconds();
        book.drop_ended(now);
        let was_alive = book.alive_until.remove(holder).is_some();
        if was_alive && book.alive_until.is_empty() {
            book.unused_since = now;
        }
        Release {
            was_alive,
            left: book.alive_until.len(),
        }
    }

    /// How many leases are alive now.
    pub fn live_count(&self) -> usize {
        let mut book = self.lock();
        let now = self.clock.monotonic_seconds();
        book.drop_ended(now);
        book.alive_until.len()
    }

    /// Start every lease again when the clock ran on while this process was frozen.
    ///
    /// The watcher calls this at the start of each check. When more than
    /// [`FROZEN_GAP_SECONDS`] passed since the last call, the computer slept. The MCP processes
    /// slept too, so none of them missed a renewal. Returns whether a gap was forgiven.
    ///
    /// A lease that ended and that no other call has dropped yet starts again with the rest.
    pub fn forgive_a_frozen_gap(&self) -> bool {
        let mut book = self.lock();
        let now = self.clock.monotonic_seconds();
        let gap = now - book.last_check;
        book.last_check = now;
        if gap <= FROZEN_GAP_SECONDS {
            return false;
        }
        let restarted = now + self.ttl;
        for until in book.alive_until.values_mut() {
            *until = restarted;
        }
        book.unused_since = book.unused_since.max(now);
        true
    }

    /// Whether no lease has been alive for long enough that the Web UI should exit.
    ///
    /// A Web UI that never had a lease waits `graces.startup` seconds: the MCP process that
    /// started it takes its lease a moment after the port opens. After that, the Web UI waits
    /// `graces.exit` seconds from the end of the last lease. This gives a restarting MCP
    /// process time to arrive before the Web UI leaves.
    pub fn should_exit(&self, graces: Graces) -> bool {
        let mut book = self.lock();
        let now = self.clock.monotonic_seconds();
        book.drop_ended(now);
        if !book.alive_until.is_empty() {
            return false;
        }
        let grace = if book.ever_leased {
            graces.exit
        } else {
            graces.startup
        };
        now - book.unused_since >= grace
    }
}

/// Call `on_unused` when the book says that nobody uses the Web UI. Run this in a task of its
/// own.
///
/// Returns after a call that answered `true`. An answer of `false` means that the call declined
/// to exit because a lease came alive in the meantime. The loop then goes on, so that the Web UI
/// still leaves when that lease ends. Returns without a call when `stop` ends the wait first.
pub async fn watch_until_unused<S, F>(
    book: &LeaseBook,
    stop: &mut S,
    mut on_unused: F,
    interval: f64,
) where
    S: Stop,
    F: FnMut() -> bool,
{
    while !stop.wait(interval).await {
        book.forgive_a_frozen_gap();
        if book.should_exit(Graces::default()) && on_unused() {
            return;
        }
    }
}
