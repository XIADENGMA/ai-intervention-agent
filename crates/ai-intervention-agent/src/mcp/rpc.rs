//! The JSON-RPC layer of the stdio server.
//!
//! A line of input is one message and a request gets one line back. The layer follows the Python
//! SDK and the FastMCP middleware stack that sit in front of the tool: what a message must look
//! like to count, which requests the handshake lets through, how many requests per second pass,
//! and which error each kind of failure becomes. A client that sees these answers cannot tell
//! this server from the Python one.
//!
//! The first request of a connection decides which of two protocol eras it speaks. This file
//! serves the handshake era. The 2026-07-28 era has its own request path in `era.rs`, and the
//! two share the gate of the rate limit, the table of calls in flight, the statistics of errors
//! and the tool call.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use super::backchannel::{Answer, BackChannel};
use super::feedback::{CallContext, CallPeer, Cancel, CancelHandle, FeedbackService, ToolFailure};
use super::metrics::{self, Status};
use super::modern::envelope;
use super::modern::era::{Era, Opening};
use super::protocol::{self, INFO_RESOURCE_URI};
use super::pyerror::{check_lax_int, validation_error_text};
use super::requests::{self, CallTool, Invalid, LogLevel};
use super::roots;
use super::server_info::{ErrorStats, InfoSource};
use super::tool::{self, CALL_TITLE, TOOL_NAME};
use crate::config::pyrepr::repr_text;

mod era;

/// Requests that pass per second, and the burst that a quiet client may send at once.
const RATE_PER_SECOND: f64 = 10.0;
const RATE_BURST: f64 = 20.0;
/// How long the close of the connection waits for the calls that it cancelled.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

const CODE_RATE_LIMIT: i64 = -32000;
const CODE_METHOD_NOT_FOUND: i64 = -32601;
const CODE_INVALID_PARAMS: i64 = -32602;
const CODE_NOT_FOUND: i64 = -32001;
const CODE_RESOURCE_NOT_FOUND: i64 = -32002;

/// A token bucket: `RATE_BURST` tokens, refilled at `RATE_PER_SECOND`, one per request.
#[derive(Debug)]
pub struct RateLimiter {
    capacity: f64,
    per_second: f64,
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(capacity: f64, per_second: f64, now: Instant) -> Self {
        Self {
            capacity,
            per_second,
            tokens: capacity,
            last: now,
        }
    }

    /// Take one token. `false` when the bucket is empty.
    pub fn consume(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.per_second).min(self.capacity);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// A request that counts: it has a method and an identifier.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: Value,
    pub method: String,
    pub params: Option<Map<String, Value>>,
}

impl Request {
    /// The request as pydantic shows it in an error text: the fields in their order, without
    /// the keys that the client sent in addition and without null parameters.
    pub fn message(&self) -> Map<String, Value> {
        let mut message = Map::new();
        message.insert("jsonrpc".to_owned(), json!("2.0"));
        message.insert("id".to_owned(), self.id.clone());
        message.insert("method".to_owned(), json!(self.method));
        if let Some(params) = &self.params {
            message.insert("params".to_owned(), Value::Object(params.clone()));
        }
        message
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub method: String,
    pub params: Option<Map<String, Value>>,
}

/// The answer of the client to a request of the server.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub id: Value,
    /// The `result` of a success response, or `None` for an error response.
    pub result: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Request(Request),
    Notification(Notification),
    /// An answer to a request that the server sent. The request may be gone by now.
    Response(Response),
    /// Not JSON, not an object, not version 2.0, neither a method nor an answer, or parameters
    /// that are no object. The SDK drops such a line without a word.
    Ignored,
}

/// An identifier is a string or an integer. Pydantic reads `RequestId` as a strict integer or a
/// string, so `1.0` and `true` are none.
fn identifier(map: &Map<String, Value>) -> Option<Value> {
    match map.get("id") {
        Some(id @ Value::String(_)) => Some(id.clone()),
        Some(id @ Value::Number(number)) if !number.is_f64() => Some(id.clone()),
        _ => None,
    }
}

/// The number of fields that `ErrorData` reads from `error`, or `None` when it does not fit: the
/// code must pass the lax integer check of pydantic and the message must be a string. `data` may
/// be anything and counts when it is there.
fn error_fields(error: &Value) -> Option<u8> {
    let error = error.as_object()?;
    check_lax_int(error.get("code")?).ok()?;
    error.get("message")?.as_str()?;
    Some(2 + u8::from(error.contains_key("data")))
}

/// Read one line of input.
///
/// The SDK validates the line against four models in this order: request, notification,
/// response, error. Pydantic keeps the model that sets the most fields, and the first of them if
/// there is a tie. A model that holds another model counts the fields of that one too, so an
/// error response with a valid `error` beats a request that has a stray `error` next to its
/// `method`. A line that fits none is dropped.
///
/// A message with a method but no usable identifier is a notification. Only a string or an
/// integer is an identifier. An error response with `"id": null` fits its model and does
/// nothing, so it is dropped as well, after it beat the models that it was measured against.
pub fn parse_line(line: &str) -> Incoming {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(line) else {
        return Incoming::Ignored;
    };
    if map.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Incoming::Ignored;
    }
    let id = identifier(&map);
    let method = map.get("method").and_then(Value::as_str);
    let params = match map.get("params") {
        None | Some(Value::Null) => Some(None),
        Some(Value::Object(params)) => Some(Some(params.clone())),
        Some(_) => None,
    };
    let params_field = u8::from(map.contains_key("params"));

    let mut best: Option<(u8, Incoming)> = None;
    let mut offer = |fields: u8, incoming: Incoming| {
        if best.as_ref().is_none_or(|(most, _)| fields > *most) {
            best = Some((fields, incoming));
        }
    };
    if let (Some(method), Some(params)) = (method, params) {
        if let Some(id) = id.clone() {
            offer(
                3 + params_field,
                Incoming::Request(Request {
                    id,
                    method: method.to_owned(),
                    params: params.clone(),
                }),
            );
        }
        offer(
            2 + params_field,
            Incoming::Notification(Notification {
                method: method.to_owned(),
                params,
            }),
        );
    }
    if let (Some(id), Some(result @ Value::Object(_))) = (id.clone(), map.get("result")) {
        offer(
            3,
            Incoming::Response(Response {
                id,
                result: Some(result.clone()),
            }),
        );
    }
    // The identifier of an error response is required, and it may be null.
    let error_id = match map.get("id") {
        Some(Value::Null) => Some(None),
        _ => id.map(Some),
    };
    if let (Some(id), Some(fields)) = (error_id, map.get("error").and_then(error_fields)) {
        offer(
            3 + fields,
            match id {
                Some(id) => Incoming::Response(Response { id, result: None }),
                None => Incoming::Ignored,
            },
        );
    }
    best.map_or(Incoming::Ignored, |(_, incoming)| incoming)
}

/// A failure of one request, with the name that the statistics count it under.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    /// The Python class name: `ValidationError`, `ToolError`, `NotFoundError`, `MCPError` or
    /// `RateLimitError`.
    pub kind: &'static str,
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl RpcError {
    fn invalid_params(kind: &'static str, text: &str) -> Self {
        Self {
            kind,
            code: CODE_INVALID_PARAMS,
            message: format!("Invalid params: {text}"),
            data: None,
        }
    }

    fn not_found(resource: bool, text: &str) -> Self {
        if resource {
            Self {
                kind: "NotFoundError",
                code: CODE_RESOURCE_NOT_FOUND,
                message: format!("Resource not found: {text}"),
                data: None,
            }
        } else {
            Self {
                kind: "NotFoundError",
                code: CODE_NOT_FOUND,
                message: format!("Not found: {text}"),
                data: None,
            }
        }
    }

    fn method_not_found(method: &str) -> Self {
        Self {
            kind: "MCPError",
            code: CODE_METHOD_NOT_FOUND,
            message: "Method not found".to_owned(),
            data: Some(json!(method)),
        }
    }

    fn rate_limited() -> Self {
        Self {
            kind: "RateLimitError",
            code: CODE_RATE_LIMIT,
            message: "Rate limit exceeded for client: global".to_owned(),
            data: None,
        }
    }

    /// The SDK refuses a request that arrives before `initialize`. The statistics count it like
    /// any other failure.
    fn uninitialized() -> Self {
        Self {
            kind: "MCPError",
            code: CODE_INVALID_PARAMS,
            message: "Invalid request parameters".to_owned(),
            data: Some(json!("")),
        }
    }

    /// The input ended while the call was still running.
    fn connection_closed() -> Self {
        Self {
            kind: "MCPError",
            code: CODE_RATE_LIMIT,
            message: "Connection closed".to_owned(),
            data: None,
        }
    }

    fn from_invalid(invalid: &Invalid) -> Self {
        Self::invalid_params("ValidationError", &invalid.text)
    }

    pub fn to_value(&self) -> Value {
        let mut error = Map::new();
        error.insert("code".to_owned(), json!(self.code));
        error.insert("message".to_owned(), json!(self.message));
        if let Some(data) = &self.data {
            error.insert("data".to_owned(), data.clone());
        }
        Value::Object(error)
    }
}

enum Reply {
    Result(Value),
    Error(RpcError),
    /// The client cancelled the request, and a cancelled request gets no answer.
    Silent,
}

/// A request whose parameters passed the check of their model.
#[derive(Debug, PartialEq)]
enum Action {
    Ping,
    ListTools,
    ListResources,
    ListTemplates,
    ListPrompts,
    Call(CallTool),
    Read(String),
    Prompt(String),
    SetLevel(LogLevel),
    /// A method that the protocol defines or that nobody defines, and that this server does not
    /// serve.
    Unserved,
}

impl Action {
    /// The SDK checks the parameters of a method that the protocol defines before it looks for a
    /// handler, so a bad request gets the error of its model whether or not it has a handler.
    fn parse(method: &str, message: &Map<String, Value>) -> Result<Self, Invalid> {
        Ok(match method {
            "ping" => {
                requests::ping(message)?;
                Self::Ping
            }
            "tools/list" => {
                requests::list("ListToolsRequest", message)?;
                Self::ListTools
            }
            "resources/list" => {
                requests::list("ListResourcesRequest", message)?;
                Self::ListResources
            }
            "resources/templates/list" => {
                requests::list("ListResourceTemplatesRequest", message)?;
                Self::ListTemplates
            }
            "prompts/list" => {
                requests::list("ListPromptsRequest", message)?;
                Self::ListPrompts
            }
            "tools/call" => Self::Call(requests::call_tool(message)?),
            "resources/read" => Self::Read(requests::read_resource(message)?),
            "prompts/get" => Self::Prompt(requests::get_prompt(message)?),
            "logging/setLevel" => Self::SetLevel(requests::set_level(message)?),
            "resources/subscribe" | "resources/unsubscribe" | "completion/complete" => {
                requests::unhandled(method, message)?;
                Self::Unserved
            }
            _ => Self::Unserved,
        })
    }
}

/// What is left to do for a request that passed every check.
enum Work {
    Reply(Reply),
    Call(CallTool),
    Read(String),
}

type Outbox = mpsc::UnboundedSender<Value>;

fn response(id: &Value, reply: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": reply})
}

fn error_response(id: &Value, error: &RpcError) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": error.to_value()})
}

/// The log frame of a call: an `info` message with its text and the facts that go with it.
fn log_frame(message: &str, extra: Map<String, Value>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/message",
        "params": {"level": "info", "data": {"msg": message, "extra": extra}},
    })
}

/// The frame that tells the client that a call is alive.
fn progress_frame(token: &Value, progress: f64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/progress",
        "params": {"progressToken": token, "progress": progress, "message": message},
    })
}

/// What a tool call can say to the client while it runs.
struct RpcPeer {
    out: Outbox,
    token: Option<Value>,
    level: Arc<AtomicU8>,
    back: Arc<BackChannel>,
}

impl CallPeer for RpcPeer {
    fn log_info(&self, message: &str, extra: Map<String, Value>) {
        if self.level.load(Ordering::Relaxed) > LogLevel::Info as u8 {
            return;
        }
        let _ = self.out.send(log_frame(message, extra));
    }

    fn progress(&self, progress: f64, message: &str) {
        let Some(token) = &self.token else {
            return;
        };
        let _ = self.out.send(progress_frame(token, progress, message));
    }

    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(roots::list(&self.back, &self.out))
    }
}

/// How a result of the handshake era is built from the content of a call or a read.
fn call_result(content: Value) -> Value {
    json!({"content": content, "isError": false})
}

fn read_result(contents: Value) -> Value {
    json!({"contents": contents})
}

/// `int(text)` of Python for the plain spellings: digits with a sign, white space around them
/// and single underscores between them. Digits of other scripts are not read.
fn python_int(text: &str) -> Option<Value> {
    let text = text.trim();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.strip_prefix('+').unwrap_or(text)),
    };
    let parts: Vec<&str> = digits.split('_').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let number = format!("{sign}{}", parts.concat());
    number
        .parse::<i64>()
        .map(Value::from)
        .or_else(|_| number.parse::<u64>().map(Value::from))
        .ok()
}

/// Whether two ids name the same request. The SDK correlates a string that spells an integer
/// with that integer, so a client may cancel the request `7` as `"7"`.
fn same_request(left: &Value, right: &Value) -> bool {
    let key = |id: &Value| match id {
        Value::String(text) => python_int(text).unwrap_or_else(|| id.clone()),
        other => other.clone(),
    };
    key(left) == key(right)
}

/// What the server is made of.
pub struct ServerParts {
    pub feedback: Arc<FeedbackService>,
    pub info: InfoSource,
    pub errors: Arc<ErrorStats>,
}

/// The state of one stdio connection.
pub struct Server {
    feedback: Arc<FeedbackService>,
    info: InfoSource,
    errors: Arc<ErrorStats>,
    limiter: Mutex<RateLimiter>,
    /// The gate of the SDK: it opens when an `initialize` succeeds or when the client sends
    /// `notifications/initialized`, and it never waits for the notification.
    accepted: AtomicBool,
    level: Arc<AtomicU8>,
    /// The requests that wait for something: calls, and the streams of `subscriptions/listen`.
    /// A cancel finds them here, and so does the end of the input.
    inflight: Mutex<Vec<(Value, CancelHandle)>>,
    /// The streams of `subscriptions/listen` that are open.
    streams: era::Streams,
    /// The requests that the server sent to the client, and whether the client has roots.
    back: Arc<BackChannel>,
}

impl Server {
    pub fn new(parts: ServerParts) -> Arc<Self> {
        Arc::new(Self {
            feedback: parts.feedback,
            info: parts.info,
            errors: parts.errors,
            limiter: Mutex::new(RateLimiter::new(
                RATE_BURST,
                RATE_PER_SECOND,
                Instant::now(),
            )),
            accepted: AtomicBool::new(false),
            level: Arc::new(AtomicU8::new(LogLevel::Debug as u8)),
            inflight: Mutex::new(Vec::new()),
            streams: era::Streams::default(),
            back: Arc::new(BackChannel::default()),
        })
    }

    /// Close what the process still holds: the tasks that wait and the lease on the Web UI.
    pub async fn shutdown(&self) {
        self.feedback.shutdown().await;
    }

    /// Serve one connection until the input ends, then shut the feedback service down.
    pub async fn serve<R, W>(self: &Arc<Self>, input: R, output: W)
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (out, mut queue) = mpsc::unbounded_channel::<Value>();
        let writer = tokio::spawn(async move {
            let mut output = output;
            while let Some(message) = queue.recv().await {
                let mut line = serde_json::to_vec(&message).unwrap_or_default();
                line.push(b'\n');
                if output.write_all(&line).await.is_err() || output.flush().await.is_err() {
                    break;
                }
            }
        });

        let mut input = BufReader::new(input);
        let mut tasks: JoinSet<()> = JoinSet::new();
        let mut buffer = Vec::new();
        let mut opening = Opening::default();
        loop {
            buffer.clear();
            match input.read_until(b'\n', &mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let frame = parse_line(&String::from_utf8_lossy(&buffer));
            if let Some((era, frames)) = opening.take(frame) {
                for frame in frames {
                    self.dispatch(era, frame, &out, &mut tasks);
                }
            }
            while tasks.try_join_next().is_some() {}
        }

        for frame in opening.end() {
            self.dispatch(Era::Handshake, frame, &out, &mut tasks);
        }
        self.close(&out, tasks).await;
        drop(out);
        let _ = writer.await;
    }

    fn dispatch(
        self: &Arc<Self>,
        era: Era,
        frame: Incoming,
        out: &Outbox,
        tasks: &mut JoinSet<()>,
    ) {
        match frame {
            Incoming::Ignored => {}
            Incoming::Notification(notification) => self.notification(era, &notification),
            Incoming::Request(request) => match era {
                Era::Handshake => self.request(request, out, tasks),
                Era::Modern => self.modern_request(request, out, tasks),
            },
            Incoming::Response(response) => {
                let answer = response.result.map_or(Answer::Error, Answer::Result);
                self.back.resolve(&response.id, answer);
            }
        }
    }

    /// Everything that can fail before the handler runs happens here, in the order of arrival, so
    /// that a request sees the gate and the rate limit as the lines before it left them. Only the
    /// handlers that wait on something else run as tasks.
    fn request(self: &Arc<Self>, request: Request, out: &Outbox, tasks: &mut JoinSet<()>) {
        // The loop of this era refuses the new envelope before the middleware. The request costs
        // no token of the rate limit and leaves no trace in the statistics.
        if request.method != "initialize" && envelope::has_envelope(request.params.as_ref()) {
            let _ = out.send(error_response(
                &request.id,
                &RpcError::enveloped_on_handshake(),
            ));
            return;
        }
        if !self.admit() {
            self.fail(&request, &RpcError::rate_limited(), out);
            return;
        }
        if request.method == "initialize" {
            self.initialize(&request, out);
            return;
        }
        match self.plan(&request) {
            Ok(Work::Reply(reply)) => self.finish(&request, reply, out),
            Ok(Work::Call(call)) => {
                // The call is in the table before the next line is read, so that a cancel that
                // follows at once finds it.
                let (handle, cancel) = Cancel::new();
                self.track(&request.id, handle);
                let peer = Arc::new(RpcPeer {
                    out: out.clone(),
                    token: call.progress_token.clone(),
                    level: Arc::clone(&self.level),
                    back: Arc::clone(&self.back),
                });
                let server = Arc::clone(self);
                let out = out.clone();
                tasks.spawn(async move {
                    let reply = server
                        .call_tool(
                            &request.id,
                            &call.name,
                            &call.arguments,
                            peer,
                            cancel,
                            call_result,
                        )
                        .await;
                    server.finish(&request, reply, &out);
                });
            }
            Ok(Work::Read(uri)) => {
                let server = Arc::clone(self);
                let out = out.clone();
                tasks.spawn(async move {
                    let reply = server.read_resource(&uri, read_result).await;
                    server.finish(&request, reply, &out);
                });
            }
            Err(error) => self.fail(&request, &error, out),
        }
    }

    /// The order of the SDK: the check of the parameters, then the lookup of a handler, then the
    /// gate of the handshake. A method without a handler is "not found" even before `initialize`.
    fn plan(&self, request: &Request) -> Result<Work, RpcError> {
        let action = Action::parse(&request.method, &request.message())
            .map_err(|invalid| RpcError::from_invalid(&invalid))?;
        let served = !matches!(action, Action::Unserved);
        if served && !matches!(action, Action::Ping) && !self.accepted.load(Ordering::Acquire) {
            return Err(RpcError::uninitialized());
        }
        let reply = |result: Value| Ok(Work::Reply(Reply::Result(result)));
        match action {
            Action::Ping => reply(json!({})),
            Action::ListTools => reply(json!({"tools": [protocol::tool_entry()]})),
            Action::ListResources => reply(json!({"resources": [protocol::resource_entry()]})),
            Action::ListTemplates => reply(json!({"resourceTemplates": []})),
            Action::ListPrompts => reply(json!({"prompts": []})),
            Action::Call(call) => Ok(Work::Call(call)),
            Action::Read(uri) => Ok(Work::Read(uri)),
            Action::Prompt(name) => Err(RpcError::not_found(
                false,
                &format!("Unknown prompt: {}", repr_text(&name)),
            )),
            Action::SetLevel(level) => {
                self.level.store(level as u8, Ordering::Relaxed);
                reply(json!({}))
            }
            Action::Unserved => Err(RpcError::method_not_found(&request.method)),
        }
    }

    /// Notifications get no answer. The SDK takes a cancel in both eras and drops the rest of
    /// what the new era does not define, such as the notification that ends the handshake.
    fn notification(&self, era: Era, notification: &Notification) {
        match notification.method.as_str() {
            "notifications/initialized" if era == Era::Handshake => {
                if requests::initialized_is_valid(notification.params.as_ref()) {
                    self.accepted.store(true, Ordering::Release);
                }
            }
            "notifications/cancelled" => {
                let id = notification
                    .params
                    .as_ref()
                    .and_then(|params| params.get("requestId"));
                if let Some(id) = id {
                    self.cancel(id);
                }
            }
            _ => {}
        }
    }

    /// Cancel the requests that the id names, and take them out of the table at once: a request
    /// that the client cancelled is never answered, not even by the failure that the end of the
    /// input brings for the others.
    fn cancel(&self, id: &Value) {
        let mut inflight = self.inflight.lock().unwrap_or_else(PoisonError::into_inner);
        inflight.retain(|(call_id, handle)| {
            let named = same_request(call_id, id);
            if named {
                handle.cancel();
            }
            !named
        });
    }

    /// Put a request that waits into the table of those in flight.
    fn track(&self, id: &Value, handle: CancelHandle) {
        self.inflight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((id.clone(), handle));
    }

    fn untrack(&self, id: &Value) {
        self.inflight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(entry, _)| entry != id);
    }

    fn admit(&self) -> bool {
        self.limiter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .consume(Instant::now())
    }

    fn fail(&self, request: &Request, error: &RpcError, out: &Outbox) {
        self.errors.record(error.kind, &request.method);
        let _ = out.send(error_response(&request.id, error));
    }

    fn initialize(&self, request: &Request, out: &Outbox) {
        match requests::initialize(&request.message()) {
            Ok(requested) => {
                let version = protocol::negotiate(&requested);
                self.accepted.store(true, Ordering::Release);
                self.back
                    .declare_roots(requests::declares_roots(&request.message()));
                let _ = out.send(response(&request.id, protocol::initialize_result(version)));
            }
            Err(invalid) => self.fail(request, &RpcError::from_invalid(&invalid), out),
        }
    }

    fn finish(&self, request: &Request, reply: Reply, out: &Outbox) {
        match reply {
            Reply::Result(result) => {
                let _ = out.send(response(&request.id, result));
            }
            Reply::Error(error) => self.fail(request, &error, out),
            Reply::Silent => {}
        }
    }

    /// Read a resource. `shape` builds the result from the contents, as the era of the
    /// connection writes it.
    async fn read_resource(&self, uri: &str, shape: fn(Value) -> Value) -> Reply {
        if uri != INFO_RESOURCE_URI {
            return Reply::Error(RpcError::not_found(
                true,
                &format!("Unknown resource: {}", repr_text(uri)),
            ));
        }
        let text = self.info.read_text().await;
        Reply::Result(shape(json!([
            {"mimeType": "application/json", "text": text, "uri": INFO_RESOURCE_URI}
        ])))
    }

    /// Run a tool call that is in the table of those in flight, and take it out when it is over.
    /// `shape` builds the result from the content blocks, as the era of the connection writes it.
    async fn call_tool(
        &self,
        id: &Value,
        name: &str,
        arguments: &Map<String, Value>,
        peer: Arc<dyn CallPeer>,
        cancel: Cancel,
        shape: fn(Value) -> Value,
    ) -> Reply {
        let reply = self.run_call(name, arguments, peer, cancel, shape).await;
        self.untrack(id);
        reply
    }

    async fn run_call(
        &self,
        name: &str,
        arguments: &Map<String, Value>,
        peer: Arc<dyn CallPeer>,
        cancel: Cancel,
        shape: fn(Value) -> Value,
    ) -> Reply {
        let started = Instant::now();
        if name != TOOL_NAME {
            metrics::record_call(name, Status::Failure, started.elapsed());
            return Reply::Error(RpcError::not_found(
                false,
                &format!("Unknown tool: {}", repr_text(name)),
            ));
        }
        if let Err(errors) = tool::check_arguments(arguments) {
            metrics::record_call(TOOL_NAME, Status::Failure, started.elapsed());
            return Reply::Error(RpcError::invalid_params(
                "ValidationError",
                &validation_error_text(CALL_TITLE, &errors),
            ));
        }

        let outcome = self
            .feedback
            .interactive_feedback(arguments, &CallContext { peer, cancel })
            .await;
        match outcome {
            Ok(blocks) => {
                metrics::record_call(TOOL_NAME, Status::Success, started.elapsed());
                let content = blocks
                    .iter()
                    .map(super::response::ContentBlock::to_wire_value)
                    .collect::<Vec<_>>();
                Reply::Result(shape(Value::Array(content)))
            }
            Err(ToolFailure::Invalid(text)) => {
                metrics::record_call(TOOL_NAME, Status::Failure, started.elapsed());
                Reply::Error(RpcError::invalid_params("ToolError", &text))
            }
            Err(ToolFailure::Cancelled) => Reply::Silent,
        }
    }

    /// The input ended. Each call still running gets the error that the SDK sends, the calls are
    /// cancelled so that their tasks close, and the feedback service shuts down.
    async fn close(self: &Arc<Self>, out: &Outbox, mut tasks: JoinSet<()>) {
        // A call that waits for the roots of the client stops waiting at once.
        self.back.close();
        let pending: Vec<(Value, CancelHandle)> =
            std::mem::take(&mut *self.inflight.lock().unwrap_or_else(PoisonError::into_inner));
        for (id, handle) in &pending {
            let _ = out.send(error_response(id, &RpcError::connection_closed()));
            handle.cancel();
        }
        let joined = tokio::time::timeout(CLOSE_GRACE, async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
        if joined.is_err() {
            tasks.abort_all();
        }
        self.feedback.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn the_bucket_lets_twenty_requests_pass_at_once_and_refills_ten_per_second() {
        let start = Instant::now();
        let mut bucket = RateLimiter::new(RATE_BURST, RATE_PER_SECOND, start);
        for _ in 0..20 {
            assert!(bucket.consume(start));
        }
        assert!(!bucket.consume(start));
        assert!(!bucket.consume(at(start, 50)));
        assert!(bucket.consume(at(start, 200)));
        assert!(bucket.consume(at(start, 300)));
        assert!(bucket.consume(at(start, 310)));
        assert!(!bucket.consume(at(start, 320)));
    }

    #[test]
    fn a_long_pause_refills_only_up_to_the_burst() {
        let start = Instant::now();
        let mut bucket = RateLimiter::new(RATE_BURST, RATE_PER_SECOND, start);
        for _ in 0..20 {
            assert!(bucket.consume(start));
        }
        let later = start + Duration::from_secs(600);
        for _ in 0..20 {
            assert!(bucket.consume(later));
        }
        assert!(!bucket.consume(later));
    }

    #[test]
    fn a_line_is_a_request_a_notification_or_nothing() {
        let request = r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#;
        assert_eq!(
            parse_line(request),
            Incoming::Request(Request {
                id: json!(7),
                method: "ping".to_owned(),
                params: None
            })
        );
        let string_id = r#"{"jsonrpc":"2.0","id":"a","method":"ping","params":null}"#;
        assert!(matches!(parse_line(string_id), Incoming::Request(r) if r.id == json!("a")));
        for odd_id in ["1.5", "1.0", "true", "null", "[]", "{}"] {
            let line = format!(r#"{{"jsonrpc":"2.0","id":{odd_id},"method":"ping"}}"#);
            assert!(
                matches!(parse_line(&line), Incoming::Notification(_)),
                "id {odd_id}"
            );
        }
        for ignored in [
            "",
            "not json",
            "[]",
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            r#"{"id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":5}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[]}"#,
            r#"{"jsonrpc":"2.0","result":{}}"#,
            r#"{"jsonrpc":"2.0","id":1.5,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":true,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":null,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":[]}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":"x"}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":"x","message":"m"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":1}}"#,
        ] {
            assert_eq!(parse_line(ignored), Incoming::Ignored, "line {ignored:?}");
        }
    }

    /// An accepted difference (decision D1, row `review: accepted differences`). The oracle reads
    /// an integer of any size and answers with it. `serde_json` reads one beyond 64 bits as a
    /// float, which is no identifier, so the line is a notification and no answer follows. The
    /// integers at the edges of 64 bits still name a request.
    #[test]
    fn an_integer_id_beyond_64_bits_is_no_identifier() {
        for id in ["18446744073709551616", "-9223372036854775809"] {
            let line = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#);
            assert!(
                matches!(parse_line(&line), Incoming::Notification(_)),
                "id {id}"
            );
        }
        for id in ["18446744073709551615", "-9223372036854775808"] {
            let line = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#);
            let expected: Value = serde_json::from_str(id).expect("the id is an integer");
            assert!(
                matches!(parse_line(&line), Incoming::Request(request) if request.id == expected),
                "id {id}"
            );
        }
    }

    #[test]
    fn a_line_with_a_result_or_an_error_and_an_identifier_is_an_answer() {
        let success = r#"{"jsonrpc":"2.0","id":1,"result":{"roots":[]}}"#;
        assert_eq!(
            parse_line(success),
            Incoming::Response(Response {
                id: json!(1),
                result: Some(json!({"roots": []}))
            })
        );
        let text_id = r#"{"jsonrpc":"2.0","id":"7","result":{}}"#;
        assert!(matches!(parse_line(text_id), Incoming::Response(r) if r.id == json!("7")));
        let failure = r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"no"}}"#;
        assert_eq!(
            parse_line(failure),
            Incoming::Response(Response {
                id: json!(2),
                result: None
            })
        );
    }

    #[test]
    fn the_model_with_the_most_fields_wins_and_the_first_wins_a_tie() {
        let answer = |result| {
            Incoming::Response(Response {
                id: json!(3),
                result,
            })
        };
        // An error that fits beats a result, because the model of the error holds a model.
        let both = r#"{"jsonrpc":"2.0","id":3,"result":{},"error":{"code":1,"message":"m"}}"#;
        assert_eq!(parse_line(both), answer(None));
        let stray_error =
            r#"{"jsonrpc":"2.0","id":3,"method":"x","error":{"code":1,"message":"m"}}"#;
        assert_eq!(parse_line(stray_error), answer(None));
        // An error that does not fit loses.
        let bad_error =
            r#"{"jsonrpc":"2.0","id":3,"result":{},"error":{"code":"x","message":"m"}}"#;
        assert_eq!(parse_line(bad_error), answer(Some(json!({}))));
        // A tie goes to the request, which comes first, and `params` makes it the larger.
        let tie = r#"{"jsonrpc":"2.0","id":3,"method":"x","result":{}}"#;
        assert!(matches!(parse_line(tie), Incoming::Request(_)));
        let params = r#"{"jsonrpc":"2.0","id":3,"method":"x","params":null,"result":{}}"#;
        assert!(matches!(parse_line(params), Incoming::Request(_)));
        // A request whose `params` are no object does not fit, and the answer behind it does.
        let flawed = r#"{"jsonrpc":"2.0","id":3,"method":"x","params":[],"result":{}}"#;
        assert_eq!(parse_line(flawed), answer(Some(json!({}))));
        // The error that has a null identifier beats the notification and then does nothing.
        let null_id =
            r#"{"jsonrpc":"2.0","id":null,"method":"x","error":{"code":1,"message":"m"}}"#;
        assert_eq!(parse_line(null_id), Incoming::Ignored);
    }

    #[test]
    fn a_code_that_pydantic_reads_as_an_integer_is_a_code() {
        for code in ["5", "5.0", "true", r#"" 5 ""#, r#""5_0""#, r#""+5""#, "1e2"] {
            let line =
                format!(r#"{{"jsonrpc":"2.0","id":3,"error":{{"code":{code},"message":"m"}}}}"#);
            assert!(matches!(parse_line(&line), Incoming::Response(_)), "{code}");
        }
        for code in ["5.5", r#""x""#, r#""1e2""#, "null", "[]"] {
            let line =
                format!(r#"{{"jsonrpc":"2.0","id":3,"error":{{"code":{code},"message":"m"}}}}"#);
            assert_eq!(parse_line(&line), Incoming::Ignored, "{code}");
        }
    }

    #[test]
    fn the_message_of_a_request_has_its_fields_in_order_and_no_null_params() {
        let line = r#"{"extra":1,"params":{"a":1},"method":"x","id":"s","jsonrpc":"2.0"}"#;
        let Incoming::Request(request) = parse_line(line) else {
            panic!("a request");
        };
        let text = serde_json::to_string(&Value::Object(request.message())).expect("json");
        assert_eq!(
            text,
            r#"{"jsonrpc":"2.0","id":"s","method":"x","params":{"a":1}}"#
        );
    }

    #[test]
    fn errors_print_code_message_and_data_in_that_order() {
        let text =
            serde_json::to_string(&RpcError::method_not_found("x/y").to_value()).expect("json");
        assert_eq!(
            text,
            r#"{"code":-32601,"message":"Method not found","data":"x/y"}"#
        );
        let text = serde_json::to_string(&RpcError::rate_limited().to_value()).expect("json");
        assert_eq!(
            text,
            r#"{"code":-32000,"message":"Rate limit exceeded for client: global"}"#
        );
    }

    #[test]
    fn an_id_names_the_request_as_the_sdk_correlates_it() {
        for (left, right, same) in [
            (json!(7), json!(7), true),
            (json!(7), json!("7"), true),
            (json!("7"), json!(7), true),
            (json!("007"), json!("7"), true),
            (json!(" 7 "), json!(7), true),
            (json!("+7"), json!(7), true),
            (json!("-3"), json!(-3), true),
            (json!("1_0"), json!(10), true),
            (json!("a"), json!("a"), true),
            (json!(7), json!(8), false),
            (json!("7"), json!(8), false),
            (json!("7x"), json!(7), false),
            (json!("1__0"), json!(10), false),
            (json!("_10"), json!(10), false),
            (json!("10_"), json!(10), false),
            (json!(""), json!(0), false),
            (json!("a"), json!("b"), false),
            // The SDK reads a boolean as no id and a float is no id either.
            (json!(1), json!(true), false),
            (json!(1), json!(1.0), false),
            (json!("1"), json!(1.0), false),
            (json!(1), json!(null), false),
        ] {
            assert_eq!(same_request(&left, &right), same, "{left} and {right}");
        }
    }
}
