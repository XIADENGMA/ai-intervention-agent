//! A config file path that cannot be examined does not stop the start.
//!
//! Locks `tests/test_config_file_override_unusable_r793.py`. The variable
//! `AI_INTERVENTION_AGENT_CONFIG_FILE` may name a path in a directory that nobody may search, a
//! name that is too long for the file system, or the home of a user that does not exist. The
//! program ignores the variable, writes one warning, and looks in the standard place. A path that
//! is only missing is used, because the loader creates the file later. A usable path stays as it
//! is.
//!
//! Python patches `os.stat` to fail for a mount, so the error numbers that no test machine can
//! make are tried too. Rust has no module to patch. The verdict of one error is a function
//! (`examination_problem_on`), and the flow of the variable takes the check as an argument
//! (`config_file_from_env_override_with`), so a test passes the failing mount in. The real file
//! system answers the cases that it can make: a directory without the search bit, a name that is
//! too long, a file in the place of a directory, a user that does not exist. Python's
//! `ERROR_NOT_READY` family exists on Windows alone, so the Windows cases name the platform.

#![cfg(unix)]

mod config_log_support;

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::env::{ENV_CONFIG_FILE, MapEnv};
use ai_intervention_agent::config::paths::{
    PathContext, Platform, config_file_from_env_override_with, examination_problem,
    examination_problem_on, find_config_file, why_path_cannot_be_examined,
};
use ai_intervention_agent::config::timers::ManualTimers;
use config_log_support::capture;
use tracing::Level;

const NOW: f64 = 1_800_000_000.0;

/// A throwaway home, where the standard config place is inside the temp directory. Python makes
/// the same with three patches. Here the place follows from `XDG_CONFIG_HOME` on Linux rules.
struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-override-")
            .tempdir()
            .expect("temp dir");
        Self { dir }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn standard(&self) -> PathBuf {
        self.root()
            .join("xdg")
            .join("ai-intervention-agent")
            .join("config.toml")
    }

    fn env(&self, override_text: Option<&str>) -> MapEnv {
        let home = self.root().join("home").to_string_lossy().into_owned();
        let xdg = self.root().join("xdg").to_string_lossy().into_owned();
        let mut env = MapEnv::new([
            ("AI_INTERVENTION_AGENT_USER_MODE", "1"),
            ("HOME", &home),
            ("XDG_CONFIG_HOME", &xdg),
        ]);
        if let Some(text) = override_text {
            env.0.insert(ENV_CONFIG_FILE.to_owned(), text.to_owned());
        }
        env
    }

    /// `find_config_file("config.toml")` with the variable set, and the warnings it logged.
    fn find(&self, override_text: &str) -> (PathBuf, Vec<String>) {
        let env = self.env(Some(override_text));
        let ctx = linux(&env);
        let (found, lines) = capture(|| find_config_file(&ctx, "config.toml", NOW));
        (found, warnings(&lines))
    }
}

fn linux(env: &MapEnv) -> PathContext<'_> {
    PathContext {
        platform: Platform::Linux,
        env,
        cwd: None,
        exe: None,
    }
}

fn warnings(lines: &[config_log_support::Line]) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.level <= Level::WARN)
        .map(|line| line.text.clone())
        .collect()
}

fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// A directory that nobody may enter. The mode comes back when the guard drops.
struct Locked(PathBuf);

impl Locked {
    fn new(path: &Path) -> Self {
        fs::create_dir(path).expect("mkdir");
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("chmod 0");
        Self(path.to_path_buf())
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

fn long_name() -> String {
    "a".repeat(400)
}

// ---------------------------------------------------------------------------------------------
// 1. Three real paths (`TestRealWorldPaths`)
// ---------------------------------------------------------------------------------------------

#[test]
fn a_directory_nobody_may_enter() {
    if is_root() {
        return; // root ignores directory permissions
    }
    let rig = Rig::new();
    let locked = Locked::new(&rig.root().join("locked"));

    let (found, warnings) = rig.find(&locked.0.join("config.toml").to_string_lossy());

    assert_eq!(found, rig.standard());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains(ENV_CONFIG_FILE));
    assert!(warnings[0].contains("Permission denied"), "{}", warnings[0]);
}

#[test]
fn a_name_longer_than_the_filesystem_allows() {
    let rig = Rig::new();
    let long_path = rig.root().join(long_name()).join("config.toml");

    let (found, warnings) = rig.find(&long_path.to_string_lossy());

    assert_eq!(found, rig.standard());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains(ENV_CONFIG_FILE));
    assert!(
        warnings[0].contains("File name too long"),
        "{}",
        warnings[0]
    );
}

#[test]
fn a_home_directory_of_nobody() {
    let rig = Rig::new();

    let (found, warnings) = rig.find("~no_such_user_r793/config.toml");

    assert_eq!(found, rig.standard());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains(ENV_CONFIG_FILE));
    assert!(
        warnings[0].contains("~no_such_user_r793/config.toml"),
        "{}",
        warnings[0]
    );
}

// ---------------------------------------------------------------------------------------------
// 2. Errors of `stat` that no machine makes on demand
// ---------------------------------------------------------------------------------------------

/// The error number as the system raises it. Its text is what `strerror` says on this system.
fn errno(code: i32) -> io::Error {
    io::Error::from_raw_os_error(code)
}

/// What the check says for a path below `mount`: this error. Other paths are asked of the file
/// system.
fn failing_below<'a>(
    mount: &'a Path,
    error: &'a io::Error,
) -> impl Fn(&Path) -> Option<String> + 'a {
    move |path| {
        if path.starts_with(mount) {
            examination_problem(error)
        } else {
            why_path_cannot_be_examined(path)
        }
    }
}

fn from_override_with(
    rig: &Rig,
    override_text: &str,
    examine: &dyn Fn(&Path) -> Option<String>,
) -> (Option<PathBuf>, Vec<String>) {
    let env = rig.env(Some(override_text));
    let ctx = linux(&env);
    let (found, lines) =
        capture(|| config_file_from_env_override_with(override_text, "config.toml", &ctx, examine));
    (found, warnings(&lines))
}

/// `test_any_error_other_than_not_there_means_ignore_the_variable` for EACCES, ENAMETOOLONG,
/// EIO, ESTALE, ETIMEDOUT and EINVAL.
#[test]
fn any_error_other_than_not_there_means_ignore_the_variable() {
    for (name, code) in [
        ("EACCES", libc::EACCES),
        ("ENAMETOOLONG", libc::ENAMETOOLONG),
        ("EIO", libc::EIO),
        ("ESTALE", libc::ESTALE),
        ("ETIMEDOUT", libc::ETIMEDOUT),
        ("EINVAL", libc::EINVAL),
    ] {
        let rig = Rig::new();
        let mount = rig.root().join("mount");
        let error = errno(code);
        let override_text = mount.join("deep").join("config.toml");
        let override_text = override_text.to_string_lossy();

        let (found, warnings) =
            from_override_with(&rig, &override_text, &failing_below(&mount, &error));

        assert_eq!(found, None, "{name}");
        assert_eq!(warnings.len(), 1, "{name}: {warnings:?}");
        assert!(warnings[0].contains(ENV_CONFIG_FILE), "{name}");
        assert!(warnings[0].contains(&*override_text), "{name}");
        assert!(
            warnings[0].contains(&ai_intervention_agent::config::paths::system_message(
                &error
            )),
            "{name}: {}",
            warnings[0]
        );
    }
}

/// `test_a_path_that_is_simply_not_there_is_still_honoured` for ENOENT, ENOTDIR and ELOOP.
#[test]
fn a_path_that_is_simply_not_there_is_still_honoured() {
    for (name, code) in [
        ("ENOENT", libc::ENOENT),
        ("ENOTDIR", libc::ENOTDIR),
        ("ELOOP", libc::ELOOP),
    ] {
        let rig = Rig::new();
        let mount = rig.root().join("mount");
        let error = errno(code);
        let override_text = mount.join("deep").join("config.toml");

        let (found, warnings) = from_override_with(
            &rig,
            &override_text.to_string_lossy(),
            &failing_below(&mount, &error),
        );

        assert_eq!(found, Some(override_text), "{name}");
        assert!(warnings.is_empty(), "{name}: {warnings:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// 3. A usable override stays as it is (`TestUsableOverridesAreUnchanged`)
// ---------------------------------------------------------------------------------------------

#[test]
fn an_existing_file() {
    let rig = Rig::new();
    let cfg = rig.root().join("mine.toml");
    fs::write(&cfg, "").expect("write");

    let (found, warnings) = rig.find(&cfg.to_string_lossy());

    assert_eq!(found, cfg);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_file_that_is_not_created_yet() {
    let rig = Rig::new();
    let cfg = rig.root().join("later.toml");

    let (found, warnings) = rig.find(&cfg.to_string_lossy());

    assert_eq!(found, cfg);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_directory_that_does_not_exist_yet() {
    let rig = Rig::new();
    let cfg = rig.root().join("new").join("dir").join("config.toml");

    let (found, warnings) = rig.find(&cfg.to_string_lossy());

    assert_eq!(found, cfg);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_directory_gets_the_file_name_appended() {
    let rig = Rig::new();
    let tmp = rig.root().to_string_lossy().into_owned();
    for override_text in [tmp.clone(), format!("{tmp}/")] {
        let (found, warnings) = rig.find(&override_text);

        assert_eq!(found, rig.root().join("config.toml"), "{override_text}");
        assert!(warnings.is_empty(), "{override_text}: {warnings:?}");
    }
}

#[test]
fn a_file_name_below_a_regular_file() {
    let rig = Rig::new();
    let regular = rig.root().join("regular-file");
    fs::write(&regular, "").expect("write");
    let override_text = regular.join("config.toml");

    let (found, warnings) = rig.find(&override_text.to_string_lossy());

    assert_eq!(found, override_text);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_tilde_path() {
    let rig = Rig::new();
    let home = rig.root().join("home");

    let (found, warnings) = rig.find("~/aiia/config.toml");

    assert_eq!(found, home.join("aiia").join("config.toml"));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn an_empty_value_is_not_an_override() {
    let rig = Rig::new();

    let (found, warnings) = rig.find("");

    assert_eq!(found, rig.standard());
    assert!(warnings.is_empty(), "{warnings:?}");
}

// ---------------------------------------------------------------------------------------------
// 3b. The verdict itself (`TestTheVerdict`)
// ---------------------------------------------------------------------------------------------

#[test]
fn a_file_that_exists_can_be_examined() {
    let rig = Rig::new();
    let cfg = rig.root().join("config.toml");
    fs::write(&cfg, "").expect("write");

    assert_eq!(why_path_cannot_be_examined(&cfg), None);
}

#[test]
fn a_path_that_is_not_there_can_be_examined() {
    let rig = Rig::new();

    assert_eq!(
        why_path_cannot_be_examined(&rig.root().join("nope").join("config.toml")),
        None
    );
}

#[test]
fn an_embedded_nul_is_a_reason() {
    // A variable cannot hold a NUL, but a path may come from elsewhere. Python's `ValueError` says
    // "embedded null byte", and the text is the reason.
    let path = Path::new(OsStr::from_bytes(b"a\0b"));

    let reason = why_path_cannot_be_examined(path).unwrap_or_default();

    assert!(reason.contains("null"), "{reason:?}");
}

#[test]
fn the_reason_is_the_system_message_not_the_whole_path() {
    let reason = examination_problem(&errno(libc::EACCES));

    assert_eq!(reason.as_deref(), Some("Permission denied"));
}

/// `test_the_windows_not_there_family_is_not_there` for 21, 123 and 1921. Windows raises these
/// as the system error, so the platform is named.
#[test]
fn the_windows_not_there_family_is_not_there() {
    for code in [21, 123, 1921] {
        assert_eq!(
            examination_problem_on(&errno(code), Platform::Windows),
            None,
            "{code}"
        );
    }
    // The same numbers mean other things elsewhere, and the codes of Windows do not hide them.
    assert!(examination_problem_on(&errno(libc::EIO), Platform::Windows).is_some());
}

// ---------------------------------------------------------------------------------------------
// 4. The manager opens the fallback and leaves the named place alone
// ---------------------------------------------------------------------------------------------

#[test]
fn config_manager_uses_the_standard_file_and_leaves_the_override_alone() {
    let rig = Rig::new();
    let long_dir = rig.root().join(long_name());
    let env = rig.env(Some(&long_dir.join("config.toml").to_string_lossy()));
    let ctx = linux(&env);

    let manager = ConfigManager::open_in(
        "config.toml",
        &ctx,
        Arc::new(ManualClock::new(NOW)),
        Arc::new(ManualTimers::new()),
    );

    assert_eq!(manager.config_file(), rig.standard());
    let port = manager
        .get_section("web_ui")
        .get("port")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    assert!(port > 0, "{port}");
    manager.shutdown();
    let made: Vec<_> = fs::read_dir(rig.root())
        .expect("read the directory")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("aaaa"))
        .collect();
    assert!(made.is_empty(), "{made:?}");
}

// ---------------------------------------------------------------------------------------------
// 5. The program starts (`import ai_intervention_agent.server` of Python)
// ---------------------------------------------------------------------------------------------

/// The program opens the config as the server does, and prints where it found it. Python imports
/// the server module and prints the same. A start that cannot go on exits with an error, so the
/// status is the assertion.
fn start_with(rig: &Rig, override_text: &str) -> (std::process::ExitStatus, String, String) {
    let home = rig.root().join("home");
    fs::create_dir_all(&home).expect("home");
    let output = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"))
        .arg("--print-config")
        .env_clear()
        .env(ENV_CONFIG_FILE, override_text)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", rig.root().join("xdg"))
        .env("APPDATA", rig.root().join("appdata"))
        .env("AI_INTERVENTION_AGENT_USER_MODE", "1")
        .current_dir(rig.root())
        .output()
        .expect("run the program");
    (
        output.status,
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn found_path(stdout: &str) -> String {
    let payload: serde_json::Value = serde_json::from_str(stdout).expect("JSON on stdout");
    payload["config_file_path"]
        .as_str()
        .expect("config_file_path")
        .to_owned()
}

#[test]
fn the_program_starts_with_a_name_that_is_too_long() {
    let rig = Rig::new();
    let override_text = rig.root().join(long_name()).join("config.toml");

    let (status, stdout, stderr) = start_with(&rig, &override_text.to_string_lossy());

    assert!(status.success(), "{stderr}");
    let found = found_path(&stdout);
    assert!(!found.contains(&long_name()), "{found}");
}

#[test]
fn the_program_starts_with_the_home_of_a_user_that_does_not_exist() {
    let rig = Rig::new();

    let (status, stdout, stderr) = start_with(&rig, "~no_such_user_r793/config.toml");

    assert!(status.success(), "{stderr}");
    assert!(!found_path(&stdout).contains("no_such_user_r793"));
}

#[test]
fn the_program_starts_with_a_directory_nobody_may_enter() {
    if is_root() {
        return;
    }
    let rig = Rig::new();
    let locked = Locked::new(&rig.root().join("locked"));

    let (status, stdout, stderr) =
        start_with(&rig, &locked.0.join("config.toml").to_string_lossy());

    assert!(status.success(), "{stderr}");
    assert!(
        !found_path(&stdout).starts_with(&*locked.0.to_string_lossy()),
        "the program used the place that nobody may enter"
    );
    fs::set_permissions(&locked.0, fs::Permissions::from_mode(0o755)).expect("chmod");
    assert!(!locked.0.join("config.toml").exists());
}
