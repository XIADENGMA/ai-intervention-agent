//! The files that hold a secret are 0600 when the program creates them.
//!
//! Locks `tests/test_files_with_secrets_are_owner_only_r827.py`. A copy of a template, a
//! default umask or a rename can leave a `config.toml`, a backup or a notification file readable by
//! other users on the same machine. The program creates such a file with mode 0600, and a file that
//! exists keeps the mode that its user chose.
//!
//! Python patches `shutil.copyfile`, `os.chmod` and `os.fdopen` for some cases. Rust embeds the
//! template, and the helpers take a `Probe` that hears each step, so the cases that patch a call
//! use the probe, and the cases that need a missing template file have no Rust form. Each such
//! case is named at its test.

#![cfg(unix)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::env::{ENV_CONFIG_FILE, MapEnv};
use ai_intervention_agent::config::files::{
    Probe, Step, restrict_to_owner, write_text_owner_only, write_text_owner_only_probed,
};
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::notify::inflight::{FILE_NAME, InflightStore};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationTrigger};
use serde_json::{Map, Value, json};

const TEMPLATE: &str = include_str!("../../../config.toml.default");
const SECRET: &str = "DEVKEY_s3cr3t_ABCDEF1234567890";
const TOKEN: &str = "tok_0123456789abcdef0123456789abcdef";

/// The umask belongs to the process, so a test that sets it, or reads a mode that it decides,
/// holds this lock. The common umask of Linux is 022, and the old code made 0644 files under it.
static PROCESS: Mutex<()> = Mutex::new(());

struct Umask {
    previous: u32,
    _lock: MutexGuard<'static, ()>,
}

impl Umask {
    #[allow(
        clippy::useless_conversion,
        reason = "mode_t is u16 on macOS and u32 on Linux"
    )]
    fn set(mask: u32) -> Self {
        let lock = PROCESS.lock().unwrap_or_else(PoisonError::into_inner);
        let previous = rustix::process::umask(rustix::fs::Mode::from_bits_truncate(
            mask.try_into().expect("a mode"),
        ));
        Self {
            previous: u32::from(previous.bits()),
            _lock: lock,
        }
    }
}

impl Drop for Umask {
    #[allow(
        clippy::useless_conversion,
        reason = "mode_t is u16 on macOS and u32 on Linux"
    )]
    fn drop(&mut self) {
        rustix::process::umask(rustix::fs::Mode::from_bits_truncate(
            self.previous.try_into().expect("a mode"),
        ));
    }
}

fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).expect("stat").permissions().mode() & 0o7777
}

fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("read the file")
}

/// A manager that shuts down when the test ends, so that no save timer is left.
struct Manager(ConfigManager);

impl Manager {
    fn open(path: &Path) -> Self {
        Self(ConfigManager::open(&path.to_string_lossy()))
    }

    /// `ConfigManager()` without a path: the lookup of the environment variable and of the
    /// standard place, which is the only way that finds and migrates an old `.jsonc` file.
    fn discover(override_file: &Path) -> Self {
        let env = MapEnv::new([(ENV_CONFIG_FILE, &*override_file.to_string_lossy())]);
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        Self(ConfigManager::open_in(
            "config.toml",
            &ctx,
            Arc::new(ManualClock::new(1_800_000_000.0)),
            Arc::new(ManualTimers::new()),
        ))
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

fn save_secret(manager: &ConfigManager) {
    manager
        .set("notification.bark_device_key", json!(SECRET), true)
        .expect("set");
    // `set` only queues a save for three seconds later.
    manager.force_save().expect("save");
}

fn save_token(manager: &ConfigManager) {
    let Value::Object(updates) = json!({ "api_token": TOKEN }) else {
        unreachable!("an object literal");
    };
    manager
        .update_network_security_config(&updates, true, false)
        .expect("update");
}

// ---------------------------------------------------------------------------------------------
// 1. the default config file of the first run (`TestTheFirstRunConfigFile`)
// ---------------------------------------------------------------------------------------------

/// `test_a_file_copied_from_the_template_is_owner_only` for the masks 000, 022 and 077, and the
/// last assertion of `test_a_filesystem_that_refuses_chmod_never_stops_the_first_run`: the
/// manager that Python builds on a file system that refuses `chmod` still reads the template, so
/// the value of `notification.sound_volume` is the 80 of the template.
#[test]
fn a_file_made_from_the_template_is_owner_only() {
    for mask in [0o000, 0o022, 0o077] {
        let dir = tempfile::tempdir().expect("temp dir");
        let created = dir.path().join("config.toml");
        let manager = {
            let _umask = Umask::set(mask);
            Manager::open(&created)
        };

        assert_eq!(read(&created), TEMPLATE, "{mask:o}");
        assert_eq!(mode_of(&created), 0o600, "{mask:o}");
        assert_eq!(
            manager.0.get("notification.sound_volume"),
            Some(json!(80)),
            "{mask:o}"
        );
    }
}

/// `test_a_file_written_without_a_template_is_owner_only` (masks 000 and 022) and
/// `test_the_json_fallback_file_is_owner_only`. Python writes JSON when no template file is found
/// or when copying it fails. Rust embeds the template, so there is no missing file, and a failed
/// write of the template cannot be told from a failed write of the JSON, as both go to the same
/// path. The call that writes the JSON default is the same one that a path with another suffix
/// than `.toml` takes, so that path stands in: the file is JSON, not empty, and 0600.
#[test]
fn a_json_default_file_is_owner_only() {
    for mask in [0o000, 0o022] {
        let dir = tempfile::tempdir().expect("temp dir");
        let created = dir.path().join("config.json");
        {
            let _umask = Umask::set(mask);
            drop(Manager::open(&created));
        }

        let text = read(&created);
        assert!(!text.is_empty(), "{mask:o}");
        assert!(
            serde_json::from_str::<Value>(&text).is_ok(),
            "{mask:o}: JSON"
        );
        assert_eq!(mode_of(&created), 0o600, "{mask:o}");
    }
}

// ---------------------------------------------------------------------------------------------
// 2. a secret that is saved later
// ---------------------------------------------------------------------------------------------

/// `test_a_bark_key_saved_through_the_manager`
#[test]
fn a_bark_key_saved_through_the_manager() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let created = dir.path().join("config.toml");
    let manager = Manager::open(&created);

    save_secret(&manager.0);

    assert!(read(&created).contains(SECRET));
    assert_eq!(mode_of(&created), 0o600);
}

/// `test_an_api_token_saved_through_network_security`
#[test]
fn an_api_token_saved_through_network_security() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let created = dir.path().join("config.toml");
    let manager = Manager::open(&created);

    save_token(&manager.0);

    assert!(read(&created).contains(TOKEN));
    assert_eq!(mode_of(&created), 0o600);
}

// ---------------------------------------------------------------------------------------------
// 3. a file that already exists is left alone
// ---------------------------------------------------------------------------------------------

/// `test_saving_a_secret_keeps_the_mode_the_user_or_an_older_version_left` for 0644 and 0640
#[test]
fn saving_a_secret_keeps_the_mode_the_user_or_an_older_version_left() {
    let _umask = Umask::set(0o022);
    for existing in [0o644, 0o640] {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, TEMPLATE).expect("seed");
        chmod(&path, existing);
        let manager = Manager::open(&path);

        save_secret(&manager.0);
        save_token(&manager.0);

        let text = read(&path);
        assert!(
            text.contains(SECRET) && text.contains(TOKEN),
            "{existing:o}"
        );
        assert_eq!(mode_of(&path), existing, "{existing:o}");
    }
}

/// `test_just_loading_it_changes_nothing`
#[test]
fn just_loading_it_changes_nothing() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    fs::write(&path, TEMPLATE).expect("seed");
    chmod(&path, 0o664);

    let _manager = Manager::open(&path);

    assert_eq!(mode_of(&path), 0o664);
}

// ---------------------------------------------------------------------------------------------
// 4. the TOML file that the migration of a JSON file writes
// ---------------------------------------------------------------------------------------------

/// `test_the_toml_written_by_the_migration_is_owner_only` for `config.jsonc` and `config.json`
/// under the masks 000 and 022. The old file is only renamed, so it keeps its 0644.
#[test]
fn the_toml_written_by_the_migration_is_owner_only() {
    for name in ["config.jsonc", "config.json"] {
        for mask in [0o000, 0o022] {
            let dir = tempfile::tempdir().expect("temp dir");
            let old = dir.path().join(name);
            fs::write(
                &old,
                json!({ "notification": { "bark_device_key": SECRET } }).to_string(),
            )
            .expect("seed");
            chmod(&old, 0o644);
            let manager = {
                let _umask = Umask::set(mask);
                Manager::discover(&old)
            };

            let migrated = dir.path().join("config.toml");
            assert_eq!(manager.0.config_file(), migrated, "{name} {mask:o}");
            assert!(read(&migrated).contains(SECRET), "{name} {mask:o}");
            assert_eq!(mode_of(&migrated), 0o600, "{name} {mask:o}");
            assert_eq!(
                mode_of(&dir.path().join(format!("{name}.bak"))),
                0o644,
                "{name} {mask:o}: a rename leaves the old file alone"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 5. `backup_config()`: the JSON holds the api_token (`TestTheBackup`)
// ---------------------------------------------------------------------------------------------

/// `test_a_new_backup_with_the_api_token_is_owner_only`
#[test]
fn a_new_backup_with_the_api_token_is_owner_only() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = Manager::open(&dir.path().join("config.toml"));
    save_token(&manager.0);

    let backup = manager.0.backup_config(None).expect("backup");

    assert!(read(&backup).contains(TOKEN));
    assert_eq!(mode_of(&backup), 0o600);
}

/// `test_it_is_owner_only_under_umask_zero`
#[test]
fn a_backup_is_owner_only_under_umask_zero() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = Manager::open(&dir.path().join("config.toml"));
    let target = dir.path().join("elsewhere").join("backup.json");
    fs::create_dir(target.parent().expect("a parent")).expect("mkdir");

    let backup = {
        let _umask = Umask::set(0o000);
        manager.0.backup_config(Some(&target)).expect("backup")
    };

    assert_eq!(backup, target);
    assert_eq!(mode_of(&backup), 0o600);
}

/// `test_an_older_world_readable_backup_is_tightened_when_it_is_overwritten`: a backup is made
/// again on every call and carries the current secret, so overwriting it narrows it.
#[test]
fn an_older_world_readable_backup_is_tightened_when_it_is_overwritten() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = Manager::open(&dir.path().join("config.toml"));
    save_token(&manager.0);
    let old_backup = dir.path().join("config.toml.backup");
    fs::write(&old_backup, "{}").expect("seed");
    chmod(&old_backup, 0o644);

    let backup = manager.0.backup_config(None).expect("backup");

    assert_eq!(backup, old_backup);
    assert!(read(&backup).contains(TOKEN));
    assert_eq!(mode_of(&backup), 0o600);
}

/// `test_the_backup_still_restores`
#[test]
fn the_backup_still_restores() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = Manager::open(&dir.path().join("config.toml"));
    manager
        .0
        .set("notification.sound_volume", json!(33), true)
        .expect("set");
    manager.0.force_save().expect("save");
    let backup = manager.0.backup_config(None).expect("backup");
    manager
        .0
        .set("notification.sound_volume", json!(77), true)
        .expect("set");
    manager.0.force_save().expect("save");

    assert!(manager.0.restore_config(&backup));

    assert_eq!(manager.0.get("notification.sound_volume"), Some(json!(33)));
}

// ---------------------------------------------------------------------------------------------
// 6. notification_inflight.json: the title and the body of a notification not yet delivered
// ---------------------------------------------------------------------------------------------

fn in_flight_event() -> NotificationEvent {
    let mut event = NotificationEvent::new(
        "n-1",
        "in flight",
        "the channel has not answered yet",
        NotificationTrigger::Immediate,
        1_800_000_000.0,
    );
    let mut metadata = Map::new();
    metadata.insert("task_id".to_owned(), json!("t-1"));
    event.metadata = metadata;
    event
}

/// Python holds a notification in a blocking channel and reads the file while it waits. The
/// manager writes the file through `InflightStore::save` each time an event starts, so the
/// tests of the file call the store with an event. The wiring of the manager to the store is held
/// by `vectors_notify_manager`.
fn save_in_flight(dir: &Path) -> PathBuf {
    let store = InflightStore::new(Some(dir));
    store.save(&[in_flight_event()], 1_800_000_000.0);
    dir.join(FILE_NAME)
}

/// `test_the_file_with_the_notification_text_is_owner_only` for the masks 000 and 022
#[test]
fn the_file_with_the_notification_text_is_owner_only() {
    for mask in [0o000, 0o022] {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = {
            let _umask = Umask::set(mask);
            save_in_flight(dir.path())
        };

        let data: Value = serde_json::from_str(&read(&path)).expect("JSON");
        assert_eq!(
            data["events"][0]["message"], "the channel has not answered yet",
            "{mask:o}"
        );
        assert_eq!(mode_of(&path), 0o600, "{mask:o}");
    }
}

/// `test_no_temporary_file_is_left_behind`
#[test]
fn no_temporary_file_is_left_beside_the_inflight_file() {
    let dir = tempfile::tempdir().expect("temp dir");

    let path = save_in_flight(dir.path());

    assert!(path.exists());
    let mut temporary = path.clone().into_os_string();
    temporary.push(".tmp");
    assert!(!Path::new(&temporary).exists());
}

/// `test_a_world_readable_file_from_an_older_version_is_replaced_by_a_private_one`
#[test]
fn a_world_readable_inflight_file_from_an_older_version_is_replaced_by_a_private_one() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let stale = dir.path().join(FILE_NAME);
    fs::write(&stale, "{}").expect("seed");
    chmod(&stale, 0o644);

    let path = save_in_flight(dir.path());

    assert_eq!(path, stale);
    assert_eq!(mode_of(&path), 0o600);
}

/// `test_a_leftover_temporary_file_from_an_older_version_does_not_leak_its_mode`: an older
/// version was killed before the rename and left a 0644 `.tmp`. The next write reuses it and
/// renames it, so the mode has to be narrowed before the rename, not follow the old inode.
#[test]
fn a_leftover_temporary_file_from_an_older_version_does_not_leak_its_mode() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let leftover = dir.path().join(format!("{FILE_NAME}.tmp"));
    fs::write(&leftover, "{}").expect("seed");
    chmod(&leftover, 0o644);

    let path = save_in_flight(dir.path());

    assert_eq!(mode_of(&path), 0o600);
    assert!(!leftover.exists());
}

// ---------------------------------------------------------------------------------------------
// 7. the two small helpers (`TestTheHelpers`)
// ---------------------------------------------------------------------------------------------

/// A probe that records the steps and fails the ones that `fail` names.
#[derive(Debug)]
struct Watch {
    seen: Mutex<Vec<Step>>,
    modes_at_write: Mutex<Vec<u32>>,
    fail: Vec<(Step, io::ErrorKind)>,
}

impl Watch {
    fn new(fail: Vec<(Step, io::ErrorKind)>) -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
            modes_at_write: Mutex::new(Vec::new()),
            fail,
        }
    }

    fn steps(&self) -> Vec<Step> {
        self.seen.lock().expect("lock").clone()
    }
}

impl Probe for Watch {
    fn before(&self, step: Step, file: &Path) -> io::Result<()> {
        self.seen.lock().expect("lock").push(step);
        if step == Step::Write {
            self.modes_at_write
                .lock()
                .expect("lock")
                .push(mode_of(file));
        }
        match self.fail.iter().find(|(failing, _)| *failing == step) {
            Some((_, kind)) => Err(io::Error::from(*kind)),
            None => Ok(()),
        }
    }
}

/// `test_a_new_file_is_created_owner_only_whatever_the_umask`
#[test]
fn a_new_file_is_created_owner_only_whatever_the_umask() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("new.json");
    {
        let _umask = Umask::set(0o000);
        write_text_owner_only(&target, "żółć — 配置\n", false).expect("write");
    }

    assert_eq!(read(&target), "żółć — 配置\n");
    assert_eq!(mode_of(&target), 0o600);
}

/// `test_an_existing_file_is_rewritten_in_full_and_keeps_its_mode_by_default`
#[test]
fn an_existing_file_is_rewritten_in_full_and_keeps_its_mode_by_default() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("old.json");
    fs::write(&target, "x".repeat(500)).expect("seed");
    chmod(&target, 0o640);

    write_text_owner_only(&target, "short", false).expect("write");

    assert_eq!(read(&target), "short");
    assert_eq!(mode_of(&target), 0o640);
}

/// `test_tighten_existing_narrows_an_existing_file`
#[test]
fn tighten_existing_narrows_an_existing_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("old.json");
    fs::write(&target, "x").expect("seed");
    chmod(&target, 0o666);

    write_text_owner_only(&target, "y", true).expect("write");

    assert_eq!(mode_of(&target), 0o600);
}

/// `test_an_existing_file_is_tightened_before_the_first_byte_is_written`: when the write step
/// is reached the mode is already 0600, so the new content (the api token of a backup) never lies
/// in a wider file.
#[test]
fn an_existing_file_is_tightened_before_the_first_byte_is_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("old.json");
    fs::write(&target, "old").expect("seed");
    chmod(&target, 0o644);
    let probe = Watch::new(Vec::new());

    write_text_owner_only_probed(&target, "SECRET", true, Some(&probe)).expect("write");

    assert_eq!(
        *probe.modes_at_write.lock().expect("lock"),
        [0o600],
        "bytes would have been written into a wider file"
    );
    assert_eq!(read(&target), "SECRET");
}

/// `test_when_fchmod_fails_the_write_still_happens_and_the_path_is_tightened`, and
/// `test_without_fchmod_the_path_is_tightened_after_the_write`, where Windows has no `fchmod`.
/// A refused call and a call that does not exist both reach the helper as a failed step of the
/// open file, and the helper narrows the path after the write.
#[test]
fn when_the_open_file_cannot_be_narrowed_the_path_is_narrowed_after_the_write() {
    for (id, kind) in [
        ("fchmod refused", io::ErrorKind::PermissionDenied),
        ("no fchmod", io::ErrorKind::Unsupported),
    ] {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("old.json");
        fs::write(&target, "old").expect("seed");
        chmod(&target, 0o644);
        let probe = Watch::new(vec![(Step::TightenOpenFile, kind)]);

        write_text_owner_only_probed(&target, "SECRET", true, Some(&probe)).expect(id);

        assert_eq!(read(&target), "SECRET", "{id}");
        assert_eq!(mode_of(&target), 0o600, "{id}");
        assert_eq!(
            probe.steps(),
            [Step::TightenOpenFile, Step::Write, Step::TightenPath],
            "{id}: the path is narrowed after the write"
        );
    }
}

/// `test_restrict_to_owner_narrows_and_never_raises`, and the refusal of `chmod` in
/// `test_a_filesystem_that_refuses_chmod_never_stops_the_first_run`: `restrict_to_owner` returns
/// nothing, so no refusal can stop its caller, and a file that is gone is only a debug line.
#[test]
fn restrict_to_owner_narrows_and_never_raises() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("f");
    fs::write(&target, "x").expect("seed");
    chmod(&target, 0o666);

    restrict_to_owner(&target);
    restrict_to_owner(&dir.path().join("does-not-exist"));

    assert_eq!(mode_of(&target), 0o600);
}
