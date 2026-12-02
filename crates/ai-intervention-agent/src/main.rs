use std::net::SocketAddr;
use std::process::ExitCode;

use ai_intervention_agent::cli::{Cli, Command, WebArgs};
use ai_intervention_agent::config::ConfigHandle;
use ai_intervention_agent::web::{self, AppState};
use clap::Parser;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Web(args)) => match run_web(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("web ui failed: {err:#}");
                ExitCode::FAILURE
            }
        },
        None => {
            eprintln!("the MCP server is not ported yet");
            ExitCode::FAILURE
        }
    }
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
