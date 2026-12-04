//! What `InflightStore::load` says when the file is not there, cannot be read or is not usable.
//!
//! Locks `tests/test_notification_inflight_load_no_exists_r511.py`. The vector `notify_manager`
//! plays the entries that come back from many texts of the file, and it logs nothing. The
//! Python test reads the log. A file that is not there is the normal first start and says
//! nothing. A file that cannot be read says so once and gives an empty list. Python also reads
//! the source of the loader to see that it does not call `exists()` first. The Rust loader has
//! one call, so the behavior is what is left to lock.
//!
//! Python patches `Path.read_text` to raise `PermissionError`. Here the file is made unreadable
//! the way a system makes it. A directory stands in its place, and on Unix a file with no mode
//! bits fails too.

mod open_b_log_support;

use std::fs;
use std::path::Path;

use ai_intervention_agent::notify::inflight::{FILE_NAME, InflightStore, SCHEMA_VERSION};
use open_b_log_support::{Line, capture};
use serde_json::{Value, json};
use tracing::Level;

const NOW: f64 = 1_800_000_000.0;

fn load(dir: &Path) -> (Vec<Value>, Vec<Line>) {
    capture(|| InflightStore::new(Some(dir)).load(NOW))
}

/// The lines at `WARN` or above. In `tracing` a more severe level compares as smaller.
fn complaints(lines: &[Line]) -> Vec<&Line> {
    lines
        .iter()
        .filter(|line| line.level <= Level::WARN)
        .collect()
}

fn dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("aiia-inflight-load-")
        .tempdir()
        .expect("a temp dir")
}

#[test]
fn a_file_that_is_not_there_gives_an_empty_list_and_no_warning() {
    let dir = dir();

    let (entries, lines) = load(dir.path());

    assert_eq!(entries, Vec::<Value>::new());
    assert!(complaints(&lines).is_empty(), "{lines:?}");
}

#[test]
fn a_valid_file_still_loads_a_fresh_event_without_a_warning() {
    let dir = dir();
    let event = json!({"id": "evt-r511", "saved_at_ts": NOW});
    let text = json!({"schema_version": SCHEMA_VERSION, "events": [event]}).to_string();
    fs::write(dir.path().join(FILE_NAME), text).expect("write the file");

    let (entries, lines) = load(dir.path());

    assert_eq!(entries, vec![event]);
    assert!(complaints(&lines).is_empty(), "{lines:?}");
}

#[test]
fn a_directory_in_the_place_of_the_file_gives_an_empty_list_and_one_warning() {
    let dir = dir();
    fs::create_dir(dir.path().join(FILE_NAME)).expect("a directory with the name of the file");

    let (entries, lines) = load(dir.path());

    assert_eq!(entries, Vec::<Value>::new());
    let warned = complaints(&lines);
    assert_eq!(warned.len(), 1, "{lines:?}");
    assert_eq!(warned[0].level, Level::WARN, "{lines:?}");
}

#[cfg(unix)]
#[test]
fn a_file_that_the_owner_may_not_read_gives_an_empty_list_and_one_warning() {
    use std::os::unix::fs::PermissionsExt;

    if rustix::process::geteuid().is_root() {
        return; // root reads any file
    }
    let dir = dir();
    let path = dir.path().join(FILE_NAME);
    let text = json!({"schema_version": SCHEMA_VERSION, "events": []}).to_string();
    fs::write(&path, text).expect("write the file");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("chmod 000");

    let (entries, lines) = load(dir.path());

    // The mode comes back before the checks, so that the directory can be removed.
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod 644");
    assert_eq!(entries, Vec::<Value>::new());
    let warned = complaints(&lines);
    assert_eq!(warned.len(), 1, "{lines:?}");
    assert_eq!(warned[0].level, Level::WARN, "{lines:?}");
}

/// The other ways that the loader gives up. Python's docstring lists them. A text that is not
/// JSON and a `schema_version` that does not match warn once. A root that is not an object and
/// `events` that is not a list say nothing.
#[test]
fn a_file_that_is_damaged_or_of_another_layout_is_told_once_or_not_at_all() {
    let cases: [(&str, String, usize); 4] = [
        ("not json", "{oops".to_owned(), 1),
        (
            "another schema",
            json!({"schema_version": SCHEMA_VERSION + 1, "events": []}).to_string(),
            1,
        ),
        ("a list at the root", "[]".to_owned(), 0),
        (
            "events is not a list",
            json!({"schema_version": SCHEMA_VERSION, "events": {"a": 1}}).to_string(),
            0,
        ),
    ];
    for (name, text, warnings) in cases {
        let dir = dir();
        fs::write(dir.path().join(FILE_NAME), text).expect("write the file");

        let (entries, lines) = load(dir.path());

        assert_eq!(entries, Vec::<Value>::new(), "{name}");
        let warned = complaints(&lines);
        assert_eq!(warned.len(), warnings, "{name}: {lines:?}");
        assert!(
            warned.iter().all(|line| line.level == Level::WARN),
            "{name}"
        );
    }
}
