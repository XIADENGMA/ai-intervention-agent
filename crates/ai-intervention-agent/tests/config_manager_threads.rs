//! One manager is read and written by several threads at once.
//!
//! Locks `TestConfigManagerThreadSafety` of `tests/test_config_manager.py`. The Python class
//! writes JSON text into a file with the name `test_config.toml`, so the manager starts from the
//! defaults after an error line, and then five readers, or three readers and two writers, run
//! side by side. The test asserts that no thread fails. The Rust manager is a handle that clones
//! for each thread and holds one mutex, so the same runs show that no call panics, deadlocks or
//! gives a torn value.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use serde_json::{Value, json};

fn manager_on_json_in_a_toml_file(dir: &Path) -> ConfigManager {
    let path = dir.join("test_config.toml");
    std::fs::write(
        &path,
        r#"{"notification": {"enabled": true}, "counter": 0}"#,
    )
    .expect("write the config");
    let env = MapEnv::default();
    let ctx = PathContext {
        platform: Platform::current(),
        env: &env,
        cwd: std::env::current_dir().ok(),
        exe: std::env::current_exe().ok(),
    };
    ConfigManager::open_in(
        &path.to_string_lossy(),
        &ctx,
        Arc::new(ManualClock::new(1_800_000_000.0)),
        Arc::new(ManualTimers::new()),
    )
}

fn reader(manager: ConfigManager, rounds: usize) -> thread::JoinHandle<Vec<Option<Value>>> {
    thread::spawn(move || {
        (0..rounds)
            .map(|_| {
                let seen = manager.get("notification.enabled");
                thread::sleep(Duration::from_millis(1));
                seen
            })
            .collect()
    })
}

/// `test_concurrent_read`: five readers, fifty reads each.
#[test]
fn concurrent_read() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_on_json_in_a_toml_file(dir.path());
    let first = manager.get("notification.enabled");

    let readers: Vec<_> = (0..5).map(|_| reader(manager.clone(), 50)).collect();

    for handle in readers {
        let seen = handle.join().expect("a reader ended in a panic");
        assert_eq!(seen.len(), 50);
        assert!(
            seen.iter().all(|value| *value == first),
            "a reader saw another value than the first"
        );
    }
}

/// `test_concurrent_read_write`: three readers and two writers. The writers set a key that no
/// reader looks at, so the value that the readers see does not change, and the last value that a
/// writer set is one of those that were written.
#[test]
fn concurrent_read_write() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_on_json_in_a_toml_file(dir.path());
    let first = manager.get("notification.enabled");

    let readers: Vec<_> = (0..3).map(|_| reader(manager.clone(), 30)).collect();
    let writers: Vec<_> = (0..2)
        .map(|_| {
            let manager = manager.clone();
            thread::spawn(move || {
                for round in 0..20 {
                    manager
                        .set("counter", json!(round), false)
                        .expect("a set without a save does not fail");
                    thread::sleep(Duration::from_millis(1));
                }
            })
        })
        .collect();

    for handle in writers {
        handle.join().expect("a writer ended in a panic");
    }
    for handle in readers {
        let seen = handle.join().expect("a reader ended in a panic");
        assert!(seen.iter().all(|value| *value == first));
    }
    assert_eq!(manager.get("counter"), Some(json!(19)));
}
