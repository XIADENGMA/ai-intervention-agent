use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::cli::{Cli, Command, WebArgs};
use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::ConfigHandle;
use ai_intervention_agent::mcp::config_file::{ConfigFile, ConfigSource};
use ai_intervention_agent::mcp::webui::process_env;
use ai_intervention_agent::mcp::{print_config, server};
use ai_intervention_agent::process_meta;
use ai_intervention_agent::web::hosts::SystemCards;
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

fn exit_code(status: i32) -> ExitCode {
    u8::try_from(status).map_or(ExitCode::FAILURE, ExitCode::from)
}

fn run_print_config() -> i32 {
    let file = ConfigFile::locate();
    let env = process_env();
    let project_root = process_meta::project_root();
    print_config::run(
        &file as &dyn ConfigSource,
        file.path(),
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
    };
    let state = AppState::with_parts(
        args.host.clone(),
        args.port,
        config,
        settings,
        Arc::new(SystemClock::new()),
        Arc::new(SystemCards),
    );
    println!("Web UI listening on http://{addr}");
    web::serve(state, listener).await
}
