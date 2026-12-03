//! The answers of the 2026-07-28 era.
//!
//! The SDK builds each answer from a model and writes it in the order of the model's fields, so
//! the order of the keys is part of what a client sees. A list says how long it may be cached
//! (`ttlMs` and `cacheScope`), every answer says that it is complete (`resultType`), and the
//! server puts a description of itself under `_meta`.

use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use super::envelope::{SERVER_INFO_KEY, SUBSCRIPTION_ID_KEY, VERSION};
use super::params::Filter;
use crate::mcp::protocol;

/// `_meta` of an answer: the server describes itself.
pub fn stamp() -> Value {
    json!({SERVER_INFO_KEY: protocol::server_info()})
}

/// The entry of `tools/list`. It is the entry of the handshake era with `inputSchema` written in
/// another order: Python builds the schema of the tool twice, and the two builds differ in the
/// order of three keys.
pub fn tool_entry() -> Value {
    static ENTRY: OnceLock<Value> = OnceLock::new();
    ENTRY
        .get_or_init(|| {
            let mut entry = protocol::tool_entry();
            if let Some(schema) = entry.get_mut("inputSchema").and_then(Value::as_object_mut) {
                let mut reordered = Map::new();
                for key in ["type", "additionalProperties", "properties"] {
                    if let Some(value) = schema.remove(key) {
                        reordered.insert(key.to_owned(), value);
                    }
                }
                reordered.append(schema);
                *schema = reordered;
            }
            entry
        })
        .clone()
}

pub fn tools_list() -> Value {
    json!({
        "cacheScope": "private",
        "resultType": "complete",
        "tools": [tool_entry()],
        "ttlMs": 0,
        "_meta": stamp(),
    })
}

pub fn resources_list() -> Value {
    json!({
        "cacheScope": "private",
        "resources": [protocol::resource_entry()],
        "resultType": "complete",
        "ttlMs": 0,
        "_meta": stamp(),
    })
}

pub fn templates_list() -> Value {
    json!({
        "cacheScope": "private",
        "resourceTemplates": [],
        "resultType": "complete",
        "ttlMs": 0,
        "_meta": stamp(),
    })
}

pub fn prompts_list() -> Value {
    json!({
        "cacheScope": "private",
        "prompts": [],
        "resultType": "complete",
        "ttlMs": 0,
        "_meta": stamp(),
    })
}

/// The answer of `resources/read` for the contents that the handshake era would send.
pub fn read(contents: Value) -> Value {
    json!({
        "cacheScope": "private",
        "contents": contents,
        "resultType": "complete",
        "ttlMs": 0,
        "_meta": stamp(),
    })
}

/// The answer of a tool call that ran: the blocks of the tool, and no error.
pub fn call(content: Value) -> Value {
    json!({
        "content": content,
        "isError": false,
        "resultType": "complete",
        "_meta": stamp(),
    })
}

/// The first frame of a `subscriptions/listen` stream. The id of the request ties the frame to
/// the stream, and the kinds that the server honors follow.
pub fn acknowledgement(id: &Value, filter: &Filter) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/subscriptions/acknowledged",
        "params": {
            "_meta": {SUBSCRIPTION_ID_KEY: id},
            "notifications": filter.honored(),
        },
    })
}

/// The answer of `server/discover`.
pub fn discover() -> Value {
    json!({
        "_meta": stamp(),
        "ttlMs": 0,
        "cacheScope": "private",
        "supportedVersions": [VERSION],
        "capabilities": {
            "logging": {},
            "prompts": {"listChanged": true},
            "resources": {"subscribe": true, "listChanged": true},
            "tools": {"listChanged": true},
            "extensions": {"io.modelcontextprotocol/ui": {}},
        },
        "instructions": protocol::instructions(),
        "resultType": "complete",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(value: &Value) -> Vec<&str> {
        value
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default()
    }

    #[test]
    fn each_answer_lists_its_keys_in_the_order_of_the_python_model() {
        for (answer, expected) in [
            (
                tools_list(),
                vec!["cacheScope", "resultType", "tools", "ttlMs", "_meta"],
            ),
            (
                resources_list(),
                vec!["cacheScope", "resources", "resultType", "ttlMs", "_meta"],
            ),
            (
                templates_list(),
                vec![
                    "cacheScope",
                    "resourceTemplates",
                    "resultType",
                    "ttlMs",
                    "_meta",
                ],
            ),
            (
                prompts_list(),
                vec!["cacheScope", "prompts", "resultType", "ttlMs", "_meta"],
            ),
            (
                read(json!([])),
                vec!["cacheScope", "contents", "resultType", "ttlMs", "_meta"],
            ),
            (
                call(json!([])),
                vec!["content", "isError", "resultType", "_meta"],
            ),
            (
                discover(),
                vec![
                    "_meta",
                    "ttlMs",
                    "cacheScope",
                    "supportedVersions",
                    "capabilities",
                    "instructions",
                    "resultType",
                ],
            ),
        ] {
            assert_eq!(keys(&answer), expected);
        }
    }

    #[test]
    fn the_tool_entry_differs_from_the_handshake_entry_in_the_order_of_the_schema_only() {
        let modern = tool_entry();
        let handshake = protocol::tool_entry();
        assert_eq!(modern, handshake, "the same content");
        assert_eq!(
            keys(&modern["inputSchema"]),
            ["type", "additionalProperties", "properties"]
        );
        assert_eq!(
            keys(&handshake["inputSchema"]),
            ["properties", "type", "additionalProperties"]
        );
        assert_eq!(keys(&modern), keys(&handshake));
    }

    #[test]
    fn the_stamp_and_the_description_share_the_icons_and_the_instructions_of_the_handshake() {
        let stamped = stamp();
        assert_eq!(stamped[SERVER_INFO_KEY], protocol::server_info());
        let described = discover();
        assert_eq!(described["_meta"], stamped);
        assert_eq!(
            described["instructions"],
            protocol::initialize_result("2025-11-25")["instructions"]
        );
        assert_eq!(described["supportedVersions"], json!(["2026-07-28"]));
    }

    #[test]
    fn the_acknowledgement_names_the_stream_and_echoes_what_is_honored() {
        let filter = Filter {
            tools_list_changed: true,
            resource_subscriptions: vec!["aiia://server/info".to_owned()],
            ..Filter::default()
        };
        for (id, expected) in [
            (
                json!(1),
                r#"{"jsonrpc":"2.0","method":"notifications/subscriptions/acknowledged","params":{"_meta":{"io.modelcontextprotocol/subscriptionId":1},"notifications":{"toolsListChanged":true,"resourceSubscriptions":["aiia://server/info"]}}}"#,
            ),
            (
                json!("s2"),
                r#"{"jsonrpc":"2.0","method":"notifications/subscriptions/acknowledged","params":{"_meta":{"io.modelcontextprotocol/subscriptionId":"s2"},"notifications":{"toolsListChanged":true,"resourceSubscriptions":["aiia://server/info"]}}}"#,
            ),
        ] {
            let text = serde_json::to_string(&acknowledgement(&id, &filter)).expect("json");
            assert_eq!(text, expected);
        }
        let none =
            serde_json::to_string(&acknowledgement(&json!(3), &Filter::default())).expect("json");
        assert!(none.ends_with(r#""notifications":{}}}"#), "{none}");
    }
}
