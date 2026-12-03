//! An exit does not rewrite a config file that this process did not change.
//!
//! Locks `tests/test_exit_leaves_an_unchanged_file_alone_r1005.py`. `shutdown()` once saved the
//! whole config every time. A short or old file got default keys in memory, so the exit
//! expanded it on disk, and another process saw an edit that nobody made. Now `shutdown()` writes
//! only what waits: a change whose save has not run, or keys that were set and never saved. A
//! forced save still writes the whole config.
//!
//! The state "keys wait but no timer runs" is made by Python through the private fields. It
//! happens in the program when the timer cannot start, so the test uses timers that refuse to
//! start.

#![cfg(unix)]

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::{ENV_CONFIG_FILE, MapEnv};
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::{Job, ManualTimers, TimerHandle, Timers};
use ai_intervention_agent::config::{ConfigCallback, ConfigManager};
use serde_json::{Map, Value, json};
use toml_edit::DocumentMut;

const TEMPLATE: &str = include_str!("../../../config.toml.default");
const SHORT: &str = "# mine\n[notification]\nbark_url = \"https://A\"\n";
const CHANGED: &str = "https://changed";

/// What an observer of the file sees: the inode, the modification time, and the bytes.
fn snapshot(path: &Path) -> (u64, (i64, i64), Vec<u8>) {
    let meta = fs::metadata(path).expect("stat");
    (
        meta.ino(),
        (meta.mtime(), meta.mtime_nsec()),
        fs::read(path).expect("read"),
    )
}

fn bark_url(path: &Path) -> String {
    let text = fs::read_to_string(path).expect("read the config");
    let document: DocumentMut = text.parse().expect("TOML");
    document["notification"]["bark_url"]
        .as_str()
        .expect("a string")
        .to_owned()
}

fn context(env: &MapEnv) -> PathContext<'_> {
    PathContext {
        platform: Platform::current(),
        env,
        cwd: std::env::current_dir().ok(),
        exe: std::env::current_exe().ok(),
    }
}

fn open_with(path: &Path, timers: Arc<dyn Timers>) -> ConfigManager {
    let env = MapEnv::default();
    ConfigManager::open_in(
        &path.to_string_lossy(),
        &context(&env),
        Arc::new(ManualClock::new(1_800_000_000.0)),
        timers,
    )
}

/// A manager whose timers never fire, as Python's `_save_delay = 600`.
fn open_manager(path: &Path) -> (ConfigManager, Arc<ManualTimers>) {
    let timers = Arc::new(ManualTimers::new());
    (open_with(path, timers.clone()), timers)
}

/// Timers that cannot start, as a process that cannot make another thread.
struct NoTimers;

impl Timers for NoTimers {
    fn after(&self, _delay: Duration, _job: Job) -> io::Result<TimerHandle> {
        Err(io::Error::other("can't start new thread"))
    }
}

struct Files {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn file_with(text: &str) -> Files {
    let dir = tempfile::Builder::new()
        .prefix("aiia-exit-")
        .tempdir()
        .expect("temp dir");
    let path = dir.path().join("config.toml");
    fs::write(&path, text).expect("write");
    Files { _dir: dir, path }
}

/// The template as a config from an older version would be: without a key and without a
/// section.
fn older_text() -> String {
    assert!(TEMPLATE.contains("sound_volume = 80\n"));
    let text = TEMPLATE.replace("sound_volume = 80\n", "");
    let start = text.find("\n[mdns]").expect("the template has [mdns]");
    let end = start
        + 1
        + text[start + 1..]
            .find("\n[")
            .expect("a section after [mdns]");
    format!("{}{}", &text[..start], &text[end..])
}

fn only(key: &str, value: Value) -> Map<String, Value> {
    Map::from_iter([(key.to_owned(), value)])
}

// ---------------------------------------------------------------------------------------------
// TestAnExitWithoutChanges
// ---------------------------------------------------------------------------------------------

#[test]
fn leaves_a_short_hand_written_file_alone() {
    let file = file_with(SHORT);
    let before = snapshot(&file.path);

    open_manager(&file.path).0.shutdown();

    assert_eq!(snapshot(&file.path), before);
}

#[test]
fn leaves_a_file_from_an_older_version_alone() {
    let file = file_with(&older_text());
    let before = snapshot(&file.path);

    open_manager(&file.path).0.shutdown();

    assert_eq!(snapshot(&file.path), before);
}

/// `test_of_a_real_process_leaves_it_alone`: a process that opens the config as the server does,
/// and ends. Python imports `config_manager`, which opens the global manager. The program prints
/// its config with `--print-config`, and that run opens the manager the same way.
#[test]
fn of_a_real_process_leaves_it_alone() {
    let file = file_with(SHORT);
    let before = snapshot(&file.path);
    let home = file.path.parent().expect("a parent").join("home");

    let output = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"))
        .arg("--print-config")
        .env_clear()
        .env(ENV_CONFIG_FILE, &file.path)
        .env("HOME", &home)
        .current_dir(file.path.parent().expect("a parent"))
        .output()
        .expect("run the program");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(snapshot(&file.path), before);
}

/// `test_does_not_tell_another_process_about_a_change_nobody_made`: a watcher in one manager
/// sees no change when another manager of the same file opens and ends, and it sees the change
/// when the other manager made one. The second half shows that the probe can see a change at all.
#[tokio::test]
async fn does_not_tell_another_process_about_a_change_nobody_made() {
    let file = file_with(SHORT);
    let (watcher_owner, _timers) = open_manager(&file.path);
    let woken = Arc::new(AtomicBool::new(false));
    let flag = woken.clone();
    let callback: ConfigCallback = Arc::new(move || flag.store(true, Ordering::SeqCst));
    watcher_owner.register_config_change_callback(callback);
    watcher_owner
        .start_file_watcher(Duration::from_millis(50))
        .expect("start the watcher");

    open_manager(&file.path).0.shutdown();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        !woken.load(Ordering::SeqCst),
        "an exit without a change woke the watcher"
    );

    let (changer, _timers) = open_manager(&file.path);
    changer
        .update_section("notification", &only("bark_url", json!(CHANGED)), true)
        .expect("update");
    changer.shutdown();
    for _ in 0..1000 {
        if woken.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        woken.load(Ordering::SeqCst),
        "the probe must see a real change"
    );
    watcher_owner.shutdown();
}

// ---------------------------------------------------------------------------------------------
// TestWhatIsWaitingIsStillWritten
// ---------------------------------------------------------------------------------------------

#[test]
fn a_scheduled_save() {
    let file = file_with(SHORT);
    let (manager, timers) = open_manager(&file.path);
    manager
        .update_section("notification", &only("bark_url", json!(CHANGED)), true)
        .expect("update");
    assert_eq!(timers.pending_delays().len(), 1, "a save is scheduled");

    manager.shutdown();

    assert_eq!(bark_url(&file.path), CHANGED);
}

#[test]
fn keys_set_one_by_one() {
    let file = file_with(SHORT);
    let (manager, _timers) = open_manager(&file.path);
    manager
        .set("notification.bark_url", json!(CHANGED), true)
        .expect("set");

    manager.shutdown();

    assert_eq!(bark_url(&file.path), CHANGED);
}

#[test]
fn keys_still_pending_without_a_timer() {
    let file = file_with(SHORT);
    let manager = open_with(&file.path, Arc::new(NoTimers));
    // The key is in memory and waits, and the timer that would write it could not start.
    let refused = manager.set("notification.bark_url", json!(CHANGED), true);
    assert!(refused.is_err(), "the timer should have been refused");
    assert_eq!(bark_url(&file.path), "https://A", "nothing is written yet");

    manager.shutdown();

    assert_eq!(bark_url(&file.path), CHANGED);
}

#[test]
fn nothing_more_after_the_save_ran() {
    let file = file_with(SHORT);
    let (manager, timers) = open_manager(&file.path);
    manager
        .update_section("notification", &only("bark_url", json!(CHANGED)), true)
        .expect("update");
    assert!(timers.fire_next(), "the save runs");
    let before = snapshot(&file.path);

    manager.shutdown();

    assert_eq!(snapshot(&file.path), before);
}

// ---------------------------------------------------------------------------------------------
// TestTheRestIsUnchanged
// ---------------------------------------------------------------------------------------------

#[test]
fn force_save_still_writes_the_defaults() {
    let file = file_with(SHORT);
    let (manager, _timers) = open_manager(&file.path);

    manager.force_save().expect("save");

    let text = fs::read_to_string(&file.path).expect("read");
    let saved: DocumentMut = text.parse().expect("TOML");
    assert_eq!(
        saved["notification"]["bark_url"].as_str(),
        Some("https://A")
    );
    assert!(saved["notification"].get("sound_volume").is_some());
}

#[test]
fn a_change_made_with_save_false_stays_in_memory() {
    let file = file_with(SHORT);
    let (manager, _timers) = open_manager(&file.path);
    let before = snapshot(&file.path);
    manager
        .set("notification.bark_url", json!(CHANGED), false)
        .expect("set");

    manager.shutdown();

    assert_eq!(snapshot(&file.path), before);
    assert_eq!(manager.get("notification.bark_url"), Some(json!(CHANGED)));
}

// ---------------------------------------------------------------------------------------------
// TestTheDocsSayIt
// ---------------------------------------------------------------------------------------------

fn docs_say_it(name: &str, said: &str, gone: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs")
        .join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{name}: {error}"));

    assert!(text.contains(said), "{name} does not say {said:?}");
    assert!(!text.contains(gone), "{name} still says {gone:?}");
}

#[test]
fn the_english_configuration_guide_says_it() {
    docs_say_it(
        "configuration.md",
        "When the agent exits, it writes only a change that had not been saved yet",
        "rewrites the file on exit",
    );
}

#[test]
fn the_chinese_configuration_guide_says_it() {
    docs_say_it(
        "configuration.zh-CN.md",
        "进程退出时只写还没来得及保存的修改，没有改动就不碰文件",
        "产品进程退出时会把填满默认值的配置写回文件",
    );
}

/// Control: the template already has every key, so an exit does not rewrite it.
#[test]
fn the_template_is_copied_untouched() {
    let file = file_with(TEMPLATE);
    let before = snapshot(&file.path);

    open_manager(&file.path).0.shutdown();

    assert_eq!(snapshot(&file.path), before);
}
