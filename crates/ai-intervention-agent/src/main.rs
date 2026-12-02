use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use ai_intervention_agent::cli::{Cli, Command, WebArgs};
use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::ConfigHandle;
use ai_intervention_agent::web::hosts::SystemCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState, settings};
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

/// `--trusted-hosts a,b`: the entries without blanks around them, and no empty one.
fn split_trusted_hosts(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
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
