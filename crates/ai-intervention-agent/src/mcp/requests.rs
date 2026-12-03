//! The check of request parameters, with the error text of pydantic.
//!
//! The Python SDK parses the parameters of each request into a pydantic model before a handler
//! runs. A client that sends a bad request reads the text of that failure, so each model here
//! reports the same errors in the same order: the fields by name, `_meta` first.

use serde_json::{Map, Value};

use super::pyerror::{ErrorType, LineError, check_lax_bool, check_lax_int, validation_error_text};

/// A request that is valid JSON-RPC but whose parameters do not fit the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    /// The text of the `ValidationError`.
    pub text: String,
}

/// The levels of `logging/setLevel`, from the least to the most severe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug,
    Info,
    Notice,
    Warning,
    Error,
    Critical,
    Alert,
    Emergency,
}

impl LogLevel {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "debug" => Self::Debug,
            "info" => Self::Info,
            "notice" => Self::Notice,
            "warning" => Self::Warning,
            "error" => Self::Error,
            "critical" => Self::Critical,
            "alert" => Self::Alert,
            "emergency" => Self::Emergency,
            _ => return None,
        })
    }
}

/// The parameters of `tools/call`.
#[derive(Debug, Clone, PartialEq)]
pub struct CallTool {
    pub name: String,
    pub arguments: Map<String, Value>,
    pub progress_token: Option<Value>,
}

/// The integer that pydantic reads from a value that passed the lax integer check. A bool counts
/// as 0 or 1, and a float with no fraction as the integer.
fn integral(token: &Value) -> Option<Value> {
    if let Value::Bool(flag) = token {
        return Some(Value::from(i64::from(*flag)));
    }
    let number = token.as_number()?;
    if number.is_f64() {
        // Exact: the check accepted only whole numbers inside the range of a 64-bit integer.
        return number.as_f64().map(|float| Value::from(float as i64));
    }
    Some(token.clone())
}

/// What the check of one request collects.
struct Check<'a> {
    title: &'static str,
    /// The whole message, for the error of a missing `params`.
    message: &'a Map<String, Value>,
    errors: Vec<LineError>,
}

impl<'a> Check<'a> {
    fn new(title: &'static str, message: &'a Map<String, Value>) -> Self {
        Self {
            title,
            message,
            errors: Vec::new(),
        }
    }

    fn fail(&mut self, location: &[&str], error: ErrorType, input: &Value) {
        self.errors.push(LineError {
            location: location.iter().map(|part| (*part).to_owned()).collect(),
            error,
            input: input.clone(),
        });
    }

    /// The `params` object. A model whose `params` are required reports a missing one.
    fn params(&mut self, required: bool) -> Option<&'a Map<String, Value>> {
        let params = self.message.get("params").and_then(Value::as_object);
        if params.is_none() && required {
            let whole = Value::Object(self.message.clone());
            self.fail(&["params"], ErrorType::Missing, &whole);
        }
        params
    }

    /// `_meta` is a model with free fields. Anything but an object fails. The progress token is
    /// the one field with a type: a string or an integer.
    fn meta(&mut self, params: &Map<String, Value>) -> Option<Value> {
        match params.get("_meta") {
            None | Some(Value::Null) => None,
            Some(Value::Object(meta)) => self.progress_token(meta),
            Some(other) => {
                self.fail(&["params", "_meta"], ErrorType::ModelType("Meta"), other);
                None
            }
        }
    }

    fn progress_token(&mut self, meta: &Map<String, Value>) -> Option<Value> {
        match meta.get("progressToken") {
            None | Some(Value::Null) => None,
            Some(token @ Value::String(_)) => Some(token.clone()),
            Some(token) => match check_lax_int(token) {
                Ok(()) => integral(token),
                Err(error) => {
                    let at = |kind: &'static str| ["params", "_meta", "progressToken", kind];
                    self.fail(&at("str"), ErrorType::StringType, token);
                    self.fail(&at("int"), error, token);
                    None
                }
            },
        }
    }

    fn required_string(&mut self, params: &Map<String, Value>, name: &str) -> Option<String> {
        match params.get(name) {
            None => {
                self.fail(
                    &["params", name],
                    ErrorType::Missing,
                    &Value::Object(params.clone()),
                );
                None
            }
            Some(Value::String(text)) => Some(text.clone()),
            Some(other) => {
                self.fail(&["params", name], ErrorType::StringType, other);
                None
            }
        }
    }

    fn optional_string(&mut self, params: &Map<String, Value>, name: &str) {
        match params.get(name) {
            None | Some(Value::Null | Value::String(_)) => {}
            Some(other) => self.fail(&["params", name], ErrorType::StringType, other),
        }
    }

    fn optional_dictionary(
        &mut self,
        params: &Map<String, Value>,
        name: &str,
    ) -> Option<Map<String, Value>> {
        match params.get(name) {
            None | Some(Value::Null) => None,
            Some(Value::Object(map)) => Some(map.clone()),
            Some(other) => {
                self.fail(&["params", name], ErrorType::DictType, other);
                None
            }
        }
    }

    fn finish<T>(self, value: T) -> Result<T, Invalid> {
        if self.errors.is_empty() {
            Ok(value)
        } else {
            Err(Invalid {
                text: validation_error_text(self.title, &self.errors),
            })
        }
    }
}

/// `ping`: the parameters hold nothing but `_meta`.
pub fn ping(message: &Map<String, Value>) -> Result<(), Invalid> {
    let mut check = Check::new("PingRequest", message);
    if let Some(params) = check.params(false) {
        check.meta(params);
    }
    check.finish(())
}

/// `notifications/initialized`: a notification whose parameters do not fit the model is dropped.
/// Its `_meta` is a free dictionary, so only a value that is no object fails.
pub fn initialized_is_valid(params: Option<&Map<String, Value>>) -> bool {
    params.is_none_or(|params| {
        matches!(
            params.get("_meta"),
            None | Some(Value::Null | Value::Object(_))
        )
    })
}

/// `tools/list`, `resources/list`, `resources/templates/list` and `prompts/list`: an optional
/// cursor.
pub fn list(title: &'static str, message: &Map<String, Value>) -> Result<(), Invalid> {
    let mut check = Check::new(title, message);
    if let Some(params) = check.params(false) {
        check.meta(params);
        check.optional_string(params, "cursor");
    }
    check.finish(())
}

pub fn call_tool(message: &Map<String, Value>) -> Result<CallTool, Invalid> {
    let mut check = Check::new("CallToolRequest", message);
    let mut name = String::new();
    let mut arguments = Map::new();
    let mut progress_token = None;
    if let Some(params) = check.params(true) {
        progress_token = check.meta(params);
        arguments = check
            .optional_dictionary(params, "arguments")
            .unwrap_or_default();
        name = check.required_string(params, "name").unwrap_or_default();
    }
    check.finish(CallTool {
        name,
        arguments,
        progress_token,
    })
}

pub fn read_resource(message: &Map<String, Value>) -> Result<String, Invalid> {
    let mut check = Check::new("ReadResourceRequest", message);
    let mut uri = String::new();
    if let Some(params) = check.params(true) {
        check.meta(params);
        uri = check.required_string(params, "uri").unwrap_or_default();
    }
    check.finish(uri)
}

pub fn get_prompt(message: &Map<String, Value>) -> Result<String, Invalid> {
    let mut check = Check::new("GetPromptRequest", message);
    let mut name = String::new();
    if let Some(params) = check.params(true) {
        check.meta(params);
        if let Some(arguments) = check.optional_dictionary(params, "arguments") {
            for (key, value) in &arguments {
                if !value.is_string() {
                    check.fail(&["params", "arguments", key], ErrorType::StringType, value);
                }
            }
        }
        name = check.required_string(params, "name").unwrap_or_default();
    }
    check.finish(name)
}

/// The methods that the protocol knows and the server does not serve: the check of their
/// parameters still comes first, so a bad request gets the error of the model and a good one
/// gets "Method not found".
pub fn unhandled(method: &str, message: &Map<String, Value>) -> Result<(), Invalid> {
    let title = match method {
        "resources/subscribe" => "SubscribeRequest",
        "resources/unsubscribe" => "UnsubscribeRequest",
        _ => "CompleteRequest",
    };
    let mut check = Check::new(title, message);
    if let Some(params) = check.params(true) {
        check.meta(params);
        if title == "CompleteRequest" {
            for name in ["argument", "ref"] {
                if !params.contains_key(name) {
                    check.fail(
                        &["params", name],
                        ErrorType::Missing,
                        &Value::Object(params.clone()),
                    );
                }
            }
        } else {
            check.required_string(params, "uri");
        }
    }
    check.finish(())
}

pub fn set_level(message: &Map<String, Value>) -> Result<LogLevel, Invalid> {
    let mut check = Check::new("SetLevelRequest", message);
    let mut level = LogLevel::Info;
    if let Some(params) = check.params(true) {
        check.meta(params);
        match params.get("level") {
            None => check.fail(
                &["params", "level"],
                ErrorType::Missing,
                &Value::Object(params.clone()),
            ),
            Some(value) => match value.as_str().and_then(LogLevel::parse) {
                Some(parsed) => level = parsed,
                None => check.fail(&["params", "level"], ErrorType::LogLevel, value),
            },
        }
    }
    check.finish(level)
}

pub fn initialize(message: &Map<String, Value>) -> Result<String, Invalid> {
    let mut check = Check::new("InitializeRequest", message);
    let mut protocol = String::new();
    if let Some(params) = check.params(true) {
        check.meta(params);
        capabilities(&mut check, params);
        client_info(&mut check, params);
        protocol = check
            .required_string(params, "protocolVersion")
            .unwrap_or_default();
    }
    check.finish(protocol)
}

/// Whether an `initialize` request that passed its checks declared the `roots` capability. The
/// SDK asks `capabilities.roots is not None`, so `{}` counts and `null` does not.
pub fn declares_roots(message: &Map<String, Value>) -> bool {
    message
        .get("params")
        .and_then(|params| params.get("capabilities"))
        .and_then(|capabilities| capabilities.get("roots"))
        .is_some_and(Value::is_object)
}

fn capabilities(check: &mut Check<'_>, params: &Map<String, Value>) {
    let name = "capabilities";
    let model = match params.get(name) {
        None => {
            check.fail(
                &["params", name],
                ErrorType::Missing,
                &Value::Object(params.clone()),
            );
            return;
        }
        Some(Value::Object(map)) => map,
        Some(other) => {
            check.fail(
                &["params", name],
                ErrorType::ModelType("ClientCapabilities"),
                other,
            );
            return;
        }
    };
    match model.get("experimental") {
        None | Some(Value::Null) => {}
        Some(Value::Object(entries)) => {
            for (key, value) in entries {
                if !value.is_object() {
                    check.fail(
                        &["params", name, "experimental", key],
                        ErrorType::DictType,
                        value,
                    );
                }
            }
        }
        Some(other) => check.fail(
            &["params", name, "experimental"],
            ErrorType::DictType,
            other,
        ),
    }
    match model.get("roots") {
        None | Some(Value::Null) => {}
        Some(Value::Object(roots)) => list_changed(check, name, roots),
        Some(other) => check.fail(
            &["params", name, "roots"],
            ErrorType::ModelType("Roots"),
            other,
        ),
    }
}

/// `RootsCapability.listChanged` is `bool | None`. Whether the client says so does not matter
/// here, but a value that is no boolean fails the whole `initialize`, as it does in the SDK.
fn list_changed(check: &mut Check<'_>, name: &str, roots: &Map<String, Value>) {
    match roots.get("listChanged") {
        None | Some(Value::Null) => {}
        Some(flag) => {
            if let Err(error) = check_lax_bool(flag) {
                check.fail(&["params", name, "roots", "listChanged"], error, flag);
            }
        }
    }
}

fn client_info(check: &mut Check<'_>, params: &Map<String, Value>) {
    let name = "clientInfo";
    let model = match params.get(name) {
        None => {
            check.fail(
                &["params", name],
                ErrorType::Missing,
                &Value::Object(params.clone()),
            );
            return;
        }
        Some(Value::Object(map)) => map,
        Some(other) => {
            check.fail(
                &["params", name],
                ErrorType::ModelType("Implementation"),
                other,
            );
            return;
        }
    };
    for field in ["name", "version"] {
        match model.get(field) {
            None => check.fail(
                &["params", name, field],
                ErrorType::Missing,
                &Value::Object(model.clone()),
            ),
            Some(Value::String(_)) => {}
            Some(other) => check.fail(&["params", name, field], ErrorType::StringType, other),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn message(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn a_missing_params_object_names_the_whole_message() {
        let invalid = call_tool(&message(
            json!({"jsonrpc": "2.0", "id": 59, "method": "tools/call"}),
        ))
        .expect_err("invalid");
        assert_eq!(
            invalid.text,
            "1 validation error for CallToolRequest\nparams\n  Field required [type=missing, input_value={'jsonrpc': '2.0', 'id': ... 'method': 'tools/call'}, input_type=dict]\n    For further information visit https://errors.pydantic.dev/2.14/v/missing"
        );
    }

    #[test]
    fn the_errors_of_one_model_come_in_alphabetical_order() {
        let invalid = initialize(&message(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        ))
        .expect_err("invalid");
        let locations: Vec<&str> = invalid
            .text
            .lines()
            .filter(|line| line.starts_with("params"))
            .collect();
        assert_eq!(
            locations,
            [
                "params.capabilities",
                "params.clientInfo",
                "params.protocolVersion"
            ]
        );
        assert!(
            invalid
                .text
                .starts_with("3 validation errors for InitializeRequest")
        );
    }

    #[test]
    fn the_errors_of_a_tool_call_name_the_arguments_before_the_name() {
        let invalid = call_tool(&message(
            json!({"params": {"name": 5, "arguments": [], "_meta": {"progressToken": 1.5}}}),
        ))
        .expect_err("invalid");
        let locations: Vec<&str> = invalid
            .text
            .lines()
            .filter(|line| line.starts_with("params"))
            .collect();
        assert_eq!(
            locations,
            [
                "params._meta.progressToken.str",
                "params._meta.progressToken.int",
                "params.arguments",
                "params.name"
            ]
        );
        assert!(
            invalid
                .text
                .contains("Input should be a valid integer, got a number with a fractional part")
        );
    }

    #[test]
    fn a_progress_token_may_be_a_string_or_an_integer() {
        for (token, expected) in [
            (json!("t"), Some(json!("t"))),
            (json!(7), Some(json!(7))),
            (json!(2.0), Some(json!(2))),
            (json!(true), Some(json!(1))),
            (json!(null), None),
        ] {
            let call = call_tool(&message(
                json!({"params": {"name": "x", "_meta": {"progressToken": token}}}),
            ))
            .expect("valid");
            assert_eq!(call.progress_token, expected);
        }
        for token in [json!([]), json!({}), json!(1.5)] {
            assert!(
                call_tool(&message(
                    json!({"params": {"name": "x", "_meta": {"progressToken": token}}}),
                ))
                .is_err()
            );
        }
    }

    #[test]
    fn a_tool_call_without_arguments_has_empty_arguments() {
        let call = call_tool(&message(
            json!({"id": 1, "method": "tools/call", "params": {"name": "x", "arguments": null, "_meta": {"progressToken": "t"}}}),
        ))
        .expect("valid");
        assert_eq!(call.name, "x");
        assert!(call.arguments.is_empty());
        assert_eq!(call.progress_token, Some(json!("t")));
    }

    #[test]
    fn the_log_levels_are_the_eight_lower_case_names() {
        for (name, level) in [
            ("debug", LogLevel::Debug),
            ("emergency", LogLevel::Emergency),
        ] {
            let request = message(json!({"params": {"level": name}}));
            assert_eq!(set_level(&request), Ok(level));
        }
        let invalid =
            set_level(&message(json!({"params": {"level": "WARNING"}}))).expect_err("invalid");
        assert!(invalid.text.contains(
            "Input should be 'alert', 'critical', 'debug', 'emergency', 'error', 'info', 'notice' or 'warning' [type=literal_error, input_value='WARNING', input_type=str]"
        ));
        assert!(LogLevel::Info < LogLevel::Notice);
    }

    #[test]
    fn prompt_arguments_must_be_strings() {
        let invalid = get_prompt(&message(
            json!({"params": {"name": "x", "arguments": {"k": 5}}}),
        ))
        .expect_err("invalid");
        assert!(
            invalid
                .text
                .contains("params.arguments.k\n  Input should be a valid string")
        );
    }

    #[test]
    fn list_requests_take_only_a_string_cursor() {
        assert!(
            list(
                "ListToolsRequest",
                &message(json!({"params": {"cursor": "c"}}))
            )
            .is_ok()
        );
        assert!(list("ListToolsRequest", &message(json!({}))).is_ok());
        let invalid = list(
            "ListToolsRequest",
            &message(json!({"params": {"cursor": 5}})),
        )
        .expect_err("invalid");
        assert!(
            invalid
                .text
                .starts_with("1 validation error for ListToolsRequest\nparams.cursor")
        );
    }

    #[test]
    fn a_ping_checks_its_meta_and_nothing_else() {
        assert!(ping(&message(json!({}))).is_ok());
        assert!(ping(&message(json!({"params": {"x": 1}}))).is_ok());
        assert!(ping(&message(json!({"params": {"_meta": {"progressToken": 4}}}))).is_ok());
        let invalid = ping(&message(json!({"params": {"_meta": 5}}))).expect_err("invalid");
        assert!(invalid.text.starts_with(
            "1 validation error for PingRequest\nparams._meta\n  Input should be a valid dictionary or instance of Meta"
        ));
        let invalid = ping(&message(
            json!({"params": {"_meta": {"progressToken": [1]}}}),
        ))
        .expect_err("invalid");
        assert!(
            invalid
                .text
                .starts_with("2 validation errors for PingRequest\nparams._meta.progressToken.str")
        );
    }

    #[test]
    fn an_initialized_notification_with_a_meta_that_is_no_object_is_dropped() {
        assert!(initialized_is_valid(None));
        for params in [
            json!({}),
            json!({"x": 1}),
            json!({"_meta": null}),
            json!({"_meta": {"progressToken": [1]}}),
        ] {
            assert!(initialized_is_valid(Some(&message(params))));
        }
        assert!(!initialized_is_valid(Some(&message(json!({"_meta": 5})))));
    }
}
