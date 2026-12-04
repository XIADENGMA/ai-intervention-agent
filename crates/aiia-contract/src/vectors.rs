//! Vector files: inputs and outputs of pure Python functions, recorded by
//! `tools/golden/vectors/<name>.py` and replayed by Rust tests.

use std::fs;
use std::io::Read;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::Layout;

/// Load `contract/vectors/<name>.json`, or `<name>.json.gz` when the recorder compressed it.
pub fn load(name: &str) -> Result<Value> {
    let layout = Layout::discover()?;
    let dir = layout.root.join("contract/vectors");
    let plain = dir.join(format!("{name}.json"));
    let packed = dir.join(format!("{name}.json.gz"));
    let bytes = if packed.exists() {
        let raw = fs::read(&packed).with_context(|| format!("read {}", packed.display()))?;
        let mut text = Vec::new();
        flate2::read::GzDecoder::new(raw.as_slice())
            .read_to_end(&mut text)
            .with_context(|| format!("unzip {}", packed.display()))?;
        text
    } else {
        fs::read(&plain).with_context(|| {
            format!(
                "read {} (record it with tools/golden/vectors/{name}.py)",
                plain.display()
            )
        })?
    };
    serde_json::from_slice(&bytes).with_context(|| format!("parse the vectors of {name}"))
}

/// Give the file that `wanted` names a second name, when a file system that ignores case would
/// have found it under another one. Returns whether it made the name.
///
/// The recorders ran on macOS, whose default file system ignores case, so a vector can ask for
/// `a.PNG` and hold the answer for the file `a.png`. A Linux file system does not, and a test that
/// replays such a vector there makes the name that is asked for, as a hard link. It shares the
/// content and the mode of the file, which is what the other file system finds. Where the name
/// exists already, as on macOS itself, nothing is done. Only the last part of the path is looked up.
#[cfg(unix)]
pub fn alias_by_case(wanted: &std::path::Path) -> std::io::Result<bool> {
    if wanted.symlink_metadata().is_ok() {
        return Ok(false);
    }
    let (Some(dir), Some(name)) = (wanted.parent(), wanted.file_name()) else {
        return Ok(false);
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(false);
    };
    let name = name.to_string_lossy();
    for entry in entries {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(&name)
        {
            fs::hard_link(entry.path(), wanted)?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Collects the cases where Rust and the recorded Python output differ, so that one test run
/// shows many failures and not only the first.
#[derive(Debug, Default)]
pub struct Replay {
    cases: usize,
    failures: Vec<String>,
}

impl Replay {
    pub fn new() -> Self {
        Self::default()
    }

    /// Compare `got` with `want` as JSON text. Text compare keeps the key order, which is part of
    /// a request body.
    pub fn check(&mut self, what: &str, input: &Value, got: &Value, want: &Value) {
        self.cases += 1;
        let (got_text, want_text) = (got.to_string(), want.to_string());
        if got_text != want_text {
            self.failures.push(format!(
                "{what}\n  input: {}\n  rust:  {}\n  python: {}",
                clip(&input.to_string()),
                clip(&got_text),
                clip(&want_text)
            ));
        }
    }

    /// Fail the test with the first mismatches.
    pub fn finish(self, name: &str) {
        assert!(self.cases > 0, "{name}: no vectors were replayed");
        if !self.failures.is_empty() {
            let shown = self
                .failures
                .iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            panic!(
                "{name}: {} of {} cases differ from Python. First ones:\n{shown}",
                self.failures.len(),
                self.cases
            );
        }
        eprintln!("{name}: {} cases match Python", self.cases);
    }
}

fn clip(text: &str) -> String {
    const MAX: usize = 240;
    if text.chars().count() <= MAX {
        return text.to_owned();
    }
    let head: String = text.chars().take(MAX).collect();
    format!("{head}… ({} chars)", text.chars().count())
}
