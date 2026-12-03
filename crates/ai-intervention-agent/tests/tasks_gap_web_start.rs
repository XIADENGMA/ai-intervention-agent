//! The Web UI process does not depend on its working directory.
//!
//! Locks `tests/test_task_id_url_safe_r780.py::TestTheWebUiDoesNotNeedTheWorkingDirectory`. The
//! Flask app asked the system for the working directory twice: for an `instance_path` that it
//! never used, and for a `.env` file that it then loaded into the environment. A deleted
//! directory crashed the child process, and a project `.env` leaked into it. The Python tests
//! build the app with a patched `os.getcwd` and read the source of `app.run`. Here the real
//! binary starts in a directory that was removed under it, and in a directory with a `.env`.

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use aiia_contract::Layout;
use aiia_contract::server::write_config;
use serde_json::{Map, Value, json};
use tempfile::TempDir;

/// What the control run puts in the environment and what the `.env` file says.
const BUILD_ID: &str = "from-the-dotenv-file";

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_ai-intervention-agent")
}

struct WebProcess {
    child: Child,
    port: u16,
    /// Held until the process is gone.
    _dir: TempDir,
}

impl Drop for WebProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .expect("bind")
        .local_addr()
        .expect("address")
        .port()
}

/// A state directory with a configuration, a home and a temp directory, as the contract harness
/// makes one. The configuration says nothing about the port: the command line does.
fn state() -> TempDir {
    let dir = tempfile::Builder::new()
        .prefix("aiia-gap-web-start-")
        .tempdir()
        .expect("state dir");
    for sub in ["home", "tmp", "work"] {
        std::fs::create_dir_all(dir.path().join(sub)).expect("create subdirectory");
    }
    let layout = Layout::discover().expect("workspace layout");
    write_config(
        &dir.path().join("config.toml"),
        &layout.config_template(),
        &Map::new(),
    )
    .expect("write config");
    dir
}

fn sub(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}

fn web_args(port: u16) -> Vec<String> {
    [
        "web",
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "--prompt",
        "",
        "--predefined-options",
        "",
    ]
    .iter()
    .map(|word| (*word).to_owned())
    .collect()
}

fn command(program: &str, dir: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", sub(dir, "home"))
        .env("TMPDIR", sub(dir, "tmp"))
        .env("LANG", "en_US.UTF-8")
        .env("NO_COLOR", "1")
        .env("AI_INTERVENTION_AGENT_CONFIG_FILE", sub(dir, "config.toml"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Start the Web UI in a directory that no longer exists. The shell makes the directory, enters
/// it, removes it and then replaces itself with the binary, which inherits the dead directory.
fn start_in_a_removed_directory() -> WebProcess {
    let dir = state();
    let port = free_port();
    let child = command("sh", dir.path())
        .arg("-c")
        .arg(
            r#"dir=$1; shift; cd "$dir/work" && mkdir doomed && cd doomed && rmdir ../doomed && exec "$0" "$@""#,
        )
        .arg(binary())
        .arg(dir.path())
        .args(web_args(port))
        .spawn()
        .expect("start the shell");
    WebProcess {
        child,
        port,
        _dir: dir,
    }
}

fn start_in_a_project(extra_env: &[(&str, &str)], dotenv: Option<&str>) -> WebProcess {
    let dir = state();
    let port = free_port();
    let work = dir.path().join("work");
    if let Some(text) = dotenv {
        std::fs::write(work.join(".env"), text).expect("write .env");
    }
    let child = command(binary(), dir.path())
        .envs(extra_env.iter().copied())
        .args(web_args(port))
        .current_dir(&work)
        .spawn()
        .expect("start the binary");
    WebProcess {
        child,
        port,
        _dir: dir,
    }
}

fn get(port: u16, path: &str) -> Option<(u16, String)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut text = String::new();
    stream.read_to_string(&mut text).ok()?;
    let status = text.split(' ').nth(1)?.parse().ok()?;
    let body = text.split_once("\r\n\r\n").map(|(_, body)| body)?;
    Some((status, body.to_owned()))
}

/// Wait until the process answers `/api/health`, or say why it did not.
fn wait_until_up(web: &mut WebProcess) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(status) = web.child.try_wait().map_err(|err| err.to_string())? {
            return Err(format!("the process exited early ({status})"));
        }
        if matches!(get(web.port, "/api/health"), Some((200, _))) {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err("the process did not answer /api/health in 40 seconds".to_owned());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn build_id(web: &WebProcess) -> Value {
    let (status, body) = get(web.port, "/api/capabilities").expect("capabilities answer");
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Value>(&body).expect("capabilities body")["build_id"].clone()
}

#[test]
fn the_server_starts_in_a_working_directory_that_was_removed() {
    let mut web = start_in_a_removed_directory();
    wait_until_up(&mut web).expect("a Web UI in a removed directory");
    let (status, body) = get(web.port, "/api/health").expect("health");
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&body).expect("health body")["status"],
        json!("ok")
    );
}

#[test]
fn a_dotenv_file_in_the_working_directory_is_not_read() {
    let line = format!("AIIA_BUILD_ID={BUILD_ID}\nHTTP_PROXY=http://127.0.0.1:9\n");
    let mut shown = start_in_a_project(&[], Some(&line));
    wait_until_up(&mut shown).expect("a Web UI beside a .env file");
    assert_eq!(build_id(&shown), json!(""));

    // The control: the same value in the environment does reach the server, so the probe sees
    // what a loaded `.env` would have changed.
    let mut control = start_in_a_project(&[("AIIA_BUILD_ID", BUILD_ID)], None);
    wait_until_up(&mut control).expect("the control Web UI");
    assert_eq!(build_id(&control), json!(BUILD_ID));
}
