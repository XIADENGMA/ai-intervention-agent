//! The request pipeline: what Flask does around a view, in the same order.
//!
//! Flask registers its hooks in this order: CORS, Compress, the rate limiter, the security hooks,
//! the token wall. Before a view runs, the `before_request` hooks run in that order and the first
//! one that answers ends the request. After the answer is known, the `after_request` hooks run in
//! the reverse order: security headers, rate-limit headers, `Vary`, CORS. A request for a path
//! that has no route, or for a method that the route does not take, goes through the same hooks
//! and ends in an error answer at the place where Flask raises the routing error.
//!
//! The order above needs to know the route before any hook runs, and axum cannot list its routes.
//! So the pipeline asks the router first, with a probe (see [`probe`]).

use std::net::{IpAddr, SocketAddr};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::Response;
use futures_util::FutureExt;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use tower::ServiceExt;

use crate::assets::routing::{merge_slashes, redirect_location};
use crate::assets::serve::WasmPage;
use crate::pycompat;

use super::access::{carries_forwarding_headers, proxy_hides_the_visitor, request_client_ip};
use super::cors::CorsRequest;
use super::environ::{RequestFacts, RequestView};
use super::errors;
use super::guard;
use super::headers::{
    ClientIp, Nonce, add_cors_headers, add_rate_limit_headers, add_security_headers_for,
    add_vary_accept_encoding, new_nonce,
};
use super::hosts::{UntrustedHost, get_host};
use super::limiter::{Decision, Policy};
use super::linger::answer_and_mark_unread;
use super::pages::ErrorPage;
use super::probe::{self, Matched, NotMatched, Probe};
use super::routes;
use super::state::AppState;

/// Python's `warning_once("proxy-hides-the-visitor", ...)`: one line per process.
static HIDDEN_VISITOR_LOGGED: AtomicBool = AtomicBool::new(false);

/// The bytes of a path that cannot stand in a URI as they are. The path of a request is decoded
/// before routing, and the decoded text goes back to the router as a URI.
const PATH_ESCAPES: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// The router with the pipeline around it.
pub fn app(state: AppState) -> Router {
    around(state, routes::router())
}

/// The pipeline around any set of routes. The tests use it for routes that the Web UI does not
/// have yet.
fn around(state: AppState, routes: Router<AppState>) -> Router {
    let inner = routes
        .fallback(|| async { probe::not_matched() })
        .with_state(state.clone());
    Router::new().fallback(move |req: Request| {
        let pipeline = Pipeline {
            state: state.clone(),
            inner: inner.clone(),
        };
        async move { answer_and_mark_unread(req, |req| pipeline.handle(req)).await }
    })
}

struct Pipeline {
    state: AppState,
    inner: Router,
}

/// What the router says about the path and the method of a request.
enum Routing {
    /// The `Host` is not trusted. Flask stores the error and raises it where it dispatches.
    Untrusted(UntrustedHost),
    NotFound,
    /// The path has slashes in a row and no route, but its merged form has one. Werkzeug answers
    /// with a redirect. The page names `url` and the `Location` header carries `location`.
    Merged {
        url: String,
        location: String,
    },
    Found(Route),
}

struct Route {
    policy: Policy,
    scope: u32,
    /// `rule.methods`: the methods of the handlers, `HEAD` for a `GET`, and `OPTIONS`. Sorted.
    methods: Vec<String>,
}

impl Route {
    fn takes(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }
}

impl Pipeline {
    async fn handle(self, mut req: Request) -> Response {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0)), |c| c.0);
        let Ok(view) = RequestView::new(req.method(), req.uri(), req.headers(), peer) else {
            return errors::error_page(ErrorPage::BadRequest, None);
        };
        let view = Arc::new(view);
        let state = &self.state;

        let host = get_host(
            view.header("host"),
            (&state.host, state.port),
            &state.trusted_hosts,
        );
        let routing = match &host {
            Ok(host) => self.discover(&view, host).await,
            Err(untrusted) => Routing::Untrusted(untrusted.clone()),
        };

        // `request.endpoint` is set only when the path and the method both match.
        let endpoint = match &routing {
            Routing::Found(route) if route.takes(&view.method) => Some(route),
            _ => None,
        };

        let mut nonce = String::new();
        let mut decision: Option<Decision> = None;

        let hooks = self.before_request(&view, &host, endpoint, &mut nonce, &mut decision);
        let mut response = match hooks {
            Err(refusal) => refusal,
            Ok(facts) => self.dispatch(&mut req, &view, routing, facts, &nonce).await,
        };

        if decision.is_none() {
            decision = response.extensions().get::<Decision>().copied();
        }
        let wasm_page = response.extensions().get::<WasmPage>().is_some();
        add_security_headers_for(&mut response, &nonce, &view, wasm_page);
        add_rate_limit_headers(&mut response, decision);
        add_vary_accept_encoding(&mut response);
        let cors = self.state.cors.headers(&CorsRequest {
            method: &view.method,
            origin: view.header("origin").filter(|o| !o.is_empty()),
            request_method: view.header("access-control-request-method"),
            request_headers: view.header("access-control-request-headers"),
            private_network: view.header("access-control-request-private-network"),
        });
        add_cors_headers(&mut response, cors);
        response
    }

    /// The route of the request, with the retry that `merge_slashes` of the Werkzeug map makes.
    async fn discover(&self, view: &RequestView, host: &str) -> Routing {
        if let Some(route) = self.probe(&view.path, &view.query).await {
            return Routing::Found(route);
        }
        if !view.path.contains("//") {
            return Routing::NotFound;
        }
        let merged = merge_slashes(&view.path);
        match self.probe(&merged, &view.query).await {
            None => Routing::NotFound,
            Some(route) if route.takes(&view.method) => {
                let (url, location) = redirect_location(Some(host), "", &merged, &view.query);
                Routing::Merged { url, location }
            }
            // The merged path has a route that does not take the method: a 405.
            Some(route) => Routing::Found(route),
        }
    }

    /// Sends the probe for `path` and reads the answer.
    async fn probe(&self, path: &str, query: &str) -> Option<Route> {
        let target = if query.is_empty() {
            utf8_percent_encode(path, PATH_ESCAPES).to_string()
        } else {
            format!("{}?{query}", utf8_percent_encode(path, PATH_ESCAPES))
        };
        let uri = target.parse::<Uri>().ok()?;
        let mut probe = Request::new(Body::empty());
        *probe.method_mut() = Method::OPTIONS;
        *probe.uri_mut() = uri;
        probe.extensions_mut().insert(Probe {
            path: path.to_owned(),
        });
        let Ok(answer) = self.inner.clone().oneshot(probe).await;
        if answer.extensions().get::<NotMatched>().is_some() {
            return None;
        }
        let (policy, scope) = answer
            .extensions()
            .get::<Matched>()
            .map_or((Policy::Default, 0), |m| (m.policy, m.scope));
        let mut methods: Vec<String> = answer
            .headers()
            .get(header::ALLOW)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .split(',')
            .map(|m| pycompat::strip(m).to_uppercase())
            .filter(|m| !m.is_empty())
            .collect();
        methods.push("OPTIONS".to_owned());
        if methods.iter().any(|m| m == "GET") {
            methods.push("HEAD".to_owned());
        }
        methods.sort_unstable();
        methods.dedup();
        Some(Route {
            policy,
            scope,
            methods,
        })
    }

    /// The `before_request` hooks. `Err` is the answer of the hook that refused the request. The
    /// nonce and the rate-limit decision are filled in as the hooks make them, because the headers
    /// of an answer that a hook gave still need them.
    fn before_request(
        &self,
        view: &Arc<RequestView>,
        host: &Result<String, UntrustedHost>,
        endpoint: Option<&Route>,
        nonce: &mut String,
        decision: &mut Option<Decision>,
    ) -> Result<RequestFacts, Response> {
        let state = &self.state;
        let forwarded_for = view.header("x-forwarded-for").unwrap_or("");

        // The rate limiter. It names the client with the hops that are known so far.
        if let Some(route) = endpoint
            && route.policy == Policy::Default
        {
            let seen = request_client_ip(
                &view.remote_addr,
                forwarded_for,
                state.trusted_proxy_hops_so_far(),
            );
            let key = if seen.is_empty() {
                limiter_fallback_key(view)
            } else {
                seen
            };
            *decision = state.limiter.check(
                route.scope,
                &key,
                Policy::Default,
                state.clock.unix_seconds(),
            );
            if decision.is_some_and(|d| !d.allowed) {
                return Err(super::limiter::too_many_requests());
            }
        }

        // The access list. A refused client gets no nonce.
        let access = state.access_policy();
        let hops = access.trusted_proxy_hops();
        let client_ip = request_client_ip(&view.remote_addr, forwarded_for, hops);
        if !access.is_ip_allowed(&client_ip) {
            tracing::warn!("refused access from {client_ip}");
            return Err(guard::forbidden());
        }
        *nonce = new_nonce();
        let connection_ip = pycompat::strip(&view.remote_addr).to_owned();
        let hidden = proxy_hides_the_visitor(
            &connection_ip,
            hops,
            carries_forwarding_headers(view.header_names()),
            forwarded_for,
        );
        if hidden && guard::first_time(&HIDDEN_VISITOR_LOGGED) {
            tracing::warn!(
                "a request from this computer carries proxy headers (X-Forwarded-Proto, Forwarded \
                 or X-Real-IP) but no usable X-Forwarded-For, so the visitor is unknown: the token \
                 wall and the settings routes do not treat it as this computer. Make the proxy add \
                 X-Forwarded-For (see the deployment guide)"
            );
        }
        let limiter_key = if client_ip.is_empty() {
            limiter_fallback_key(view)
        } else {
            client_ip.clone()
        };
        let made = RequestFacts {
            view: Arc::clone(view),
            client_ip,
            connection_ip,
            visitor_is_hidden: hidden,
            csp_nonce: nonce.clone(),
            limiter_key,
        };

        if let Some(refusal) = guard::reject_cross_origin_writes(state, view, host) {
            return Err(refusal);
        }
        if let Some(refusal) = guard::token_wall(state, view, &made) {
            return Err(refusal);
        }
        Ok(made)
    }

    /// Where Flask calls `dispatch_request`: the routing errors, the automatic `OPTIONS` answer,
    /// and the view.
    async fn dispatch(
        &self,
        req: &mut Request,
        view: &Arc<RequestView>,
        routing: Routing,
        facts: RequestFacts,
        nonce: &str,
    ) -> Response {
        let accept = view.header("accept");
        let route = match routing {
            Routing::Untrusted(untrusted) => {
                return errors::error_page(ErrorPage::BadRequest, Some(&untrusted.description()));
            }
            Routing::NotFound => return errors::not_found(&view.path, accept, nonce),
            Routing::Merged { url, location } => {
                return errors::permanent_redirect(&url, &location);
            }
            Routing::Found(route) => route,
        };
        if !route.takes(&view.method) {
            return errors::method_not_allowed(&view.path, accept, &route.methods);
        }
        if view.method == "OPTIONS" {
            let mut response = errors::html(StatusCode::OK, String::new());
            if let Ok(allow) = HeaderValue::from_str(&route.methods.join(", ")) {
                response.headers_mut().insert(header::ALLOW, allow);
            }
            return response;
        }

        let client_ip = facts
            .client_ip
            .parse::<IpAddr>()
            .ok()
            .or_else(|| view.remote_addr.parse::<IpAddr>().ok());
        let mut forwarded = Request::new(std::mem::take(req.body_mut()));
        *forwarded.method_mut() = req.method().clone();
        *forwarded.headers_mut() = req.headers().clone();
        *forwarded.version_mut() = req.version();
        *forwarded.uri_mut() = inner_uri(view, req.uri());
        *forwarded.extensions_mut() = std::mem::take(req.extensions_mut());
        let extensions = forwarded.extensions_mut();
        extensions.insert(self.state.clone());
        extensions.insert(Nonce(nonce.to_owned()));
        if let Some(ip) = client_ip {
            extensions.insert(ClientIp(ip));
        }
        extensions.insert(facts);

        let served = AssertUnwindSafe(self.inner.clone().oneshot(forwarded))
            .catch_unwind()
            .await;
        match served {
            Ok(Ok(response)) => response,
            Ok(Err(never)) => match never {},
            Err(_) => {
                tracing::error!("a handler panicked on {} {}", view.method, view.path);
                errors::internal_server_error()
            }
        }
    }
}

/// `request.remote_addr or "unknown"`: the name of a client that the visitor check gave nothing for.
fn limiter_fallback_key(view: &RequestView) -> String {
    if view.remote_addr.is_empty() {
        "unknown".to_owned()
    } else {
        view.remote_addr.clone()
    }
}

/// The URI that the router sees: the decoded path of Flask, and the query as it came.
fn inner_uri(view: &RequestView, original: &Uri) -> Uri {
    let target = if view.query.is_empty() {
        utf8_percent_encode(&view.path, PATH_ESCAPES).to_string()
    } else {
        format!(
            "{}?{}",
            utf8_percent_encode(&view.path, PATH_ESCAPES),
            view.query
        )
    };
    target.parse().unwrap_or_else(|_| original.clone())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use axum::body::Bytes;
    use axum::routing::get;
    use futures_util::StreamExt;
    use tokio::sync::mpsc;
    use tokio_stream::wrappers::ReceiverStream;

    use super::*;
    use crate::web::limiter::{limited, limited_if};

    type Chunk = Result<Bytes, std::io::Error>;

    /// A route that streams what the test sends on the channel, like an event stream.
    fn streaming_routes(receiver: ReceiverStream<Chunk>) -> Router<AppState> {
        let slot = Arc::new(Mutex::new(Some(receiver)));
        Router::new().route(
            "/api/stream",
            limited(
                get(move || {
                    let slot = Arc::clone(&slot);
                    async move {
                        let stream = slot
                            .lock()
                            .expect("the slot is not poisoned")
                            .take()
                            .expect("the route is called once");
                        let mut response = Response::new(Body::from_stream(stream));
                        response.headers_mut().insert(
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("text/event-stream"),
                        );
                        response
                    }
                }),
                Policy::Default,
            ),
        )
    }

    async fn next_chunk(
        body: &mut (impl futures_util::Stream<Item = Result<Bytes, axum::Error>> + Unpin),
    ) -> Bytes {
        tokio::time::timeout(Duration::from_secs(5), body.next())
            .await
            .expect("a chunk arrived in time")
            .expect("the stream is open")
            .expect("the chunk is not an error")
    }

    fn numbered_routes() -> Router<AppState> {
        Router::new().route(
            "/api/item/{id}",
            limited_if(get(|| async { "ok" }), Policy::Default, |candidate| {
                candidate
                    .param("id")
                    .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            }),
        )
    }

    #[tokio::test]
    async fn a_capture_that_flask_would_not_take_is_a_404_that_nothing_counts() {
        let app = around(AppState::for_tests(), numbered_routes());

        let taken = app
            .clone()
            .oneshot(
                Request::get("/api/item/12")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("served");
        assert_eq!(taken.status(), StatusCode::OK);
        assert_eq!(taken.headers()["x-ratelimit-limit"], "10");

        let refused = app
            .oneshot(
                Request::get("/api/item/twelve")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("served");
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
        assert!(!refused.headers().contains_key("x-ratelimit-limit"));
    }

    #[tokio::test]
    async fn a_doubled_slash_before_a_taken_capture_is_the_308_of_werkzeug() {
        let app = around(AppState::for_tests(), numbered_routes());
        let response = app
            .oneshot(
                Request::get("/api//item/12?v=1")
                    .header(header::HOST, "localhost:8081")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("served");
        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(
            response.headers()[header::LOCATION],
            "http://localhost:8081/api/item/12?v=1"
        );
    }

    #[tokio::test]
    async fn a_streamed_answer_gets_the_headers_and_leaves_before_its_body_ends() {
        let (sender, receiver) = mpsc::channel::<Chunk>(4);
        let app = around(
            AppState::for_tests(),
            streaming_routes(ReceiverStream::new(receiver)),
        );
        let request = Request::builder()
            .uri("/api/stream")
            .header(header::ORIGIN, "http://127.0.0.1:8081")
            .body(Body::empty())
            .expect("request");

        // Nothing was sent yet. A pipeline that waited for the body would never answer.
        let response = tokio::time::timeout(Duration::from_secs(5), app.oneshot(request))
            .await
            .expect("the pipeline answered before the body ended")
            .expect("served");

        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "text/event-stream");
        assert!(
            headers[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .is_ok_and(|csp| {
                    csp.starts_with("default-src 'self'; script-src 'self' 'nonce-")
                })
        );
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers["x-ratelimit-limit"], "10");
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "http://127.0.0.1:8081"
        );
        let vary: Vec<&str> = headers
            .get_all(header::VARY)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect();
        assert_eq!(vary, ["Accept-Encoding", "Origin"]);
        assert!(!headers.contains_key(header::CACHE_CONTROL));

        let mut body = response.into_body().into_data_stream();
        sender
            .send(Ok(Bytes::from("data: one\n\n")))
            .await
            .expect("open");
        assert_eq!(next_chunk(&mut body).await, "data: one\n\n");
        sender
            .send(Ok(Bytes::from("data: two\n\n")))
            .await
            .expect("open");
        assert_eq!(next_chunk(&mut body).await, "data: two\n\n");
        drop(sender);
        assert!(body.next().await.is_none());
    }
}
