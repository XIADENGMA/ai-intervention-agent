//! The MCP server on stdio and its client of the Web UI.

mod charclass_table;
mod nfkc_table;

pub mod backchannel;
pub mod casefold;
pub mod channels;
pub mod feedback;
pub mod live_config;
pub mod local_images;
pub mod logring;
pub mod metrics;
pub mod modern;
pub mod notifier;
pub mod options;
pub mod print_config;
pub mod protocol;
pub mod pyerror;
pub mod requests;
pub mod response;
pub mod roots;
pub mod rpc;
pub mod server;
pub mod server_info;
pub mod settings;
pub mod taskid;
pub mod tool;
pub mod urls;
pub mod web_client;
pub mod webui;
