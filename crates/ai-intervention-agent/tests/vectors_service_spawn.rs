//! Replays `contract/vectors/service_spawn.json`: the helpers that start the Web UI process.
//!
//! The recorder ran the Python helpers against real directories and real sockets. A replay builds
//! the same state, calls the Rust helper and compares what it returns and what it logs. The
//! words of an operating system error come from the platform, and the vectors were recorded on
//! macOS, so those comparisons run on Unix only.

mod service_support;

use std::ffi::OsString;
#[cfg(unix)]
use std::fs;
use std::net::TcpListener;
#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
use ai_intervention_agent::service::spawn::web_ui_log_path;
use ai_intervention_agent::service::spawn::{
    CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, Detach, LOG_LIMIT_BYTES, child_env, detach_for,
    is_port_available,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use service_support::{MANAGER, capture_lines, taken};

fn pairs_of(value: &Value) -> Vec<(OsString, OsString)> {
    value
        .as_array()
        .expect("a list of pairs")
        .iter()
        .map(|pair| {
            (
                OsString::from(pair[0].as_str().expect("a name")),
                OsString::from(pair[1].as_str().expect("a value")),
            )
        })
        .collect()
}

#[test]
fn the_limit_is_the_one_of_the_recorder() {
    let data = vectors::load("service_spawn").expect("load vectors");
    assert_eq!(data["constants"]["limit"], json!(LOG_LIMIT_BYTES));
}

#[test]
fn the_child_environment_matches_python() {
    let data = vectors::load("service_spawn").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["env"].as_array().expect("cases") {
        let got: Vec<Value> = child_env(&pairs_of(&case["parent"]))
            .into_iter()
            .map(|(name, value)| json!([name.to_string_lossy(), value.to_string_lossy()]))
            .collect();
        replay.check(
            "child env",
            &case["parent"],
            &Value::Array(got),
            &case["out"],
        );
    }
    replay.finish("service_spawn env");
}

/// Make the file system state that a case names, as the recorder does.
#[cfg(unix)]
fn build(root: &Path, case: &Value) -> std::path::PathBuf {
    let script_dir = root.join("app");
    let state = case["logs"].as_str().expect("a state");
    if state == "parent_missing" {
        return script_dir;
    }
    fs::create_dir(&script_dir).expect("app dir");
    let logs = script_dir.join("logs");
    match state {
        "dir" | "symlink_dir" => {
            if state == "dir" {
                fs::create_dir(&logs).expect("logs dir");
            } else {
                fs::create_dir(script_dir.join("real")).expect("real dir");
                #[cfg(unix)]
                std::os::unix::fs::symlink("real", &logs).expect("symlink");
            }
            let log = logs.join("web_ui.log");
            if let Some(size) = case.get("log").and_then(|spec| spec.get("size")) {
                let size = usize::try_from(size.as_u64().expect("a size")).expect("fits");
                fs::write(&log, vec![b'x'; size]).expect("log file");
            } else if case
                .get("log")
                .is_some_and(|spec| spec.get("dir").is_some())
            {
                fs::create_dir(&log).expect("log dir");
            }
        }
        "file" => fs::write(&logs, "a file").expect("logs file"),
        #[cfg(unix)]
        "dangling" => std::os::unix::fs::symlink("nowhere", &logs).expect("symlink"),
        _ => {}
    }
    script_dir
}

#[cfg(unix)]
fn clean(text: &str, root: &Path) -> String {
    text.replace(&root.display().to_string(), "{dir}")
}

#[cfg(unix)]
#[test]
fn the_log_path_matches_python() {
    let data = vectors::load("service_spawn").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["log"].as_array().expect("cases") {
        let root = tempfile::tempdir().expect("temp dir");
        let script_dir = build(root.path(), case);
        let (lines, _guard) = capture_lines(&[MANAGER]);
        let path = web_ui_log_path(&script_dir);
        let log = script_dir.join("logs").join("web_ui.log");
        let (kind, size) = if log.is_dir() {
            (json!("dir"), Value::Null)
        } else if log.is_file() {
            (
                json!("file"),
                json!(fs::metadata(&log).expect("meta").len()),
            )
        } else {
            (Value::Null, Value::Null)
        };
        let shown: Vec<Value> = taken(&lines)
            .as_array()
            .expect("lines")
            .iter()
            .map(|line| {
                Value::Array(
                    line.as_array()
                        .expect("a line")
                        .iter()
                        .map(|part| json!(clean(part.as_str().expect("text"), root.path())))
                        .collect(),
                )
            })
            .collect();
        let got = json!({
            "path": path.map(|path| path.strip_prefix(&script_dir).expect("inside").display().to_string()),
            "kind": kind,
            "size": size,
            "lines": shown,
        });
        let mut input = case.clone();
        input.as_object_mut().expect("a case").remove("out");
        replay.check("log path", &input, &got, &case["out"]);
    }
    replay.finish("service_spawn log");
}

#[test]
fn the_detachment_table_matches_python() {
    let data = vectors::load("service_spawn").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["detach"].as_array().expect("cases") {
        let platform = case["platform"].as_str().expect("a platform");
        // Python gives Windows no keyword, and this port gives it two flags. Both leave Windows
        // out of the new session that the other platforms get.
        let got = match detach_for(platform) {
            Detach::NewSession => json!({"start_new_session": true}),
            Detach::WindowsFlags => json!({}),
        };
        replay.check("detach", &case["platform"], &got, &case["out"]);
    }
    replay.finish("service_spawn detach");
    assert_eq!(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS, 0x208);
}

/// Hold a port on the loopback, or find one that is free.
fn port_for(held: bool) -> (u16, Option<TcpListener>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    if held {
        (port, Some(listener))
    } else {
        (port, None)
    }
}

/// The recorder ran on macOS. A line of the probe holds the number and the text of the error, and
/// Linux has other ones for the two errors that the cases cause.
fn as_recorded(line: &str) -> String {
    if cfg!(target_os = "linux") {
        line.replace(
            "errno=99, [Errno 99] Cannot assign requested address",
            "errno=49, [Errno 49] Can't assign requested address",
        )
        .replace(
            "errno=98, [Errno 98] Address already in use",
            "errno=48, [Errno 48] Address already in use",
        )
    } else {
        line.to_owned()
    }
}

#[tokio::test]
async fn the_port_probe_matches_python() {
    let data = vectors::load("service_spawn").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["probe"].as_array().expect("cases") {
        let host = case["host"].as_str().expect("a host");
        let (port, holder) = port_for(case["held"].as_bool().expect("held"));
        let (lines, _guard) = capture_lines(&[MANAGER]);
        let got = is_port_available(host, i64::from(port)).await;
        drop(holder);
        let mut input = case.clone();
        input.as_object_mut().expect("a case").remove("out");
        input.as_object_mut().expect("a case").remove("lines");
        replay.check("port probe", &input, &json!(got), &case["out"]);
        if case["lines"].is_null() {
            continue;
        }
        let shown: Vec<Value> = taken(&lines)
            .as_array()
            .expect("lines")
            .iter()
            .map(|line| {
                json!([
                    line[0],
                    as_recorded(
                        &line[1]
                            .as_str()
                            .expect("text")
                            .replace(&format!(":{port},"), ":{port},")
                    )
                ])
            })
            .collect();
        #[cfg(unix)]
        replay.check(
            "port probe lines",
            &input,
            &Value::Array(shown),
            &case["lines"],
        );
        #[cfg(not(unix))]
        drop(shown);
    }
    replay.finish("service_spawn probe");
}
