//! AI Intervention Agent.
//!
//! One binary has two jobs. By default it is an MCP server on stdio that offers the
//! `interactive_feedback` tool. With the `web` subcommand it is the Web UI server that holds
//! the task queue and serves the page. The MCP server starts the Web UI server as a
//! subprocess of the same binary.

pub mod assets;
pub mod cli;
pub mod clock;
pub mod config;
pub mod constants;
pub mod i18n;
pub mod images;
pub mod logging;
pub mod mcp;
pub mod notify;
pub mod process_meta;
pub mod pycompat;
pub mod service;
pub mod skills;
pub mod tasks;
pub mod uploads;
pub mod web;
