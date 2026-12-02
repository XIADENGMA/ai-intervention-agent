//! Command line of the `ai-intervention-agent` binary.

use clap::{Parser, Subcommand};

/// MCP server with a Web UI.
#[derive(Debug, Parser)]
#[command(name = "ai-intervention-agent", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run the Web UI server in this process.
    Web {
        /// Port to listen on.
        #[arg(long)]
        port: Option<u16>,
    },
}
