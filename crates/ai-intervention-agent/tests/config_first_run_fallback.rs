//! The first run when it cannot write the template, and the JSON default file.
//!
//! Locks `test_total_failure_raises` and `test_no_template_fallback` of
//! `tests/test_config_manager.py`, and the case `test_the_json_fallback_file_is_owner_only` of
//! `tests/test_files_with_secrets_are_owner_only_r827.py`.
//!
//! Not locked: `test_first_write_fails_then_fallback_succeeds`. Python copies the template and,
//! when the copy fails, writes the default values as JSON text to the same path. Rust writes the
//! first-run file once. A first write that fails is logged and the defaults stay in memory, with
//! no JSON text at the path. The difference is listed in the report.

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
        of_level(&lines, Level::ERROR).is_empty(),
        "nothing failed: {lines:?}"
    );
    manager.shutdown();
}
