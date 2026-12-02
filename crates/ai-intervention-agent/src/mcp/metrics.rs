//! Counts and latencies of the tool calls of this process.
//!
//! Each `(tool, status)` pair has a count and a histogram of the time a call took. A call that
//! returns counts as a success, even when its text tells the agent that the call failed. A call
//! that ends in an error counts as a failure.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// The upper bounds of the latency buckets, in seconds. The `+Inf` bucket is the call count.
pub const LATENCY_BUCKETS: [f64; 8] = [0.1, 0.5, 1.0, 5.0, 30.0, 120.0, 300.0, 600.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Success,
    Failure,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
        }
    }
}

/// `{"success": n, "failure": n, "total": n}` of one tool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolStats {
    pub success: u64,
    pub failure: u64,
    pub total: u64,
}

/// The histogram of one `(tool, status)` pair. `buckets[i]` counts the calls that took at most
/// `LATENCY_BUCKETS[i]` seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Latency {
    pub tool: String,
    pub status: Status,
    pub count: u64,
    pub sum_seconds: f64,
    pub buckets: [u64; LATENCY_BUCKETS.len()],
}

#[derive(Default)]
struct Registry {
    counts: Vec<(String, Status, u64)>,
    latencies: Vec<Latency>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    counts: Vec::new(),
    latencies: Vec::new(),
});

fn registry() -> std::sync::MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Count one finished call and file its duration.
pub fn record_call(tool: &str, status: Status, duration: Duration) {
    let seconds = duration.as_secs_f64();
    let mut registry = registry();
    match registry
        .counts
        .iter_mut()
        .find(|(name, kind, _)| name == tool && *kind == status)
    {
        Some(entry) => entry.2 += 1,
        None => registry.counts.push((tool.to_owned(), status, 1)),
    }
    let index = match registry
        .latencies
        .iter()
        .position(|row| row.tool == tool && row.status == status)
    {
        Some(index) => index,
        None => {
            registry.latencies.push(Latency {
                tool: tool.to_owned(),
                status,
                count: 0,
                sum_seconds: 0.0,
                buckets: [0; LATENCY_BUCKETS.len()],
            });
            registry.latencies.len() - 1
        }
    };
    let row = &mut registry.latencies[index];
    row.count += 1;
    row.sum_seconds += seconds;
    for (bucket, upper) in row.buckets.iter_mut().zip(LATENCY_BUCKETS) {
        if seconds <= upper {
            *bucket += 1;
        }
    }
}

/// The counts per tool, in the order in which the tools were first seen.
pub fn tool_call_stats() -> Vec<(String, ToolStats)> {
    let registry = registry();
    let mut result: Vec<(String, ToolStats)> = Vec::new();
    for (tool, status, value) in &registry.counts {
        let position = match result.iter().position(|(name, _)| name == tool) {
            Some(position) => position,
            None => {
                result.push((tool.clone(), ToolStats::default()));
                result.len() - 1
            }
        };
        let stats = &mut result[position].1;
        match status {
            Status::Success => stats.success = *value,
            Status::Failure => stats.failure = *value,
        }
        stats.total += value;
    }
    result
}

/// A copy of the histograms.
pub fn latency_snapshot() -> Vec<Latency> {
    registry().latencies.clone()
}

/// Forget every count and every histogram.
pub fn reset() {
    let mut registry = registry();
    registry.counts.clear();
    registry.latencies.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_buckets_follow_the_calls() {
        reset();
        record_call("t", Status::Success, Duration::from_millis(50));
        record_call("t", Status::Success, Duration::from_secs(2));
        record_call("t", Status::Failure, Duration::from_secs(700));
        let stats = tool_call_stats();
        assert_eq!(stats.len(), 1);
        assert_eq!(
            stats[0].1,
            ToolStats {
                success: 2,
                failure: 1,
                total: 3
            }
        );
        let snapshot = latency_snapshot();
        let success = snapshot
            .iter()
            .find(|row| row.status == Status::Success)
            .expect("success row");
        assert_eq!(success.count, 2);
        assert_eq!(success.buckets, [1, 1, 1, 2, 2, 2, 2, 2]);
        let failure = snapshot
            .iter()
            .find(|row| row.status == Status::Failure)
            .expect("failure row");
        assert_eq!(failure.buckets, [0; 8]);
        assert!((failure.sum_seconds - 700.0).abs() < 1e-9);
        reset();
        assert!(tool_call_stats().is_empty());
    }
}
