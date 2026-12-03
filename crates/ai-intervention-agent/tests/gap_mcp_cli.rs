//! Locks for the command line of the binary.
//!
//! `tests/test_server_cli_argparse.py`, 22 cases. Python calls `server.main(argv)` with `mcp.run`
//! patched and catches `SystemExit`. Rust has no such seam, because `main` parses the arguments
//! of the process. So each test starts the real binary and reads its exit status, its stdout and
//! its stderr, which is what a user or an MCP client sees.
//!
//! Python cases and their Rust forms:
//!
//! - `test_prog_name_is_pypi_console_script_name`: `the_program_is_called_ai_intervention_agent`.
//! - `test_version_action_is_registered`, `test_version_flag_exits_zero`,
//!   `test_version_flag_prints_to_stdout`: `the_version_flag_prints_the_name_and_the_version_...`.
//! - `test_version_short_flag_is_capital_V`, `test_version_short_flag_works`:
//!   `the_short_version_flag_is_a_capital_v`.
//! - `test_version_output_matches_resolve_server_version`,
//!   `test_cli_main_with_version_flag_in_sys_argv`: the version test above, and
//!   `the_version_of_the_flag_is_the_version_the_server_announces`.
//! - `TestMainCliHelpFlag`, five cases: the four `help_...` tests.
//! - `test_unknown_flag_exits_two`, `test_unknown_flag_error_goes_to_stderr`: the two
//!   `an_unknown_...` tests. Python says `unrecognized arguments: ...`, and the text is kept.
//! - `test_no_args_falls_through_to_mcp_run`, `test_no_args_uses_stdio_transport`,
//!   `test_cli_main_no_flag_falls_through_to_stdio`: `without_arguments_the_binary_serves_mcp_on_stdio`.
//!
//! No Rust form: `test_returns_argparse_parser` (a Python type), `test_none_argv_skips_argparse`
//! (a Python function argument; the binary reads only the arguments of its process) and the two
//! cases of `TestConsoleScriptEntryPointWiring` (Python package metadata).

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ai_intervention_agent::cli::{Cli, unrecognized_arguments};
use clap::{CommandFactory, Parser};
use serde_json::{Value, json};
use tempfile::TempDir;

const BINARY: &str = env!("CARGO_BIN_EXE_ai-intervention-agent");
const NAME: &str = "ai-intervention-agent";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn command(home: &TempDir) -> Command {
    let mut command = Command::new(BINARY);
    command
        .env_clear()
        .env("HOME", home.path())
        .env(
            "AI_INTERVENTION_AGENT_CONFIG_FILE",
            home.path().join("config.toml"),
        )
        .stdin(Stdio::null());
    command
}

/// Run the binary with these arguments and no input, and wait for the end.
fn run(args: &[&str]) -> Output {
    let home = TempDir::new().expect("a home");
    command(&home).args(args).output().expect("the binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `test_prog_name_is_pypi_console_script_name`: the name of the program is the name of the
/// console script, in the parser and in what a user reads.
#[test]
fn the_program_is_called_ai_intervention_agent() {
    assert_eq!(Cli::command().get_name(), NAME);
    let help = stdout(&run(&["--help"]));
    assert!(
        help.contains(&format!("Usage: {NAME}")),
        "the usage line names the program: {help}"
    );
}

/// `test_version_action_is_registered`, `test_version_flag_exits_zero` and
/// `test_version_flag_prints_to_stdout`.
#[test]
fn the_version_flag_prints_the_name_and_the_version_to_stdout_and_exits_zero() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), format!("{NAME} {VERSION}\n"));
    assert_eq!(stderr(&output), "", "nothing on stderr");
}

/// `test_version_short_flag_is_capital_V` and `test_version_short_flag_works`. A small `-v` is
/// kept free for `--verbose`, as the docstring of Python says, so it is no version flag.
#[test]
fn the_short_version_flag_is_a_capital_v() {
    let long = run(&["--version"]);
    let short = run(&["-V"]);
    assert_eq!(short.status.code(), Some(0));
    assert_eq!(stdout(&short), stdout(&long));
    assert!(stdout(&short).contains(NAME));
    let small = run(&["-v"]);
    assert_eq!(small.status.code(), Some(2), "a small v is not a flag");
    assert_eq!(stdout(&small), "");
}

/// `test_help_flag_exits_zero` and `test_help_short_flag_works`: both flags end the process with
/// status 0 and write the help to stdout.
#[test]
fn help_exits_zero_for_both_flags_and_writes_to_stdout() {
    for flag in ["--help", "-h"] {
        let output = run(&[flag]);
        assert_eq!(output.status.code(), Some(0), "{flag}");
        assert!(!stdout(&output).is_empty(), "{flag} writes the help");
        assert_eq!(stderr(&output), "", "{flag}");
    }
}

/// `test_help_contains_usage_line`.
#[test]
fn help_has_a_usage_line() {
    for flag in ["--help", "-h"] {
        let text = stdout(&run(&[flag]));
        assert!(text.to_lowercase().contains("usage:"), "{flag}: {text}");
    }
}

/// `test_help_mentions_version_flag`.
#[test]
fn help_names_the_version_flag() {
    for flag in ["--help", "-h"] {
        let text = stdout(&run(&[flag]));
        assert!(text.contains("--version"), "{flag}: {text}");
    }
}

/// `test_help_mentions_mcp_or_stdio_context`: a reader who does not know MCP can tell what the
/// program is.
#[test]
fn help_gives_the_mcp_context() {
    for flag in ["--help", "-h"] {
        let lower = stdout(&run(&[flag])).to_lowercase();
        assert!(
            lower.contains("mcp") || lower.contains("stdio"),
            "{flag}: no MCP or stdio in the help: {lower}"
        );
    }
}

/// `test_unknown_flag_exits_two` and `test_unknown_flag_error_goes_to_stderr`. The wording is the
/// one of argparse: the test of Python looks for `unrecognized`.
#[test]
fn an_unknown_flag_exits_two_and_the_error_is_on_stderr() {
    let output = run(&["--unknown-flag"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "", "nothing on stdout");
    let error = stderr(&output);
    assert!(error.to_lowercase().contains("unrecognized"), "{error:?}");
    assert!(
        error.contains(&format!(
            "{NAME}: error: unrecognized arguments: --unknown-flag"
        )),
        "{error:?}"
    );
}

/// A word that is no subcommand is an argument that argparse does not know, and a flag of the
/// `web` subcommand that does not exist is the same. Both end with 2 and the same wording.
#[test]
fn an_unknown_word_and_an_unknown_web_flag_get_the_same_wording() {
    for (args, text) in [
        (vec!["stray"], "unrecognized arguments: stray"),
        (vec!["web", "--nope"], "unrecognized arguments: --nope"),
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(stderr(&output).contains(text), "{args:?}: {output:?}");
    }
}

/// The pure part of the rewording: what an error of the parser says in the words of argparse.
/// Errors of other kinds keep their own words.
#[test]
fn only_the_unknown_arguments_are_reworded() {
    let unknown = Cli::try_parse_from([NAME, "--unknown-flag"]).expect_err("an error");
    assert_eq!(
        unrecognized_arguments(&unknown).as_deref(),
        Some("unrecognized arguments: --unknown-flag")
    );
    let stray = Cli::try_parse_from([NAME, "stray"]).expect_err("an error");
    assert_eq!(
        unrecognized_arguments(&stray).as_deref(),
        Some("unrecognized arguments: stray")
    );
    let bad_value = Cli::try_parse_from([NAME, "web", "--port", "x"]).expect_err("an error");
    assert_eq!(unrecognized_arguments(&bad_value), None);
    let version = Cli::try_parse_from([NAME, "--version"]).expect_err("version ends the parse");
    assert_eq!(unrecognized_arguments(&version), None);
}

/// Start the binary without arguments, send the first request of an MCP client on its stdin and
/// give back the answer. The process ends when stdin is closed.
fn initialize_without_arguments() -> Value {
    let home = TempDir::new().expect("a home");
    let mut child = command(&home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the binary starts");
    let mut input = child.stdin.take().expect("stdin");
    let output = child.stdout.take().expect("stdout");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let read = BufReader::new(output).read_line(&mut line);
        drop(sender.send((read.is_ok(), line)));
    });
    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"},
        },
    });
    writeln!(input, "{request}").expect("write the request");
    input.flush().expect("flush");
    let answer = receiver.recv_timeout(Duration::from_secs(60));
    drop(input);
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break Some(status);
        }
        if Instant::now() > deadline {
            drop(child.kill());
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (read_ok, line) = answer.expect("the server answers on its stdout");
    assert!(read_ok, "a line was read");
    let status = status.expect("the server ends when its input ends");
    assert!(status.success(), "the server ends with 0: {status}");
    serde_json::from_str(&line).expect("an answer in JSON")
}

/// `test_no_args_falls_through_to_mcp_run`, `test_no_args_uses_stdio_transport` and
/// `test_cli_main_no_flag_falls_through_to_stdio`: without arguments the binary is the MCP
/// server, and it talks on stdin and stdout.
#[test]
fn without_arguments_the_binary_serves_mcp_on_stdio() {
    let answer = initialize_without_arguments();
    assert_eq!(answer["id"], 1);
    assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
    assert!(answer["result"]["serverInfo"].is_object(), "{answer}");
}

/// `test_version_output_matches_resolve_server_version`: the version of the flag and the version
/// that `initialize` announces are one, so the two paths cannot drift apart.
#[test]
fn the_version_of_the_flag_is_the_version_the_server_announces() {
    let printed = stdout(&run(&["--version"]));
    let announced = initialize_without_arguments()["result"]["serverInfo"]["version"]
        .as_str()
        .expect("a version")
        .to_owned();
    assert!(
        printed.contains(&announced),
        "the flag prints {printed:?}, the server says {announced:?}"
    );
    assert_eq!(announced, VERSION);
}
