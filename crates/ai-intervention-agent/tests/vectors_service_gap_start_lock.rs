//! Replays `contract/vectors/service_gap_start_lock.json`: the plain values of the start lock.
//!
//! Locks the part of `tests/test_two_mcp_processes_start_the_web_ui_one_by_one.py` that is a value
//! and not a behavior of the file system: where the lock file is (`TestWhereTheLockIs`), how long
//! a process waits and how often it asks (`TestTheFileLock`), and the two lines that the lock logs
//! when the start goes on without it (`TestTheBlockRunsEvenWhenTheLockCannotBeTaken`). The values
//! are the ones that Python wrote. The program must give the same text for each of them.

mod service_support;

use std::path::Path;
use std::time::Duration;

use ai_intervention_agent::service::start_lock::{
    LockTiming, POLL, WAIT, lock_path, one_mcp_process_starts, take, wait_ran_out_text,
};
use aiia_contract::vectors;
use serde_json::{Value, json};
use service_support::{MANAGER, capture_lines, taken};

fn load() -> Value {
    vectors::load("service_gap_start_lock").expect("load the service_gap_start_lock vectors")
}

fn rows<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name].as_array().expect("a list of rows")
}

/// `test_the_file_sits_next_to_the_config_file_and_names_the_port`,
/// `test_another_port_is_another_lock` and `test_a_missing_config_file_name_means_no_lock`: the
/// path of the lock file for each configuration file and port that Python was asked about, and no
/// path when the configuration file has no name.
#[test]
fn the_lock_file_is_where_python_puts_it() {
    let data = load();
    let paths = rows(&data, "paths");
    assert!(paths.len() > 30, "the vector holds the cases");
    let mut seen_no_file = false;
    for row in paths {
        let port = row["port"].as_i64().expect("a port");
        let got = row["config_file"].as_str().map(|file| {
            lock_path(Path::new(file), port)
                .to_string_lossy()
                .into_owned()
        });
        seen_no_file |= got.is_none();
        assert_eq!(
            json!(got),
            row["lock_file"],
            "config file {} port {port}",
            row["config_file"]
        );
    }
    assert!(
        seen_no_file,
        "the vector holds a configuration without a file"
    );
}

/// `test_a_taker_waits_for_the_holder_and_gets_it_after_the_release`: the wait of a start is
/// twenty seconds and a process asks again every fifty milliseconds.
#[test]
fn the_wait_and_the_pause_are_the_numbers_of_python() {
    let numbers = &load()["numbers"];
    assert_eq!(json!(WAIT.as_secs_f64()), numbers["wait_seconds"]);
    assert_eq!(json!([POLL.as_secs_f64()]), numbers["poll_seconds"]);
}

/// `test_a_start_that_does_not_end_is_waited_for_only_so_long`: the text for a wait of every
/// size. The number has no decimals, and a half goes to the even number.
#[test]
fn the_wait_that_ran_out_is_named_the_way_python_names_it() {
    let data = load();
    let warnings = rows(&data, "warnings");
    assert!(
        warnings.iter().any(|row| row["wait"] == json!(20.0)),
        "the vector holds the wait that a user sees"
    );
    for row in warnings {
        let wait = row["wait"].as_f64().expect("a wait");
        assert_eq!(
            json!(wait_ran_out_text(Duration::from_secs_f64(wait))),
            row["text"],
            "wait {wait}"
        );
    }
}

/// The same line, from the call that logs it: a lock that another holds and a wait of nothing.
/// The cause that keeps the line from repeating is the one of Python.
#[tokio::test]
async fn the_line_of_a_wait_that_ran_out_is_logged_with_the_cause_of_python() {
    let data = load();
    let row = rows(&data, "warnings")
        .iter()
        .find(|row| row["wait"] == json!(0.0))
        .expect("a wait of nothing");
    let port = row["port"].as_i64().expect("a port");
    let dir = tempfile::tempdir().expect("temp dir");
    let path = lock_path(&dir.path().join("config.toml"), port);
    let nothing = LockTiming {
        wait: Duration::ZERO,
        poll: Duration::from_millis(5),
    };
    let held = take(&path, nothing).await.expect("no error");
    assert!(held.is_some());

    let (lines, _guard) = capture_lines(&[MANAGER]);
    assert!(
        one_mcp_process_starts(Some(&path), port, nothing)
            .await
            .is_none()
    );
    assert_eq!(
        taken(&lines),
        json!([["warning", row["text"], row["cause"]]])
    );
}

/// `test_a_file_system_without_locks_runs_the_block_at_once` and
/// `test_no_directory_runs_the_block_at_once`: when the file cannot be opened the start goes on
/// without a lock, and the debug line has the words of Python, with the operating system error
/// of the directory that could not be made.
#[tokio::test]
async fn the_line_of_a_lock_file_that_cannot_be_made_is_the_line_of_python() {
    let data = load();
    let cases = rows(&data, "unlockable");
    assert!(!cases.is_empty());
    let quick = LockTiming {
        wait: Duration::from_millis(20),
        poll: Duration::from_millis(5),
    };
    for row in cases {
        let path = row["path"].as_str().expect("a path");
        let port = row["port"].as_i64().expect("a port");
        let (lines, _guard) = capture_lines(&[MANAGER]);
        assert!(
            one_mcp_process_starts(Some(Path::new(path)), port, quick)
                .await
                .is_none(),
            "{path}"
        );
        assert_eq!(taken(&lines), json!([["debug", row["text"]]]), "{path}");
    }
}
