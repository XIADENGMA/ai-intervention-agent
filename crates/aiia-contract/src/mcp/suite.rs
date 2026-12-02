//! Run many MCP scenarios at once and sum up the result.
//!
//! Every scenario owns its processes, ports and state directory, so scenarios run in parallel
//! without sharing anything. The report is the one of the HTTP scenarios.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;

use super::McpScenario;
use crate::Layout;
use crate::suite::{Entry, Outcome, Report, parallel};

/// Verify the Rust binary against every golden file of `scenarios`.
pub fn verify_all(
    layout: &Layout,
    binary: &Path,
    scenarios: &[McpScenario],
    jobs: usize,
    check_pending_names: bool,
) -> Result<Report> {
    let pending = layout.mcp_pending()?;
    let outcomes = parallel(scenarios, jobs, |s| {
        match super::verify(layout, binary, s) {
            Ok(diffs) if diffs.is_empty() => Outcome::Pass,
            Ok(diffs) => Outcome::Differs(diffs),
            Err(err) => Outcome::Broke(format!("{err:#}")),
        }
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

/// Record every scenario from the Python server and write the golden files.
pub fn record_all(
    layout: &Layout,
    scenarios: &[McpScenario],
    jobs: usize,
) -> Vec<(String, Result<()>)> {
    let results = parallel(scenarios, jobs, |s| {
        super::record(layout, s).and_then(|t| layout.write_mcp_golden(&t).map(|_| ()))
    });
    scenarios
        .iter()
        .map(|s| s.name.clone())
        .zip(results)
        .collect()
}
