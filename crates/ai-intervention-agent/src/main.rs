use ai_intervention_agent::cli::Cli;
use clap::Parser;

fn main() {
    let cli = Cli::parse();
    println!("{cli:?}");
}
