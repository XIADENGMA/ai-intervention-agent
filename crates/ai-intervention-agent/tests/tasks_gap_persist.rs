//! The snapshot file of the task queue: writers that overlap, a write that fails, and the order of
//! the steps of one write.
//!
//! Every change of the queue ends in a write of `tasks.json`. A writer that took its snapshot early
//! and is slow to rename it must not replace the file after a writer with a newer snapshot. The file
//! would go back in time, and the next start would restore the stale one.
//!
//! Locks `tests/test_task_queue_persist_serialized_r834.py` and
//! `tests/test_task_queue_persist_fsync.py::TestPersistFsyncContract`. The two
//! `TestPersistStructure` cases of r834 read the source for the lock. Here the first two tests fail
//! when the lock is taken out, which is the behavior that the source reading stands for. The three
//! cases of `TestPersistAtomicWriteParity` read the source of the Python modules and have no
//! counterpart.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::tasks::{NewTask, TaskQueue, TaskResult, TaskStatus};
use serde_json::{Value, json};

/// A prompt just under the limit of the queue (10 MiB). A write of a few of them takes far longer
/// than a write of a small file, so a slow writer is still busy when a fast one has come and gone.
const BIG_PROMPT_BYTES: usize = 10 * 1024 * 1024 - 1024;

fn queue_at(path: &Path, max_tasks: usize) -> Arc<TaskQueue> {
    Arc::new(TaskQueue::new(
        max_tasks,
        Some(path.to_path_buf()),
        Arc::new(SystemClock::new()),
    ))
}

fn answer() -> TaskResult {
    match json!({"user_input": "done", "selected_options": [], "images": []}) {
        Value::Object(map) => map,
        _ => unreachable!("a JSON object literal"),
    }
}

/// The ids that the file holds, none when there is no file.
fn ids_on_disk(path: &Path) -> BTreeSet<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return BTreeSet::new();
    };
    let data: Value = serde_json::from_str(&text).expect("the file is whole JSON");
    data["tasks"]
        .as_array()
        .expect("tasks")
        .iter()
        .map(|task| task["task_id"].as_str().expect("an id").to_owned())
        .collect()
}

/// The tasks that wait for an answer.
fn ids_in_memory(queue: &TaskQueue) -> BTreeSet<String> {
    queue
        .get_all_tasks_with_stats()
        .0
        .iter()
        .filter(|task| task.status != TaskStatus::Completed)
        .map(|task| task.task_id.clone())
        .collect()
}

fn temp_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .expect("read the directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "tmp"))
        .collect()
}

/// Waits until a writer has made its temporary file, which is when it has taken its snapshot.
fn wait_for_a_write_in_progress(dir: &Path) {
    let started = Instant::now();
    while temp_files(dir).is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no write began in thirty seconds"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

/// Locks `TestStaleSnapshotNeverWins::test_slow_first_writer_does_not_overwrite_the_newer_snapshot`
/// of r834. Python stalls the first writer at two points with a hook. Rust has no hook, so the
/// first writer is slow because its snapshot is big, and the newer snapshot is the one that the
/// answer to the big task leaves empty.
#[test]
fn a_slow_writer_does_not_put_the_file_back_in_time() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("tasks.json");
    let queue = queue_at(&path, 10);
    let slow = {
        let queue = Arc::clone(&queue);
        thread::spawn(move || {
            let prompt = "x".repeat(BIG_PROMPT_BYTES);
            queue.add_task(NewTask::new("big", &prompt)).expect("add");
        })
    };
    // The first writer holds a snapshot with the big task. The task is answered while it writes,
    // so the next snapshot has nothing in it, and it is the one that must be on disk at the end.
    wait_for_a_write_in_progress(dir.path());
    queue.complete_task("big", answer()).expect("complete");
    slow.join().expect("the writer finished");

    assert_eq!(ids_in_memory(&queue), BTreeSet::new());
    assert_eq!(
        ids_on_disk(&path),
        BTreeSet::new(),
        "the file kept the stale snapshot"
    );
    assert!(
        temp_files(dir.path()).is_empty(),
        "no temporary file is left"
    );
}

/// Locks `TestStaleSnapshotNeverWins::test_every_writer_blocked_behind_one_stalled_writer_still_lands`
/// of r834.
#[test]
fn every_writer_that_waits_behind_a_slow_one_lands() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("tasks.json");
    let queue = queue_at(&path, 10);
    let slow = {
        let queue = Arc::clone(&queue);
        thread::spawn(move || {
            let prompt = "x".repeat(BIG_PROMPT_BYTES);
            queue.add_task(NewTask::new("t0", &prompt)).expect("add");
        })
    };
    wait_for_a_write_in_progress(dir.path());
    let others: Vec<_> = (1..5)
        .map(|number| {
            let queue = Arc::clone(&queue);
            thread::spawn(move || {
                queue
                    .add_task(NewTask::new(format!("t{number}"), "small"))
                    .expect("add");
            })
        })
        .collect();
    // The big task is answered at once, so that every snapshot after it is small and the writers
    // behind the slow one are quick.
    queue.complete_task("t0", answer()).expect("complete");
    slow.join().expect("the slow writer finished");
    for other in others {
        other.join().expect("a writer finished");
    }

    let want: BTreeSet<String> = (1..5).map(|number| format!("t{number}")).collect();
    assert_eq!(ids_on_disk(&path), want);
    assert_eq!(ids_in_memory(&queue), want);
}

/// Other writers that sync files in the same directory, so that the disk answers at uneven times.
fn noisy_disk(dir: &Path, stop: &Arc<AtomicBool>) -> Vec<thread::JoinHandle<()>> {
    (0..2)
        .map(|number| {
            let file = dir.join(format!("noise-{number}.bin"));
            let stop = Arc::clone(stop);
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    if fs::write(&file, vec![number as u8; 64 * 1024]).is_ok()
                        && let Ok(handle) = fs::File::open(&file)
                    {
                        let _ = handle.sync_all();
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            })
        })
        .collect()
}

/// Locks `TestConcurrentChurnEndsConsistent::test_file_matches_memory_after_concurrent_adds_and_completions`
/// of r834.
#[test]
fn the_file_matches_memory_after_concurrent_adds_and_answers() {
    let dir = tempfile::tempdir().expect("temp dir");
    let noise_dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("tasks.json");
    // Room for every task that the workers add, so that no add is refused.
    let queue = queue_at(&path, 100);
    let stop = Arc::new(AtomicBool::new(false));
    let noise = noisy_disk(noise_dir.path(), &stop);

    let workers: Vec<_> = (0..6_u64)
        .map(|worker| {
            let queue = Arc::clone(&queue);
            thread::spawn(move || {
                let mut seed = 0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(worker + 1);
                for step in 0..12 {
                    let id = format!("w{worker}-{step}");
                    queue
                        .add_task(NewTask::new(&id, format!("prompt {id}")))
                        .expect("add");
                    // A xorshift step decides which tasks are answered, the same for every run.
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    if seed % 10 < 4 {
                        queue.complete_task(&id, answer()).expect("complete");
                    }
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("a worker finished");
    }
    stop.store(true, Ordering::SeqCst);
    for handle in noise {
        handle.join().expect("a noise writer finished");
    }

    assert_eq!(ids_on_disk(&path), ids_in_memory(&queue));
    assert!(
        temp_files(dir.path()).is_empty(),
        "no temporary file is left"
    );
}

#[cfg(unix)]
/// Locks `TestPersistFsyncContract::test_fsync_failure_does_not_replace` as far as the disk can be
/// made to fail from a test: the temporary file cannot be made, and the old file stays whole. The
/// failure of `sync_all` itself needs a tracer, so the next test reads that every step returns on
/// failure before the rename.
#[test]
fn a_write_that_fails_leaves_the_old_file_as_it_was() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("tasks.json");
    let queue = queue_at(&path, 10);
    queue.add_task(NewTask::new("t1", "hello")).expect("add");
    let before = fs::read(&path).expect("the first write made the file");
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).expect("lock the directory");
    // A user who may write anywhere (root) cannot make this write fail.
    let can_still_write = fs::write(dir.path().join("probe"), b"x").is_ok();

    let added = queue.add_task(NewTask::new("t2", "world"));

    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("unlock");
    if can_still_write {
        return;
    }
    assert!(
        added.is_ok(),
        "the queue goes on when the disk does not take the write"
    );
    assert_eq!(fs::read(&path).expect("the old file"), before);
    assert!(
        temp_files(dir.path()).is_empty(),
        "no temporary file is left"
    );
}

/// The text of the function that starts with `signature` in `source`.
fn function_in<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` is missing"));
    let rest = &source[start..];
    let end = rest.find("\n}\n").map_or(rest.len(), |end| end + 3);
    &rest[..end]
}

/// The steps of a write, in the order of the statements: the data is written, flushed and synced
/// (the sync is the call of `flush_to_disk`, which a test can watch through a probe), and only
/// then does the rename make the name point at it. A rename before the sync leaves an
/// empty file after a power cut. No test can see the order of the calls to the disk without a
/// tracer, so it is read from the text, as the Python test reads it. Locks
/// `TestPersistFsyncContract::test_persist_calls_fsync_before_replace` and
/// `test_persist_calls_flush_before_fsync` of the fsync file, and the part of
/// `test_fsync_failure_does_not_replace` that no disk fault is needed for: each step is a
/// statement that ends in `?`, so a failure returns before the rename.
///
/// The queue writes through the writer of `config/files.rs`, as `test_atomic_write_single_home_r844`
/// asks, so that one function is read. `config_atomic_write.rs` holds the order of the calls that a
/// probe sees and the check that the queue keeps no copy.
#[test]
fn the_data_is_flushed_and_synced_before_the_rename() {
    let sources = [("config/files.rs", include_str!("../src/config/files.rs"))];
    for (name, source) in sources {
        let body = function_in(source, "fn atomic_write_text");
        let position = |token: &str| {
            body.find(token)
                .unwrap_or_else(|| panic!("{name}: `{token}` is missing"))
        };
        let steps = [
            position(".write_all("),
            position(".flush()"),
            position("flush_to_disk("),
            position(".persist("),
        ];
        assert!(
            steps.windows(2).all(|pair| pair[0] < pair[1]),
            "{name}: write, flush, sync and rename are out of order: {steps:?}"
        );
        for token in [".write_all(", ".flush()", "flush_to_disk("] {
            let from = position(token);
            let statement = &body[from..from + body[from..].find(';').expect("a statement")];
            assert!(
                statement.ends_with('?'),
                "{name}: a failure of `{token}` must leave before the rename: `{statement}`"
            );
        }
        // The helper is where the data goes to the disk, with a probe and without one.
        let helper = function_in(source, "fn flush_to_disk");
        assert!(
            helper.contains(".sync_all()") && helper.contains("probe.sync(file)"),
            "{name}: `flush_to_disk` must sync the file, through the probe when there is one"
        );
    }
}
