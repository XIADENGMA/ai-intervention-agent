//! Command line of the `ai-intervention-agent` binary.
//!
//! Without a subcommand the binary is the MCP server on stdio. `web` runs the Web UI server.
//! The `web` flags are the ones the Python `web_ui.py` took, so a script or an older parent
//! process that starts the Web UI keeps working.

use std::path::PathBuf;

use clap::builder::{OsStringValueParser, TypedValueParser};
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Args, CommandFactory, Parser, Subcommand};

use crate::config::pyint::parse_int;
use crate::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;

/// The exit status of a command line that does not parse, as argparse ends such a run.
const USAGE_ERROR_STATUS: i32 = 2;

/// `type=int` of argparse, which is Python's `int(text)`: white space around the number, and
/// underscores between digits, are allowed. A number beyond `i64` stops at the limit, which the
/// countdown clamps like any other number that is too large.
fn python_int(text: &str) -> Result<i64, String> {
    let number = parse_int(text).ok_or_else(|| format!("invalid int value: '{text}'"))?;
    Ok(i64::try_from(number).unwrap_or(if number < 0 { i64::MIN } else { i64::MAX }))
}

/// What argparse says about an argument that the program does not know: `unrecognized
/// arguments: ...`. A test of Python looks for the word `unrecognized`, and a script may look for
/// it too. Clap says `unexpected argument ... found` for a flag and `unrecognized subcommand` for
/// a word, so both are put in the words of argparse. Any other error keeps the words of clap.
/// Clap stops at the first argument it does not know, and argparse names all of them.
pub fn unrecognized_arguments(error: &clap::Error) -> Option<String> {
    let kind = match error.kind() {
        ErrorKind::UnknownArgument => ContextKind::InvalidArg,
        ErrorKind::InvalidSubcommand => ContextKind::InvalidSubcommand,
        _ => return None,
    };
    match error.get(kind) {
        Some(ContextValue::String(text)) => Some(format!("unrecognized arguments: {text}")),
        _ => None,
    }
}

/// Parse the arguments of this process. A command line that is wrong ends the process with
/// status 2 and writes to stderr: the usage line, then `ai-intervention-agent: error: ...`, as
/// argparse does. Help and version are written to stdout, and the status is 0.
pub fn parse() -> Cli {
    match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => match unrecognized_arguments(&error) {
            Some(message) => {
                let command = Cli::command();
                eprintln!(
                    "{}\n{}: error: {message}",
                    command.clone().render_usage(),
                    command.get_name()
                );
                std::process::exit(USAGE_ERROR_STATUS);
            }
            None => error.exit(),
        },
    }
}

/// MCP server with a Web UI.
#[derive(Debug, Parser)]
#[command(name = "ai-intervention-agent", version, about)]
pub struct Cli {
    /// Print the merged configuration as JSON and exit.
    #[arg(long)]
    pub print_config: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run the Web UI server in this process.
    Web(WebArgs),
}

/// The flags behave as argparse made them behave. A flag given twice keeps its last value, and
/// the start of a long name is enough when it is not the start of another name.
#[derive(Debug, Clone, Args)]
#[command(args_override_self = true, infer_long_args = true)]
pub struct WebArgs {
    /// Text shown to the user, as Markdown. Empty means no first task.
    #[arg(long, default_value = "我已经实现了您请求的更改。")]
    pub prompt: String,

    /// Predefined options, separated by `|||`.
    #[arg(long, default_value = "")]
    pub predefined_options: String,

    /// Id of the first task. For debugging and scripts.
    #[arg(long)]
    pub task_id: Option<String>,

    /// Seconds before the page answers on its own. 0 turns the countdown off.
    #[arg(
        long,
        default_value_t = AUTO_RESUBMIT_TIMEOUT_DEFAULT,
        value_parser = python_int,
        allow_negative_numbers = true
    )]
    pub auto_resubmit_timeout: i64,

    /// Write the feedback to this JSON file when the server stops. An empty path means none.
    #[arg(long, value_parser = OsStringValueParser::new().map(PathBuf::from))]
    pub output_file: Option<PathBuf>,

    /// Address to listen on. Loopback by default.
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,

    /// Port to listen on.
    #[arg(long, default_value_t = 8080)]
    pub port: u16,

    /// Public base URL when a reverse proxy or a custom domain fronts the server.
    #[arg(long, default_value = "")]
    pub external_base_url: String,

    /// mDNS host name.
    #[arg(long, default_value = "ai.local")]
    pub mdns_hostname: String,

    /// More allowed `Host` values, separated by commas.
    #[arg(long, default_value = "")]
    pub trusted_hosts: String,

    /// Stop when no MCP process holds a lease. The MCP server sets this when it starts the
    /// Web UI. Leave it off for a manual start.
    #[arg(long)]
    pub exit_when_unused: bool,
}
