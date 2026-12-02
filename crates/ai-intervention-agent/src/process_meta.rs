//! Process facts that the MCP server and the Web UI process both report.
//!
//! Port of `process_meta.py`. Three things live here:
//!
//! * [`process_started_at_unix`]: the wall-clock time this process started. `main` calls
//!   [`mark_process_start`] before anything else, so the figure includes start-up work.
//! * [`resolve_build_info`]: git commit, branch and dirty flag of the running checkout. It is read
//!   once and kept for the life of the process.
//! * [`is_this_project`]: whether a package name from some manifest is this project's.
//!
//! A binary has no `src/<package>` directory to look at, as the Python package had. The nearest
//! thing is the directory the crate was built from, `CARGO_MANIFEST_DIR`. It counts as a checkout
//! only in the same cases as in Python: the layout `<root>/crates/<crate>`, a `.git` in
//! `<root>` (a directory, or a file in a linked worktree), a workspace manifest in `<root>`, and a
//! crate manifest that names this project. A binary that was built elsewhere and copied to another
//! machine finds no such directory, so it answers `unknown` and never starts `git`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

const PROJECT_NAME: &str = "ai-intervention-agent";

/// How long one `git` call may take, as in Python.
const GIT_TIMEOUT: Duration = Duration::from_secs(2);

static STARTED_AT: OnceLock<f64> = OnceLock::new();
static BUILD_INFO: OnceLock<BuildInfo> = OnceLock::new();

/// Wall-clock seconds since the Unix epoch, as `time.time()` gives them.
fn now_unix() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Fix the start time of the process to now, unless it is fixed already. Call it first in `main`.
pub fn mark_process_start() {
    STARTED_AT.get_or_init(now_unix);
}

/// Wall-clock time (seconds since the epoch) of [`mark_process_start`], or of the first call of
/// this function when nobody marked the start.
pub fn process_started_at_unix() -> f64 {
    *STARTED_AT.get_or_init(now_unix)
}

/// `git_commit`, `git_branch` and `git_dirty` of the running checkout.
///
/// A field that cannot be found is `"unknown"`. The field order is the order of the Python dict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildInfo {
    pub git_commit: String,
    pub git_branch: String,
    pub git_dirty: String,
}

impl BuildInfo {
    fn unknown() -> Self {
        Self {
            git_commit: "unknown".into(),
            git_branch: "unknown".into(),
            git_dirty: "unknown".into(),
        }
    }
}

/// Whether `name` is this project's name, compared the way pip does: case and runs of `-`, `_`
/// and `.` do not matter.
///
/// Python also answers `False` for a value that is not a string. A caller that holds a JSON value
/// writes `value.as_str().is_some_and(is_this_project)`.
pub fn is_this_project(name: &str) -> bool {
    let mut normalized = String::with_capacity(name.len());
    let mut in_separator = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !in_separator {
                normalized.push('-');
            }
            in_separator = true;
        } else {
            in_separator = false;
            normalized.push(c);
        }
    }
    normalized.to_lowercase() == PROJECT_NAME
}

/// The git work tree root of this repository, when `source_dir` is `<root>/crates/<crate>` of this
/// project's own checkout. `None` for every other place.
fn checkout_root(source_dir: &Path) -> Option<PathBuf> {
    let crates_dir = source_dir.parent()?;
    if crates_dir.file_name()? != "crates" {
        return None;
    }
    let root = crates_dir.parent()?;
    if !root.join(".git").exists() {
        return None;
    }
    let workspace: toml_edit::DocumentMut = std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()?
        .parse()
        .ok()?;
    workspace.get("workspace")?.as_table_like()?;
    let manifest: toml_edit::DocumentMut = std::fs::read_to_string(source_dir.join("Cargo.toml"))
        .ok()?
        .parse()
        .ok()?;
    let name = manifest.get("package")?.get("name")?.as_str()?;
    is_this_project(name).then(|| root.to_path_buf())
}

/// Run `git` in `dir` and return its trimmed standard output. `None` when git cannot run, fails or
/// does not finish within [`GIT_TIMEOUT`].
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    // The output of these commands is small, but a full pipe would stop the child, so read it on
    // a thread while the timeout is watched here.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut bytes);
        bytes
    });
    let deadline = Instant::now() + GIT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let bytes = reader.join().ok()?;
    status
        .success()
        .then(|| crate::pycompat::strip(&String::from_utf8_lossy(&bytes)).to_owned())
}

/// The build info of the checkout that `source_dir` belongs to, found now and not cached.
pub fn build_info_at(source_dir: &Path) -> BuildInfo {
    let Some(root) = checkout_root(source_dir) else {
        return BuildInfo::unknown();
    };
    let unknown = || "unknown".to_owned();
    BuildInfo {
        git_commit: git(&root, &["rev-parse", "--short", "HEAD"]).unwrap_or_else(unknown),
        git_branch: git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_else(unknown),
        git_dirty: git(&root, &["status", "--porcelain"])
            .map(|out| if out.is_empty() { "no" } else { "yes" }.to_owned())
            .unwrap_or_else(unknown),
    }
}

/// The root of the checkout this program was built from, when there is one.
///
/// The Python code asks for the directory that holds the package. A binary that was installed
/// has no such place, so the answer is `None` there.
pub fn project_root() -> Option<PathBuf> {
    checkout_root(Path::new(env!("CARGO_MANIFEST_DIR")))
}

/// The build info of the running checkout. It is found on the first call and fixed after that.
pub fn resolve_build_info() -> BuildInfo {
    BUILD_INFO
        .get_or_init(|| build_info_at(Path::new(env!("CARGO_MANIFEST_DIR"))))
        .clone()
}
