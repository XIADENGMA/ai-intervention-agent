use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::cli::{Cli, Command, WebArgs};
use ai_intervention_agent::clock::{Clock, SystemClock};
use ai_intervention_agent::config::ConfigHandle;
use ai_intervention_agent::config::paths::{self, PathContext};
use ai_intervention_agent::mcp::live_config::{CONFIG_FILE_NAME, LiveConfig};
use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::webui::process_env;
use ai_intervention_agent::mcp::{print_config, server};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::process_meta;
use ai_intervention_agent::tasks::{CLEANUP_PERIOD, DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::SystemCards;
use ai_intervention_agent::web::routes::lease::LeaseMonitor;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState, settings};
use clap::Parser;

/// How long the runtime may take to stop. A blocked read of stdin never ends by itself.
const RUNTIME_STOP_BUDGET: Duration = Duration::from_millis(200);

fn main() -> ExitCode {
    process_meta::mark_process_start();
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Web(args)) => match run_web(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("web ui failed: {err:#}");
                ExitCode::FAILURE
            }
        },
        None if cli.print_config => exit_code(run_print_config()),
        None => exit_code(run_mcp()),
    }
}

/// `--trusted-hosts a,b`: the entries without blanks around them, and no empty one.
fn split_trusted_hosts(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Where the Web UI keeps what survives a restart: the task snapshot and the in-flight file of
/// the notifier. Python keeps them next to its code. A binary has no such directory, so they sit
/// beside the configuration file, until the lead picks a data directory.
fn data_dir() -> PathBuf {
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

fn exit_code(status: i32) -> ExitCode {
    u8::try_from(status).map_or(ExitCode::FAILURE, ExitCode::from)
}

/// Python logs to stderr here too, so a file that cannot be read says why before the defaults
/// show. The manager opens the file as the server does, without the watcher.
fn run_print_config() -> i32 {
    server::init_tracing(&LogRing::new());
    let config = LiveConfig::open();
    let env = process_env();
    let project_root = process_meta::project_root();
    print_config::run(
        config.manager(),
        &config.handle().snapshot(),
        project_root.as_deref(),
        env.as_ref(),
        &mut std::io::stdout().lock(),
    )
}

fn run_mcp() -> i32 {
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("cannot start the async runtime: {err}");
            return 1;
        }
    };
    let status = runtime.block_on(server::run_stdio());
    runtime.shutdown_timeout(RUNTIME_STOP_BUDGET);
    status
}

#[tokio::main]
async fn run_web(args: &WebArgs) -> anyhow::Result<()> {
    // The host may be a name (`localhost`) or an IPv6 address with or without brackets.
    let host = args.host.trim().trim_matches(['[', ']']);
    let addr: SocketAddr = tokio::net::lookup_host((host, args.port))
        .await?
        .next()
        .ok_or_else(|| anyhow::anyhow!("no address for the host {host:?}"))?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let config = Arc::new(ConfigHandle::new(settings::load_from_env()));
    let settings = WebSettings {
        external_base_url: args.external_base_url.clone(),
        mdns_hostname: args.mdns_hostname.clone(),
        trusted_hosts: split_trusted_hosts(&args.trusted_hosts),
        wasm_ui: ai_intervention_agent::web::wasm_ui::WasmUi::from_process_env()?,
        exit_when_unused: args.exit_when_unused,
        ..WebSettings::default()
    };
    // The queue, the notifier and the state read one clock, so that the monotonic seconds that a
    // route passes to a task are the ones the queue counts in.
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let data_dir = data_dir();
    let tasks = Arc::new(TaskQueue::in_data_dir(
        DEFAULT_MAX_TASKS,
        &data_dir,
        NonZeroU16::new(args.port),
        Arc::clone(&clock),
    ));
    let notifier = Arc::new(NotificationManager::new(
        SettingsHandle::new(config.snapshot().notification.clone()),
        Arc::clone(&clock),
        Some(&data_dir),
    ));
    let cleanup = tasks.start_cleanup(CLEANUP_PERIOD);
    let state = AppState::with_parts(
        args.host.clone(),
        args.port,
        config,
        settings,
        clock,
        Arc::new(SystemCards),
        tasks,
        notifier,
    );
    println!("Web UI listening on http://{addr}");
    let monitor = LeaseMonitor::start(&state);
    let served = web::serve(state, listener).await;
    if let Some(monitor) = monitor {
        monitor.stop().await;
    }
    cleanup.stop().await;
    served
}
