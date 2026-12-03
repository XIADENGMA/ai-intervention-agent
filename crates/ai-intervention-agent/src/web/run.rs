//! The life of the Web UI process. Port of the `__main__` block of `web_ui.py`, of
//! `web_feedback_ui` and of `WebFeedbackUI.run`.
//!
//! The process starts in this order:
//!
//! 1. logging, then the config with its file watcher;
//! 2. the listener, so that a port in use ends the process before anything else is touched;
//! 3. the task queue, which restores the snapshot of the last run on the same port, and the
//!    notifier;
//! 4. the state, and the callback that tells the open pages about a config change (the callback
//!    of the countdown goes in with the first `GET /api/config`, as in Python);
//! 5. the banner, mDNS, the lease monitor and the signal handlers;
//! 6. the ready lines, and the server.
//!
//! It stops in this order: the lease monitor, mDNS, the answer (the output file, or the
//! summary on the terminal), the notifier, the config with its watcher, and the queue cleanup.
//! The last three are what Python's `atexit` hooks do, last registered first.
//!
//! The queue writes its snapshot at every change, and the notifier writes its in-flight file when
//! a send starts and ends, so nothing is saved at exit. A push on its way at exit gets
//! [`NOTIFIER_GRACE`] to land.
//!
//! Python binds its port last, inside `app.run`, after it printed the banner and published mDNS.
//! A second process on the same port would restore the snapshot of the first and then fail. The
//! listener comes first here, so that cannot happen. The process prints the same lines in the
//! same order when the port is free.

use std::fs;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::net::TcpListener;

use crate::cli::WebArgs;
use crate::clock::{Clock, SystemClock};
use crate::config::dirs::{expand_user, safe_home};
use crate::config::env::ProcessEnv;
use crate::config::network::validate_auto_resubmit_timeout;
use crate::config::paths::{self, PathContext};
use crate::config::pyjson::dumps_indent2;
use crate::config::pyrepr::{py_str, py_truthy};
use crate::logging;
use crate::mcp::live_config::{CONFIG_FILE_NAME, LiveConfig};
use crate::mcp::response::options_one_per_line;
use crate::notify::manager::NotificationManager;
use crate::notify::settings::SettingsHandle;
use crate::pycompat::strip;
use crate::service::mdns::{ConfigSource, Lifecycle, MdnsService};
use crate::tasks::{CLEANUP_PERIOD, DEFAULT_MAX_TASKS, TaskQueue};

use super::config_sync;
use super::hosts::SystemCards;
use super::remote_environment::{PROC_VERSION_PATH, RemoteEnvironment, detect_remote_environment};
use super::routes::lease::LeaseMonitor;
use super::serve;
use super::single_task::{FeedbackResult, Seed};
use super::state::{AppState, WebSettings};
use super::wasm_ui::WasmUi;

/// `_ATEXIT_GRACE_PERIOD_SECONDS`: how long a push that is on its way at exit has to land.
pub const NOTIFIER_GRACE: Duration = Duration::from_millis(1500);

/// The line before the empty one that tells the user that the page stays open.
const READY_LINE: &str = "🔄 页面将保持打开，可实时更新内容";

/// What an empty `--host` means. Python gives `bind` an empty name, and that is every address.
const ALL_ADDRESSES: &str = "0.0.0.0";

/// What the command line asks for, as the process uses it.
#[derive(Debug, Clone)]
pub struct Plan {
    pub host: String,
    pub port: u16,
    pub settings: WebSettings,
    /// `--output-file`. An empty path counts as none, as an empty string does in Python.
    pub output_file: Option<PathBuf>,
}

impl Plan {
    /// The `__main__` block: split the two lists, hold the countdown inside its range and hand
    /// the rest over as it is. The WebAssembly page comes from the environment, which the caller
    /// reads.
    pub fn from_args(args: &WebArgs) -> Self {
        let settings = WebSettings {
            external_base_url: args.external_base_url.clone(),
            mdns_hostname: args.mdns_hostname.clone(),
            trusted_hosts: split_trusted_hosts(&args.trusted_hosts),
            exit_when_unused: args.exit_when_unused,
            seed: Seed {
                prompt: args.prompt.clone(),
                options: split_predefined_options(&args.predefined_options),
                task_id: args.task_id.clone(),
                auto_resubmit_timeout: validate_auto_resubmit_timeout(args.auto_resubmit_timeout),
            },
            ..WebSettings::default()
        };
        Self {
            host: args.host.clone(),
            port: args.port,
            settings,
            output_file: args
                .output_file
                .clone()
                .filter(|path| !path.as_os_str().is_empty()),
        }
    }
}

/// `--predefined-options a|||b`: the pieces that are not empty.
fn split_predefined_options(text: &str) -> Vec<String> {
    text.split("|||")
        .filter(|option| !option.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `--trusted-hosts a, b`: the entries without the white space around them, and no empty one.
fn split_trusted_hosts(text: &str) -> Vec<String> {
    text.split(',')
        .map(strip)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What `WebFeedbackUI.run` prints before it starts mDNS. Each item is one `print`, so it may
/// hold a line break. `remote` is the probe for SSH and WSL, which only a loopback host asks.
pub fn start_prints(host: &str, port: u16, remote: Option<&RemoteEnvironment>) -> Vec<String> {
    let mut prints = vec!["\nWeb 反馈界面已启动".to_owned()];
    if host == "0.0.0.0" {
        prints.push(format!("监听地址：http://{host}:{port}"));
        prints.push(format!("本机访问（推荐）：http://127.0.0.1:{port}"));
        prints.push(format!("本机访问（推荐）：http://localhost:{port}"));
        prints.push(format!(
            "SSH 端口转发：ssh -L {port}:localhost:{port} user@remote_server"
        ));
    } else {
        prints.push(format!("请在浏览器中打开：http://{host}:{port}"));
    }
    if (host == "127.0.0.1" || host == "localhost")
        && let Some(remote) = remote
    {
        if remote.is_ssh {
            let source = remote.ssh_source.as_deref().unwrap_or_default();
            prints.push(format!(
                "⚠ 检测到 SSH 会话（source={source}），且 host=127.0.0.1。本地浏览器打不开上面的 URL。"
            ));
            prints.push(format!(
                "  方案 A（推荐）：在本地机器执行 `ssh -L {port}:127.0.0.1:{port} user@remote_host`，再访问 http://localhost:{port}"
            ));
            prints.push(
                "  方案 B：重启时设置 `AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`。这会让所有网卡都能访问，只在可信网络里用。"
                    .to_owned(),
            );
        } else if remote.is_wsl {
            let source = remote.wsl_source.as_deref().unwrap_or_default();
            prints.push(format!(
                "ℹ 检测到 WSL 环境（source={source}）。Windows 宿主机的浏览器一般能直接打开上面的 URL（WSL2 会自动转发 localhost）。WSL1 请改用 `AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`。"
            ));
        }
    }
    prints
}

/// What it prints when everything is started: the line, and an empty one.
pub fn ready_prints() -> Vec<String> {
    vec![READY_LINE.to_owned(), String::new()]
}

/// What `__main__` prints when the answer comes back and no output file was asked for.
///
/// Python crashes on an option that is not text, after the answer was given. This prints the
/// option as Python's `str` shows it.
pub fn summary_prints(result: &FeedbackResult) -> Vec<String> {
    let mut prints = vec!["\n收到反馈:".to_owned()];
    let selected: Vec<String> = match result.get("selected_options") {
        Some(Value::Array(items)) => items.iter().map(py_str).collect(),
        _ => Vec::new(),
    };
    if !selected.is_empty() {
        prints.push(format!("选择的选项:\n{}", options_one_per_line(&selected)));
    }
    if let Some(input) = result.get("user_input")
        && py_truthy(input)
    {
        prints.push(format!("用户输入: {}", py_str(input)));
    }
    if let Some(Value::Array(images)) = result.get("images")
        && !images.is_empty()
    {
        prints.push(format!("包含 {} 张图片", images.len()));
    }
    prints
}

/// The text that `print` writes for these items.
pub fn print_text(prints: &[String]) -> String {
    prints.iter().map(|text| format!("{text}\n")).collect()
}

/// `web_feedback_ui` with an `output_file`: `~` is the home of the user, the folders above the
/// file are made, and the answer is written as JSON with two spaces of indent and no escape for
/// text that is not ASCII. `home` is where `~` leads.
pub fn write_output_file(
    path: &Path,
    result: &FeedbackResult,
    home: Option<&Path>,
) -> io::Result<()> {
    let target = expand_user(&path.to_string_lossy(), home)
        .ok_or_else(|| io::Error::other("Could not determine home directory."))?;
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, dumps_indent2(&Value::Object(result.clone())))
}

/// Where the server listens, by the rule of `select_address_family` in Werkzeug: a host with a
/// colon is an IPv6 address, any other host is IPv4. A name such as `localhost` can resolve to
/// both, and a client that dials `127.0.0.1` must find the server.
pub async fn resolve(host: &str, port: u16) -> io::Result<SocketAddr> {
    let host = if host.is_empty() { ALL_ADDRESSES } else { host };
    let want_v6 = host.contains(':');
    tokio::net::lookup_host((host, port))
        .await?
        .find(|addr| addr.is_ipv6() == want_v6)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                format!(
                    "no {} address for {host}",
                    if want_v6 { "IPv6" } else { "IPv4" }
                ),
            )
        })
}

/// Bind the port. Unix sockets get `SO_REUSEADDR`, as the socket of Werkzeug does, so a restart
/// does not wait for connections that are closing.
pub async fn listen(host: &str, port: u16) -> io::Result<TcpListener> {
    TcpListener::bind(resolve(host, port).await?).await
}

/// What Rust puts before the text of the resolver when a name does not resolve. Python prints
/// the text of the resolver alone, as `e.strerror` of the `gaierror`.
const LOOKUP_FAILED: &str = "failed to lookup address information: ";

/// What Werkzeug writes to stderr when it cannot bind, before it exits with 1: the message of the
/// operating system, and for a port in use the way out. `on_macos` is `sys.platform == "darwin"`.
pub fn bind_failure_lines(port: u16, error: &io::Error, on_macos: bool) -> Vec<String> {
    let text = error.to_string();
    let text = text.strip_prefix(LOOKUP_FAILED).unwrap_or(&text);
    let message = text
        .rsplit_once(" (os error ")
        .map_or(text, |(head, _)| head);
    let mut lines = vec![message.to_owned()];
    if error.kind() == io::ErrorKind::AddrInUse {
        lines.push(format!(
            "Port {port} is in use by another program. Either identify and stop that program, \
             or start the server with a different port."
        ));
        if on_macos && port == 5000 {
            lines.push(
                "On macOS, try searching for and disabling 'AirPlay Receiver' in System Settings."
                    .to_owned(),
            );
        }
    }
    lines
}

/// Where the Web UI keeps what survives a restart: the task snapshot and the in-flight file of
/// the notifier. Python keeps them next to its code. A binary has no such directory, so they sit
/// beside the configuration file, until the lead picks a data directory.
pub fn data_dir() -> PathBuf {
    let file = paths::find_config_file(
        &PathContext::process(),
        CONFIG_FILE_NAME,
        SystemClock::new().unix_seconds(),
    );
    file.parent()
        .map(Path::to_path_buf)
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// A line on the standard output. A closed pipe is ignored: a missing terminal must not stop the
/// service, and `println!` panics on it.
fn say(text: &str) {
    let _ = io::stdout().lock().write_all(text.as_bytes());
}

fn complain(line: &str) {
    let _ = writeln!(io::stderr().lock(), "{line}");
}

/// Make SIGINT and SIGTERM ask the server to stop. Python does the same: its SIGTERM handler
/// raises `KeyboardInterrupt`, which SIGINT raises anyway, and `run` then leaves through its
/// normal way out. The handlers are set before the ready line. A stop that comes while the
/// server is still starting is kept, and the server stops as soon as it runs.
#[cfg(unix)]
pub fn forward_stop_signals(state: &AppState) {
    use tokio::signal::unix::{SignalKind, signal};

    let (mut interrupt, mut terminate) = match (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
    ) {
        (Ok(interrupt), Ok(terminate)) => (interrupt, terminate),
        (Err(error), _) | (_, Err(error)) => {
            tracing::debug!("无法注册 SIGTERM handler: {error}");
            return;
        }
    };
    let state = state.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        state.shutdown_server();
    });
}

/// Ctrl-C is the only stop signal that other systems send to a console program.
#[cfg(not(unix))]
pub fn forward_stop_signals(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        state.shutdown_server();
    });
}

/// Run the Web UI until it is asked to stop, and return the exit status of the process.
pub async fn run(args: &WebArgs) -> i32 {
    // Logging comes first, so that a config file that cannot be read says why.
    let _ = logging::init();
    let live = LiveConfig::open();
    logging::configure_logging_from_config(live.handle());
    live.watch();

    let mut plan = Plan::from_args(args);
    match WasmUi::from_process_env() {
        Ok(wasm) => plan.settings.wasm_ui = wasm,
        Err(error) => {
            complain(&format!("error: {error}"));
            return 1;
        }
    }

    let listener = match listen(&plan.host, plan.port).await {
        Ok(listener) => listener,
        Err(error) => {
            for line in bind_failure_lines(plan.port, &error, cfg!(target_os = "macos")) {
                complain(&line);
            }
            return 1;
        }
    };

    // The queue, the notifier and the state read one clock, so that the monotonic seconds that a
    // route passes to a task are the ones the queue counts in.
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let data_dir = data_dir();
    let tasks = Arc::new(TaskQueue::in_data_dir(
        DEFAULT_MAX_TASKS,
        &data_dir,
        NonZeroU16::new(plan.port),
        Arc::clone(&clock),
    ));
    let notifier = Arc::new(NotificationManager::new(
        SettingsHandle::new(live.handle().snapshot().notification.clone()),
        Arc::clone(&clock),
        Some(&data_dir),
    ));
    let cleanup = tasks.start_cleanup(CLEANUP_PERIOD);
    let state = AppState::with_parts(
        plan.host.clone(),
        plan.port,
        Arc::clone(live.handle()),
        plan.settings.clone(),
        clock,
        Arc::new(SystemCards),
        tasks,
        Arc::clone(&notifier),
    );
    config_sync::ensure_base_config_runtime_hooks(&state);

    let remote = matches!(plan.host.as_str(), "127.0.0.1" | "localhost")
        .then(|| detect_remote_environment(&ProcessEnv, Path::new(PROC_VERSION_PATH)));
    say(&print_text(&start_prints(
        &plan.host,
        plan.port,
        remote.as_ref(),
    )));

    let source = ConfigSource::new(Arc::clone(live.handle()))
        .with_file(live.manager().config_file().to_string_lossy().into_owned());
    let mdns = MdnsService::new(Lifecycle::new(
        plan.host.clone(),
        plan.port,
        Arc::new(source),
    ));
    mdns.start();
    let monitor = LeaseMonitor::start(&state);
    forward_stop_signals(&state);
    say(&print_text(&ready_prints()));

    let served = serve(state.clone(), listener).await;

    if let Some(monitor) = monitor {
        monitor.stop().await;
    }
    mdns.stop().await;
    let status = match served {
        Ok(()) => finish(&plan, &state.single_task.result_or_empty()),
        Err(error) => {
            complain(&format!("error: {error:#}"));
            1
        }
    };

    notifier.shutdown(false, NOTIFIER_GRACE).await;
    drop(live);
    cleanup.stop().await;
    status
}

/// The answer leaves the process: in the output file when one was asked for, on the terminal
/// otherwise.
fn finish(plan: &Plan, result: &FeedbackResult) -> i32 {
    let Some(path) = &plan.output_file else {
        say(&print_text(&summary_prints(result)));
        return 0;
    };
    match write_output_file(path, result, safe_home().as_deref()) {
        Ok(()) => 0,
        Err(error) => {
            complain(&format!("error: cannot write {}: {error}", path.display()));
            1
        }
    }
}
