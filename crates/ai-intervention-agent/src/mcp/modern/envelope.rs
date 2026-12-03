//! The envelope of a request of the 2026-07-28 era.
//!
//! A request of that era carries the protocol version and the client capabilities in
//! `params._meta`. The SDK tells such a request from a request of the handshake era by one
//! thing: `_meta` is an object that holds the version key. Then it checks the envelope in a
//! fixed order, and the first failure wins.

use serde_json::{Map, Value, json};

pub const VERSION: &str = "2026-07-28";

pub const PROTOCOL_VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
pub const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
pub const CLIENT_INFO_KEY: &str = "io.modelcontextprotocol/clientInfo";
pub const LOG_LEVEL_KEY: &str = "io.modelcontextprotocol/logLevel";
pub const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";
pub const SUBSCRIPTION_ID_KEY: &str = "io.modelcontextprotocol/subscriptionId";

/// The JSON-RPC code of a protocol version that the server does not speak.
pub const CODE_UNSUPPORTED_VERSION: i64 = -32022;
/// The code of a request that the connection cannot serve in its era.
pub const CODE_INVALID_REQUEST: i64 = -32600;
pub const CODE_INVALID_PARAMS: i64 = -32602;

/// Whether `params` is the params of a request of the new era. The key alone is the signal: a
/// value that is not a string, or null, still makes the request one of the new era, and the
/// check of the envelope then says what is wrong with it.
pub fn has_envelope(params: Option<&Map<String, Value>>) -> bool {
    params
        .and_then(|params| params.get("_meta"))
        .and_then(Value::as_object)
        .is_some_and(|meta| meta.contains_key(PROTOCOL_VERSION_KEY))
}

/// Why the envelope of a request is not good.
#[derive(Debug, Clone, PartialEq)]
pub enum Rejection {
    /// A defect of the shape. The message names it and the error has no data.
    Shape(String),
    /// A version that the server does not speak.
    Unsupported { requested: Value },
}

impl Rejection {
    pub fn code(&self) -> i64 {
        match self {
            Self::Shape(_) => CODE_INVALID_PARAMS,
            Self::Unsupported { .. } => CODE_UNSUPPORTED_VERSION,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Shape(message) => message.clone(),
            Self::Unsupported { .. } => "Unsupported protocol version".to_owned(),
        }
    }

    pub fn data(&self) -> Option<Value> {
        match self {
            Self::Shape(_) => None,
            Self::Unsupported { requested } => {
                Some(json!({"supported": [VERSION], "requested": requested}))
            }
        }
    }
}

/// The checks of the envelope, in the order of the SDK: `_meta` is an object, it holds both
/// keys, the version is a string, and the version is one that the server speaks.
pub fn ladder(params: Option<&Map<String, Value>>) -> Result<(), Rejection> {
    let Some(meta) = params
        .and_then(|params| params.get("_meta"))
        .and_then(Value::as_object)
    else {
        return Err(Rejection::Shape(format!(
            "params._meta must be an object carrying the required '{PROTOCOL_VERSION_KEY}' and '{CAPABILITIES_KEY}' envelope keys"
        )));
    };
    let missing: Vec<&str> = [PROTOCOL_VERSION_KEY, CAPABILITIES_KEY]
        .into_iter()
        .filter(|key| !meta.contains_key(*key))
        .collect();
    if !missing.is_empty() {
        return Err(Rejection::Shape(format!(
            "params._meta is missing the required envelope key(s): {}",
            missing.join(", ")
        )));
    }
    match meta.get(PROTOCOL_VERSION_KEY) {
        Some(Value::String(version)) if version == VERSION => Ok(()),
        Some(Value::String(version)) => Err(Rejection::Unsupported {
            requested: Value::String(version.clone()),
        }),
        _ => Err(Rejection::Shape(
            "the protocol-version envelope value must be a string".to_owned(),
        )),
    }
}

/// The data of the error that a connection of the new era answers to `initialize`: the versions
/// it speaks, and the one that the client asked for when that is a string.
pub fn initialize_refusal_data(params: Option<&Map<String, Value>>) -> Value {
    let requested = params
        .and_then(|params| params.get("protocolVersion"))
        .filter(|version| version.is_string());
    match requested {
        Some(requested) => json!({"supported": [VERSION], "requested": requested}),
        None => json!({"supported": [VERSION]}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn meta(extra: Value) -> Value {
        json!({"_meta": extra})
    }

    #[test]
    fn the_version_key_alone_makes_a_request_one_of_the_new_era() {
        let version = PROTOCOL_VERSION_KEY;
        for (value, expected) in [
            (meta(json!({version: "2026-07-28"})), true),
            (meta(json!({version: null})), true),
            (meta(json!({version: 5})), true),
            (meta(json!({version: ""})), true),
            (meta(json!({CAPABILITIES_KEY: {}})), false),
            (meta(json!({"progressToken": "t"})), false),
            (meta(json!({})), false),
            (meta(json!(null)), false),
            (meta(json!([version])), false),
            (
                meta(json!("io.modelcontextprotocol/protocolVersion")),
                false,
            ),
            (json!({}), false),
            (json!({"other": {version: "x"}}), false),
        ] {
            assert_eq!(
                has_envelope(Some(&params(value.clone()))),
                expected,
                "{value}"
            );
        }
        assert!(!has_envelope(None));
    }

    #[test]
    fn the_ladder_names_the_first_defect_of_the_envelope() {
        let version = PROTOCOL_VERSION_KEY;
        let capabilities = CAPABILITIES_KEY;
        let both = |version_value: Value| meta(json!({version: version_value, capabilities: {}}));
        let shape = |text: &str| Err(Rejection::Shape(text.to_owned()));
        let unsupported = |requested: Value| Err(Rejection::Unsupported { requested });
        let no_meta = "params._meta must be an object carrying the required 'io.modelcontextprotocol/protocolVersion' and 'io.modelcontextprotocol/clientCapabilities' envelope keys";
        for (input, expected) in [
            (json!({}), shape(no_meta)),
            (meta(json!(null)), shape(no_meta)),
            (meta(json!([])), shape(no_meta)),
            (meta(json!("x")), shape(no_meta)),
            (
                meta(json!({})),
                shape(
                    "params._meta is missing the required envelope key(s): io.modelcontextprotocol/protocolVersion, io.modelcontextprotocol/clientCapabilities",
                ),
            ),
            (
                meta(json!({version: "2026-07-28"})),
                shape(
                    "params._meta is missing the required envelope key(s): io.modelcontextprotocol/clientCapabilities",
                ),
            ),
            (
                meta(json!({capabilities: {}})),
                shape(
                    "params._meta is missing the required envelope key(s): io.modelcontextprotocol/protocolVersion",
                ),
            ),
            (
                both(json!(5)),
                shape("the protocol-version envelope value must be a string"),
            ),
            (
                both(json!(null)),
                shape("the protocol-version envelope value must be a string"),
            ),
            (both(json!("2025-11-25")), unsupported(json!("2025-11-25"))),
            (both(json!("")), unsupported(json!(""))),
            (
                both(json!(" 2026-07-28")),
                unsupported(json!(" 2026-07-28")),
            ),
            (both(json!("2026-07-28")), Ok(())),
        ] {
            assert_eq!(ladder(Some(&params(input.clone()))), expected, "{input}");
        }
        assert!(ladder(None).is_err());
    }

    #[test]
    fn a_capabilities_value_of_any_type_passes_the_ladder() {
        for capabilities in [json!(null), json!(5), json!([]), json!({"roots": 5})] {
            let input = meta(json!({
                PROTOCOL_VERSION_KEY: VERSION,
                CAPABILITIES_KEY: capabilities,
            }));
            assert_eq!(ladder(Some(&params(input))), Ok(()));
        }
    }

    #[test]
    fn the_rejections_carry_the_codes_and_data_of_the_sdk() {
        let unsupported = Rejection::Unsupported {
            requested: json!("1999-01-01"),
        };
        assert_eq!(unsupported.code(), -32022);
        assert_eq!(unsupported.message(), "Unsupported protocol version");
        assert_eq!(
            unsupported.data(),
            Some(json!({"supported": ["2026-07-28"], "requested": "1999-01-01"}))
        );
        let shape = Rejection::Shape("x".to_owned());
        assert_eq!((shape.code(), shape.data()), (-32602, None));
    }

    #[test]
    fn the_refusal_of_initialize_names_the_version_only_when_it_is_a_string() {
        let text = |value: Value| initialize_refusal_data(Some(&params(value)));
        assert_eq!(
            text(json!({"protocolVersion": "2025-11-25"})),
            json!({"supported": ["2026-07-28"], "requested": "2025-11-25"})
        );
        for value in [
            json!({"protocolVersion": 5}),
            json!({"protocolVersion": null}),
            json!({}),
        ] {
            assert_eq!(text(value), json!({"supported": ["2026-07-28"]}));
        }
        assert_eq!(
            initialize_refusal_data(None),
            json!({"supported": ["2026-07-28"]})
        );
    }
}
