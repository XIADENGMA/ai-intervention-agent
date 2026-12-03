//! A config file with wrong content logs one `ERROR` line and no traceback.
//!
//! Locks `tests/test_unparseable_config_logs_one_line.py`. A TOML syntax error, a repeated key
//! and a file that is not UTF-8 are mistakes in the file. The user fixes one line, so the error
//! line names the file and the place, the trace goes to `DEBUG`, and a `WARNING` says what the
//! program does next. An error that is not about the content, such as a file that the process may
//! not read, keeps its trace.
//!
//! Python hands a trace to the logger as `exc_info`. The Rust lines carry a field of that name, and
//! the support module reads it. Python patches `open` to raise `PermissionError` for the unreadable
//! file. Here the file loses its mode bits, which is the same failure from the system.

#![cfg(unix)]

mod config_log_support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use config_log_support::{Line, capture, of_level, said};
use serde_json::json;
use tracing::Level;

const CASES: [(&str, &[u8]); 3] = [
    ("syntax-error", b"[notification\nenabled = tru\n"),
    ("repeated-key", b"[web_ui]\nport = 18792\nport = 18793\n"),
    ("not-utf-8", b"[web_ui]\nport = \xff\xfe\n"),
];

const GOOD: &[u8] = b"[web_ui]\nport = 18792\n";

fn open(path: &Path) -> ConfigManager {
    let env = MapEnv::default();
    let ctx = PathContext {
        platform: Platform::current(),
        env: &env,
        cwd: std::env::current_dir().ok(),
        exe: std::env::current_exe().ok(),
    };
    ConfigManager::open_in(
        &path.to_string_lossy(),
        &ctx,
        Arc::new(ManualClock::new(1_800_000_000.0)),
        Arc::new(ManualTimers::new()),
    )
}

/// A file with this content in a directory of its own.
fn file_with(content: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("aiia-unparseable-")
        .tempdir()
        .expect("temp dir");
    let path = dir.path().join("config.toml");
    fs::write(&path, content).expect("write the config");
    (dir, path)
}

/// What each test does for every broken file of `CASES`.
fn for_each_case(check: impl Fn(&str, &Path)) {
    for (name, content) in CASES {
        let (_dir, path) = file_with(content);
        check(name, &path);
    }
}

fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// A file that its owner may not read. The mode comes back when the guard drops, so the
/// directory can be removed.
struct Unreadable(PathBuf);

impl Unreadable {
    fn new(path: &Path) -> Self {
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
        Self(path.to_path_buf())
    }
}

impl Drop for Unreadable {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
    }
}

fn errors(lines: &[Line]) -> Vec<&Line> {
    of_level(lines, Level::ERROR)
}

// ---------------------------------------------------------------------------------------------
// TestAFileWithWrongContent
// ---------------------------------------------------------------------------------------------

#[test]
fn one_error_line_names_the_file() {
    for_each_case(|name, path| {
        let (_manager, lines) = capture(|| open(path));
        let errors = errors(&lines);
        assert_eq!(errors.len(), 1, "{name}: {lines:?}");
        assert!(errors[0].text.starts_with("加载配置文件失败"), "{name}");
        assert!(errors[0].text.contains(&*path.to_string_lossy()), "{name}");
    });
}

#[test]
fn the_error_line_has_no_traceback() {
    for_each_case(|name, path| {
        let (_manager, lines) = capture(|| open(path));
        let errors = errors(&lines);
        assert_eq!(errors.len(), 1, "{name}");
        assert!(!errors[0].has_trace(), "{name}: the error line has a trace");
        assert!(!errors[0].text.contains("Traceback"), "{name}");
    });
}

#[test]
fn the_traceback_is_kept_at_debug() {
    for_each_case(|name, path| {
        let (_manager, lines) = capture(|| open(path));
        let kept = said(&lines, Level::DEBUG, "加载配置文件失败的调用栈");
        assert_eq!(kept.len(), 1, "{name}: {lines:?}");
        assert!(kept[0].has_trace(), "{name}");
    });
}

#[test]
fn a_warning_says_what_the_program_does_next() {
    for_each_case(|name, path| {
        let (_manager, lines) = capture(|| open(path));
        let said_next = of_level(&lines, Level::WARN)
            .iter()
            .any(|line| line.text.contains("先用默认配置运行") && line.text.contains("不会改写"));
        assert!(said_next, "{name}: {lines:?}");
    });
}

#[test]
fn the_file_stays_as_it_was() {
    for (name, content) in CASES {
        let (_dir, path) = file_with(content);
        let (_manager, _lines) = capture(|| open(&path));
        assert_eq!(fs::read(&path).expect("read"), content, "{name}");
    }
}

#[test]
fn the_program_runs_with_the_defaults() {
    for_each_case(|name, path| {
        let manager = open(path);
        assert_eq!(manager.get("web_ui.port"), Some(json!(8080)), "{name}");
    });
}

// ---------------------------------------------------------------------------------------------
// TestTheErrorLineOfASyntaxError
// ---------------------------------------------------------------------------------------------

#[test]
fn the_error_line_of_a_syntax_error_has_the_position_that_tomlkit_reports() {
    let (_dir, path) = file_with(CASES[0].1);
    let (_manager, lines) = capture(|| open(&path));
    let errors = errors(&lines);
    assert_eq!(errors.len(), 1, "{lines:?}");
    assert!(errors[0].text.contains("line 1"), "{}", errors[0].text);
}

// ---------------------------------------------------------------------------------------------
// TestAnErrorThatIsNotAboutTheContent
// ---------------------------------------------------------------------------------------------

#[test]
fn a_file_that_cannot_be_read_keeps_its_traceback() {
    if is_root() {
        return; // root reads any file
    }
    let (_dir, path) = file_with(GOOD);
    let manager = open(&path);
    let _locked = Unreadable::new(&path);

    let ((), lines) = capture(|| manager.reload());

    let errors = errors(&lines);
    assert_eq!(errors.len(), 1, "{lines:?}");
    assert!(errors[0].has_trace(), "the error line has no trace");
    assert!(
        errors[0].text.contains("Permission denied"),
        "{}",
        errors[0].text
    );
}

#[test]
fn a_file_that_cannot_be_read_is_not_said_to_be_left_alone() {
    if is_root() {
        return;
    }
    let (_dir, path) = file_with(GOOD);
    let manager = open(&path);
    let _locked = Unreadable::new(&path);

    let ((), lines) = capture(|| manager.reload());

    let said_next = of_level(&lines, Level::WARN)
        .iter()
        .any(|line| line.text.contains("先用默认配置运行"));
    assert!(!said_next, "{lines:?}");
}

// ---------------------------------------------------------------------------------------------
// TestTheNetworkSecurityReadOfTheSameFile
// ---------------------------------------------------------------------------------------------

#[test]
fn the_network_security_read_logs_one_error_line_without_a_traceback() {
    for_each_case(|name, path| {
        let manager = open(path);
        let (_section, lines) = capture(|| manager.get_network_security_config());

        let errors = said(&lines, Level::ERROR, "读取 network_security 配置失败");
        assert_eq!(errors.len(), 1, "{name}: {lines:?}");
        assert!(errors[0].text.contains(&*path.to_string_lossy()), "{name}");
        assert!(!errors[0].has_trace(), "{name}: the error line has a trace");
    });
}

#[test]
fn the_network_security_read_keeps_its_traceback_at_debug() {
    for_each_case(|name, path| {
        let manager = open(path);
        let (_section, lines) = capture(|| manager.get_network_security_config());

        let kept = said(
            &lines,
            Level::DEBUG,
            "读取 network_security 配置失败的调用栈",
        );
        assert_eq!(kept.len(), 1, "{name}: {lines:?}");
        assert!(kept[0].has_trace(), "{name}");
    });
}

#[test]
fn the_network_security_read_of_a_file_that_cannot_be_read_keeps_its_traceback() {
    if is_root() {
        return;
    }
    let (_dir, path) = file_with(GOOD);
    let manager = open(&path);
    let _locked = Unreadable::new(&path);

    let (_section, lines) = capture(|| manager.get_network_security_config());

    let errors = said(&lines, Level::ERROR, "读取 network_security 配置失败");
    assert_eq!(errors.len(), 1, "{lines:?}");
    assert!(errors[0].has_trace(), "the error line has no trace");
    assert!(said(&lines, Level::DEBUG, "调用栈").is_empty(), "{lines:?}");
}

// ---------------------------------------------------------------------------------------------
// TestTheTroubleshootingGuideQuotesTheRealLines
// ---------------------------------------------------------------------------------------------

const QUOTED: [&str; 3] = [
    "加载配置文件失败",
    "先用默认配置运行，不会改写这个配置文件",
    "读取 network_security 配置失败",
];

fn repository_file(relative: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(root.join(relative)).unwrap_or_else(|error| panic!("{relative}: {error}"))
}

/// Section 23 of the guide quotes the log lines. The code must still write them.
fn each_quoted_line_is_in_the_guide_and_in_the_code(guide: &str) {
    let page = repository_file(&format!("docs/{guide}"));
    let after = page
        .split_once("## 23. ")
        .unwrap_or_else(|| panic!("{guide} has no section 23"))
        .1;
    let section = after.split("\n## ").next().expect("a section");
    let code = repository_file("crates/ai-intervention-agent/src/config/manager.rs")
        + &repository_file("crates/ai-intervention-agent/src/config/manager_netsec.rs");

    for line in QUOTED {
        assert!(
            section.contains(line),
            "{guide} §23 does not quote {line:?}"
        );
        assert!(code.contains(line), "the code does not write {line:?}");
    }
}

#[test]
fn the_english_guide_quotes_the_real_lines() {
    each_quoted_line_is_in_the_guide_and_in_the_code("troubleshooting.md");
}

#[test]
fn the_chinese_guide_quotes_the_real_lines() {
    each_quoted_line_is_in_the_guide_and_in_the_code("troubleshooting.zh-CN.md");
}

// ---------------------------------------------------------------------------------------------
// `tests/test_config_manager.py`, TestReloadDiscardsPendingChanges
// ---------------------------------------------------------------------------------------------

/// `test_initial_load_does_not_warn_on_empty_pending`: a file that is fine opens and closes
/// without a line at `WARN` or above. The pending changes are empty at the first load, so the
/// code that drops them has nothing to report.
#[test]
fn a_good_file_opens_and_closes_without_a_warning() {
    let (_dir, path) = file_with(b"[notification]\nbark_url = \"https://A\"\n");

    let ((), lines) = capture(|| {
        let manager = open(&path);
        manager.shutdown();
    });

    assert!(of_level(&lines, Level::WARN).is_empty(), "{lines:?}");
    assert!(errors(&lines).is_empty(), "{lines:?}");
}
