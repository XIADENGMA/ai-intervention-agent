//! The golden-contract harness.
//!
//! The Python Web UI is the oracle. A scenario is a script of requests. `record` runs it against
//! the oracle, twice, and stores the transcript as a golden file when both runs agree. `verify`
//! runs the same scenario against the Rust server and diffs the normalized transcripts.
//!
//! Layout, relative to the repository root:
//!
//! ```text
//! contract/scenarios/<name>.json   what to send
//! contract/golden/<name>.json      what the oracle answered
//! contract/routes.json             every route of the oracle, for the coverage report
//! contract/pending.txt             scenarios the Rust server may still fail
//! contract/pending.d/<slice>.txt  the same list, one file for each slice
//! contract/vectors/<name>.json[.gz]  inputs and outputs of pure Python functions
//! ```

pub mod compare;
pub mod coverage;
pub mod exec;
pub mod fake_bark;
pub mod generate;
pub mod mcp;
pub mod raw;
pub mod scenario;
pub mod server;
pub mod suite;
pub mod transcript;
pub mod vectors;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub use compare::{Mismatch, compare, compare_normalized, normalize};
pub use scenario::Scenario;
pub use server::{Server, Target};
pub use transcript::Transcript;

/// Where the contract files live.
#[derive(Debug, Clone)]
pub struct Layout {
    pub root: PathBuf,
}

impl Layout {
    /// The workspace root, found from this crate's manifest directory.
    pub fn discover() -> Result<Self> {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = manifest
            .parent()
            .and_then(Path::parent)
            .context("locate the workspace root")?
            .to_path_buf();
        Ok(Self { root })
    }

    pub fn scenarios_dir(&self) -> PathBuf {
        self.root.join("contract/scenarios")
    }

    pub fn golden_dir(&self) -> PathBuf {
        self.root.join("contract/golden")
    }

    pub fn golden_path(&self, name: &str) -> PathBuf {
        self.golden_dir().join(format!("{name}.json"))
    }

    pub fn routes_file(&self) -> PathBuf {
        self.root.join("contract/routes.json")
    }

    pub fn pending_file(&self) -> PathBuf {
        self.root.join("contract/pending.txt")
    }

    pub fn config_template(&self) -> PathBuf {
        self.root.join("config.toml.default")
    }

    pub fn serve_script(&self) -> PathBuf {
        self.root.join("tools/golden/serve.py")
    }

    /// The Python oracle. `AIIA_ORACLE_PYTHON` and `AIIA_ORACLE_SRC` override the defaults.
    pub fn oracle(&self) -> Result<Target> {
        let python = std::env::var_os("AIIA_ORACLE_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.root.join(".venv/bin/python"));
        if !python.exists() {
            bail!(
                "oracle python not found at {}. Set AIIA_ORACLE_PYTHON, or run `uv sync --frozen` in the repository.",
                python.display()
            );
        }
        let src = std::env::var_os("AIIA_ORACLE_SRC")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.root.join("src"));
        if !src.join("ai_intervention_agent").is_dir() {
            bail!(
                "oracle source not found at {}. Set AIIA_ORACLE_SRC to a checkout of the baseline.",
                src.display()
            );
        }
        Ok(Target::Oracle {
            python,
            src,
            serve_script: self.serve_script(),
        })
    }

    pub fn load_scenarios(&self, filter: &[String]) -> Result<Vec<Scenario>> {
        let all = scenario::load_all(&self.scenarios_dir())?;
        if filter.is_empty() {
            return Ok(all);
        }
        let picked: Vec<Scenario> = all
            .into_iter()
            .filter(|s| filter.iter().any(|f| s.name.contains(f.as_str())))
            .collect();
        if picked.is_empty() {
            bail!("no scenario matches {filter:?}");
        }
        Ok(picked)
    }

    pub fn load_golden(&self, name: &str) -> Result<Transcript> {
        let path = self.golden_path(name);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("read golden {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parse golden {}", path.display()))
    }

    pub fn write_golden(&self, transcript: &Transcript) -> Result<PathBuf> {
        std::fs::create_dir_all(self.golden_dir())?;
        let path = self.golden_path(&transcript.scenario);
        let mut text = serde_json::to_string_pretty(transcript)?;
        text.push('\n');
        std::fs::write(&path, text)?;
        Ok(path)
    }

    /// Scenario names the Rust server may still fail: `pending.txt` and the files of
    /// `pending.d` beside it.
    pub fn pending(&self) -> Result<BTreeSet<String>> {
        read_pending(&self.pending_file())
    }
}

/// The scenario names of a pending list. The list is the file `pending.txt` and every `*.txt`
/// file in the folder `pending.d` next to it. A slice writes its own file there, so that
/// branches that run side by side never edit the same lines. A name is a line; blank lines and
/// lines that start with `#` do not count. A missing file or folder is an empty list.
pub(crate) fn read_pending(file: &Path) -> Result<BTreeSet<String>> {
    let mut files = vec![file.to_path_buf()];
    let folder = file.with_file_name("pending.d");
    match std::fs::read_dir(&folder) {
        Ok(entries) => {
            let mut more = Vec::new();
            for entry in entries {
                let path = entry
                    .with_context(|| format!("read {}", folder.display()))?
                    .path();
                if path.extension().is_some_and(|ext| ext == "txt") {
                    more.push(path);
                }
            }
            more.sort();
            files.extend(more);
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("read {}", folder.display())),
    }
    let mut names = BTreeSet::new();
    for path in files {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        names.extend(
            text.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(str::to_owned),
        );
    }
    Ok(names)
}

/// Run a scenario against a fresh server of `target`.
pub fn run_once(layout: &Layout, target: &Target, scenario: &Scenario) -> Result<Transcript> {
    // The fake Bark server comes first: the server reads its address from the configuration.
    let rig = scenario
        .bark
        .clone()
        .map(fake_bark::Rig::start)
        .transpose()
        .context("start the fake Bark server")?;
    let started;
    let scenario = match &rig {
        Some(rig) => {
            started = scenario.with_start_vars(rig.vars());
            &started
        }
        None => scenario,
    };
    let server = Server::start(target, scenario, &layout.config_template())?;
    let label = match target {
        Target::Oracle { src, .. } => format!("python oracle @ {}", source_revision(src)),
        Target::Candidate { .. } => "rust candidate".to_owned(),
    };
    let mut transcript = exec::run_scenario(&server, scenario, &label, rig.as_ref())?;
    if transcript.aborted.is_some() {
        let tail = server.log_tail();
        if !tail.is_empty() {
            let why = transcript.aborted.take().unwrap_or_default();
            transcript.aborted = Some(format!("{why}\nserver log tail:\n{tail}"));
        }
    }
    Ok(transcript)
}

/// The last commit that touched the oracle's source, for the golden file's label.
/// It stays the same while the source stays the same, so re-recording changes no label.
pub(crate) fn source_revision(src: &Path) -> String {
    std::process::Command::new("git")
        .arg("-C")
        .arg(src)
        .args(["log", "-1", "--format=%h", "--", "."])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown revision".to_owned())
}

/// Record a scenario from the oracle. Two fresh runs must agree, else the scenario is flaky.
///
/// The returned transcript is normalized: it holds no port, path, timestamp or nonce.
pub fn record(layout: &Layout, scenario: &Scenario) -> Result<Transcript> {
    let target = layout.oracle()?;
    let first = run_once(layout, &target, scenario)?;
    if let Some(why) = &first.aborted {
        bail!("scenario {} stopped on the oracle: {why}", scenario.name);
    }
    let second = run_once(layout, &target, scenario)?;
    let first = normalize(&first, scenario);
    let second = normalize(&second, scenario);
    let diffs = compare_normalized(&first, &second, scenario);
    if !diffs.is_empty() {
        let report: Vec<String> = diffs.iter().map(ToString::to_string).collect();
        bail!(
            "scenario {} is not stable: two oracle runs differ. Mark the moving parts `fuzzy`.\n{}",
            scenario.name,
            report.join("\n")
        );
    }
    Ok(first)
}

/// Run a scenario against the Rust binary and compare with its golden file.
pub fn verify(layout: &Layout, binary: &Path, scenario: &Scenario) -> Result<Vec<Mismatch>> {
    let golden = layout.load_golden(&scenario.name)?;
    let target = Target::Candidate {
        binary: binary.to_path_buf(),
    };
    let actual = run_once(layout, &target, scenario)?;
    Ok(compare(&golden, &actual, scenario))
}

#[cfg(test)]
mod tests {
    use super::read_pending;

    #[test]
    fn a_pending_list_is_the_file_and_the_folder_beside_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("pending.txt");
        std::fs::write(&file, "# why\nalpha\n\n  beta  \n").expect("write");
        let folder = dir.path().join("pending.d");
        std::fs::create_dir(&folder).expect("folder");
        std::fs::write(folder.join("one.txt"), "# why\ngamma\nalpha\n").expect("write");
        std::fs::write(folder.join("two.txt"), "delta\n").expect("write");
        std::fs::write(folder.join("notes.md"), "epsilon\n").expect("write");

        let names = read_pending(&file).expect("read");
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_eq!(names, ["alpha", "beta", "delta", "gamma"]);
    }

    #[test]
    fn a_missing_file_and_a_missing_folder_are_an_empty_list() {
        let dir = tempfile::tempdir().expect("temp dir");
        let names = read_pending(&dir.path().join("pending.txt")).expect("read");
        assert!(names.is_empty());
    }

    #[test]
    fn the_folder_alone_makes_a_list() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("pending.d");
        std::fs::create_dir(&folder).expect("folder");
        std::fs::write(folder.join("slice.txt"), "only\n").expect("write");
        let names = read_pending(&dir.path().join("pending.txt")).expect("read");
        assert_eq!(names.len(), 1);
        assert!(names.contains("only"));
    }
}
