//! Run many scenarios at once and sum up the result.
//!
//! Every scenario owns its server, its ports and its state directory, so scenarios can run in
//! parallel without sharing anything.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;

use crate::compare::Mismatch;
use crate::scenario::Scenario;
use crate::{Layout, Source, record_from, verify};

#[derive(Debug)]
pub enum Outcome {
    Pass,
    /// The server answered, and the answers differ from the golden file.
    Differs(Vec<Mismatch>),
    /// The run itself broke: no golden file, server did not start, request failed.
    Broke(String),
}

#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub outcome: Outcome,
    /// Listed in `contract/pending.txt`: the Rust server may still fail it.
    pub pending: bool,
}

#[derive(Debug, Default)]
pub struct Report {
    pub entries: Vec<Entry>,
    /// Names in `pending.txt` that match no scenario.
    pub unknown_pending: Vec<String>,
}

impl Report {
    /// True when every non-pending scenario passes and no pending scenario passes.
    ///
    /// A pending scenario that passes must leave the list, so the list only ever shrinks.
    pub fn ok(&self) -> bool {
        self.unknown_pending.is_empty()
            && self.entries.iter().all(|e| match (&e.outcome, e.pending) {
                (Outcome::Pass, false) => true,
                (Outcome::Pass, true) => false,
                (_, pending) => pending,
            })
    }

    pub fn passed(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| matches!(e.outcome, Outcome::Pass))
            .count()
    }

    pub fn render(&self, verbose: bool) -> String {
        let mut out = String::new();
        for e in &self.entries {
            let tag = match (&e.outcome, e.pending) {
                (Outcome::Pass, false) => "pass   ",
                (Outcome::Pass, true) => "UNLIST ",
                (Outcome::Differs(_), false) => "FAIL   ",
                (Outcome::Differs(_), true) => "pending",
                (Outcome::Broke(_), false) => "BROKE  ",
                (Outcome::Broke(_), true) => "pending",
            };
            out.push_str(&format!("{tag} {}\n", e.name));
            let show = match (&e.outcome, e.pending) {
                (_, true) => verbose,
                (Outcome::Pass, false) => false,
                _ => true,
            };
            if show {
                match &e.outcome {
                    Outcome::Pass if e.pending => {
                        out.push_str("    passes now: remove it from contract/pending.txt or contract/pending.d\n")
                    }
                    Outcome::Pass => {}
                    Outcome::Differs(list) => {
                        for m in list {
                            for line in m.to_string().lines() {
                                out.push_str(&format!("    {line}\n"));
                            }
                        }
                    }
                    Outcome::Broke(why) => {
                        for line in why.lines() {
                            out.push_str(&format!("    {line}\n"));
                        }
                    }
                }
            }
        }
        for name in &self.unknown_pending {
            out.push_str(&format!(
                "UNKNOWN pending entry {name:?} matches no scenario\n"
            ));
        }
        let pending = self.entries.iter().filter(|e| e.pending).count();
        out.push_str(&format!(
            "{} scenarios: {} pass, {} pending, {} fail\n",
            self.entries.len(),
            self.passed(),
            pending,
            self.entries
                .iter()
                .filter(|e| !e.pending && !matches!(e.outcome, Outcome::Pass))
                .count()
        ));
        out
    }
}

/// How many scenarios run at once.
pub fn default_jobs() -> usize {
    std::env::var("AIIA_CONTRACT_JOBS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .clamp(1, 8)
        })
}

pub(crate) fn parallel<T: Sync, R: Send>(
    items: &[T],
    jobs: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1).min(items.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(item) = items.get(i) else { break };
                    let result = work(item);
                    if let Ok(mut slot) = slots[i].lock() {
                        *slot = Some(result);
                    }
                }
            });
        }
    });
    slots
        .into_iter()
        .filter_map(|m| m.into_inner().ok().flatten())
        .collect()
}

/// A run that takes longer than this is a run on a busy machine.
///
/// The rate limits count in fixed windows that start on a multiple of their period, a whole second
/// or a whole minute of the clock. A scenario that sends its requests slowly can fall across a
/// window, and then a request that the golden file saw limited is not limited. That is not a
/// difference of behavior. A scenario that runs into a limit starts with an `align` step, so that
/// only a run of more than a second can cross a window (a test in `scenario.rs` checks that).
const SLOW: std::time::Duration = std::time::Duration::from_secs(10);

/// How often a scenario that failed after a slow run is run again.
const SLOW_RETRIES: usize = 2;

/// Verify one scenario. A failure after a slow run is tried again, up to `retries` times. A run
/// that was fast is judged at once, so a real difference or a race in a quiet run still fails.
fn verify_with_retries(
    layout: &Layout,
    binary: &Path,
    scenario: &Scenario,
    retries: usize,
) -> Outcome {
    let mut left = retries;
    loop {
        let started = std::time::Instant::now();
        let outcome = match verify(layout, binary, scenario) {
            Ok(diffs) if diffs.is_empty() => Outcome::Pass,
            Ok(diffs) => Outcome::Differs(diffs),
            Err(err) => Outcome::Broke(format!("{err:#}")),
        };
        if matches!(outcome, Outcome::Pass) || left == 0 || started.elapsed() <= SLOW {
            return outcome;
        }
        left -= 1;
        eprintln!(
            "contract: {} failed after a slow run ({:.0} s), run again",
            scenario.name,
            started.elapsed().as_secs_f64()
        );
    }
}

/// Verify the Rust binary against every golden file of `scenarios`.
pub fn verify_all(
    layout: &Layout,
    binary: &Path,
    scenarios: &[Scenario],
    jobs: usize,
    check_pending_names: bool,
) -> Result<Report> {
    let pending = layout.pending()?;
    let outcomes = parallel(scenarios, jobs, |s| {
        let retries = if pending.contains(&s.name) {
            0
        } else {
            SLOW_RETRIES
        };
        verify_with_retries(layout, binary, s, retries)
    });
    let entries: Vec<Entry> = scenarios
        .iter()
        .zip(outcomes)
        .map(|(s, outcome)| Entry {
            name: s.name.clone(),
            pending: pending.contains(&s.name),
            outcome,
        })
        .collect();
    let known: BTreeSet<&str> = scenarios.iter().map(|s| s.name.as_str()).collect();
    let unknown_pending = if check_pending_names {
        pending
            .iter()
            .filter(|n| !known.contains(n.as_str()))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    Ok(Report {
        entries,
        unknown_pending,
    })
}

/// Record every scenario from `source` and write the golden files.
pub fn record_all(
    layout: &Layout,
    scenarios: &[Scenario],
    jobs: usize,
    source: &Source,
) -> Vec<(String, Result<()>)> {
    let results = parallel(scenarios, jobs, |s| {
        record_from(layout, source, s).and_then(|t| layout.write_golden(&t).map(|_| ()))
    });
    scenarios
        .iter()
        .map(|s| s.name.clone())
        .zip(results)
        .collect()
}
