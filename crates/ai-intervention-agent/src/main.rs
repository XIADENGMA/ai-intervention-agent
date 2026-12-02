use std::net::SocketAddr;
use std::process::ExitCode;

use ai_intervention_agent::cli::{Cli, Command, WebArgs};
use ai_intervention_agent::config::ConfigHandle;
use ai_intervention_agent::mcp::config_file::{ConfigFile, ConfigSource};
use ai_intervention_agent::mcp::print_config;
use ai_intervention_agent::mcp::webui::process_env;
use ai_intervention_agent::process_meta;
use ai_intervention_agent::web::{self, AppState};
use clap::Parser;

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
        None => {
            eprintln!("the MCP server is not ported yet");
            ExitCode::FAILURE
        }
    }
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

#[tokio::main]
async fn run_web(args: &WebArgs) -> anyhow::Result<()> {
    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let config = std::sync::Arc::new(ConfigHandle::default());
    let state = AppState::new(args.host.clone(), args.port, config);
    println!("Web UI listening on http://{addr}");
    web::serve(state, listener).await
}
