//! Start a Web UI server in its own process, with its own state directory.
//!
//! The oracle and the candidate start the same way: fresh temp state, an isolated `HOME`, a config
//! file written from `config.toml.default` plus the scenario's overlay, a free local port, and the
//! repository root as the working directory (the oracle folder, for the oracle). Neither one can
//! reach the user's real config or tasks.

use std::io::Write as _;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};
use tempfile::TempDir;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Value as TomlValue};

use crate::scenario::Scenario;

/// Which program serves the scenario.
#[derive(Debug, Clone)]
pub enum Target {
    /// The Python Web UI, through `tools/golden/serve.py` of the oracle folder.
    Oracle {
        python: PathBuf,
        /// The oracle folder. The process starts in it, so a path that a scenario names relative
        /// to the root is the path in the oracle's own tree.
        root: PathBuf,
        /// Directory that holds the `ai_intervention_agent` package.
        src: PathBuf,
        serve_script: PathBuf,
    },
    /// The Rust binary. It runs `web --host ... --port ...`.
    Candidate { binary: PathBuf },
}

impl Target {
    pub fn label(&self) -> &'static str {
        match self {
            Target::Oracle { .. } => "oracle",
            Target::Candidate { .. } => "candidate",
        }
    }
}

pub struct Server {
    /// Behind a lock because a scenario that waits for the process to exit only holds `&Server`.
    child: Mutex<Child>,
    pub base_url: String,
    pub port: u16,
    state: Option<TempDir>,
    state_path: PathBuf,
    /// Held until the server is gone, so that no other harness picks the port meanwhile.
    _port_claim: PortClaim,
}

/// Why a start failed. A taken port is the only failure that a second try can cure.
enum StartFailure {
    PortTaken(anyhow::Error),
    Other(anyhow::Error),
}

/// How many times `Server::start` picks a port before it gives up on a taken one.
const START_ATTEMPTS: usize = 4;

impl Server {
    /// Start the server. The port is free when it is picked, and another scenario that runs at
    /// the same time may take it before the server binds. A server that dies on a taken port
    /// is started again on a new port. Any other failure is final.
    pub fn start(target: &Target, scenario: &Scenario, config_template: &Path) -> Result<Self> {
        retry_on_taken_port(START_ATTEMPTS, || {
            Self::start_once(target, scenario, config_template)
        })
    }

    fn start_once(
        target: &Target,
        scenario: &Scenario,
        config_template: &Path,
    ) -> std::result::Result<Self, StartFailure> {
        let mut server =
            Self::spawn(target, scenario, config_template).map_err(StartFailure::Other)?;
        server.wait_ready(target)?;
        Ok(server)
    }

    fn spawn(target: &Target, scenario: &Scenario, config_template: &Path) -> Result<Self> {
        let state = tempfile::Builder::new()
            .prefix("aiia-contract-")
            .tempdir_in(short_tmp_root())
            .context("create state dir")?;
        let state_path = state
            .path()
            .canonicalize()
            .context("canonicalize state dir")?;
        for sub in ["home", "tmp", "data"] {
            std::fs::create_dir_all(state_path.join(sub))?;
        }
        let config_file = state_path.join("config.toml");
        match &scenario.config_text {
            Some(text) => std::fs::write(&config_file, text)?,
            None => write_config(&config_file, config_template, &scenario.config)?,
        }

        let (port, port_claim) = claim_port()?;
        let host_is_set = scenario
            .server_args
            .iter()
            .any(|arg| arg == "--host" || arg.starts_with("--host="));
        let mut args: Vec<String> = Vec::new();
        if !host_is_set {
            args.extend(["--host".to_owned(), "127.0.0.1".to_owned()]);
        }
        args.extend(
            [
                "--port",
                &port.to_string(),
                "--prompt",
                "",
                "--predefined-options",
                "",
            ]
            .iter()
            .map(|s| (*s).to_owned()),
        );
        args.extend(scenario.server_args.iter().cloned());

        let mut cmd = match target {
            Target::Oracle {
                python,
                serve_script,
                ..
            } => {
                let mut c = Command::new(python);
                c.arg(serve_script).arg(&state_path).args(&args);
                c
            }
            Target::Candidate { binary } => {
                let mut c = Command::new(binary);
                c.arg("web").args(&args);
                c
            }
        };
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", state_path.join("home"))
            .env("TMPDIR", state_path.join("tmp"))
            .env("LANG", "en_US.UTF-8")
            .env("NO_COLOR", "1")
            .env("AI_INTERVENTION_AGENT_CONFIG_FILE", &config_file);
        if let Target::Oracle { src, .. } = target {
            cmd.env("AIIA_ORACLE_SRC", src)
                .env("PYTHONPATH", src)
                .env("PYTHONUNBUFFERED", "1")
                .env("PYTHONDONTWRITEBYTECODE", "1");
        }
        for (k, v) in &scenario.env {
            cmd.env(k, v);
        }
        // The server starts in the repository root, which holds the config template. `cargo xtask`
        // runs there and `cargo test` runs in the crate directory. Without this line a scenario
        // that names a fixture by a relative path passes under one and fails under the other.
        // The oracle starts in its own folder, which may be another checkout.
        match target {
            Target::Oracle { root, .. } => {
                cmd.current_dir(root);
            }
            Target::Candidate { .. } => {
                if let Some(root) = config_template.parent() {
                    cmd.current_dir(root);
                }
            }
        }

        let log = std::fs::File::create(state_path.join("server.log"))?;
        cmd.stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log));

        let child = cmd
            .spawn()
            .with_context(|| format!("start {} server: {cmd:?}", target.label()))?;
        Ok(Server {
            child: Mutex::new(child),
            base_url: format!("http://127.0.0.1:{port}"),
            port,
            state: Some(state),
            state_path,
            _port_claim: port_claim,
        })
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_path
    }

    pub fn pid(&self) -> u32 {
        self.child().id()
    }

    fn child(&self) -> MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stop the process at once, as a crash would.
    pub fn kill(&mut self) {
        let _ = self.child().kill();
        let _ = self.child().wait();
    }

    /// Wait until the process has ended, for at most `timeout`. The exit code is `None` for a
    /// process that a signal ended. The outer `None` means that it was still running.
    pub fn wait_for_exit(&self, timeout: Duration) -> Option<Option<i32>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(Some(status)) = self.child().try_wait() {
                return Some(status.code());
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn wait_ready(&mut self, target: &Target) -> std::result::Result<(), StartFailure> {
        let deadline = Instant::now() + Duration::from_secs(40);
        let probe = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .map_err(|err| StartFailure::Other(err.into()))?;
        let url = format!("{}/api/health", self.base_url);
        loop {
            let exited = self
                .child()
                .try_wait()
                .map_err(|err| StartFailure::Other(err.into()))?;
            if let Some(status) = exited {
                let log = self.log_tail();
                let err = anyhow!(
                    "{} server exited early ({status}). Log:\n{log}",
                    target.label()
                );
                return Err(if port_is_taken(&log) {
                    StartFailure::PortTaken(err)
                } else {
                    StartFailure::Other(err)
                });
            }
            if probe.get(&url).send().is_ok() {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(StartFailure::Other(anyhow!(
                    "{} server not ready after 40 s. Log:\n{}",
                    target.label(),
                    self.log_tail()
                )));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    pub fn log_tail(&self) -> String {
        let text = std::fs::read_to_string(self.state_path.join("server.log")).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.len().saturating_sub(40);
        lines[start..].join("\n")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child().kill();
        let _ = self.child().wait();
        if let Some(state) = self.state.take()
            && std::env::var_os("AIIA_CONTRACT_KEEP").is_some()
        {
            let kept = state.keep();
            eprintln!("kept state dir: {}", kept.display());
        }
    }
}

/// A short temp root: paths stay short, and logs are easy to find.
fn short_tmp_root() -> PathBuf {
    for candidate in ["/private/tmp", "/tmp"] {
        let p = Path::new(candidate);
        if p.is_dir() {
            return p.to_path_buf();
        }
    }
    std::env::temp_dir()
}

/// Run `once` until it works, it fails for another reason than a taken port, or `attempts`
/// tries are spent.
fn retry_on_taken_port<T>(
    attempts: usize,
    mut once: impl FnMut() -> std::result::Result<T, StartFailure>,
) -> Result<T> {
    let mut tries = 1;
    loop {
        match once() {
            Ok(value) => return Ok(value),
            Err(StartFailure::PortTaken(_)) if tries < attempts => tries += 1,
            Err(StartFailure::PortTaken(err) | StartFailure::Other(err)) => return Err(err),
        }
    }
}

/// Whether the log of a server that died says that its port was in use. Python writes
/// `Address already in use`. Rust writes `Address already in use (os error 48)`.
fn port_is_taken(log: &str) -> bool {
    let log = log.to_ascii_lowercase();
    log.contains("address already in use") || log.contains("address in use")
}

fn free_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("find a free port")?;
    Ok(listener.local_addr()?.port())
}

/// A claim on a port number that every harness on this machine respects.
///
/// `free_port` finds a port that nobody listens on and gives it back at once. Two scenarios that
/// ask at about the same time, in one harness or in two, can get the same number. The second
/// server then dies on the taken port. Its probe of `/api/health` meanwhile succeeds against the
/// first server, so the scenario talks to a stranger, and it loses the server when the stranger
/// stops. A file in a shared folder records the claim, and the claim ends with the server.
struct PortClaim {
    path: PathBuf,
}

impl Drop for PortClaim {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A claim older than this belongs to a harness that died before it could clean up.
const CLAIM_STALE: Duration = Duration::from_secs(600);

/// How many ports `claim_port` tries before it gives up.
const CLAIM_TRIES: usize = 200;

fn claim_port() -> Result<(u16, PortClaim)> {
    let dir = short_tmp_root().join("aiia-contract-ports");
    std::fs::create_dir_all(&dir).context("create the folder of port claims")?;
    for _ in 0..CLAIM_TRIES {
        let port = free_port()?;
        let path = dir.join(format!("{port}.claim"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                return Ok((port, PortClaim { path }));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = std::fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age > CLAIM_STALE);
                if stale {
                    let _ = std::fs::remove_file(&path);
                }
            }
            Err(e) => return Err(e).context("claim a port"),
        }
    }
    bail!("no port found that another harness has not claimed")
}

/// Copy the default template and write the scenario's overlay over it.
pub fn write_config(dest: &Path, template: &Path, overlay: &Map<String, Value>) -> Result<()> {
    let text = std::fs::read_to_string(template)
        .with_context(|| format!("read config template {}", template.display()))?;
    let mut doc: DocumentMut = text.parse().context("parse config template")?;
    for (table, value) in overlay {
        match value {
            Value::Object(entries) => {
                for (key, entry) in entries {
                    doc[table.as_str()][key.as_str()] = Item::Value(to_toml(entry)?);
                }
            }
            other => doc[table.as_str()] = Item::Value(to_toml(other)?),
        }
    }
    std::fs::write(dest, doc.to_string())?;
    Ok(())
}

fn to_toml(value: &Value) -> Result<TomlValue> {
    Ok(match value {
        Value::Null => return Err(anyhow!("TOML has no null")),
        Value::Bool(b) => TomlValue::from(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                TomlValue::from(i)
            } else if let Some(f) = n.as_f64() {
                TomlValue::from(f)
            } else {
                return Err(anyhow!("number {n} does not fit TOML"));
            }
        }
        Value::String(s) => TomlValue::from(s.as_str()),
        Value::Array(items) => {
            let mut array = Array::new();
            for item in items {
                array.push(to_toml(item)?);
            }
            TomlValue::Array(array)
        }
        Value::Object(map) => {
            let mut table = InlineTable::new();
            for (k, v) in map {
                table.insert(k, to_toml(v)?);
            }
            TomlValue::InlineTable(table)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claimed_ports_are_all_different_until_the_claim_ends() {
        let claims: Vec<(u16, PortClaim)> =
            (0..40).map(|_| claim_port().expect("a claim")).collect();
        let mut ports: Vec<u16> = claims.iter().map(|(port, _)| *port).collect();
        ports.sort_unstable();
        ports.dedup();
        assert_eq!(ports.len(), claims.len());
        let files: Vec<PathBuf> = claims.iter().map(|(_, claim)| claim.path.clone()).collect();
        assert!(files.iter().all(|path| path.exists()));
        drop(claims);
        assert!(files.iter().all(|path| !path.exists()));
    }

    #[test]
    fn a_taken_port_shows_in_the_logs_of_both_servers() {
        assert!(port_is_taken("OSError: [Errno 48] Address already in use"));
        assert!(port_is_taken("Error: Address already in use (os error 48)"));
        assert!(!port_is_taken(
            "ModuleNotFoundError: No module named 'flask'"
        ));
    }

    #[test]
    fn a_taken_port_gets_a_new_try() {
        let mut calls = 0;
        let value = retry_on_taken_port(4, || {
            calls += 1;
            if calls < 3 {
                Err(StartFailure::PortTaken(anyhow!("taken")))
            } else {
                Ok(calls)
            }
        });
        assert_eq!(value.expect("the third try works"), 3);
    }

    #[test]
    fn a_taken_port_gives_up_after_the_last_try() {
        let mut calls = 0;
        let value: Result<()> = retry_on_taken_port(4, || {
            calls += 1;
            Err(StartFailure::PortTaken(anyhow!("taken")))
        });
        assert!(value.is_err());
        assert_eq!(calls, 4);
    }

    #[test]
    fn another_failure_is_final() {
        let mut calls = 0;
        let value: Result<()> = retry_on_taken_port(4, || {
            calls += 1;
            Err(StartFailure::Other(anyhow!("no such program")))
        });
        assert_eq!(
            value.expect_err("fails at once").to_string(),
            "no such program"
        );
        assert_eq!(calls, 1);
    }
}
