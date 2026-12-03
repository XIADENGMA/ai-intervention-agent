//! The checks that the SDK runs on the params of a request of the 2026-07-28 era.
//!
//! The envelope has passed by the time these run. What is left, in the order of the SDK:
//!
//! 1. FastMCP checks `server/discover` as a whole `DiscoverRequest`, and then passes the params
//!    on as `model_dump(exclude_none=True)`, so a null is gone when the next check looks.
//! 2. A `requestState` that is not null is refused on the three methods that carry one. The
//!    server mints no state, so no client can hold a good one.
//! 3. The wire model of the method checks the params. A method that the version does not define
//!    is "not found" without a look at its params.
//! 4. A method without a handler is "not found". Otherwise the monolith model of the handler
//!    checks the params again. It differs from the wire model in two places: the progress token
//!    may not be null, and `tools/call` knows a `task`.
//!
//! The errors of the second look are the only ones that carry the name of a params class and no
//! `params.` in front of the location.

use serde_json::{Map, Value};

use super::envelope::{CAPABILITIES_KEY, CLIENT_INFO_KEY, LOG_LEVEL_KEY, PROTOCOL_VERSION_KEY};
use super::schema::{Arm, Field, Model, Schema, validate};
use crate::mcp::pyerror::{ErrorType, LineError, check_lax_int, validation_error_text};
use crate::mcp::requests::LogLevel;

const TEXT: Schema = Schema::Text;
const ANY: Schema = Schema::Any;
const NULLABLE_TEXT: Schema = Schema::Nullable(&TEXT);
const FREE_DICT: Schema = Schema::Dict(&ANY);
const NULLABLE_FREE_DICT: Schema = Schema::Nullable(&FREE_DICT);
/// `dict[str, dict[str, JSONValue]] | None`.
const NULLABLE_DICT_OF_DICTS: Schema = Schema::Nullable(&Schema::Dict(&FREE_DICT));
const FLAG: Schema = Schema::Flag;
const NULLABLE_FLAG: Schema = Schema::Nullable(&FLAG);

/// The levels in the order of the SDK's `Literal`, which is the order of their severity.
const LEVELS: [&str; 8] = [
    "debug",
    "info",
    "notice",
    "warning",
    "error",
    "critical",
    "alert",
    "emergency",
];

const ELICITATION: Model = Model {
    name: "Elicitation",
    fields: &[
        Field::optional("form", NULLABLE_FREE_DICT),
        Field::optional("url", NULLABLE_FREE_DICT),
    ],
};

const SAMPLING: Model = Model {
    name: "Sampling",
    fields: &[
        Field::optional("context", NULLABLE_FREE_DICT),
        Field::optional("tools", NULLABLE_FREE_DICT),
    ],
};

const CAPABILITIES: Model = Model {
    name: "ClientCapabilities",
    fields: &[
        Field::optional(
            "elicitation",
            Schema::Nullable(&Schema::Model(&ELICITATION)),
        ),
        Field::optional("experimental", NULLABLE_DICT_OF_DICTS),
        Field::optional("extensions", NULLABLE_DICT_OF_DICTS),
        Field::optional("roots", NULLABLE_FREE_DICT),
        Field::optional("sampling", Schema::Nullable(&Schema::Model(&SAMPLING))),
    ],
};

const ICON: Model = Model {
    name: "Icon",
    fields: &[
        Field::optional("mimeType", NULLABLE_TEXT),
        Field::optional("sizes", Schema::Nullable(&Schema::List(&TEXT))),
        Field::required("src", TEXT),
        Field::optional(
            "theme",
            Schema::Nullable(&Schema::Literal(&["light", "dark"])),
        ),
    ],
};

const IMPLEMENTATION: Model = Model {
    name: "Implementation",
    fields: &[
        Field::optional("description", NULLABLE_TEXT),
        Field::optional(
            "icons",
            Schema::Nullable(&Schema::List(&Schema::Model(&ICON))),
        ),
        Field::required("name", TEXT),
        Field::optional("title", NULLABLE_TEXT),
        Field::required("version", TEXT),
        Field::optional("websiteUrl", NULLABLE_TEXT),
    ],
};

const TOKEN_ARMS: [Arm; 2] = [
    Arm {
        name: "str",
        schema: TEXT,
    },
    Arm {
        name: "int",
        schema: Schema::Integer,
    },
];

/// `_meta` as the wire model of the SDK reads it. Its other keys are free.
const META: Model = Model {
    name: "RequestMetaObject",
    fields: &[
        Field::required(CAPABILITIES_KEY, Schema::Model(&CAPABILITIES)),
        Field::optional(
            CLIENT_INFO_KEY,
            Schema::Nullable(&Schema::Model(&IMPLEMENTATION)),
        ),
        Field::optional(LOG_LEVEL_KEY, Schema::Nullable(&Schema::Literal(&LEVELS))),
        Field::required(PROTOCOL_VERSION_KEY, TEXT),
        Field::optional(
            "progressToken",
            Schema::Nullable(&Schema::Union(&TOKEN_ARMS)),
        ),
    ],
};

const META_FIELD: Field = Field::required("_meta", Schema::Model(&META));
const CURSOR_FIELD: Field = Field::optional("cursor", NULLABLE_TEXT);
const STATE_FIELD: Field = Field::optional("requestState", NULLABLE_TEXT);

const META_OBJECT: Model = Model {
    name: "MetaObject",
    fields: &[],
};
const NULLABLE_META_OBJECT: Schema = Schema::Nullable(&Schema::Model(&META_OBJECT));

const ANNOTATIONS: Model = Model {
    name: "Annotations",
    fields: &[
        Field::optional(
            "audience",
            Schema::Nullable(&Schema::List(&Schema::Literal(&["assistant", "user"]))),
        ),
        Field::optional("lastModified", NULLABLE_TEXT),
        Field::optional("priority", Schema::Nullable(&Schema::Number)),
    ],
};
const NULLABLE_ANNOTATIONS: Schema = Schema::Nullable(&Schema::Model(&ANNOTATIONS));

const TEXT_CONTENT: Model = Model {
    name: "TextContent",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::optional("annotations", NULLABLE_ANNOTATIONS),
        Field::required("text", TEXT),
        Field::required("type", Schema::Literal(&["text"])),
    ],
};

const IMAGE_CONTENT: Model = Model {
    name: "ImageContent",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::optional("annotations", NULLABLE_ANNOTATIONS),
        Field::required("data", TEXT),
        Field::required("mimeType", TEXT),
        Field::required("type", Schema::Literal(&["image"])),
    ],
};

const AUDIO_CONTENT: Model = Model {
    name: "AudioContent",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::optional("annotations", NULLABLE_ANNOTATIONS),
        Field::required("data", TEXT),
        Field::required("mimeType", TEXT),
        Field::required("type", Schema::Literal(&["audio"])),
    ],
};

const RESOURCE_LINK: Model = Model {
    name: "ResourceLink",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::optional("annotations", NULLABLE_ANNOTATIONS),
        Field::optional("description", NULLABLE_TEXT),
        Field::optional("mimeType", NULLABLE_TEXT),
        Field::required("name", TEXT),
        Field::optional("size", Schema::Nullable(&Schema::Integer)),
        Field::optional("title", NULLABLE_TEXT),
        Field::required("type", Schema::Literal(&["resource_link"])),
        Field::required("uri", TEXT),
    ],
};

const TEXT_RESOURCE: Model = Model {
    name: "TextResourceContents",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::optional("mimeType", NULLABLE_TEXT),
        Field::required("text", TEXT),
        Field::required("uri", TEXT),
    ],
};

const BLOB_RESOURCE: Model = Model {
    name: "BlobResourceContents",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::required("blob", TEXT),
        Field::optional("mimeType", NULLABLE_TEXT),
        Field::required("uri", TEXT),
    ],
};

const RESOURCE_ARMS: [Arm; 2] = [
    Arm {
        name: "TextResourceContents",
        schema: Schema::Model(&TEXT_RESOURCE),
    },
    Arm {
        name: "BlobResourceContents",
        schema: Schema::Model(&BLOB_RESOURCE),
    },
];

const EMBEDDED_RESOURCE: Model = Model {
    name: "EmbeddedResource",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::optional("annotations", NULLABLE_ANNOTATIONS),
        Field::required("resource", Schema::Union(&RESOURCE_ARMS)),
        Field::required("type", Schema::Literal(&["resource"])),
    ],
};

const RESULT_BLOCK_ARMS: [Arm; 5] = [
    Arm {
        name: "TextContent",
        schema: Schema::Model(&TEXT_CONTENT),
    },
    Arm {
        name: "ImageContent",
        schema: Schema::Model(&IMAGE_CONTENT),
    },
    Arm {
        name: "AudioContent",
        schema: Schema::Model(&AUDIO_CONTENT),
    },
    Arm {
        name: "ResourceLink",
        schema: Schema::Model(&RESOURCE_LINK),
    },
    Arm {
        name: "EmbeddedResource",
        schema: Schema::Model(&EMBEDDED_RESOURCE),
    },
];

const TOOL_USE: Model = Model {
    name: "ToolUseContent",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::required("id", TEXT),
        Field::required("input", FREE_DICT),
        Field::required("name", TEXT),
        Field::required("type", Schema::Literal(&["tool_use"])),
    ],
};

const TOOL_RESULT: Model = Model {
    name: "ToolResultContent",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::required("content", Schema::List(&Schema::Union(&RESULT_BLOCK_ARMS))),
        Field::optional("isError", NULLABLE_FLAG),
        Field::optional("structuredContent", ANY),
        Field::required("toolUseId", TEXT),
        Field::required("type", Schema::Literal(&["tool_result"])),
    ],
};

const SAMPLING_BLOCK_ARMS: [Arm; 5] = [
    Arm {
        name: "TextContent",
        schema: Schema::Model(&TEXT_CONTENT),
    },
    Arm {
        name: "ImageContent",
        schema: Schema::Model(&IMAGE_CONTENT),
    },
    Arm {
        name: "AudioContent",
        schema: Schema::Model(&AUDIO_CONTENT),
    },
    Arm {
        name: "ToolUseContent",
        schema: Schema::Model(&TOOL_USE),
    },
    Arm {
        name: "ToolResultContent",
        schema: Schema::Model(&TOOL_RESULT),
    },
];

const MESSAGE_CONTENT_ARMS: [Arm; 6] = [
    SAMPLING_BLOCK_ARMS[0],
    SAMPLING_BLOCK_ARMS[1],
    SAMPLING_BLOCK_ARMS[2],
    SAMPLING_BLOCK_ARMS[3],
    SAMPLING_BLOCK_ARMS[4],
    Arm {
        name: "list[union[TextContent,ImageContent,AudioContent,ToolUseContent,ToolResultContent]]",
        schema: Schema::List(&Schema::Union(&SAMPLING_BLOCK_ARMS)),
    },
];

const CREATE_MESSAGE_RESULT: Model = Model {
    name: "CreateMessageResult",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::required("content", Schema::Union(&MESSAGE_CONTENT_ARMS)),
        Field::required("model", TEXT),
        Field::required("role", Schema::Literal(&["assistant", "user"])),
        Field::optional("stopReason", NULLABLE_TEXT),
    ],
};

const ROOT: Model = Model {
    name: "Root",
    fields: &[
        Field::optional("_meta", NULLABLE_META_OBJECT),
        Field::optional("name", NULLABLE_TEXT),
        Field::required("uri", TEXT),
    ],
};

const LIST_ROOTS_RESULT: Model = Model {
    name: "ListRootsResult",
    fields: &[Field::required(
        "roots",
        Schema::List(&Schema::Model(&ROOT)),
    )],
};

/// `list[str] | str | int | float | bool | None`, the type of a value that a form returns.
const ELICIT_VALUE_ARMS: [Arm; 5] = [
    Arm {
        name: "list[str]",
        schema: Schema::List(&TEXT),
    },
    Arm {
        name: "str",
        schema: TEXT,
    },
    Arm {
        name: "int",
        schema: Schema::Integer,
    },
    Arm {
        name: "float",
        schema: Schema::Number,
    },
    Arm {
        name: "bool",
        schema: FLAG,
    },
];

const ELICIT_RESULT: Model = Model {
    name: "ElicitResult",
    fields: &[
        Field::required("action", Schema::Literal(&["accept", "cancel", "decline"])),
        Field::optional(
            "content",
            Schema::Nullable(&Schema::Dict(&Schema::Nullable(&Schema::Union(
                &ELICIT_VALUE_ARMS,
            )))),
        ),
    ],
};

const INPUT_RESPONSE_ARMS: [Arm; 3] = [
    Arm {
        name: "CreateMessageResult",
        schema: Schema::Model(&CREATE_MESSAGE_RESULT),
    },
    Arm {
        name: "ListRootsResult",
        schema: Schema::Model(&LIST_ROOTS_RESULT),
    },
    Arm {
        name: "ElicitResult",
        schema: Schema::Model(&ELICIT_RESULT),
    },
];

const INPUT_RESPONSES_FIELD: Field = Field::optional(
    "inputResponses",
    Schema::Nullable(&Schema::Dict(&Schema::Union(&INPUT_RESPONSE_ARMS))),
);

const SUBSCRIPTION_FILTER: Model = Model {
    name: "SubscriptionFilter",
    fields: &[
        Field::optional("promptsListChanged", NULLABLE_FLAG),
        Field::optional(
            "resourceSubscriptions",
            Schema::Nullable(&Schema::List(&TEXT)),
        ),
        Field::optional("resourcesListChanged", NULLABLE_FLAG),
        Field::optional("toolsListChanged", NULLABLE_FLAG),
    ],
};

const ARGUMENT: Model = Model {
    name: "Argument",
    fields: &[
        Field::required("name", TEXT),
        Field::required("value", TEXT),
    ],
};

const COMPLETE_CONTEXT: Model = Model {
    name: "Context",
    fields: &[Field::optional(
        "arguments",
        Schema::Nullable(&Schema::Dict(&TEXT)),
    )],
};

const PROMPT_REFERENCE: Model = Model {
    name: "PromptReference",
    fields: &[
        Field::required("name", TEXT),
        Field::optional("title", NULLABLE_TEXT),
        Field::required("type", Schema::Literal(&["ref/prompt"])),
    ],
};

const TEMPLATE_REFERENCE: Model = Model {
    name: "ResourceTemplateReference",
    fields: &[
        Field::required("type", Schema::Literal(&["ref/resource"])),
        Field::required("uri", TEXT),
    ],
};

const REFERENCE_ARMS: [Arm; 2] = [
    Arm {
        name: "PromptReference",
        schema: Schema::Model(&PROMPT_REFERENCE),
    },
    Arm {
        name: "ResourceTemplateReference",
        schema: Schema::Model(&TEMPLATE_REFERENCE),
    },
];

/// What the SDK knows about one method of the era.
struct Method {
    name: &'static str,
    /// The request model, which titles the errors of the wire check.
    title: &'static str,
    /// The monolith params class of the handler, or none when the server has no handler.
    handler: Option<&'static str>,
    fields: &'static [Field],
}

const LIST_FIELDS: &[Field] = &[META_FIELD, CURSOR_FIELD];

const METHODS: [Method; 10] = [
    Method {
        name: "server/discover",
        title: "DiscoverRequest",
        handler: Some("RequestParams"),
        fields: &[META_FIELD],
    },
    Method {
        name: "tools/list",
        title: "ListToolsRequest",
        handler: Some("PaginatedRequestParams"),
        fields: LIST_FIELDS,
    },
    Method {
        name: "resources/list",
        title: "ListResourcesRequest",
        handler: Some("PaginatedRequestParams"),
        fields: LIST_FIELDS,
    },
    Method {
        name: "resources/templates/list",
        title: "ListResourceTemplatesRequest",
        handler: Some("PaginatedRequestParams"),
        fields: LIST_FIELDS,
    },
    Method {
        name: "prompts/list",
        title: "ListPromptsRequest",
        handler: Some("PaginatedRequestParams"),
        fields: LIST_FIELDS,
    },
    Method {
        name: "tools/call",
        title: "CallToolRequest",
        handler: Some("CallToolRequestParams"),
        fields: &[
            META_FIELD,
            Field::optional("arguments", NULLABLE_FREE_DICT),
            INPUT_RESPONSES_FIELD,
            Field::required("name", TEXT),
            STATE_FIELD,
        ],
    },
    Method {
        name: "resources/read",
        title: "ReadResourceRequest",
        handler: Some("ReadResourceRequestParams"),
        fields: &[
            META_FIELD,
            INPUT_RESPONSES_FIELD,
            STATE_FIELD,
            Field::required("uri", TEXT),
        ],
    },
    Method {
        name: "prompts/get",
        title: "GetPromptRequest",
        handler: Some("GetPromptRequestParams"),
        fields: &[
            META_FIELD,
            Field::optional("arguments", Schema::Nullable(&Schema::Dict(&TEXT))),
            INPUT_RESPONSES_FIELD,
            Field::required("name", TEXT),
            STATE_FIELD,
        ],
    },
    Method {
        name: "subscriptions/listen",
        title: "SubscriptionsListenRequest",
        handler: Some("SubscriptionsListenRequestParams"),
        fields: &[
            META_FIELD,
            Field::required("notifications", Schema::Model(&SUBSCRIPTION_FILTER)),
        ],
    },
    Method {
        name: "completion/complete",
        title: "CompleteRequest",
        handler: None,
        fields: &[
            META_FIELD,
            Field::required("argument", Schema::Model(&ARGUMENT)),
            Field::optional(
                "context",
                Schema::Nullable(&Schema::Model(&COMPLETE_CONTEXT)),
            ),
            Field::required("ref", Schema::Union(&REFERENCE_ARMS)),
        ],
    },
];

/// The methods that carry a `requestState` of a multi-round-trip exchange.
const STATE_METHODS: [&str; 3] = ["tools/call", "resources/read", "prompts/get"];

/// The notifications that a stream honors: the kinds that the client switched on and the URIs
/// that it named. The acknowledgement of the stream echoes exactly this.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub tools_list_changed: bool,
    pub prompts_list_changed: bool,
    pub resources_list_changed: bool,
    pub resource_subscriptions: Vec<String>,
}

impl Filter {
    /// The `notifications` of the acknowledgement. A kind that is off, and an empty list of
    /// URIs, are left out instead of being echoed as false values.
    pub fn honored(&self) -> Value {
        let mut honored = Map::new();
        for (key, on) in [
            ("toolsListChanged", self.tools_list_changed),
            ("promptsListChanged", self.prompts_list_changed),
            ("resourcesListChanged", self.resources_list_changed),
        ] {
            if on {
                honored.insert(key.to_owned(), Value::Bool(true));
            }
        }
        if !self.resource_subscriptions.is_empty() {
            honored.insert(
                "resourceSubscriptions".to_owned(),
                Value::from(self.resource_subscriptions.clone()),
            );
        }
        Value::Object(honored)
    }
}

/// What a handler reads from params that passed every check.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    /// The progress token, as an integer when it was a number that reads as one.
    pub token: Option<Value>,
    pub level: Option<LogLevel>,
    /// The name of a tool or a prompt.
    pub name: String,
    pub uri: String,
    pub arguments: Option<Map<String, Value>>,
    pub filter: Filter,
}

/// The outcome of the checks.
#[derive(Debug, Clone, PartialEq)]
pub enum Checked {
    /// Boxed: the other variants are a word or a string, and a result is much larger.
    Ok(Box<Parsed>),
    /// The era has no such method, or the server has no handler for it.
    NotFound,
    /// A `requestState` that no client can have got from this server.
    State,
    /// The text of the `ValidationError`.
    Invalid(String),
}

/// Run the checks of the era on the params of `method`.
pub fn check(method: &str, params: &Map<String, Value>) -> Checked {
    let dumped;
    let mut params = params;
    if method == "server/discover" {
        match discover_request(params) {
            Ok(rest) => {
                dumped = rest;
                params = &dumped;
            }
            Err(text) => return Checked::Invalid(text),
        }
    }
    if STATE_METHODS.contains(&method)
        && params
            .get("requestState")
            .is_some_and(|state| !state.is_null())
    {
        return Checked::State;
    }
    let Some(spec) = METHODS.iter().find(|spec| spec.name == method) else {
        return Checked::NotFound;
    };
    let mut errors = Vec::new();
    let mut at = vec!["params".to_owned()];
    for field in spec.fields {
        check_field(field, params, &mut at, &mut errors);
    }
    if !errors.is_empty() {
        return Checked::Invalid(validation_error_text(spec.title, &errors));
    }
    let Some(class) = spec.handler else {
        return Checked::NotFound;
    };
    let mut errors = monolith_meta(params);
    if method == "tools/call" {
        check_task(params, &mut errors);
    }
    if !errors.is_empty() {
        return Checked::Invalid(validation_error_text(class, &errors));
    }
    Checked::Ok(Box::new(read(method, params)))
}

fn check_field(
    field: &Field,
    params: &Map<String, Value>,
    at: &mut Vec<String>,
    errors: &mut Vec<LineError>,
) {
    at.push(field.key.to_owned());
    match params.get(field.key) {
        Some(value) => validate(&field.schema, value, at, errors),
        None if field.required => errors.push(LineError {
            location: at.clone(),
            error: ErrorType::Missing,
            input: Value::Object(params.clone()),
        }),
        None => {}
    }
    at.pop();
}

/// The monolith type of `_meta` is a typed dictionary with one typed key. A progress token is a
/// string or an integer, and null is neither.
fn monolith_meta(params: &Map<String, Value>) -> Vec<LineError> {
    let mut errors = Vec::new();
    let token = params
        .get("_meta")
        .and_then(Value::as_object)
        .and_then(|meta| meta.get("progressToken"));
    if let Some(token) = token
        && !token.is_string()
        && let Err(error) = check_lax_int(token)
    {
        for (arm, kind) in [("str", ErrorType::StringType), ("int", error)] {
            errors.push(LineError {
                location: ["_meta", "progressToken", arm]
                    .iter()
                    .map(|part| (*part).to_owned())
                    .collect(),
                error: kind,
                input: token.clone(),
            });
        }
    }
    errors
}

/// `task` of `tools/call`: an object with an optional time to live.
fn check_task(params: &Map<String, Value>, errors: &mut Vec<LineError>) {
    const TASK: Model = Model {
        name: "TaskMetadata",
        fields: &[Field::optional("ttl", Schema::Nullable(&Schema::Integer))],
    };
    if let Some(task) = params.get("task") {
        let mut at = vec!["task".to_owned()];
        validate(
            &Schema::Nullable(&Schema::Model(&TASK)),
            task,
            &mut at,
            errors,
        );
    }
}

/// FastMCP validates `server/discover` as a whole request of the monolith types, then goes on
/// with the params dumped without their nulls. The first look reads the progress token only.
/// The dump drops the entries of `_meta` that are null. It stops there: a null deeper down
/// stays, and the wire model sees it.
fn discover_request(params: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let errors: Vec<LineError> = monolith_meta(params)
        .into_iter()
        .map(|mut error| {
            error.location.insert(0, "params".to_owned());
            error
        })
        .collect();
    if !errors.is_empty() {
        return Err(validation_error_text("DiscoverRequest", &errors));
    }
    let mut rest = Map::new();
    if let Some(Value::Object(meta)) = params.get("_meta") {
        let kept = meta
            .iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        rest.insert("_meta".to_owned(), Value::Object(kept));
    }
    Ok(rest)
}

/// The integer that a progress token reads as: a bool is 0 or 1 and a whole float is the
/// integer.
fn token_value(token: &Value) -> Value {
    match token {
        Value::Bool(flag) => Value::from(i64::from(*flag)),
        Value::Number(number) if number.is_f64() => number
            .as_f64()
            // Exact: the check let only whole numbers inside the range of an i64 through.
            .map_or_else(|| token.clone(), |float| Value::from(float as i64)),
        other => other.clone(),
    }
}

fn read(method: &str, params: &Map<String, Value>) -> Parsed {
    let meta = params.get("_meta").and_then(Value::as_object);
    let text = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let mut parsed = Parsed {
        token: meta
            .and_then(|meta| meta.get("progressToken"))
            .filter(|token| !token.is_null())
            .map(token_value),
        level: meta
            .and_then(|meta| meta.get(LOG_LEVEL_KEY))
            .and_then(Value::as_str)
            .and_then(LogLevel::parse),
        ..Parsed::default()
    };
    match method {
        "tools/call" | "prompts/get" => {
            parsed.name = text("name");
            parsed.arguments = params.get("arguments").and_then(Value::as_object).cloned();
        }
        "resources/read" => parsed.uri = text("uri"),
        "subscriptions/listen" => {
            if let Some(filter) = params.get("notifications").and_then(Value::as_object) {
                parsed.filter = read_filter(filter);
            }
        }
        _ => {}
    }
    parsed
}

fn read_filter(filter: &Map<String, Value>) -> Filter {
    let flag = |key: &str| filter.get(key).is_some_and(lax_flag);
    Filter {
        tools_list_changed: flag("toolsListChanged"),
        prompts_list_changed: flag("promptsListChanged"),
        resources_list_changed: flag("resourcesListChanged"),
        resource_subscriptions: filter
            .get("resourceSubscriptions")
            .and_then(Value::as_array)
            .map(|uris| {
                uris.iter()
                    .filter_map(|uri| uri.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// The boolean of a value that passed the lax check.
fn lax_flag(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|float| float != 0.0),
        Value::String(text) => ["1", "t", "y", "on", "yes", "true"]
            .iter()
            .any(|name| text.eq_ignore_ascii_case(name)),
        _ => false,
    }
}
