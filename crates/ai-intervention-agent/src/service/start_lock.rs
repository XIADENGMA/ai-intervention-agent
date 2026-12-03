//! The lock that makes MCP processes start the Web UI one by one.
//!
//! Two IDE windows can ask for a Web UI in the same second while none runs. Without a lock both
//! start one: the second port probe collides with the first, or the second Web UI loses the port
//! and exits while the first does not answer yet. With the lock the second process waits, then
//! finds the Web UI that the first one started and uses it.
//!
//! It is a help and not a requirement. When the file cannot be locked (no such directory, a file
//! system without locks) or the other start takes longer than the wait, the caller goes on
//! without the lock.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use tokio::time::{Instant, sleep};

use super::MANAGER_LOGGER;
use super::spawn::os_error_text;

/// How long one MCP process waits for another one that is starting the Web UI. A start takes up
/// to 15 seconds, so 20 seconds sees the other start through.
pub const WAIT: Duration = Duration::from_secs(20);

/// How often a waiting process tries the lock again.
pub const POLL: Duration = Duration::from_millis(50);

/// How a process waits for the lock. A test shortens both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockTiming {
    pub wait: Duration,
    pub poll: Duration,
}

impl Default for LockTiming {
    fn default() -> Self {
        Self {
            wait: WAIT,
            poll: POLL,
        }
    }
}

/// `_start_lock_file`: the file beside `config.toml`, with the port in its name. A Web UI on
/// another port is another Web UI.
pub fn lock_path(config_file: &Path, port: i64) -> PathBuf {
    // The parent of a root is the root, as `pathlib` has it. A bare name has the current directory.
    let parent = config_file.parent().unwrap_or(if config_file.has_root() {
        config_file
    } else {
        Path::new("")
    });
    // `pathlib` writes a path without its `.` parts and its doubled slashes: `./a/./b` is `a/b`.
    // `components` drops the doubled slashes and the inner dots, and keeps a dot at the start.
    let mut path: PathBuf = parent
        .components()
        .filter(|part| !matches!(part, Component::CurDir))
        .collect();
    path.push(format!(".web-ui-start-{port}.lock"));
    path
}

/// The lock, held for as long as this value lives. The system lets it go when the file is
/// closed, and when the process ends even by `kill -9`, so a crashed process never leaves one
/// behind. The file is not inherited by the Web UI that is started under the lock: std opens
/// every file with close-on-exec, and a Web UI that lives for hours must not keep the lock.
#[derive(Debug)]
pub struct StartLock {
    file: File,
}

impl Drop for StartLock {
    fn drop(&mut self) {
        // Closing the file lets go. Unlocking at once keeps the window short on a system that
        // keeps a descriptor open a moment longer.
        let _ = self.file.unlock();
    }
}

/// Why the lock file could not be locked, with the words that Python gives: the operating system
/// error, and the path that it names when it names one.
#[derive(Debug, thiserror::Error)]
#[error("{text}")]
pub struct LockError {
    text: String,
    #[source]
    source: io::Error,
}

impl LockError {
    fn new(source: io::Error, path: Option<&Path>) -> Self {
        Self {
            text: os_error_text(&source, path),
            source,
        }
    }
}

/// `Path.mkdir(parents=True, exist_ok=True)`. On failure, the directory that could not be made.
fn make_dirs(path: &Path) -> Result<(), (io::Error, PathBuf)> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }
    let settle = |error: io::Error| {
        // `exist_ok` forgives any error when the path is a directory by now.
        if path.is_dir() {
            Ok(())
        } else {
            Err((error, path.to_path_buf()))
        }
    };
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => match path.parent() {
            Some(parent) if parent != path => {
                make_dirs(parent)?;
                fs::create_dir(path).or_else(settle)
            }
            _ => Err((error, path.to_path_buf())),
        },
        Err(error) => settle(error),
    }
}

fn open(path: &Path) -> Result<File, LockError> {
    if let Some(parent) = path.parent() {
        make_dirs(parent).map_err(|(error, made)| LockError::new(error, Some(&made)))?;
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A link at the path is not followed: the file that it names is not ours to open.
        let no_follow = i32::try_from(rustix::fs::OFlags::NOFOLLOW.bits()).unwrap_or(0);
        options.mode(0o600).custom_flags(no_follow);
    }
    options
        .open(path)
        .map_err(|error| LockError::new(error, Some(path)))
}

/// `_try_lock`: take the exclusive lock if nobody holds it. `Ok(false)` when another holds it.
/// An error means that the file system cannot lock at all.
fn try_lock(file: &File) -> Result<bool, LockError> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        // Python treats a refused lock (`PermissionError`) as one that is held.
        Err(TryLockError::Error(error)) if error.kind() == io::ErrorKind::PermissionDenied => {
            Ok(false)
        }
        Err(TryLockError::Error(error)) => Err(LockError::new(error, None)),
    }
}

/// `_take_file_lock`: wait up to `timing.wait` for the exclusive lock on `path`. `Ok(None)` when
/// it was not free in time. The lock is tried once before the time is looked at.
pub async fn take(path: &Path, timing: LockTiming) -> Result<Option<StartLock>, LockError> {
    take_with(path, timing, try_lock).await
}

/// [`take`] with the operation that tries the lock given. A test plays a file system that cannot
/// lock with it: no real file system on every system refuses, and Python's test patches the same
/// function.
async fn take_with(
    path: &Path,
    timing: LockTiming,
    mut try_lock: impl FnMut(&File) -> Result<bool, LockError>,
) -> Result<Option<StartLock>, LockError> {
    let file = open(path)?;
    let deadline = Instant::now() + timing.wait;
    while !try_lock(&file)? {
        if Instant::now() >= deadline {
            return Ok(None);
        }
        sleep(timing.poll).await;
    }
    Ok(Some(StartLock { file }))
}

/// The line that says a wait ran out. The number of seconds has no decimals, and a half goes to
/// the even number, as in Python's `:.0f`.
pub fn wait_ran_out_text(wait: Duration) -> String {
    format!(
        "另一个 MCP 进程启动 Web UI 超过 {:.0} 秒还没有结束，这里不再等它，自己继续启动",
        wait.as_secs_f64()
    )
}

/// `_one_mcp_process_starts_the_web_ui`: the lock for the start of one Web UI, or `None` when the
/// start goes on without it. The cause is logged as Python logs it.
pub async fn one_mcp_process_starts(
    path: Option<&Path>,
    port: i64,
    timing: LockTiming,
) -> Option<StartLock> {
    one_mcp_process_starts_with(path, port, timing, try_lock).await
}

async fn one_mcp_process_starts_with(
    path: Option<&Path>,
    port: i64,
    timing: LockTiming,
    try_lock: impl FnMut(&File) -> Result<bool, LockError>,
) -> Option<StartLock> {
    let path = path?;
    match take_with(path, timing, try_lock).await {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            crate::warning_once!(
                target: MANAGER_LOGGER,
                format!("start-lock-wait:{port}"),
                "{}",
                wait_ran_out_text(timing.wait)
            );
            None
        }
        Err(error) => {
            tracing::debug!(
                target: MANAGER_LOGGER,
                "无法锁住启动锁文件 {}（已忽略，不加锁继续）: {error}",
                path.display()
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quick() -> LockTiming {
        LockTiming {
            wait: Duration::from_millis(150),
            poll: Duration::from_millis(5),
        }
    }

    #[test]
    fn the_lock_file_sits_beside_the_config_file_and_names_the_port() {
        assert_eq!(
            lock_path(Path::new("/home/a/.config/ai/config.toml"), 8080),
            Path::new("/home/a/.config/ai/.web-ui-start-8080.lock")
        );
        assert_eq!(
            lock_path(Path::new("config.toml"), 1),
            Path::new(".web-ui-start-1.lock")
        );
        assert_eq!(
            lock_path(Path::new("/"), 9),
            Path::new("/.web-ui-start-9.lock")
        );
    }

    #[tokio::test]
    async fn a_free_lock_is_taken_and_its_directory_is_made() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("deep").join("er").join("start.lock");
        let lock = take(&path, quick()).await.expect("no error");
        assert!(lock.is_some());
        assert!(path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[tokio::test]
    async fn a_held_lock_is_waited_for_and_then_given_up() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("start.lock");
        let held = take(&path, quick()).await.expect("no error");
        assert!(held.is_some());
        let started = Instant::now();
        let second = take(&path, quick()).await.expect("no error");
        assert!(second.is_none());
        assert!(started.elapsed() >= Duration::from_millis(150));
    }

    #[tokio::test]
    async fn a_lock_that_is_let_go_goes_to_the_one_that_waits() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("start.lock");
        let held = take(&path, quick()).await.expect("no error");
        let patient = LockTiming {
            wait: Duration::from_secs(10),
            poll: Duration::from_millis(5),
        };
        let waiter = {
            let path = path.clone();
            tokio::spawn(async move { take(&path, patient).await })
        };
        sleep(Duration::from_millis(60)).await;
        assert!(!waiter.is_finished());
        drop(held);
        let got = waiter.await.expect("joined").expect("no error");
        assert!(got.is_some());
    }

    #[tokio::test]
    async fn the_lock_is_tried_once_even_when_the_wait_is_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("start.lock");
        let none = LockTiming {
            wait: Duration::ZERO,
            poll: Duration::from_millis(5),
        };
        assert!(take(&path, none).await.expect("no error").is_some());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_at_the_path_is_not_followed() {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("target");
        fs::write(&target, "mine").expect("write");
        let path = dir.path().join("start.lock");
        std::os::unix::fs::symlink(&target, &path).expect("symlink");
        let error = take(&path, quick()).await.expect_err("a link is refused");
        let text = error.to_string();
        assert!(text.starts_with("[Errno "), "{text}");
        assert!(text.contains("symbolic links"), "{text}");
        assert!(text.ends_with(&format!(": '{}'", path.display())), "{text}");
        assert_eq!(fs::read_to_string(&target).expect("read"), "mine");
    }

    #[tokio::test]
    async fn no_path_means_no_lock_and_no_noise() {
        assert!(one_mcp_process_starts(None, 8080, quick()).await.is_none());
    }

    /// A file system that refuses every lock, such as a network share. Python's tests patch
    /// `_try_lock` to raise `ENOLCK`.
    fn no_locks(_: &File) -> Result<bool, LockError> {
        Err(LockError::new(
            io::Error::from(io::ErrorKind::Unsupported),
            None,
        ))
    }

    /// A long wait and a long pause: a caller that waits for a lock that never comes is slow.
    fn patient() -> LockTiming {
        LockTiming {
            wait: Duration::from_secs(5),
            poll: Duration::from_secs(5),
        }
    }

    #[tokio::test]
    async fn a_file_system_that_cannot_lock_is_an_error_and_is_not_waited_for() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut tried = 0;
        let started = Instant::now();
        let outcome = take_with(&dir.path().join("start.lock"), patient(), |file| {
            tried += 1;
            no_locks(file)
        })
        .await;
        assert!(outcome.is_err());
        assert_eq!(tried, 1, "no second try");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn a_file_system_without_locks_lets_the_start_go_on_at_once() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("start.lock");
        let started = Instant::now();
        let lock = one_mcp_process_starts_with(Some(&path), 1, patient(), no_locks).await;
        assert!(lock.is_none());
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
