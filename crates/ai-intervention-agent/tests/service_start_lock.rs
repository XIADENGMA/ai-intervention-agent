//! The start lock between processes, and the lines that the manager logs about it.
//!
//! A lock that only works inside one process is of no use: the point is that the MCP processes of
//! several IDE windows start the Web UI one by one. The first test starts a second process, in
//! which the test binary holds the lock, and checks that this process cannot take it and takes
//! it as soon as the other one dies, even by SIGKILL.

mod service_support;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use ai_intervention_agent::service::start_lock::{
    LockTiming, lock_path, one_mcp_process_starts, take,
};
use serde_json::json;
use service_support::{MANAGER, capture_lines, taken};

const HOLDER: &str = "AIIA_TEST_START_LOCK_HOLDER";

fn quick() -> LockTiming {
    LockTiming {
        wait: Duration::from_millis(150),
        poll: Duration::from_millis(5),
    }
}

/// The other process. It does nothing when the test binary runs on its own.
#[test]
fn start_lock_holder_process() {
    let Ok(path) = std::env::var(HOLDER) else {
        return;
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime");
    let lock = runtime
        .block_on(take(Path::new(&path), LockTiming::default()))
        .expect("no error");
    assert!(lock.is_some(), "the holder could not take the lock");
    println!("holder: locked");
    // The test kills this process. A minute is a limit for the case that the test failed first.
    for _ in 0..60 {
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[tokio::test]
async fn another_process_holds_the_lock_until_it_dies() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = lock_path(&dir.path().join("config.toml"), 18_080);
    let mut holder = Command::new(std::env::current_exe().expect("this binary"))
        .args([
            "--exact",
            "start_lock_holder_process",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HOLDER, &path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the holder");
    let reader = BufReader::new(holder.stdout.take().expect("piped"));
    let mut locked = false;
    for line in reader.lines() {
        if line.expect("a line").contains("holder: locked") {
            locked = true;
            break;
        }
    }
    assert!(locked, "the holder never said that it holds the lock");

    assert!(take(&path, quick()).await.expect("no error").is_none());

    holder.kill().expect("kill the holder");
    holder.wait().expect("reaped");
    assert!(take(&path, quick()).await.expect("no error").is_some());
}

#[tokio::test]
async fn a_start_that_waits_too_long_is_named_once_and_goes_on_without_the_lock() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = lock_path(&dir.path().join("config.toml"), 18_081);
    let held = take(&path, quick()).await.expect("no error");
    assert!(held.is_some());
    let (lines, _guard) = capture_lines(&[MANAGER]);
    let timing = LockTiming {
        wait: Duration::from_millis(40),
        poll: Duration::from_millis(5),
    };
    assert!(
        one_mcp_process_starts(Some(&path), 18_081, timing)
            .await
            .is_none()
    );
    assert_eq!(
        taken(&lines),
        json!([[
            "warning",
            "另一个 MCP 进程启动 Web UI 超过 0 秒还没有结束，这里不再等它，自己继续启动",
            "start-lock-wait:18081"
        ]])
    );
}

#[tokio::test]
async fn the_wait_is_named_in_whole_seconds() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = lock_path(&dir.path().join("config.toml"), 18_082);
    let held = take(&path, quick()).await.expect("no error");
    assert!(held.is_some());
    let (lines, _guard) = capture_lines(&[MANAGER]);
    let timing = LockTiming {
        wait: Duration::from_secs(1),
        poll: Duration::from_millis(20),
    };
    assert!(
        one_mcp_process_starts(Some(&path), 18_082, timing)
            .await
            .is_none()
    );
    assert_eq!(
        taken(&lines)[0][1],
        json!("另一个 MCP 进程启动 Web UI 超过 1 秒还没有结束，这里不再等它，自己继续启动")
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_locked_is_ignored_with_a_debug_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    // A file where the directory should be: the directory cannot be made.
    let blocker = dir.path().join("not-a-dir");
    std::fs::write(&blocker, "a file").expect("write");
    let path = blocker.join("sub").join(".web-ui-start-1.lock");
    let (lines, _guard) = capture_lines(&[MANAGER]);
    assert!(
        one_mcp_process_starts(Some(&path), 1, quick())
            .await
            .is_none()
    );
    let seen = taken(&lines);
    assert_eq!(seen.as_array().expect("lines").len(), 1, "{seen}");
    let line = seen[0].as_array().expect("a line");
    assert_eq!(line[0], json!("debug"));
    let text = line[1].as_str().expect("text");
    assert!(
        text.starts_with(&format!(
            "无法锁住启动锁文件 {}（已忽略，不加锁继续）: [Errno ",
            path.display()
        )),
        "{text}"
    );
    assert!(
        text.ends_with(&format!(": '{}'", blocker.join("sub").display())),
        "{text}"
    );
}

#[tokio::test]
async fn no_lock_file_means_no_line() {
    let (lines, _guard) = capture_lines(&[MANAGER]);
    assert!(one_mcp_process_starts(None, 1, quick()).await.is_none());
    assert_eq!(taken(&lines), json!([]));
}
