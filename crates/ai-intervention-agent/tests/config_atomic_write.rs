//! The one writer of whole files, and the files that go through it.
//!
//! Locks `tests/test_atomic_write_single_home_r844.py` and
//! `tests/test_atomic_write_windows_busy_file.py`.
//!
//! Python patches `os.fsync`, `os.replace` and `os.fchmod` to see the order of the calls and to
//! make one of them fail. Rust has no module to patch, so `files::atomic_write_text` takes an
//! optional `Probe` that hears each step before it happens and may fail it. A probe also stands in
//! for Windows: no Windows runner exists, so the test names the error codes that Windows raises.
//!
//! What has no Rust form is named at the test that stands in for it: a lone surrogate cannot be a
//! `str`, a cleanup cannot return an error from `Drop`, and the AST checks of the one-home class
//! are replaced by a read of the sources.

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::sync::MutexGuard;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

#[cfg(unix)]
use ai_intervention_agent::clock::SystemClock;
#[cfg(unix)]
use ai_intervention_agent::config::ConfigManager;
#[cfg(unix)]
use ai_intervention_agent::config::error::ConfigError;
use ai_intervention_agent::config::files::{AtomicWrite, Probe, Step, atomic_write_text};
#[cfg(unix)]
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
#[cfg(unix)]
use serde_json::{Value, json};

/// The umask belongs to the process, so a test that sets it or reads a mode that it decides
/// holds this lock.
#[cfg(unix)]
static PROCESS: Mutex<()> = Mutex::new(());

#[cfg(unix)]
fn process_lock() -> MutexGuard<'static, ()> {
    PROCESS.lock().unwrap_or_else(PoisonError::into_inner)
}

type Hook = Box<dyn Fn(Step, &Path) -> io::Result<()> + Send + Sync>;

/// A probe that records the steps, runs a hook before each and records the waits.
struct Script {
    seen: Mutex<Vec<(Step, PathBuf)>>,
    hook: Hook,
    /// The steps that had been heard each time that the file was flushed.
    flushed_after: Mutex<Vec<Vec<Step>>>,
    pauses: Mutex<Vec<Duration>>,
    on_pause: Option<Box<dyn Fn(Duration) + Send + Sync>>,
    windows: bool,
}

impl fmt::Debug for Script {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Script").finish_non_exhaustive()
    }
}

impl Script {
    fn new(hook: impl Fn(Step, &Path) -> io::Result<()> + Send + Sync + 'static) -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
            hook: Box::new(hook),
            flushed_after: Mutex::new(Vec::new()),
            pauses: Mutex::new(Vec::new()),
            on_pause: None,
            windows: false,
        }
    }

    fn watching() -> Self {
        Self::new(|_, _| Ok(()))
    }

    fn on_windows(mut self) -> Self {
        self.windows = true;
        self
    }

    fn steps(&self) -> Vec<Step> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.iter().map(|(step, _)| *step).collect()
    }

    fn count(&self, step: Step) -> usize {
        self.steps().iter().filter(|seen| **seen == step).count()
    }

    fn flushes(&self) -> Vec<Vec<Step>> {
        self.flushed_after
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn waits(&self) -> Vec<Duration> {
        self.pauses
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Probe for Script {
    fn before(&self, step: Step, file: &Path) -> io::Result<()> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((step, file.to_path_buf()));
        (self.hook)(step, file)
    }

    fn sync(&self, file: &File) -> io::Result<()> {
        let heard = self.steps();
        self.flushed_after
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(heard);
        file.sync_all()
    }

    fn pause(&self, delay: Duration) {
        self.pauses
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(delay);
        if let Some(on_pause) = &self.on_pause {
            on_pause(delay);
        }
    }

    fn windows(&self) -> bool {
        self.windows
    }
}

fn names_in(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .expect("read the directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn write_with(path: &Path, text: &str, options: AtomicWrite<'_>) -> io::Result<()> {
    atomic_write_text(path, text, options)
}

fn with_probe<'a>(probe: &'a dyn Probe, keep_existing_mode: bool) -> AtomicWrite<'a> {
    AtomicWrite {
        keep_existing_mode,
        temp_prefix: "",
        probe: Some(probe),
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("read the file")
}

/// The failure that an injected syscall reports.
#[cfg(unix)]
fn io_error() -> io::Error {
    io::Error::from_raw_os_error(5)
}

// ---------------------------------------------------------------------------------------------
// 1. the helper: what it writes, in which order, with which names (`TestTheSequence`)
// ---------------------------------------------------------------------------------------------

/// `test_the_new_content_replaces_the_old_and_nothing_else_is_left`
#[test]
fn the_new_content_replaces_the_old_and_nothing_else_is_left() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("config.toml");
    fs::write(&target, "old").expect("seed");

    write_with(&target, "new", AtomicWrite::default()).expect("write");

    assert_eq!(read(&target), "new");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
}

/// What the hook of the sync test saw at one step.
struct Seen {
    step: Step,
    temporary: String,
    target: String,
    directory: PathBuf,
}

/// `test_the_data_is_flushed_and_synced_before_the_rename`: at the sync the temporary file holds
/// the whole text and the target still holds the old one. At the rename the temporary file is in
/// the directory of the target. Only the steps of the sync and the rename are compared, as in
/// Python, where only `fsync` and `replace` are recorded.
#[test]
fn the_data_is_flushed_and_synced_before_the_rename() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("config.toml");
    fs::write(&target, "old").expect("seed");
    let events: Arc<Mutex<Vec<Seen>>> = Arc::default();
    let log = Arc::clone(&events);
    let watched = target.clone();
    let probe = Script::new(move |step, temporary| {
        if matches!(step, Step::Sync | Step::Replace) {
            log.lock().expect("lock").push(Seen {
                step,
                temporary: read(temporary),
                target: read(&watched),
                directory: temporary.parent().expect("a directory").to_path_buf(),
            });
        }
        Ok(())
    });

    write_with(&target, "new", with_probe(&probe, false)).expect("write");

    let events = events.lock().expect("lock");
    let steps: Vec<Step> = events.iter().map(|event| event.step).collect();
    assert_eq!(steps, [Step::Sync, Step::Replace]);
    for event in events.iter() {
        assert_eq!(
            event.temporary, "new",
            "{:?}: the whole text is in the temporary file",
            event.step
        );
        assert_eq!(
            event.target, "old",
            "{:?}: the target is not touched yet",
            event.step
        );
    }
    assert_eq!(events[1].directory, dir.path());
    assert_eq!(read(&target), "new");
}

/// The step that the test above hears is only an announcement. This test looks at the call that
/// the announcement stands for: the file is flushed once, with the whole text in it, after the
/// write and before the rename. A change that drops the flush, or moves it behind the rename,
/// leaves the test above green, because it never sees the call. This one sees it.
#[test]
fn the_file_is_flushed_once_after_the_write_and_before_the_rename() {
    for keep_existing_mode in [false, true] {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("config.toml");
        fs::write(&target, "old").expect("seed");
        let probe = Script::watching();

        write_with(&target, "new", with_probe(&probe, keep_existing_mode)).expect("write");

        let heard_at_the_flush = probe.flushes();
        assert_eq!(
            heard_at_the_flush.len(),
            1,
            "keep_existing_mode={keep_existing_mode}: one flush per write"
        );
        let before_it = &heard_at_the_flush[0];
        assert_eq!(
            before_it.last(),
            Some(&Step::Sync),
            "keep_existing_mode={keep_existing_mode}: the step is announced, then the flush runs"
        );
        assert!(
            before_it.contains(&Step::Write),
            "keep_existing_mode={keep_existing_mode}: the text is written before the flush"
        );
        assert!(
            !before_it.contains(&Step::Replace),
            "keep_existing_mode={keep_existing_mode}: the flush is not behind the rename"
        );
        assert_eq!(probe.steps().last(), Some(&Step::Replace));
    }
}

/// A flush that fails fails the write. The old file stays whole and no temporary file remains.
/// The error is the one of the flush: it is not dropped on the way.
#[test]
fn a_failed_flush_fails_the_write_and_leaves_the_old_file() {
    #[derive(Debug)]
    struct FailingFlush {
        steps: Mutex<Vec<Step>>,
    }
    impl Probe for FailingFlush {
        fn before(&self, step: Step, _file: &Path) -> io::Result<()> {
            self.steps
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(step);
            Ok(())
        }
        fn sync(&self, _file: &File) -> io::Result<()> {
            // ENOSPC on Linux and macOS alike.
            Err(io::Error::from_raw_os_error(28))
        }
    }

    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("config.toml");
    fs::write(&target, "old").expect("seed");
    let probe = FailingFlush {
        steps: Mutex::new(Vec::new()),
    };

    let error = write_with(&target, "new", with_probe(&probe, false)).expect_err("the flush fails");

    assert_eq!(error.raw_os_error(), Some(28), "the error of the flush");
    assert_eq!(read(&target), "old");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
    let steps = probe.steps.lock().expect("lock");
    assert!(
        !steps.contains(&Step::Replace),
        "the rename must not happen after a failed flush: {steps:?}"
    );
}

/// `test_the_temporary_file_is_named_after_the_caller_and_sits_beside_the_target`
#[test]
fn the_temporary_file_is_named_after_the_caller_and_sits_beside_the_target() {
    let dir = tempfile::tempdir().expect("temp dir");
    let probe = Script::watching();

    write_with(&dir.path().join("one.json"), "1", with_probe(&probe, false)).expect("write one");
    let second = AtomicWrite {
        keep_existing_mode: false,
        temp_prefix: ".two_",
        probe: Some(&probe),
    };
    write_with(&dir.path().join("two.json"), "2", second).expect("write two");

    let seen = probe.seen.lock().expect("lock");
    let replaced: Vec<&PathBuf> = seen
        .iter()
        .filter(|(step, _)| *step == Step::Replace)
        .map(|(_, path)| path)
        .collect();
    let [first, second] = replaced[..] else {
        panic!("two renames expected, saw {replaced:?}");
    };
    assert_eq!(first.parent(), Some(dir.path()));
    assert_eq!(second.parent(), Some(dir.path()));
    assert_eq!(first.extension().and_then(|e| e.to_str()), Some("tmp"));
    assert_eq!(second.extension().and_then(|e| e.to_str()), Some("tmp"));
    let name_of = |path: &Path| {
        path.file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned()
    };
    assert!(!name_of(first).starts_with('.'));
    assert!(name_of(second).starts_with(".two_"));
}

/// The descriptors of this process that still refer to the unlinked file `(dev, ino)`. A leaked
/// descriptor of a temporary file that was removed is one of these. A descriptor on a file that
/// still has a name, which another test may have open, is not.
#[cfg(unix)]
fn descriptors_on_unlinked(dev: u64, ino: u64) -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let table = if cfg!(target_os = "linux") {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    let Ok(entries) = fs::read_dir(table) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let meta = fs::metadata(entry.path()).ok()?;
            (meta.dev() == dev && meta.ino() == ino && meta.nlink() == 0)
                .then(|| entry.file_name().to_string_lossy().into_owned())
        })
        .collect()
}

/// What an interrupt looks like: an unwinding that no panic hook reports. Dropping the temporary
/// file during the unwinding must remove it, as Python's `finally` does.
struct Interrupt;

/// `test_a_failure_at_any_step_leaves_the_old_file_and_nothing_else`, for `write`, `fsync`,
/// `replace`, `fchmod` and `interrupt`. The `write` case of Python fails on a lone surrogate that
/// no UTF-8 text can hold, and a Rust `str` cannot hold one, so here the write step is made to
/// fail. The error must reach the caller as it is, the old file must stay whole, no temporary file
/// may remain and no descriptor may stay open.
#[cfg(unix)]
#[test]
fn a_failure_at_any_step_leaves_the_old_file_and_nothing_else() {
    use std::os::unix::fs::MetadataExt;

    for failing in [Step::Write, Step::Sync, Step::Replace, Step::CopyMode] {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("config.toml");
        fs::write(&target, b"old content").expect("seed");
        let identity: Arc<Mutex<Option<(u64, u64)>>> = Arc::default();
        let remember = Arc::clone(&identity);
        let probe = Script::new(move |step, temporary| {
            if step == failing {
                let meta = fs::metadata(temporary).expect("the temporary file exists");
                *remember.lock().expect("lock") = Some((meta.dev(), meta.ino()));
                return Err(io_error());
            }
            Ok(())
        });

        let error = write_with(&target, "new content", with_probe(&probe, true))
            .expect_err("the step fails");

        assert_eq!(
            error.raw_os_error(),
            Some(5),
            "{failing:?}: the error is the injected one"
        );
        assert_eq!(
            fs::read(&target).expect("read"),
            b"old content",
            "{failing:?}"
        );
        assert_eq!(names_in(dir.path()), ["config.toml"], "{failing:?}");
        let (dev, ino) = identity
            .lock()
            .expect("lock")
            .expect("the step was reached");
        assert_eq!(
            descriptors_on_unlinked(dev, ino),
            Vec::<String>::new(),
            "{failing:?}"
        );
    }

    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("config.toml");
    fs::write(&target, b"old content").expect("seed");
    let identity: Arc<Mutex<Option<(u64, u64)>>> = Arc::default();
    let remember = Arc::clone(&identity);
    let probe = Script::new(move |step, temporary| {
        if step == Step::Sync {
            let meta = fs::metadata(temporary).expect("the temporary file exists");
            *remember.lock().expect("lock") = Some((meta.dev(), meta.ino()));
            panic::resume_unwind(Box::new(Interrupt));
        }
        Ok(())
    });
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
        write_with(&target, "new content", with_probe(&probe, true))
    }));
    let payload = outcome.expect_err("the interrupt unwinds through the write");
    assert!(
        payload.downcast_ref::<Interrupt>().is_some(),
        "the interrupt arrives as it was"
    );
    assert_eq!(fs::read(&target).expect("read"), b"old content");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
    let (dev, ino) = identity
        .lock()
        .expect("lock")
        .expect("the step was reached");
    assert_eq!(descriptors_on_unlinked(dev, ino), Vec::<String>::new());
}

/// `test_a_failing_cleanup_does_not_hide_the_error`. The removal of the temporary file is the
/// `Drop` of the file, which cannot return an error, so a failing cleanup cannot replace the
/// error of the write by type. The cleanup is made to fail for real: the directory loses its
/// write bit when the sync fails, so the temporary file cannot be unlinked. The error of the
/// sync must still be the one that arrives, and the old file stays whole.
#[cfg(unix)]
#[test]
fn a_failing_cleanup_does_not_hide_the_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("config.toml");
    fs::write(&target, b"old").expect("seed");
    let folder = dir.path().to_path_buf();
    let probe = Script::new(move |step, _| {
        if step == Step::Sync {
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).expect("lock");
            return Err(io_error());
        }
        Ok(())
    });

    let error = write_with(&target, "new", with_probe(&probe, false)).expect_err("the sync fails");
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).expect("unlock");

    assert_eq!(error.raw_os_error(), Some(5));
    assert_eq!(fs::read(&target).expect("read"), b"old");
    let leftovers: Vec<String> = names_in(dir.path())
        .into_iter()
        .filter(|name| name != "config.toml")
        .collect();
    // A user who may remove anything (root) cannot make the cleanup fail.
    if !rustix::process::geteuid().is_root() {
        assert_eq!(
            leftovers.len(),
            1,
            "the one file that the failing cleanup kept"
        );
    }
    for name in leftovers {
        fs::remove_file(dir.path().join(name)).expect("remove the leftover");
    }
}

/// `test_a_missing_directory_is_the_callers_to_create`
#[test]
fn a_missing_directory_is_the_callers_to_create() {
    let dir = tempfile::tempdir().expect("temp dir");

    let error = write_with(
        &dir.path().join("missing").join("config.toml"),
        "x",
        AtomicWrite::default(),
    )
    .expect_err("the directory is missing");

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(names_in(dir.path()), Vec::<String>::new());
}

const CHILD_ENV: &str = "AIIA_CONFIG_ATOMIC_CHILD";

/// Runs this test binary again for one test, in `directory`, with `variables` set. The child
/// writes a file and leaves. A test that needs another working directory or another locale
/// cannot change them in this process, where other tests run on other threads.
fn run_child(test: &str, directory: &Path, target: &str, variables: &[(&str, &str)]) {
    let output = Command::new(std::env::current_exe().expect("this binary"))
        .args(["--exact", test, "--test-threads=1"])
        .current_dir(directory)
        .env(CHILD_ENV, target)
        .envs(variables.iter().copied())
        .output()
        .expect("start the child");
    assert!(
        output.status.success(),
        "the child failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `test_str_path_and_a_bare_file_name_all_work`. A `str` and a `Path` are the same argument
/// here, so the part that has a Rust form is the bare name: a child process writes `c.txt` in
/// its working directory.
#[test]
fn a_bare_file_name_works() {
    const NAME: &str = "a_bare_file_name_works";
    if let Some(target) = std::env::var_os(CHILD_ENV) {
        atomic_write_text(Path::new(&target), "3", AtomicWrite::default()).expect("write");
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    atomic_write_text(&dir.path().join("a.txt"), "1", AtomicWrite::default()).expect("path");
    atomic_write_text(
        Path::new(&dir.path().join("b.txt")),
        "2",
        AtomicWrite::default(),
    )
    .expect("path");

    run_child(NAME, dir.path(), "c.txt", &[]);

    assert_eq!(names_in(dir.path()), ["a.txt", "b.txt", "c.txt"]);
    assert_eq!(
        ["a.txt", "b.txt", "c.txt"].map(|name| read(&dir.path().join(name))),
        ["1", "2", "3"]
    );
}

/// `test_the_bytes_on_disk_are_the_text_in_utf8` for the four texts of Python.
#[cfg(unix)]
#[test]
fn the_bytes_on_disk_are_the_text_in_utf8() {
    let one_megabyte = "x".repeat(1_000_000);
    let texts = [
        ("empty", ""),
        ("non-ascii", "żółć — 配置 🙂"),
        ("line-endings", "a\nb\r\nc\n"),
        ("one-megabyte", one_megabyte.as_str()),
    ];
    for (id, text) in texts {
        let dir = tempfile::tempdir().expect("temp dir");
        let out = dir.path().join("out.txt");

        atomic_write_text(&out, text, AtomicWrite::default()).expect("write");

        assert_eq!(fs::read(&out).expect("read"), text.as_bytes(), "{id}");
    }
}

/// `test_the_encoding_does_not_depend_on_the_locale`: a child process under `LC_ALL=C` writes
/// non-ASCII text, and the bytes on disk are its UTF-8.
#[cfg(unix)]
#[test]
fn the_encoding_does_not_depend_on_the_locale() {
    const NAME: &str = "the_encoding_does_not_depend_on_the_locale";
    const TEXT: &str = "配置 — żółć";
    if let Some(target) = std::env::var_os(CHILD_ENV) {
        atomic_write_text(Path::new(&target), TEXT, AtomicWrite::default()).expect("write");
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");

    run_child(
        NAME,
        dir.path(),
        "out.txt",
        &[("LC_ALL", "C"), ("LANG", "C")],
    );

    assert_eq!(
        fs::read(dir.path().join("out.txt")).expect("read"),
        TEXT.as_bytes()
    );
}

// ---------------------------------------------------------------------------------------------
// 2. the helper: the mode of the file (`TestTheMode`)
// ---------------------------------------------------------------------------------------------

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).expect("stat").permissions().mode() & 0o7777
}

#[cfg(unix)]
fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

/// Sets the umask of the process and gives back the old one when it is dropped. The holder of the
/// guard also holds `PROCESS`.
#[cfg(unix)]
struct Umask {
    previous: u32,
    _lock: MutexGuard<'static, ()>,
}

#[cfg(unix)]
impl Umask {
    #[allow(
        clippy::useless_conversion,
        reason = "mode_t is u16 on macOS and u32 on Linux"
    )]
    fn set(mask: u32) -> Self {
        let lock = process_lock();
        let previous = rustix::process::umask(rustix::fs::Mode::from_bits_truncate(
            mask.try_into().expect("a mode"),
        ));
        Self {
            previous: u32::from(previous.bits()),
            _lock: lock,
        }
    }
}

#[cfg(unix)]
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

/// `test_a_new_file_is_owner_only_whatever_the_umask`
#[cfg(unix)]
#[test]
fn a_new_file_is_owner_only_whatever_the_umask() {
    let dir = tempfile::tempdir().expect("temp dir");
    {
        let _umask = Umask::set(0o000);
        atomic_write_text(&dir.path().join("plain"), "x", AtomicWrite::default()).expect("plain");
        let kept = AtomicWrite {
            keep_existing_mode: true,
            ..AtomicWrite::default()
        };
        atomic_write_text(&dir.path().join("kept"), "x", kept).expect("kept");
    }

    assert_eq!(mode_of(&dir.path().join("plain")), 0o600);
    assert_eq!(mode_of(&dir.path().join("kept")), 0o600);
}

/// `test_keep_existing_mode_keeps_the_mode_of_the_file_it_replaces` for the five modes. The
/// 0400 file is read only, and the write still replaces it, as the name is replaced.
#[cfg(unix)]
#[test]
fn keep_existing_mode_keeps_the_mode_of_the_file_it_replaces() {
    for existing in [0o400, 0o600, 0o640, 0o644, 0o664] {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("config.toml");
        fs::write(&target, "old").expect("seed");
        chmod(&target, existing);

        let keep = AtomicWrite {
            keep_existing_mode: true,
            ..AtomicWrite::default()
        };
        atomic_write_text(&target, "new", keep).expect("write");

        assert_eq!(read(&target), "new", "{existing:o}");
        assert_eq!(mode_of(&target), existing, "{existing:o}");
    }
}

/// `test_without_it_the_new_file_is_owner_only`
#[cfg(unix)]
#[test]
fn without_it_the_new_file_is_owner_only() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("tasks.json");
    fs::write(&target, "old").expect("seed");
    chmod(&target, 0o644);

    atomic_write_text(&target, "new", AtomicWrite::default()).expect("write");

    assert_eq!(mode_of(&target), 0o600);
}

/// `test_a_platform_without_fchmod_still_writes`. Every Unix has `fchmod`, and a Windows build
/// skips the copy of the mode by `cfg`, so the branch itself cannot run here. What can run is the
/// same code path, the write that copies no mode: it makes no mode step, and it writes.
#[cfg(unix)]
#[test]
fn a_write_that_copies_no_mode_still_writes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("config.toml");
    fs::write(&target, "old").expect("seed");
    chmod(&target, 0o644);
    let probe = Script::watching();

    write_with(&target, "new", with_probe(&probe, false)).expect("write");

    assert_eq!(probe.count(Step::CopyMode), 0);
    assert_eq!(read(&target), "new");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
}

// ---------------------------------------------------------------------------------------------
// 3. the call sites, with real objects and real files
// ---------------------------------------------------------------------------------------------

#[cfg(unix)]
const TOKEN: &str = "tok_0123456789abcdef0123456789abcdef";

/// `update_network_security_config({"api_token": TOKEN})`, saved at once as Python does by default.
#[cfg(unix)]
fn store_token(manager: &ConfigManager) -> Result<(), ConfigError> {
    let Value::Object(updates) = json!({ "api_token": TOKEN }) else {
        unreachable!("an object literal");
    };
    manager.update_network_security_config(&updates, true, false)
}

/// A manager on `path` that shuts down when the test ends, so that no save timer is left.
#[cfg(unix)]
struct Manager(ConfigManager);

#[cfg(unix)]
impl Manager {
    fn open(path: &Path) -> Self {
        Self(ConfigManager::open(&path.to_string_lossy()))
    }
}

#[cfg(unix)]
impl Drop for Manager {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

/// `TestConfigSave::test_a_save_keeps_the_mode_of_the_file_it_replaces` for 0600, 0640 and 0644.
#[cfg(unix)]
#[test]
fn a_config_save_keeps_the_mode_of_the_file_it_replaces() {
    for existing in [0o600, 0o640, 0o644] {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = dir.path().join("config.toml");
        let manager = Manager::open(&config);
        chmod(&config, existing);

        manager
            .0
            .set("notification.sound_volume", json!(33), true)
            .expect("set");
        manager.0.force_save().expect("save");

        assert!(read(&config).contains("sound_volume = 33"), "{existing:o}");
        assert_eq!(mode_of(&config), existing, "{existing:o}");
    }
}

/// `TestNetworkSecuritySave::test_a_refused_fchmod_does_not_leak_a_descriptor`. A refused
/// `fchmod` cannot be injected into a manager, so a write that fails for a real reason stands in:
/// the directory cannot be written. The error is the write error, no temporary file is left, and
/// the token is not in the file. The helper test above holds the case of the refused `fchmod`
/// itself, with the descriptor check.
#[cfg(unix)]
#[test]
fn a_refused_write_of_the_network_security_section_leaves_nothing_behind() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("config.toml");
    let manager = Manager::open(&config);
    chmod(&config, 0o644);
    chmod(dir.path(), 0o500);
    // A user who may write anywhere (root) cannot make this write fail.
    let can_still_write = fs::write(dir.path().join("probe"), b"x").is_ok();

    let outcome = store_token(&manager.0);
    chmod(dir.path(), 0o700);
    if can_still_write {
        return;
    }

    assert!(
        matches!(outcome, Err(ConfigError::Write { .. })),
        "the write error reaches the caller: {outcome:?}"
    );
    assert!(
        names_in(dir.path())
            .iter()
            .all(|name| !name.ends_with(".tmp")),
        "no temporary file is left"
    );
    assert!(!read(&config).contains(TOKEN));
}

/// `TestNetworkSecuritySave::test_a_save_keeps_the_mode_of_the_file_it_replaces`
#[cfg(unix)]
#[test]
fn a_network_security_save_keeps_the_mode_of_the_file_it_replaces() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("config.toml");
    let manager = Manager::open(&config);
    chmod(&config, 0o640);

    store_token(&manager.0).expect("update");

    assert!(read(&config).contains(TOKEN));
    assert_eq!(mode_of(&config), 0o640);
}

/// `TestRestore::test_a_restore_keeps_the_mode_of_the_file_it_replaces` for 0600, 0640 and 0644.
#[cfg(unix)]
#[test]
fn a_restore_keeps_the_mode_of_the_file_it_replaces() {
    for existing in [0o600, 0o640, 0o644] {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = dir.path().join("config.toml");
        let manager = Manager::open(&config);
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
        chmod(&config, existing);

        assert!(manager.0.restore_config(&backup), "{existing:o}");

        assert_eq!(manager.0.get("notification.sound_volume"), Some(json!(33)));
        assert_eq!(mode_of(&config), existing, "{existing:o}");
        assert!(
            names_in(dir.path())
                .iter()
                .all(|name| !name.ends_with(".tmp")),
            "{existing:o}: no temporary file is left"
        );
    }
}

#[cfg(unix)]
fn queue_at(path: &Path) -> Arc<TaskQueue> {
    Arc::new(TaskQueue::new(
        10,
        Some(path.to_path_buf()),
        Arc::new(SystemClock::new()),
    ))
}

/// `TestTaskQueueFile::test_the_task_file_is_always_owner_only`: unlike a config file, the file
/// is state of the program and is 0600 after each write, whatever it was before.
#[cfg(unix)]
#[test]
fn the_task_file_is_always_owner_only() {
    let _umask = Umask::set(0o022);
    let dir = tempfile::tempdir().expect("temp dir");
    let persist = dir.path().join("tasks.json");
    let queue = queue_at(&persist);
    queue
        .add_task(NewTask::new("t1", "prompt one"))
        .expect("add");
    chmod(&persist, 0o644);

    queue
        .add_task(NewTask::new("t2", "prompt two"))
        .expect("add");

    assert_eq!(mode_of(&persist), 0o600);
}

// `TestTaskQueueFile::test_the_temporary_file_keeps_its_hidden_prefix` has its Rust form inside the
// crate, in `src/tasks/persist.rs` (`the_temporary_file_keeps_its_hidden_prefix_and_sits_beside_the_target`).
// A queue takes no probe, so a test here could only look at the directory while the queue writes,
// and that depends on how long the write lasts: it failed once under load. The unit test hears
// the steps of the writer that the queue uses, and it does not depend on time.

// ---------------------------------------------------------------------------------------------
// 4. structure: the call sites call the helper and hold no copy of the sequence (`TestOneHome`)
// ---------------------------------------------------------------------------------------------

/// The Rust files under `src/`, with their text.
fn sources() -> Vec<(String, String)> {
    fn walk(directory: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).expect("read the directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths = Vec::new();
    walk(&root, &mut paths);
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let name = path
                .strip_prefix(&root)
                .expect("below src")
                .to_string_lossy()
                .replace('\\', "/");
            (name, fs::read_to_string(&path).expect("read the source"))
        })
        .collect()
}

/// The name of the function that holds byte `at` of `code`: the last line before it that starts
/// a function.
fn function_at(code: &str, at: usize) -> String {
    code[..at]
        .lines()
        .rev()
        .find_map(|line| {
            let line = line.trim_start();
            let line = line.strip_prefix("pub(super) ").unwrap_or(line);
            let line = line.strip_prefix("pub(crate) ").unwrap_or(line);
            let line = line.strip_prefix("pub ").unwrap_or(line);
            let name = line.strip_prefix("fn ")?;
            Some(name.split(['(', '<']).next().unwrap_or(name).to_owned())
        })
        .unwrap_or_default()
}

/// The Python class reads the AST of the four call sites and of every module. Here the sources
/// are read: the rename and the sync of the temporary file are in `config/files.rs` alone, no
/// other function calls the writer than the ones that Python names, and none holds a copy of it.
/// The restore goes through `atomic_write_config`, as the network security save does, so its
/// call of the writer is that one. The probe file of the task queue (`prepare_directory`) is the
/// answer to `os.access`, not a write, and is no copy of the sequence.
///
/// The record of the notifications in flight is a caller that Python does not have. Python wrote
/// it through its own copy of the sequence, with one fixed temporary name, and two processes that
/// shared the folder could tear it (review round 3, finding B1, `notify_inflight_writers.rs`).
/// It calls the writer now, and the sequence has no copy.
///
/// Covers `test_the_call_site_calls_the_helper_and_holds_no_copy_of_the_sequence` and
/// `test_the_four_call_sites_are_the_only_callers`.
#[test]
fn the_call_sites_call_the_helper_and_hold_no_copy_of_the_sequence() {
    let sources = sources();
    // The tests inside a file may name what they check.
    let code_of = |text: &'_ str| text.split("#[cfg(test)]").next().unwrap_or(text).to_owned();
    let holders = |token: &str| -> Vec<String> {
        sources
            .iter()
            .filter(|(name, text)| {
                let code = code_of(text);
                // `self.persist()` is the queue's own method, not the rename of a temporary file.
                let held = code
                    .match_indices(token)
                    .any(|(at, _)| !code[..at].ends_with("self"));
                name != "config/files.rs" && held
            })
            .map(|(name, _)| name.clone())
            .collect()
    };
    for token in [".persist(", ".sync_all()"] {
        assert_eq!(
            holders(token),
            Vec::<String>::new(),
            "`{token}` belongs to config/files.rs alone"
        );
    }
    // The flush has two forms in `config/files.rs`: the default of `Probe::sync`, which a probe
    // sees, and the direct call that the program runs when it has no probe. The tests above see
    // the first. Nothing but a read of the source can see the second.
    let files = sources
        .iter()
        .find(|(name, _)| name == "config/files.rs")
        .map(|(_, text)| code_of(text))
        .expect("config/files.rs");
    assert_eq!(
        files.matches(".sync_all()").count(),
        2,
        "the writer flushes in two places: the default of `Probe::sync` and the call without a probe"
    );

    let mut callers = Vec::new();
    for (name, text) in &sources {
        let code = code_of(text);
        assert!(
            name == "config/files.rs" || !code.contains("fn atomic_write_text"),
            "{name} holds a copy of the writer"
        );
        for (at, _) in code.match_indices("files::atomic_write_text(") {
            callers.push(format!("{name}::{}", function_at(&code, at)));
        }
    }
    assert_eq!(
        callers,
        [
            "config/manager.rs::write_config",
            "config/manager_netsec.rs::atomic_write_config",
            "notify/inflight.rs::write_replacing",
            "tasks/persist.rs::store_probed",
        ],
        "the callers of the writer"
    );
}

// ---------------------------------------------------------------------------------------------
// 5. Windows: a busy target is retried (`test_atomic_write_windows_busy_file.py`)
// ---------------------------------------------------------------------------------------------

/// The error that `os.replace` raises on Windows for a file in use, for a code of Windows. A code
/// of the system that this runs on would not mean the same.
fn windows_error(code: i32) -> io::Error {
    io::Error::from_raw_os_error(code)
}

/// A probe that fails the first renames with `errors` in turn, then lets the rename happen.
fn busy_target(errors: Vec<io::Error>) -> Script {
    let pending = Mutex::new(
        errors
            .into_iter()
            .collect::<std::collections::VecDeque<_>>(),
    );
    Script::new(move |step, _| {
        if step != Step::Replace {
            return Ok(());
        }
        match pending.lock().expect("lock").pop_front() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    })
}

fn seeded_target(dir: &Path) -> PathBuf {
    let target = dir.join("config.toml");
    fs::write(&target, "old").expect("seed");
    target
}

/// `test_a_busy_target_is_retried_until_it_is_free`
#[test]
fn a_busy_target_is_retried_until_it_is_free() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = seeded_target(dir.path());
    let probe =
        busy_target(vec![windows_error(32), windows_error(5), windows_error(33)]).on_windows();

    write_with(&target, "new", with_probe(&probe, false)).expect("the write gets through");

    assert_eq!(read(&target), "new");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
    assert_eq!(probe.count(Step::Replace), 4);
    let waits = probe.waits();
    assert_eq!(waits.len(), 3);
    assert!(
        waits.windows(2).all(|pair| pair[0] <= pair[1]),
        "the waits grow: {waits:?}"
    );
    assert!(
        waits
            .iter()
            .all(|wait| *wait > Duration::ZERO && *wait <= Duration::from_millis(250)),
        "{waits:?}"
    );
}

/// `test_a_target_that_stays_busy_fails_with_its_own_error_in_under_half_a_second`
#[test]
fn a_target_that_stays_busy_fails_with_its_own_error_in_under_half_a_second() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = seeded_target(dir.path());
    let probe = busy_target((0..50).map(|_| windows_error(32)).collect()).on_windows();

    let error = write_with(&target, "new", with_probe(&probe, false)).expect_err("it stays busy");

    assert_eq!(error.raw_os_error(), Some(32));
    let waits = probe.waits();
    assert!(waits.len() >= 2, "{waits:?}");
    assert!(
        waits.iter().sum::<Duration>() < Duration::from_millis(500),
        "{waits:?}"
    );
    assert_eq!(probe.count(Step::Replace), waits.len() + 1);
    assert_eq!(read(&target), "old");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
}

/// `test_any_other_failure_is_raised_at_once`: a privilege that the process does not hold, an
/// error without a Windows code, and a full disk.
#[test]
fn any_other_failure_is_raised_at_once() {
    let cases = [
        ("a privilege the process does not hold", windows_error(1314)),
        (
            "no Windows code",
            io::Error::from(io::ErrorKind::PermissionDenied),
        ),
        ("disk full", io::Error::from_raw_os_error(28)),
    ];
    for (id, error) in cases {
        let kind = error.kind();
        let code = error.raw_os_error();
        let dir = tempfile::tempdir().expect("temp dir");
        let target = seeded_target(dir.path());
        let probe = busy_target(vec![error]).on_windows();

        let raised = write_with(&target, "new", with_probe(&probe, false)).expect_err(id);

        assert_eq!((raised.kind(), raised.raw_os_error()), (kind, code), "{id}");
        assert_eq!(probe.count(Step::Replace), 1, "{id}");
        assert_eq!(probe.waits(), Vec::<Duration>::new(), "{id}");
        assert_eq!(read(&target), "old", "{id}");
        assert_eq!(names_in(dir.path()), ["config.toml"], "{id}");
    }
}

/// `test_a_platform_other_than_windows_never_waits`
#[test]
fn a_platform_other_than_windows_never_waits() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = seeded_target(dir.path());
    let probe = busy_target(vec![windows_error(32)]);

    let error = write_with(&target, "new", with_probe(&probe, false)).expect_err("no retry");

    assert_eq!(error.raw_os_error(), Some(32));
    assert_eq!(probe.count(Step::Replace), 1);
    assert_eq!(probe.waits(), Vec::<Duration>::new());
    assert_eq!(read(&target), "old");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
}

/// `test_an_interrupt_during_the_wait_leaves_no_temporary_file`
#[test]
fn an_interrupt_during_the_wait_leaves_no_temporary_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = seeded_target(dir.path());
    let mut probe = busy_target(vec![windows_error(32)]).on_windows();
    probe.on_pause = Some(Box::new(|_| panic::resume_unwind(Box::new(Interrupt))));

    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
        write_with(&target, "new", with_probe(&probe, false))
    }));

    let payload = outcome.expect_err("the interrupt unwinds through the wait");
    assert!(payload.downcast_ref::<Interrupt>().is_some());
    assert_eq!(read(&target), "old");
    assert_eq!(names_in(dir.path()), ["config.toml"]);
}
