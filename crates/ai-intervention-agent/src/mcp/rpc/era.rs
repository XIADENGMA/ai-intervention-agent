//! The request path of the 2026-07-28 era.
//!
//! A request of this era carries its own envelope, so the connection holds no handshake and no
//! gate. The order is the one of the SDK. `initialize` is refused and the envelope is checked
//! outside the middleware, so those failures cost no token of the rate limit and leave no trace
//! in the statistics. Everything after them runs inside the middleware: the rate limit first,
//! then the check of the params and the lookup of the method. Their failures are counted by the
//! name of the method.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio::task::JoinSet;

use super::{
    CODE_INVALID_PARAMS, Outbox, Reply, Request, RpcError, Server, error_response, log_frame,
    progress_frame,
};
use crate::config::pyrepr::repr_text;
use crate::mcp::feedback::{CallPeer, Cancel};
use crate::mcp::modern::envelope::{self, Rejection};
use crate::mcp::modern::params::{self, Checked, Filter, Parsed};
use crate::mcp::modern::shape;
use crate::mcp::requests::LogLevel;

const CODE_INTERNAL_ERROR: i64 = -32603;

/// The streams of `subscriptions/listen` that are open. The SDK lets 1024 be open at once.
#[derive(Debug, Default)]
pub(super) struct Streams(AtomicUsize);

impl Streams {
    const MAX: usize = 1024;

    /// Take a place for a stream. `false` when all places are taken.
    fn open(&self) -> bool {
        // `fetch_update` is renamed `try_update` in Rust 1.95, and the minimum version of this
        // workspace is older. The loop below is what both of them do.
        let mut open = self.0.load(Ordering::Acquire);
        loop {
            if open >= Self::MAX {
                return false;
            }
            match self
                .0
                .compare_exchange_weak(open, open + 1, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return true,
                Err(current) => open = current,
            }
        }
    }

    fn close(&self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl RpcError {
    /// The loop of the handshake era refuses the envelope of the new era. The error has no data.
    pub(super) fn enveloped_on_handshake() -> Self {
        Self {
            kind: "MCPError",
            code: envelope::CODE_INVALID_REQUEST,
            message: "this connection serves the handshake protocol era; requests carrying the \
                      2026-07-28 envelope are not accepted on it"
                .to_owned(),
            data: None,
        }
    }

    /// The loop of the new era refuses `initialize` and names the versions that it serves.
    fn initialize_on_modern(params: Option<&Map<String, Value>>) -> Self {
        Self {
            kind: "MCPError",
            code: envelope::CODE_UNSUPPORTED_VERSION,
            message: "connection is serving the 2026-07-28 protocol; the initialize handshake is \
                      not accepted"
                .to_owned(),
            data: Some(envelope::initialize_refusal_data(params)),
        }
    }

    fn rejected(rejection: &Rejection) -> Self {
        Self {
            kind: "MCPError",
            code: rejection.code(),
            message: rejection.message(),
            data: rejection.data(),
        }
    }

    /// This server never hands out a `requestState`, so no client holds a good one.
    fn stale_state() -> Self {
        Self {
            kind: "MCPError",
            code: CODE_INVALID_PARAMS,
            message: "Invalid or expired requestState".to_owned(),
            data: Some(json!({"reason": "invalid_request_state"})),
        }
    }

    fn subscription_limit() -> Self {
        Self {
            kind: "MCPError",
            code: CODE_INTERNAL_ERROR,
            message: "Subscription limit reached".to_owned(),
            data: None,
        }
    }
}

/// What a tool call of the new era can say to the client while it runs.
struct ModernPeer {
    out: Outbox,
    token: Option<Value>,
    level: Option<LogLevel>,
}

impl CallPeer for ModernPeer {
    fn log_info(&self, message: &str, extra: Map<String, Value>) {
        // The client opts in to logs on each request. A request without a level gets none, and a
        // level above `info` shuts the `info` frames out.
        if self.level.is_none_or(|level| level > LogLevel::Info) {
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

    /// The era forbids a request from the server, so nobody asks for the roots. The prompt is
    /// then read against the other allowed folders, as it is for a client without roots.
    fn client_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async { Vec::new() })
    }
}

impl Server {
    /// A request on a connection of the new era.
    pub(super) fn modern_request(
        self: &Arc<Self>,
        request: Request,
        out: &Outbox,
        tasks: &mut JoinSet<()>,
    ) {
        if request.method == "initialize" {
            let error = RpcError::initialize_on_modern(request.params.as_ref());
            let _ = out.send(error_response(&request.id, &error));
            return;
        }
        if let Err(rejection) = envelope::ladder(request.params.as_ref()) {
            let error = RpcError::rejected(&rejection);
            let _ = out.send(error_response(&request.id, &error));
            return;
        }
        if !self.admit() {
            self.fail(&request, &RpcError::rate_limited(), out);
            return;
        }
        let none = Map::new();
        let params = request.params.as_ref().unwrap_or(&none);
        match params::check(&request.method, params) {
            Checked::Ok(parsed) => match Self::modern_reply(&request, &parsed) {
                Some(reply) => self.finish(&request, reply, out),
                None => self.modern_wait(request, *parsed, out, tasks),
            },
            Checked::NotFound => {
                self.fail(&request, &RpcError::method_not_found(&request.method), out);
            }
            Checked::State => self.fail(&request, &RpcError::stale_state(), out),
            Checked::Invalid(text) => {
                self.fail(
                    &request,
                    &RpcError::invalid_params("ValidationError", &text),
                    out,
                );
            }
        }
    }

    /// The methods that answer at once.
    fn modern_reply(request: &Request, parsed: &Parsed) -> Option<Reply> {
        let result = match request.method.as_str() {
            "server/discover" => shape::discover(),
            "tools/list" => shape::tools_list(),
            "resources/list" => shape::resources_list(),
            "resources/templates/list" => shape::templates_list(),
            "prompts/list" => shape::prompts_list(),
            "prompts/get" => {
                return Some(Reply::Error(RpcError::not_found(
                    false,
                    &format!("Unknown prompt: {}", repr_text(&parsed.name)),
                )));
            }
            _ => return None,
        };
        Some(Reply::Result(result))
    }

    /// The methods that wait on something: the tool call, the read of the info resource, and the
    /// stream of `subscriptions/listen`.
    fn modern_wait(
        self: &Arc<Self>,
        request: Request,
        parsed: Parsed,
        out: &Outbox,
        tasks: &mut JoinSet<()>,
    ) {
        match request.method.as_str() {
            "tools/call" => {
                // The call is in the table before the next line is read, so that a cancel that
                // follows at once finds it.
                let (handle, cancel) = Cancel::new();
                self.track(&request.id, handle);
                let peer = Arc::new(ModernPeer {
                    out: out.clone(),
                    token: parsed.token.clone(),
                    level: parsed.level,
                });
                let server = Arc::clone(self);
                let out = out.clone();
                tasks.spawn(async move {
                    let arguments = parsed.arguments.unwrap_or_default();
                    let reply = server
                        .call_tool(
                            &request.id,
                            &parsed.name,
                            &arguments,
                            peer,
                            cancel,
                            shape::call,
                        )
                        .await;
                    server.finish(&request, reply, &out);
                });
            }
            "resources/read" => {
                let server = Arc::clone(self);
                let out = out.clone();
                tasks.spawn(async move {
                    let reply = server.read_resource(&parsed.uri, shape::read).await;
                    server.finish(&request, reply, &out);
                });
            }
            "subscriptions/listen" => self.listen(&request, &parsed.filter, out, tasks),
            _ => self.fail(&request, &RpcError::method_not_found(&request.method), out),
        }
    }

    /// Open a stream. The acknowledgement is its first frame. The request gets no answer until
    /// the client cancels it, or the input ends and the connection fails it as it fails a call.
    fn listen(
        self: &Arc<Self>,
        request: &Request,
        filter: &Filter,
        out: &Outbox,
        tasks: &mut JoinSet<()>,
    ) {
        if !self.streams.open() {
            self.fail(request, &RpcError::subscription_limit(), out);
            return;
        }
        let (handle, cancel) = Cancel::new();
        self.track(&request.id, handle);
        let _ = out.send(shape::acknowledgement(&request.id, filter));
        let server = Arc::clone(self);
        let id = request.id.clone();
        tasks.spawn(async move {
            cancel.cancelled().await;
            server.untrack(&id);
            server.streams.close();
        });
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::*;

    fn rig(
        level: Option<LogLevel>,
        token: Option<Value>,
    ) -> (ModernPeer, mpsc::UnboundedReceiver<Value>) {
        let (out, queue) = mpsc::unbounded_channel();
        (ModernPeer { out, token, level }, queue)
    }

    #[test]
    fn a_call_hears_info_logs_only_when_its_request_asked_for_them() {
        for (level, sent) in [
            (None, false),
            (Some(LogLevel::Debug), true),
            (Some(LogLevel::Info), true),
            (Some(LogLevel::Notice), false),
            (Some(LogLevel::Warning), false),
            (Some(LogLevel::Emergency), false),
        ] {
            let (peer, mut queue) = rig(level, None);
            peer.log_info("Created task", Map::new());
            assert_eq!(queue.try_recv().is_ok(), sent, "level {level:?}");
        }
    }

    #[test]
    fn progress_needs_the_token_of_the_request() {
        let (without, mut queue) = rig(None, None);
        without.progress(1.0, "waiting");
        assert!(queue.try_recv().is_err());

        let (with, mut queue) = rig(None, Some(json!("p1")));
        with.progress(1.0, "waiting");
        let frame = queue.try_recv().expect("a progress frame");
        assert_eq!(frame["method"], "notifications/progress");
        assert_eq!(frame["params"]["progressToken"], "p1");
    }

    #[tokio::test]
    async fn the_new_era_has_no_roots_to_ask_for() {
        let (peer, _queue) = rig(Some(LogLevel::Debug), None);
        assert!(peer.client_roots().await.is_empty());
    }

    #[test]
    fn a_stream_takes_one_of_1024_places_and_gives_it_back() {
        let streams = Streams::default();
        // The number is the limit of the SDK, so the test does not read it from the constant.
        for _ in 0..1024 {
            assert!(streams.open());
        }
        assert!(!streams.open());
        streams.close();
        assert!(streams.open());
        assert!(!streams.open());
    }

    #[test]
    fn the_refusals_of_the_eras_carry_the_text_and_the_data_of_the_sdk() {
        let request_params = json!({"protocolVersion": "2025-11-25"});
        let refused = RpcError::initialize_on_modern(request_params.as_object());
        assert_eq!(
            refused.to_value(),
            json!({
                "code": -32022,
                "message": "connection is serving the 2026-07-28 protocol; the initialize handshake is not accepted",
                "data": {"supported": ["2026-07-28"], "requested": "2025-11-25"},
            })
        );
        assert_eq!(
            RpcError::enveloped_on_handshake().to_value(),
            json!({
                "code": -32600,
                "message": "this connection serves the handshake protocol era; requests carrying the 2026-07-28 envelope are not accepted on it",
            })
        );
        assert_eq!(
            RpcError::stale_state().to_value(),
            json!({
                "code": -32602,
                "message": "Invalid or expired requestState",
                "data": {"reason": "invalid_request_state"},
            })
        );
        assert_eq!(
            RpcError::subscription_limit().to_value(),
            json!({"code": -32603, "message": "Subscription limit reached"})
        );
    }
}
