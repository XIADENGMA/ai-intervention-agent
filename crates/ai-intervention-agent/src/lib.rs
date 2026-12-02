//! AI Intervention Agent.
//!
//! One binary has two jobs. By default it is an MCP server on stdio that offers the
//! `interactive_feedback` tool. With the `web` subcommand it is the Web UI server that holds
//! the task queue and serves the page. The MCP server starts the Web UI server as a
//! subprocess of the same binary.

pub mod cli;
