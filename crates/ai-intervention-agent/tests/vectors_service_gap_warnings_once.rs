//! Replays `contract/vectors/service_gap_warnings_once.json`: the cause and the text of the two
//! lines that a read-only install makes the service manager say once.
//!
//! `tests/test_read_only_warnings_are_said_once_r1054.py` and
//! `tests/test_read_only_package_dir_r755.py` count the WARNING and the DEBUG that the logger
//! makes of them. `service_gap_warnings_once.rs` counts them with the real pipeline. What a count
//! cannot tell is whether the words are the words of Python, and whether a second folder gets a
//! cause of its own. The vector holds the text and the cause that Python gave, for a folder that
//! cannot be made and for a log file that cannot be opened.

mod service_gap_support;
mod service_support;

use std::fs;
use std::path::Path;

use ai_intervention_agent::service::spawn::web_ui_log_path;
use ai_intervention_agent::service::version::own_version;
use aiia_contract::vectors;
use serde_json::{Value, json};
use service_gap_support::{Rig, config_for};
use service_support::world::{FakeSpawner, Script, free_port};
use service_support::{MANAGER, capture_lines, taken};

fn load() -> Value {
    vectors::load("service_gap_warnings_once").expect("load the service_gap_warnings_once vectors")
}

/// A recorded text with the folder that the recorder called `marker` named as it is here.
fn written(text: &Value, marker: &str, folder: &Path) -> String {
    text.as_str()
        .expect("a text")
        .replace(marker, &folder.to_string_lossy())
}

/// The warnings that Python made, as the lines that the capture keeps: `[level, text, cause]`.
fn recorded_lines(warnings: &Value, marker: &str, folder: &Path) -> Vec<Value> {
    warnings
        .as_array()
        .expect("a list of warnings")
        .iter()
        .map(|warning| {
            json!([
                "warning",
                written(&warning["text"], marker, folder),
                written(&warning["cause"], marker, folder)
            ])
        })
        .collect()
}

/// `test_no_log_path_when_the_logs_folder_cannot_be_created` and the three tests of
/// `TestTheLogsFolderThatCannotBeCreated`: no path, and a warning that names the folder, with the
/// cause that keeps it from repeating.
#[test]
fn a_logs_folder_that_cannot_be_made_says_what_python_says() {
    let case = &load()["logs_folder_blocked"];
    let root = tempfile::tempdir().expect("temp dir");
    let folder = root.path().join("folder");
    fs::create_dir(&folder).expect("the package folder");
    fs::write(folder.join("logs"), "not a folder").expect("the file that blocks the folder");
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let asked = case["results"].as_array().expect("the answers").len();
    let results: Vec<Value> = (0..asked)
        .map(|_| json!(web_ui_log_path(&folder)))
        .collect();

    assert_eq!(json!(results), case["results"]);
    assert_eq!(
        taken(&lines),
        json!(recorded_lines(&case["warnings"], "{dir}/folder", &folder))
    );
}

/// `test_the_web_ui_starts_when_there_is_nowhere_to_write_its_log` and the tests of
/// `TestTheLogFileThatCannotBeOpened`: a start with a folder where the log file should be gives
/// the warning of Python, once per start as the capture sees it, and the Web UI is started each
/// time with no log.
#[tokio::test]
async fn a_log_file_that_cannot_be_opened_says_what_python_says_and_the_start_goes_on() {
    let case = &load()["log_file_blocked"];
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = Rig::new(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &spawner,
        |_timing| {},
    );
    fs::create_dir_all(rig.dir.path().join("logs").join("web_ui.log"))
        .expect("the folder that blocks the file");
    // After the rig, so that this capture is the one that the start reaches.
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let started = case["started"].as_array().expect("the starts");
    let without_log = case["stderr_is_devnull"]
        .as_array()
        .expect("the standard errors");
    assert_eq!(started.len(), without_log.len());
    for (start, (count, devnull)) in started.iter().zip(without_log).enumerate() {
        let before = spawner.launched().len();
        rig.ensure().await;
        let launched = spawner.launched();
        assert_eq!(
            json!(launched.len() - before),
            *count,
            "start {start} launches as many processes as Python"
        );
        assert_eq!(
            json!(!launched[before].has_log),
            *devnull,
            "start {start} throws the standard error away as Python does"
        );
        rig.end_the_web_ui(port).await;
    }

    let said: Vec<Value> = taken(&lines)
        .as_array()
        .expect("lines")
        .iter()
        .filter(|line| line[0] == "warning")
        .cloned()
        .collect();
    assert_eq!(
        Value::Array(said),
        json!(recorded_lines(
            &case["warnings"],
            "{dir}/package",
            rig.dir.path()
        ))
    );
}
