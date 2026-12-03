//! A read-only install directory does not stop the server from starting. The Python tests are
//! `tests/test_read_only_package_dir_r755.py` (8 cases).
//!
//! The queue snapshot and the log of the Web UI live in folders that the process may not be allowed
//! to make. Python patches `logger.warning` of the module and counts its calls. Here a capture of
//! the logger reads the lines, so a line that reaches the log at another level than `warning`
//! does not count as one.
//!
//! Where each case is locked:
//!
//! - `test_a_snapshot_folder_that_cannot_be_created_leaves_a_working_queue`:
//!   `a_snapshot_folder_that_cannot_be_created_leaves_a_working_queue`.
//! - `test_a_read_only_snapshot_folder_is_noticed_once_and_not_on_every_write`:
//!   `a_read_only_snapshot_folder_is_noticed_once_and_not_on_every_write`. Python skips it for the
//!   super user, who may write to any folder. The test finds out the same way: it makes a file in the
//!   folder it just closed, and returns when that works.
//! - `test_a_writable_snapshot_folder_still_persists`:
//!   `a_writable_snapshot_folder_still_persists`.
//! - `test_the_global_queue_is_built_even_when_its_default_path_is_unusable`:
//!   `the_queue_of_the_web_ui_is_built_even_when_its_data_folder_is_unusable`. The Rust Web UI has
//!   no global queue to patch. It makes its queue with `TaskQueue::in_data_dir` (`web::run`), so the
//!   test builds the queue that way on a folder that cannot be made.
//! - `test_no_log_path_when_the_logs_folder_cannot_be_created`:
//!   `no_log_path_when_the_logs_folder_cannot_be_created`.
//! - `test_the_log_path_of_a_writable_folder_is_created`:
//!   `the_log_path_of_a_writable_folder_is_created`.
//! - `test_the_web_ui_starts_when_there_is_nowhere_to_write_its_log`:
//!   `the_web_ui_starts_when_there_is_nowhere_to_write_its_log`.
//! - `test_the_web_ui_log_goes_to_the_log_file_when_it_can_be_written`:
//!   `the_web_ui_log_goes_to_the_log_file_when_it_can_be_written`.

#![cfg(unix)]

mod service_gap_support;
mod service_support;

use std::fs;
use std::num::NonZeroU16;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::service::spawn::web_ui_log_path;
use ai_intervention_agent::service::version::own_version;
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use serde_json::Value;
use service_gap_support::{Rig, config_for};
use service_support::world::{FakeSpawner, Script, free_port};
use service_support::{MANAGER, capture_lines, taken};
use tempfile::TempDir;

/// The logger of the queue: a module path is the target of its lines.
static QUEUE: &[&str] = &["ai_intervention_agent::tasks::queue"];
static SERVICE: &[&str] = &[MANAGER];

/// `blocked_path(tmp_path)`: a snapshot path whose folder cannot be made, whoever runs the test,
/// because a file sits where the folder belongs.
fn blocked_path(dir: &TempDir) -> PathBuf {
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "not a folder").expect("the file that blocks the folder");
    blocker.join("data").join("tasks.json")
}

fn queue_on(path: PathBuf) -> TaskQueue {
    TaskQueue::new(3, Some(path), Arc::new(SystemClock::new()))
}

/// `add_one_task`: the queue takes a task and gives it back.
fn add_one_task(queue: &TaskQueue) {
    let task = NewTask {
        auto_resubmit_timeout: 60,
        ..NewTask::new("t1", "hello")
    };
    queue.add_task(task).expect("the queue took the task");
    assert!(queue.get_task("t1").is_some());
}

fn warnings(lines: &Value) -> Vec<&Value> {
    lines
        .as_array()
        .expect("a list of lines")
        .iter()
        .filter(|line| line[0] == "warning")
        .collect()
}

#[test]
fn a_snapshot_folder_that_cannot_be_created_leaves_a_working_queue() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (lines, _guard) = capture_lines(QUEUE);

    let queue = queue_on(blocked_path(&dir));

    assert_eq!(queue.persist_path(), None);
    add_one_task(&queue);
    assert_eq!(warnings(&taken(&lines)).len(), 1);
}

/// Puts the folder back to what a temporary directory can remove, whatever the test did.
struct Reopen(PathBuf);

impl Drop for Reopen {
    fn drop(&mut self) {
        // A folder that stays closed would only be left behind in the temporary directory.
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
    }
}

#[test]
fn a_read_only_snapshot_folder_is_noticed_once_and_not_on_every_write() {
    let dir = tempfile::tempdir().expect("temp dir");
    let data = dir.path().join("data");
    fs::create_dir(&data).expect("the folder");
    fs::set_permissions(&data, fs::Permissions::from_mode(0o500)).expect("close the folder");
    let _reopen = Reopen(data.clone());
    if fs::write(data.join("probe"), "x").is_ok() {
        eprintln!("skipped: this user writes to a folder that is closed to it");
        return;
    }
    let (lines, _guard) = capture_lines(QUEUE);

    let queue = queue_on(data.join("tasks.json"));
    assert_eq!(queue.persist_path(), None);
    add_one_task(&queue);

    assert_eq!(warnings(&taken(&lines)).len(), 1);
    assert_eq!(fs::read_dir(&data).expect("read the folder").count(), 0);
}

#[test]
fn a_writable_snapshot_folder_still_persists() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data").join("tasks.json");

    let queue = queue_on(path.clone());

    assert_eq!(queue.persist_path(), Some(path.as_path()));
    add_one_task(&queue);
    assert!(path.is_file());
}

#[test]
fn the_queue_of_the_web_ui_is_built_even_when_its_data_folder_is_unusable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let data_folder = blocked_path(&dir)
        .parent()
        .map(Path::to_path_buf)
        .expect("the folder of the snapshot");
    let _quiet = capture_lines(QUEUE);

    let queue = TaskQueue::in_data_dir(
        3,
        &data_folder,
        NonZeroU16::new(18755),
        Arc::new(SystemClock::new()),
    );

    assert_eq!(queue.persist_path(), None);
    add_one_task(&queue);
}

#[test]
fn no_log_path_when_the_logs_folder_cannot_be_created() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join("logs"), "not a folder").expect("the file that blocks the folder");
    let (lines, _guard) = capture_lines(SERVICE);

    assert_eq!(web_ui_log_path(dir.path()), None);

    assert_eq!(warnings(&taken(&lines)).len(), 1);
}

#[test]
fn the_log_path_of_a_writable_folder_is_created() {
    let dir = tempfile::tempdir().expect("temp dir");

    let path = web_ui_log_path(dir.path()).expect("a log path");

    assert_eq!(path, dir.path().join("logs").join("web_ui.log"));
    assert!(path.parent().is_some_and(Path::is_dir));
}

/// `start_with_package_dir`: one start on a provider whose data folder is `prepare` of the test,
/// with a Web UI that comes up. The rig is returned with the number of warnings of the start.
async fn start_with_package_dir(
    prepare: impl FnOnce(&Path),
) -> (Rig, Arc<FakeSpawner>, u16, usize) {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = Rig::new(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &spawner,
        |_timing| {},
    );
    prepare(rig.dir.path());
    rig.start().await.expect("the start");
    let warned = rig.said().warnings().len();
    (rig, spawner, port, warned)
}

#[tokio::test]
async fn the_web_ui_starts_when_there_is_nowhere_to_write_its_log() {
    let (rig, spawner, port, warned) = start_with_package_dir(|folder| {
        fs::write(folder.join("logs"), "not a folder").expect("the file that blocks the folder");
    })
    .await;

    let launched = spawner.launched();
    assert_eq!(launched.len(), 1, "one process was started");
    assert!(
        !launched[0].has_log,
        "the standard error was not thrown away"
    );
    assert_eq!(warned, 1, "one warning for the folder");
    rig.end_the_web_ui(port).await;
}

#[tokio::test]
async fn the_web_ui_log_goes_to_the_log_file_when_it_can_be_written() {
    let (rig, spawner, port, _) = start_with_package_dir(|_| {}).await;

    let launched = spawner.launched();
    assert_eq!(launched.len(), 1, "one process was started");
    assert!(launched[0].has_log, "the standard error was thrown away");
    assert!(rig.dir.path().join("logs").join("web_ui.log").is_file());
    rig.end_the_web_ui(port).await;
}
