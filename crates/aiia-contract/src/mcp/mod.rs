//! Contract scenarios for the MCP server process.
//!
//! The MCP server talks JSON-RPC over stdio and, behind that, to a Web UI over HTTP. A scenario
//! scripts both sides: messages on stdin, and HTTP requests to the Web UI in between. The Web UI
//! is always the Python oracle, so both servers face the same one. `record` runs a scenario
//! against the Python server, twice, and stores the transcript when both runs agree. `verify`
//! runs it against the Rust binary and diffs the normalized transcripts.
//!
//! Layout, relative to the repository root:
//!
//! ```text
//! contract/mcp/<name>.json          what to send
//! contract/mcp/golden/<name>.json   what the Python server answered
//! contract/mcp/pending.txt          scenarios the Rust server may still fail
//! ```

pub mod normalize;
pub mod run;
pub mod scenario;
pub mod suite;
pub mod transcript;

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

pub use scenario::McpScenario;
pub use transcript::McpTranscript;

use crate::Layout;
use crate::compare::Mismatch;
use crate::server::Target;

impl Layout {
    pub fn mcp_dir(&self) -> PathBuf {
        self.root.join("contract/mcp")
    }

    pub fn mcp_golden_dir(&self) -> PathBuf {
        self.mcp_dir().join("golden")
    }

    pub fn mcp_golden_path(&self, name: &str) -> PathBuf {
        self.mcp_golden_dir().join(format!("{name}.json"))
    }

    pub fn mcp_pending_file(&self) -> PathBuf {
        self.mcp_dir().join("pending.txt")
    }

    /// The scenarios of the MCP server. Slow ones are left out unless `slow` is set.
    pub fn load_mcp_scenarios(&self, filter: &[String], slow: bool) -> Result<Vec<McpScenario>> {
        let all = scenario::load_all(&self.mcp_dir())?;
        let picked: Vec<McpScenario> = all
            .into_iter()
            .filter(|s| filter.is_empty() || filter.iter().any(|f| s.name.contains(f.as_str())))
            .collect();
        if picked.is_empty() {
            bail!("no MCP scenario matches {filter:?}");
        }
        Ok(picked.into_iter().filter(|s| slow || !s.slow).collect())
    }

    pub fn load_mcp_golden(&self, name: &str) -> Result<McpTranscript> {
        let path = self.mcp_golden_path(name);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("read golden {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parse golden {}", path.display()))
    }

    pub fn write_mcp_golden(&self, transcript: &McpTranscript) -> Result<PathBuf> {
        std::fs::create_dir_all(self.mcp_golden_dir())?;
        let path = self.mcp_golden_path(&transcript.scenario);
        let mut text = serde_json::to_string_pretty(transcript)?;
        text.push('\n');
        std::fs::write(&path, text)?;
        Ok(path)
    }

    /// Scenario names the Rust server may still fail.
    pub fn mcp_pending(&self) -> Result<BTreeSet<String>> {
        let path = self.mcp_pending_file();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        Ok(text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_owned)
            .collect())
    }
}

/// Record a scenario from the Python server. Two fresh runs must agree, else it is flaky.
///
/// The returned transcript is normalized: it holds no port, path, pid, timestamp or task id.
pub fn record(layout: &Layout, scenario: &McpScenario) -> Result<McpTranscript> {
    let target = layout.oracle()?;
    let first = run::run_once(layout, &target, scenario)?;
    if let Some(why) = &first.aborted {
        bail!("scenario {} stopped on the oracle: {why}", scenario.name);
    }
    let second = run::run_once(layout, &target, scenario)?;
    if let Some(why) = &second.aborted {
        bail!("scenario {} stopped on the oracle: {why}", scenario.name);
    }
    let first = normalize::normalize(&first, scenario);
    let second = normalize::normalize(&second, scenario);
    let diffs = normalize::compare_normalized(&first, &second);
    if !diffs.is_empty() {
        let report: Vec<String> = diffs.iter().map(ToString::to_string).collect();
        bail!(
            "scenario {} is not stable: two oracle runs differ.\n{}",
            scenario.name,
            report.join("\n")
        );
    }
    Ok(first)
}

/// Run a scenario against the Rust binary and compare with its golden file.
pub fn verify(
    layout: &Layout,
    binary: &std::path::Path,
    scenario: &McpScenario,
) -> Result<Vec<Mismatch>> {
    let golden = layout.load_mcp_golden(&scenario.name)?;
    let target = Target::Candidate {
        binary: binary.to_path_buf(),
    };
    let actual = run::run_once(layout, &target, scenario)?;
    Ok(normalize::compare(&golden, &actual, scenario))
}
