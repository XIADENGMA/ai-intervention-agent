use anyhow::Result;
use clap::{Parser, Subcommand};

/// Build and verification tasks.
#[derive(Debug, Parser)]
#[command(name = "xtask")]
struct Args {
    #[command(subcommand)]
    command: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Print the workspace root.
    Root,
}

fn main() -> Result<()> {
    match Args::parse().command {
        Task::Root => {
            println!("{}", env!("CARGO_MANIFEST_DIR"));
        }
    }
    Ok(())
}
