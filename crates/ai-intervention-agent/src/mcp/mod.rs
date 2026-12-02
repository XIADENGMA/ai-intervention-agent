//! The MCP server on stdio and its client of the Web UI.

mod casefold_table;
mod charclass_table;
mod nfkc_table;
mod printable_table;

pub mod casefold;
pub mod config_file;
pub mod feedback;
pub mod local_images;
pub mod logring;
pub mod metrics;
pub mod notifier;
pub mod options;
pub mod print_config;
pub mod prompts;
pub mod protocol;
pub mod pyerror;
pub mod pyjson;
pub mod pyrepr;
pub mod redact;
pub mod requests;
pub mod response;
pub mod rpc;
pub mod server;
pub mod server_info;
pub mod settings;
pub mod taskid;
pub mod tool;
pub mod urls;
pub mod web_client;
pub mod webui;
