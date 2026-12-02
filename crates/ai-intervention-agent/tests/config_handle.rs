//! `ConfigHandle`: the snapshot, the validated update, the reload and the subscription.
//!
//! The handle is new code. Python has no such object, so there is no recording to replay. These
//! tests state what the handle promises, and the rules it leans on (validation, clamping, the
//! pause before a save) are proved by the vectors of the sections and the manager.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::error::ConfigError;
use ai_intervention_agent::config::model::Config;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::{ConfigChange, ConfigHandle, ConfigManager};
use serde_json::{Map, Value, json};
use tokio::sync::broadcast::error::TryRecvError;

fn changes(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

/// A config file in a temp dir, a manager on it with a manual timer, and a handle on that.
struct Rig {
    _dir: tempfile::TempDir,
    path: PathBuf,
    timers: Arc<ManualTimers>,
    handle: Arc<ConfigHandle>,
    edits: u64,
}

impl Rig {
    fn with_text(text: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-handle-")
            .tempdir()
            .expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, text).expect("write the config");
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
            _dir: dir,
            path,
            timers,
            handle: ConfigHandle::with_manager(manager),
            edits: 0,
        }
    }

    fn new() -> Self {
        Self::with_text("[web_ui]\nport = 8765\n")
    }

    /// Someone else edits the file: new text and a modification time after the last one.
    fn edit(&mut self, text: &str) {
        self.edits += 1;
        write_newer(&self.path, text, self.edits);
    }

    fn manager(&self) -> &ConfigManager {
        self.handle.manager().expect("a handle on a manager")
    }

    fn file(&self) -> String {
        fs::read_to_string(&self.path).expect("read the config")
    }
}

fn write_newer(path: &Path, text: &str, step: u64) {
    fs::write(path, text).expect("write the config");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open the config");
    file.set_modified(UNIX_EPOCH + Duration::from_secs(4_000_000_000 + step * 10))
        .expect("set the modification time");
}

fn port_of(config: &Config) -> i64 {
    config.web_ui.port
}

#[test]
fn a_handle_without_a_file_keeps_its_config() {
    let handle = ConfigHandle::default();
    assert_eq!(*handle.snapshot(), Config::default());
    assert_eq!(handle.path(), None);
    assert!(handle.manager().is_none());
    assert!(!handle.on_disk_config_invalid());
    assert_eq!(*handle.reload(), Config::default());

    let mut config = Config::default();
    config.web_ui.port = 9000;
    let handle = ConfigHandle::new(config.clone());
    assert_eq!(*handle.snapshot(), config);
    assert_eq!(*handle.reload(), config);
}

#[test]
fn update_validates_and_names_the_keys_that_changed() {
    let handle = ConfigHandle::default();
    let (config, changed) = handle
        .update("web_ui", &changes(&[("port", json!(9000))]))
        .expect("update");
    assert_eq!(port_of(&config), 9000);
    assert_eq!(changed, ["web_ui.port"]);
    assert_eq!(port_of(&handle.snapshot()), 9000);

    // A number out of range reads back clamped.
    let (config, changed) = handle
        .update("web_ui", &changes(&[("port", json!(99_999))]))
        .expect("update");
    assert_eq!(port_of(&config), 65_535);
    assert_eq!(changed, ["web_ui.port"]);

    // Several keys come back in the order of the section.
    let (_, changed) = handle
        .update(
            "web_ui",
            &changes(&[("language", json!("en")), ("debug", json!(true))]),
        )
        .expect("update");
    assert_eq!(changed, ["web_ui.language", "web_ui.debug"]);

    // A key the section does not know stays and is named.
    let (config, changed) = handle
        .update("web_ui", &changes(&[("zzz", json!(1))]))
        .expect("update");
    assert_eq!(changed, ["web_ui.zzz"]);
    assert_eq!(config.web_ui.extra.get("zzz"), Some(&json!(1)));
}

#[test]
fn a_value_of_the_wrong_type_reads_back_as_the_default() {
    let handle = ConfigHandle::default();
    let (config, changed) = handle
        .update("web_ui", &changes(&[("debug", json!("maybe"))]))
        .expect("update");
    assert!(!config.web_ui.debug);
    assert!(changed.is_empty());
}

#[test]
fn an_update_that_changes_nothing_names_no_key_and_tells_nobody() {
    let handle = ConfigHandle::default();
    let mut feed = handle.subscribe();
    let (config, changed) = handle
        .update("web_ui", &changes(&[("port", json!(8080))]))
        .expect("update");
    assert_eq!(*config, Config::default());
    assert!(changed.is_empty());
    assert!(matches!(feed.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn a_section_that_does_not_exist_is_refused() {
    let handle = ConfigHandle::default();
    let refused = handle.update("nope", &changes(&[("port", json!(1))]));
    assert!(matches!(refused, Err(ConfigError::Validation(_))));
    assert_eq!(*handle.snapshot(), Config::default());
}

#[test]
fn a_subscriber_hears_each_change_once_with_the_new_config_and_the_keys() {
    let handle = ConfigHandle::default();
    let mut feed = handle.subscribe();
    handle
        .update("web_ui", &changes(&[("port", json!(9000))]))
        .expect("update");
    let heard: ConfigChange = feed.try_recv().expect("one change");
    assert_eq!(heard.changed, ["web_ui.port"]);
    assert_eq!(port_of(&heard.config), 9000);
    assert!(matches!(feed.try_recv(), Err(TryRecvError::Empty)));

    // A subscriber that comes later hears only what follows.
    let mut late = handle.subscribe();
    assert!(matches!(late.try_recv(), Err(TryRecvError::Empty)));
    handle
        .update("feedback", &changes(&[("prompt_suffix", json!("tail"))]))
        .expect("update");
    assert_eq!(
        late.try_recv().expect("one change").changed,
        ["feedback.prompt_suffix"]
    );
    assert_eq!(
        feed.try_recv().expect("one change").changed,
        ["feedback.prompt_suffix"]
    );
}

#[test]
fn replace_publishes_only_a_config_that_differs() {
    let handle = ConfigHandle::default();
    let mut feed = handle.subscribe();
    handle.replace(Config::default());
    assert!(matches!(feed.try_recv(), Err(TryRecvError::Empty)));

    let mut config = Config::default();
    config.web_ui.language = "en".into();
    handle.replace(config.clone());
    assert_eq!(*handle.snapshot(), config);
    assert_eq!(
        feed.try_recv().expect("one change").changed,
        ["web_ui.language"]
    );
}

#[test]
fn a_snapshot_does_not_change_under_the_hands_of_its_reader() {
    let handle = ConfigHandle::default();
    let before = handle.snapshot();
    handle
        .update("web_ui", &changes(&[("port", json!(9000))]))
        .expect("update");
    assert_eq!(port_of(&before), 8080);
    assert_eq!(port_of(&handle.snapshot()), 9000);
}

#[test]
fn a_handle_on_a_file_reads_it_and_writes_an_update_after_the_pause() {
    let rig = Rig::new();
    assert_eq!(rig.handle.path(), Some(rig.path.clone()));
    assert_eq!(port_of(&rig.handle.snapshot()), 8765);

    let (config, changed) = rig
        .handle
        .update("web_ui", &changes(&[("port", json!(9001))]))
        .expect("update");
    assert_eq!(port_of(&config), 9001);
    assert_eq!(changed, ["web_ui.port"]);
    assert!(
        rig.file().contains("port = 8765"),
        "the file waits for the pause"
    );

    assert!(rig.timers.fire_next(), "the save is waiting");
    assert!(rig.file().contains("port = 9001"));
    assert_eq!(port_of(&rig.handle.reload()), 9001);
}

#[test]
fn reload_reads_an_edit_and_tells_the_subscribers() {
    let mut rig = Rig::new();
    let mut feed = rig.handle.subscribe();
    rig.edit("[web_ui]\nport = 8081\n");
    let config = rig.handle.reload();
    assert_eq!(port_of(&config), 8081);
    assert_eq!(
        feed.try_recv().expect("one change").changed,
        ["web_ui.port"]
    );
    assert!(matches!(feed.try_recv(), Err(TryRecvError::Empty)));

    // Nothing new in the file: nothing to tell.
    rig.handle.reload();
    assert!(matches!(feed.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn what_the_watcher_finds_reaches_the_snapshot_and_the_subscribers() {
    let mut rig = Rig::new();
    let mut feed = rig.handle.subscribe();
    rig.edit("[web_ui]\nport = 8082\n");
    assert!(rig.manager().poll_config_file(), "the look found the edit");
    assert_eq!(port_of(&rig.handle.snapshot()), 8082);
    assert_eq!(
        feed.try_recv().expect("one change").changed,
        ["web_ui.port"]
    );
    assert!(!rig.manager().poll_config_file(), "the edit is read once");
    assert!(matches!(feed.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn a_file_that_cannot_be_parsed_is_reported_and_the_defaults_stay() {
    let rig = Rig::with_text("[web_ui\nport = \n");
    assert!(rig.handle.on_disk_config_invalid());
    assert_eq!(port_of(&rig.handle.snapshot()), 8080);
    assert_eq!(rig.file(), "[web_ui\nport = \n", "the file is left alone");
}

#[test]
fn dropping_the_handle_leaves_the_manager_working() {
    let rig = Rig::new();
    let manager = rig.manager().clone();
    let Rig {
        handle,
        path,
        timers,
        _dir,
        ..
    } = rig;
    drop(handle);
    // The callback in the manager holds the handle only weakly, so this does not panic.
    manager.trigger_config_change_callbacks();
    manager
        .set("web_ui.port", json!(9100), true)
        .expect("set after the handle is gone");
    assert!(timers.fire_next());
    assert!(
        fs::read_to_string(&path)
            .expect("read the config")
            .contains("port = 9100")
    );
}
