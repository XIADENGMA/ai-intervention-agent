//! The first run when it cannot write the template, and the JSON default file.
//!
//! Locks `test_total_failure_raises`, `test_no_template_fallback` and
//! `test_first_write_fails_then_fallback_succeeds` of `tests/test_config_manager.py`, and the case
//! `test_the_json_fallback_file_is_owner_only` of
//! `tests/test_files_with_secrets_are_owner_only_r827.py`.
//!
//! The Python case `test_first_write_fails_then_fallback_succeeds` opens a `config.json` path and
//! patches `shutil.copy2`. Python never calls that function, because only a TOML path copies the
//! template, and it copies with `copyfile`. So the case checks that a JSON path gets the default
//! values as JSON text. The test of that name in this file holds the same assertion, and the
//! vector `config_manager` (scenario `start_missing_json`) records the bytes and the mode.
//!
//! One path stays without a twin. A TOML path whose template copy fails and whose JSON write then
//! works needs a template that cannot be read. The port embeds the template, so that read cannot
//! fail. A failed write of the first-run file is followed by the JSON text at the same path, as in
//! Python, and a second failure keeps the defaults in memory.

#![cfg(unix)]

mod config_log_support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use ai_intervention_agent::config::ConfigManager;
use config_log_support::{Line, capture, of_level};
use serde_json::{Value, json};
use tracing::Level;

/// Gives a folder its write bit back when the test ends, so that the temp dir can be removed.
struct Reopen<'a>(&'a Path);

impl Drop for Reopen<'_> {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.0, fs::Permissions::from_mode(0o755));
    }
}

fn open(path: &Path) -> (ConfigManager, Vec<Line>) {
    let (manager, lines) = capture(|| ConfigManager::open(&path.to_string_lossy()));
    (manager, lines)
}

fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// `test_total_failure_raises`. The write of the template and the write of the JSON text both
/// fail in a folder that nobody may write to. Python raises the second error out of the creator.
/// The loader catches it, writes the error to the log, and keeps the defaults in memory, so the
/// observable outcome is the same lines, no file, and the default values.
#[test]
fn a_total_failure_is_logged_and_the_defaults_stay_in_memory() {
    if is_root() {
        // Root writes into a folder without the write bit.
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let _reopen = Reopen(dir.path());
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).expect("chmod");
    let path = dir.path().join("config.toml");

    let (manager, lines) = open(&path);

    assert!(!path.exists(), "nothing was written");
    assert_eq!(manager.get("notification.sound_volume"), Some(json!(80)));
    let errors = of_level(&lines, Level::ERROR);
    assert_eq!(
        errors.len(),
        3,
        "the template write, the fallback write and the load: {errors:?}"
    );
    assert!(
        errors
            .last()
            .is_some_and(|line| line.text.starts_with("加载配置文件失败")),
        "the loader names the failure"
    );
    manager.shutdown();
}

/// `test_no_template_fallback`. Python writes JSON when it finds no template. Rust embeds the
/// template, so a missing file cannot happen, and a path that is not TOML takes the same call
/// that writes the default values as JSON.
#[test]
fn a_json_path_gets_the_default_values_as_json_text() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.json");

    let (manager, lines) = open(&path);

    let text = fs::read_to_string(&path).expect("the file was created");
    let parsed: Value = serde_json::from_str(&text).expect("JSON text");
    assert!(parsed.get("notification").is_some());
    assert!(
        parsed.get("network_security").is_none(),
        "the section that the file keeps for the network rules is left out"
    );
    let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "a new file that may hold keys is owner-only");
    assert!(
        of_level(&lines, Level::ERROR).is_empty(),
        "nothing failed: {lines:?}"
    );
    manager.shutdown();
}
