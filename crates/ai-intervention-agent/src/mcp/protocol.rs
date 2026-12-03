//! The fixed answers of the MCP handshake.
//!
//! The name and the description of the tool, its schema, the instructions and the icons are the
//! text a client shows to the model and the user. `tools/golden/gen_mcp_assets.py` captures them
//! from the Python server into `handshake/`, and this module serves them unchanged.

use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

pub const SERVER_NAME: &str = "AI Intervention Agent MCP";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const WEBSITE_URL: &str = "https://github.com/xiadengma/ai-intervention-agent";
pub const INFO_RESOURCE_URI: &str = "aiia://server/info";

/// The protocol versions that the stdio server agrees to speak, oldest first.
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

/// The class names of the middleware, in the order of the stack.
pub const MIDDLEWARE: [&str; 6] = [
    "ErrorHandlingMiddleware",
    "RateLimitingMiddleware",
    "ToolCallCounterMiddleware",
    "DereferenceRefsMiddleware",
    "TimingMiddleware",
    "LoggingMiddleware",
];

const TOOL: &str = include_str!("handshake/tool.json");
const RESOURCE: &str = include_str!("handshake/resource.json");
const INSTRUCTIONS_FILE: &str = include_str!("handshake/instructions.txt");

const ICONS: [(&str, &str, &[u8]); 4] = [
    (
        "image/png",
        "32x32",
        include_bytes!("handshake/icons/favicon-32.png"),
    ),
    (
        "image/png",
        "192x192",
        include_bytes!("handshake/icons/icon-192.png"),
    ),
    (
        "image/png",
        "512x512",
        include_bytes!("handshake/icons/icon-512.png"),
    ),
    (
        "image/svg+xml",
        "any",
        include_bytes!("handshake/icons/icon.svg"),
    ),
];

/// The instructions of the `initialize` answer and of `server/discover`. The file ends with one
/// newline that the text does not have.
pub(crate) fn instructions() -> &'static str {
    INSTRUCTIONS_FILE
        .strip_suffix('\n')
        .unwrap_or(INSTRUCTIONS_FILE)
}

/// The version the server answers with: the one the client asked for when the server knows it,
/// else the newest one.
pub fn negotiate(requested: &str) -> &'static str {
    PROTOCOL_VERSIONS
        .iter()
        .find(|version| **version == requested)
        .copied()
        .unwrap_or(PROTOCOL_VERSIONS[PROTOCOL_VERSIONS.len() - 1])
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|err| {
        // The files are part of the build and a test reads them, so this only happens when
        // a bad capture was committed.
        tracing::error!("握手资源不是合法的 JSON: {err}");
        Value::Null
    })
}

/// The entry of `tools/list`, with this build's version where the capture has one.
pub fn tool_entry() -> Value {
    static ENTRY: OnceLock<Value> = OnceLock::new();
    ENTRY
        .get_or_init(|| {
            let mut entry = parse(TOOL);
            if let Some(Value::Object(fastmcp)) = entry.pointer_mut("/_meta/fastmcp") {
                fastmcp.insert("versions".to_owned(), json!([SERVER_VERSION]));
                fastmcp.insert("version".to_owned(), json!(SERVER_VERSION));
            }
            entry
        })
        .clone()
}

/// The entry of `resources/list`.
pub fn resource_entry() -> Value {
    static ENTRY: OnceLock<Value> = OnceLock::new();
    ENTRY.get_or_init(|| parse(RESOURCE)).clone()
}

fn icons() -> Value {
    Value::Array(
        ICONS
            .iter()
            .map(|(mime, size, bytes)| {
                json!({
                    "src": format!("data:{mime};base64,{}", STANDARD.encode(bytes)),
                    "mimeType": mime,
                    "sizes": [size],
                })
            })
            .collect(),
    )
}

/// The `serverInfo` of the `initialize` answer.
pub fn server_info() -> Value {
    json!({
        "name": SERVER_NAME,
        "version": SERVER_VERSION,
        "websiteUrl": WEBSITE_URL,
        "icons": icons(),
    })
}

/// The `result` of `initialize` for the negotiated `protocol` version.
pub fn initialize_result(protocol: &str) -> Value {
    let mut result = Map::new();
    result.insert("protocolVersion".to_owned(), json!(protocol));
    result.insert(
        "capabilities".to_owned(),
        json!({
            "logging": {},
            "prompts": {"listChanged": true},
            "resources": {"subscribe": false, "listChanged": true},
            "tools": {"listChanged": true},
        }),
    );
    result.insert("serverInfo".to_owned(), server_info());
    result.insert("instructions".to_owned(), json!(instructions()));
    Value::Object(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_version_is_kept_and_any_other_text_gets_the_newest() {
        assert_eq!(negotiate("2024-11-05"), "2024-11-05");
        assert_eq!(negotiate("2025-06-18"), "2025-06-18");
        assert_eq!(negotiate("2025-11-25"), "2025-11-25");
        assert_eq!(negotiate("1999-01-01"), "2025-11-25");
        assert_eq!(negotiate(""), "2025-11-25");
    }

    #[test]
    fn the_captured_files_parse_and_name_this_server() {
        let tool = tool_entry();
        assert_eq!(tool["name"], "interactive_feedback");
        assert_eq!(tool["_meta"]["fastmcp"]["version"], SERVER_VERSION);
        assert_eq!(
            tool["_meta"]["fastmcp"]["versions"],
            json!([SERVER_VERSION])
        );
        assert_eq!(resource_entry()["uri"], INFO_RESOURCE_URI);
        assert!(instructions().starts_with("本 MCP 服务只提供一个工具"));
        assert!(!instructions().ends_with('\n'));
    }

    #[test]
    fn the_initialize_answer_lists_its_fields_in_the_order_of_the_python_server() {
        let result = initialize_result("2025-06-18");
        let keys: Vec<&str> = result
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            [
                "protocolVersion",
                "capabilities",
                "serverInfo",
                "instructions"
            ]
        );
        let info = &result["serverInfo"];
        let info_keys: Vec<&str> = info
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(info_keys, ["name", "version", "websiteUrl", "icons"]);
        assert_eq!(info["icons"].as_array().map(Vec::len), Some(4));
        assert!(
            info["icons"][3]["src"]
                .as_str()
                .is_some_and(|src| src.starts_with("data:image/svg+xml;base64,"))
        );
    }
}
