//! The pause before a save, which the manager vectors do not measure.
//!
//! The recorder counts the live timers after each step and fires the next one on request. It
//! never reads how long a timer waits. Python waits 3 seconds, and a second change inside the
//! pause starts the wait again, so a burst of changes is one write.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use serde_json::json;

struct Rig {
    dir: tempfile::TempDir,
    manager: ConfigManager,
    timers: Arc<ManualTimers>,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-pause-")
            .tempdir()
            .expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, "[web_ui]\nport = 8765\n").expect("write the config");
        let env = MapEnv::default();
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let timers = Arc::new(ManualTimers::new());
        let manager = ConfigManager::open_in(
            &path.to_string_lossy(),
            &ctx,
            Arc::new(ManualClock::new(1_800_000_000.0)),
            timers.clone(),
        );
        Self {
            dir,
            manager,
            timers,
        }
    }

    fn file(&self) -> String {
        fs::read_to_string(self.dir.path().join("config.toml")).expect("read the config")
    }
}

#[test]
fn a_change_is_written_after_three_seconds() {
    let rig = Rig::new();
    rig.manager
        .set("web_ui.port", json!(9001), true)
        .expect("set");
    assert_eq!(rig.timers.pending_delays(), [Duration::from_secs(3)]);
    assert!(rig.file().contains("port = 8765"), "nothing is written yet");

    assert!(rig.timers.fire_next());
    assert!(rig.file().contains("port = 9001"));
    assert!(rig.timers.pending_delays().is_empty());
}

#[test]
fn a_change_without_save_starts_no_pause() {
    let rig = Rig::new();
    rig.manager
        .set("web_ui.port", json!(9001), false)
        .expect("set");
    assert!(rig.timers.pending_delays().is_empty());
    assert_eq!(rig.manager.get("web_ui.port"), Some(json!(9001)));
}

#[test]
fn a_second_change_restarts_the_pause_and_one_write_follows() {
    let rig = Rig::new();
    rig.manager
        .set("web_ui.port", json!(9001), true)
        .expect("set");
    rig.manager
        .set("web_ui.language", json!("en"), true)
        .expect("set");
    assert_eq!(
        rig.timers.pending_delays(),
        [Duration::from_secs(3)],
        "the first wait is dropped and one wait is left"
    );

    assert!(rig.timers.fire_next());
    let text = rig.file();
    assert!(text.contains("port = 9001"), "{text}");
    assert!(text.contains("language = \"en\""), "{text}");
    assert!(!rig.timers.fire_next(), "no second write is waiting");
}

#[test]
fn force_save_writes_at_once_and_ends_the_pause() {
    let rig = Rig::new();
    rig.manager
        .set("web_ui.port", json!(9001), true)
        .expect("set");
    rig.manager.force_save().expect("force save");
    assert!(rig.file().contains("port = 9001"));
    assert!(rig.timers.pending_delays().is_empty());
}
