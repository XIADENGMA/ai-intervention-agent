//! Starting the Web UI process and stopping it again.
//!
//! The command line, the environment, the log file and the detachment from this process are the
//! ones of `start_web_service`. A [`Spawner`] turns them into a process, so that a test can start
//! a stand-in that no operating system knows.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};

use crate::config::pyrepr::repr_text;
use crate::mcp::settings::WebUiSettings;

use super::MANAGER_LOGGER;

/// The directory beside the Web UI data that holds its log, and the name of the log.
pub const LOG_DIR_NAME: &str = "logs";
pub const LOG_FILE_NAME: &str = "web_ui.log";

/// A log that grew past this size is emptied when the next Web UI starts.
pub const LOG_LIMIT_BYTES: u64 = 5 * 1024 * 1024;

/// The setting that makes a Python child write any character to its log instead of failing on
/// one that the locale cannot encode. The Web UI of this crate ignores it. It stays so that a
/// Python Web UI started by this process behaves as one started by the Python manager.
pub const CHILD_ENCODING: (&str, &str) = ("PYTHONIOENCODING", "utf-8:backslashreplace");

// ------------------------------------------------------------------------------- the command

/// What starts a Web UI: a program and the arguments that come before the flags of the Web UI.
///
/// For this binary the arguments are `web`. For a Python Web UI they are `-u` and the path of
/// `web_ui.py`, which is the command line of the Python manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebUiCommand {
    pub program: PathBuf,
    pub leading: Vec<OsString>,
}

impl WebUiCommand {
    /// This binary with its `web` subcommand.
    pub fn this_binary() -> io::Result<Self> {
        Ok(Self {
            program: std::env::current_exe()?,
            leading: vec![OsString::from("web")],
        })
    }

    /// The flags that the Python manager passes, in its order. The first prompt and the options
    /// are empty, the Web UI exits by itself when no MCP process holds a lease.
    pub fn flags(settings: &WebUiSettings) -> Vec<OsString> {
        [
            "--prompt",
            "",
            "--predefined-options",
            "",
            "--host",
            &settings.host,
            "--port",
            &settings.port.to_string(),
            "--external-base-url",
            &settings.external_base_url,
            "--mdns-hostname",
            &settings.mdns_hostname,
            "--trusted-hosts",
            &settings.trusted_hosts.join(","),
            "--exit-when-unused",
        ]
        .into_iter()
        .map(OsString::from)
        .collect()
    }

    /// The arguments after the program.
    pub fn arguments(&self, settings: &WebUiSettings) -> Vec<OsString> {
        let mut all = self.leading.clone();
        all.extend(Self::flags(settings));
        all
    }

    /// The command line as the log shows it: the words joined by one space, an empty argument
    /// leaving two spaces, as `' '.join(args)` does.
    pub fn line(&self, settings: &WebUiSettings) -> String {
        let mut words = vec![self.program.to_string_lossy().into_owned()];
        words.extend(
            self.arguments(settings)
                .iter()
                .map(|word| word.to_string_lossy().into_owned()),
        );
        words.join(" ")
    }
}

/// `_web_ui_child_env`: the environment of this process with the encoding setting. An existing
/// value of the setting is replaced where it stands.
pub fn child_env(parent: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
    let (name, value) = CHILD_ENCODING;
    let mut out: Vec<(OsString, OsString)> = parent.to_vec();
    match out.iter_mut().find(|(key, _)| key == OsStr::new(name)) {
        Some(entry) => entry.1 = OsString::from(value),
        None => out.push((OsString::from(name), OsString::from(value))),
    }
    out
}

// ---------------------------------------------------------------------------- detaching

/// How the Web UI is cut loose from the process that started it.
///
/// Without it the Web UI and the MCP process share a process group, and a signal that the host
/// sends to the group (a closed window, Ctrl-C) takes the Web UI along while another window uses
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detach {
    /// Its own process group on Unix. Python makes a new session (`start_new_session`), which
    /// needs `setsid` in the child, and that cannot be written without `unsafe`.
    NewSession,
    /// `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS`. Python passes nothing on Windows.
    WindowsFlags,
}

pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
pub const DETACHED_PROCESS: u32 = 0x0000_0008;

/// `_detached_spawn_kwargs`: what `sys.platform` says about how to detach.
pub fn detach_for(platform: &str) -> Detach {
    if platform == "win32" {
        Detach::WindowsFlags
    } else {
        Detach::NewSession
    }
}

impl Detach {
    /// The way of the platform that this build runs on.
    pub fn current() -> Self {
        detach_for(if cfg!(windows) { "win32" } else { "posix" })
    }

    fn apply(self, command: &mut Command) {
        #[cfg(unix)]
        if self == Self::NewSession {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        if self == Self::WindowsFlags {
            use std::os::windows::process::CommandExt;
            command.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
        }
        #[cfg(not(any(unix, windows)))]
        let _ = (self, command);
    }
}

// ------------------------------------------------------------------------------ errors in text

/// `str(OSError)`: `[Errno 13] Permission denied: '/path'`.
///
/// The reason is the text of the operating system, which `io::Error` shows before its own
/// ` (os error N)`. An error without an operating system code has no number to show.
pub fn os_error_text(error: &io::Error, path: Option<&Path>) -> String {
    let Some(code) = error.raw_os_error() else {
        return error.to_string();
    };
    let text = error.to_string();
    let reason = text.split(" (os error").next().unwrap_or(&text);
    match path {
        Some(path) => format!(
            "[Errno {code}] {reason}: {}",
            repr_text(&path.to_string_lossy())
        ),
        None => format!("[Errno {code}] {reason}"),
    }
}

// ----------------------------------------------------------------------------- the log file

/// `_get_web_ui_log_path`: the log of the Web UI, in a `logs` directory that it creates under
/// `dir`. A log over [`LOG_LIMIT_BYTES`] is emptied. `None` when the directory cannot be made.
pub fn web_ui_log_path(dir: &Path) -> Option<PathBuf> {
    let log_dir = dir.join(LOG_DIR_NAME);
    // `mkdir(exist_ok=True)` forgives any error when the path is a directory already.
    if let Err(error) = fs::create_dir(&log_dir)
        && !log_dir.is_dir()
    {
        crate::warning_once!(
            target: MANAGER_LOGGER,
            format!("create-log-dir:{}", log_dir.display()),
            "无法创建日志目录 {}: {}，子进程日志将被丢弃",
            log_dir.display(),
            os_error_text(&error, Some(&log_dir))
        );
        return None;
    }
    let log_path = log_dir.join(LOG_FILE_NAME);
    if fs::metadata(&log_path).is_ok_and(|meta| meta.len() > LOG_LIMIT_BYTES) {
        // A failure to empty it leaves it as it is.
        let _ = fs::write(&log_path, "");
    }
    Some(log_path)
}

/// Open the log for appending. `None` when it cannot be opened: the log of the Web UI is then
/// dropped, and the cause is named once.
pub fn open_log(path: &Path) -> Option<File> {
    match OpenOptions::new().create(true).append(true).open(path) {
        Ok(file) => Some(file),
        Err(error) => {
            crate::warning_once!(
                target: MANAGER_LOGGER,
                format!("open-log-file:{}", path.display()),
                "无法打开日志文件 {}: {}，子进程日志将被丢弃",
                path.display(),
                os_error_text(&error, Some(path))
            );
            None
        }
    }
}

// ------------------------------------------------------------------------- the port probe

/// The number that `socket.AF_INET6` has on this platform, which the debug line of the probe
/// shows. `AF_INET` is 2 everywhere.
const fn af_inet6() -> i32 {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        30
    } else if cfg!(windows) {
        23
    } else if cfg!(any(target_os = "freebsd", target_os = "dragonfly")) {
        28
    } else if cfg!(any(target_os = "openbsd", target_os = "netbsd")) {
        24
    } else {
        10
    }
}

/// `_is_port_available`: can the address be bound? A probe before the start, so that a port that
/// something else holds is named at once and not after the whole wait for the health check.
///
/// Only one family is tried, as the Python probe does: IPv6 for a host with a colon, IPv4 for
/// anything else. The probe closes the socket at once, so another program may take the port
/// before the Web UI binds it. The Web UI then fails to start and the start reports it.
pub async fn is_port_available(host: &str, port: i64) -> bool {
    let v6 = host.contains(':');
    let family = if v6 { af_inet6() } else { 2 };
    let outcome = bind_once(host, port, v6).await;
    match outcome {
        Ok(()) => true,
        Err(error) => {
            let errno = error
                .raw_os_error()
                .map_or_else(|| "None".to_owned(), |code| code.to_string());
            tracing::debug!(
                target: MANAGER_LOGGER,
                "_is_port_available({host}:{port}, family={family}) bind 失败: exc.errno={errno}, {}",
                os_error_text(&error, None)
            );
            false
        }
    }
}

async fn bind_once(host: &str, port: i64, v6: bool) -> io::Result<()> {
    let number = u16::try_from(port)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "port must be 0-65535"))?;
    // An empty host means every address, as for `bind(("", port))`.
    let name = if host.is_empty() { "0.0.0.0" } else { host };
    let address = tokio::net::lookup_host((name, number))
        .await?
        .find(|address| address.is_ipv6() == v6)
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::AddrNotAvailable, "no address of the family")
        })?;
    TcpListener::bind(address).map(drop)
}

// ---------------------------------------------------------------------------- the process

/// What `Popen` is given.
#[derive(Debug)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    /// Where the standard error goes. Without it, nowhere.
    pub log: Option<File>,
    pub detach: Detach,
}

/// A started process, as the manager needs to see it.
pub trait ChildProcess: Send {
    fn id(&self) -> u32;

    /// `Popen.poll()`: the exit code when the process has ended. A process that a signal ended
    /// has the negative number of the signal, as in Python.
    fn poll(&mut self) -> io::Result<Option<i32>>;

    /// `Popen.terminate()`: SIGTERM on Unix, an end of the process on Windows.
    fn terminate(&mut self) -> io::Result<()>;

    /// `Popen.kill()`.
    fn kill(&mut self) -> io::Result<()>;
}

/// Starts processes.
pub trait Spawner: Send + Sync {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>>;
}

/// The operating system.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsSpawner;

impl Spawner for OsSpawner {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .env_clear()
            .envs(launch.env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(match launch.log {
                Some(file) => Stdio::from(file),
                None => Stdio::null(),
            });
        launch.detach.apply(&mut command);
        Ok(Box::new(OsChild(command.spawn()?)))
    }
}

struct OsChild(Child);

/// The code that Python reports: the exit code, or minus the number of the signal.
fn code_of(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return -signal;
        }
    }
    -1
}

impl ChildProcess for OsChild {
    fn id(&self) -> u32 {
        self.0.id()
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        Ok(self.0.try_wait()?.map(code_of))
    }

    fn terminate(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        {
            use rustix::process::{Pid, Signal, kill_process};
            // A process that ended already and was not waited for is a zombie, and the signal
            // reaches it without harm. One that was waited for has no process to signal, and
            // Python's `terminate` then does nothing.
            if self.0.try_wait()?.is_some() {
                return Ok(());
            }
            kill_process(Pid::from_child(&self.0), Signal::TERM).map_err(io::Error::from)
        }
        #[cfg(not(unix))]
        {
            self.0.kill()
        }
    }

    fn kill(&mut self) -> io::Result<()> {
        self.0.kill()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> WebUiSettings {
        WebUiSettings {
            host: "127.0.0.1".to_owned(),
            port: 8080,
            language: "auto".to_owned(),
            timeout: 30,
            max_retries: 3,
            retry_delay: 1.0,
            external_base_url: String::new(),
            mdns_hostname: "ai.local".to_owned(),
            trusted_hosts: vec!["a.example".to_owned(), "b.example".to_owned()],
            replace_older_web_ui: true,
        }
    }

    #[test]
    fn the_flags_are_the_ones_of_the_python_manager() {
        let flags: Vec<String> = WebUiCommand::flags(&settings())
            .iter()
            .map(|flag| flag.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            flags,
            [
                "--prompt",
                "",
                "--predefined-options",
                "",
                "--host",
                "127.0.0.1",
                "--port",
                "8080",
                "--external-base-url",
                "",
                "--mdns-hostname",
                "ai.local",
                "--trusted-hosts",
                "a.example,b.example",
                "--exit-when-unused",
            ]
        );
    }

    #[test]
    fn the_log_shows_the_words_joined_by_one_space() {
        let command = WebUiCommand {
            program: PathBuf::from("/usr/bin/ai"),
            leading: vec![OsString::from("web")],
        };
        assert_eq!(
            command.line(&settings()),
            "/usr/bin/ai web --prompt  --predefined-options  --host 127.0.0.1 --port 8080 \
             --external-base-url  --mdns-hostname ai.local --trusted-hosts a.example,b.example \
             --exit-when-unused"
        );
    }

    #[test]
    fn a_python_web_ui_gets_the_command_line_of_the_python_manager() {
        let command = WebUiCommand {
            program: PathBuf::from("/venv/bin/python"),
            leading: vec![OsString::from("-u"), OsString::from("/src/web_ui.py")],
        };
        let line = command.line(&settings());
        assert!(line.starts_with(
            "/venv/bin/python -u /src/web_ui.py --prompt  --predefined-options  --host"
        ));
    }

    #[test]
    fn the_encoding_setting_is_added_or_replaced_where_it_stands() {
        let pair = |key: &str, value: &str| (OsString::from(key), OsString::from(value));
        assert_eq!(
            child_env(&[pair("A", "1")]),
            [
                pair("A", "1"),
                pair("PYTHONIOENCODING", "utf-8:backslashreplace")
            ]
        );
        assert_eq!(
            child_env(&[pair("PYTHONIOENCODING", "latin-1"), pair("B", "2")]),
            [
                pair("PYTHONIOENCODING", "utf-8:backslashreplace"),
                pair("B", "2")
            ]
        );
        assert_eq!(
            child_env(&[]),
            [pair("PYTHONIOENCODING", "utf-8:backslashreplace")]
        );
    }

    #[test]
    fn only_windows_is_detached_in_its_own_way() {
        for platform in [
            "linux",
            "darwin",
            "cygwin",
            "freebsd14",
            "aix",
            "emscripten",
            "",
        ] {
            assert_eq!(detach_for(platform), Detach::NewSession, "{platform}");
        }
        assert_eq!(detach_for("win32"), Detach::WindowsFlags);
        assert_eq!(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS, 0x208);
    }

    #[test]
    fn an_os_error_reads_like_the_python_one() {
        let error = io::Error::from_raw_os_error(2);
        let path = Path::new("/no/such/web ui's");
        let text = os_error_text(&error, Some(path));
        assert!(text.starts_with("[Errno 2] "), "{text}");
        assert!(text.ends_with(": \"/no/such/web ui's\""), "{text}");
        assert!(!text.contains("os error"), "{text}");
        assert_eq!(
            os_error_text(&io::Error::other("plain"), Some(path)),
            "plain"
        );
        assert_eq!(
            os_error_text(&error, None),
            "[Errno 2] No such file or directory"
        );
    }

    #[test]
    fn a_log_over_the_limit_is_emptied_and_a_small_one_is_kept() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = web_ui_log_path(dir.path()).expect("a log path");
        assert_eq!(path, dir.path().join("logs").join("web_ui.log"));
        fs::write(
            &path,
            vec![b'x'; usize::try_from(LOG_LIMIT_BYTES).expect("fits")],
        )
        .expect("write");
        web_ui_log_path(dir.path()).expect("a log path");
        assert_eq!(fs::metadata(&path).expect("meta").len(), LOG_LIMIT_BYTES);
        fs::write(
            &path,
            vec![b'x'; usize::try_from(LOG_LIMIT_BYTES).expect("fits") + 1],
        )
        .expect("write");
        web_ui_log_path(dir.path()).expect("a log path");
        assert_eq!(fs::metadata(&path).expect("meta").len(), 0);
    }

    #[test]
    fn a_logs_path_that_is_a_file_gives_no_log() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join("logs"), "a file").expect("write");
        assert_eq!(web_ui_log_path(dir.path()), None);
        let missing = dir.path().join("missing");
        assert_eq!(web_ui_log_path(&missing), None);
    }

    #[tokio::test]
    async fn a_port_that_is_held_is_not_available() {
        let held = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = i64::from(held.local_addr().expect("address").port());
        assert!(!is_port_available("127.0.0.1", port).await);
        drop(held);
        // Another test in this process may fork while the listener is still open. The child keeps
        // its copy of the socket until it execs, so the port is free only a moment after the drop.
        // The probe tries again every 10 ms, at most 500 times, and then gives up.
        let mut freed = false;
        for _ in 0..500 {
            if is_port_available("127.0.0.1", port).await {
                freed = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(freed, "the released port did not become available");
        assert!(!is_port_available("127.0.0.1", 70_000).await);
    }

    #[tokio::test]
    async fn the_probe_tries_one_family_only() {
        // A name for the IPv4 address: only the IPv4 address of it is bound.
        let held = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = i64::from(held.local_addr().expect("address").port());
        assert!(!is_port_available("localhost", port).await);
    }

    #[cfg(unix)]
    #[test]
    fn a_process_that_a_signal_ended_has_the_negative_signal_as_its_code() {
        let mut child = OsSpawner
            .spawn(Launch {
                program: PathBuf::from("/bin/sleep"),
                args: vec![OsString::from("30")],
                env: Vec::new(),
                log: None,
                detach: Detach::current(),
            })
            .expect("spawn sleep");
        assert_eq!(child.poll().expect("poll"), None);
        child.terminate().expect("terminate");
        let mut code = None;
        for _ in 0..200 {
            code = child.poll().expect("poll");
            if code.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(code, Some(-15));
    }

    #[test]
    fn a_program_that_is_not_there_is_not_found() {
        let error = OsSpawner
            .spawn(Launch {
                program: PathBuf::from("/no/such/program"),
                args: Vec::new(),
                env: Vec::new(),
                log: None,
                detach: Detach::current(),
            })
            .map(|_| ())
            .expect_err("no such program");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
