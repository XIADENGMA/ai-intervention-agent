use std::future::Future;
use std::process::ExitCode;
use std::time::Duration;

use ai_intervention_agent::cli::{Cli, Command, WebArgs};
use ai_intervention_agent::mcp::live_config::LiveConfig;
use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::webui::process_env;
use ai_intervention_agent::mcp::{print_config, server};
use ai_intervention_agent::process_meta;
use ai_intervention_agent::web;
use clap::Parser;

/// How long the runtime may take to stop. A blocked read of stdin never ends by itself.
const RUNTIME_STOP_BUDGET: Duration = Duration::from_millis(200);

fn main() -> ExitCode {
    process_meta::mark_process_start();
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Web(args)) => exit_code(run_web(&args)),
        None if cli.print_config => exit_code(run_print_config()),
        None => exit_code(run_mcp()),
    }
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
    run_async(server::run_stdio())
}

fn run_web(args: &WebArgs) -> i32 {
    run_async(web::run::run(args))
}

/// Run a process to its end on a runtime of its own, and give back its exit status.
fn run_async(process: impl Future<Output = i32>) -> i32 {
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("cannot start the async runtime: {err}");
            return 1;
        }
    };
    let status = runtime.block_on(process);
    runtime.shutdown_timeout(RUNTIME_STOP_BUDGET);
    status
}
