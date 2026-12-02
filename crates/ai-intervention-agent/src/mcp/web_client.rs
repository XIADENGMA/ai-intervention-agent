//! The MCP process as a client of the Web UI.
//!
//! One typed method per route the process calls. The client talks plain HTTP to the address in a
//! [`Target`], ignores the proxy settings of the environment and retries a refused connection
//! with the pauses the Python transport used: none, then 0.5 s, 1 s, 2 s and so on.

use std::time::Duration;

use serde_json::Value;

use super::urls::is_loopback_address_text;
use crate::web::json::{decode_json_bytes, scrub_lone_surrogates_in_json_text};

/// The header that carries the API token to a Web UI that is not on this computer.
pub const TOKEN_HEADER: &str = "X-API-Token";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_BACKOFF_FACTOR: f64 = 0.5;

/// Where the Web UI is and how to address it.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// The host of the configuration, as written there.
    pub host: String,
    /// The host a client connects to: a wildcard listen address becomes `localhost`.
    pub target_host: String,
    pub port: i64,
    /// `http://host:port`, with an IPv6 literal in brackets.
    pub base_url: String,
    /// The token to show to the Web UI, when the Web UI is not on this computer.
    pub token: Option<String>,
    /// Seconds for one request that names no time of its own.
    pub timeout: Duration,
    /// How often a refused connection is tried again.
    pub max_retries: u32,
}

impl Target {
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }
}

/// The failure of a request, named like the `httpx` exception the Python code saw.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct HttpError {
    pub kind: HttpErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpErrorKind {
    /// Nothing accepted the connection.
    Connect,
    ConnectTimeout,
    ReadTimeout,
    /// The answer broke off, or was not HTTP.
    Protocol,
    Other,
}

impl HttpError {
    /// The class name that Python shows in a failure text.
    pub fn type_name(&self) -> &'static str {
        match self.kind {
            HttpErrorKind::Connect => "ConnectError",
            HttpErrorKind::ConnectTimeout => "ConnectTimeout",
            HttpErrorKind::ReadTimeout => "ReadTimeout",
            HttpErrorKind::Protocol => "RemoteProtocolError",
            HttpErrorKind::Other => "HTTPError",
        }
    }

    pub fn is_connect_refused(&self) -> bool {
        self.kind == HttpErrorKind::Connect
    }

    fn from_reqwest(err: &reqwest::Error) -> Self {
        let mut os_error: Option<&std::io::Error> = None;
        let mut source: Option<&(dyn std::error::Error + 'static)> = Some(err);
        while let Some(current) = source {
            if let Some(io) = current.downcast_ref::<std::io::Error>() {
                os_error = Some(io);
                break;
            }
            source = current.source();
        }
        let detail = os_error.map_or_else(
            || err.to_string(),
            |io| match io.raw_os_error() {
                Some(code) => {
                    let text = io.to_string();
                    let text = text.split(" (os error").next().unwrap_or(&text).to_owned();
                    format!("[Errno {code}] {text}")
                }
                None => io.to_string(),
            },
        );
        let kind = if err.is_timeout() && err.is_connect() {
            HttpErrorKind::ConnectTimeout
        } else if err.is_timeout() {
            HttpErrorKind::ReadTimeout
        } else if err.is_connect() {
            HttpErrorKind::Connect
        } else if err.is_request() || err.is_body() || err.is_decode() {
            HttpErrorKind::Protocol
        } else {
            HttpErrorKind::Other
        };
        let message = if kind == HttpErrorKind::Connect && os_error.is_none() {
            "All connection attempts failed".to_owned()
        } else if kind == HttpErrorKind::ReadTimeout {
            String::new()
        } else {
            detail
        };
        Self { kind, message }
    }
}

/// An answer with its status and its body, read to the end.
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    /// The `Retry-After` header, when the answer has one. A rate limit names it.
    pub retry_after: Option<String>,
}

impl Reply {
    /// The body as JSON, when it is JSON, read as `json.loads` reads bytes: the first bytes tell
    /// the encoding (a UTF-8 byte order mark, UTF-16 and UTF-32 included), a lone surrogate
    /// becomes U+FFFD and the integer `-0` is zero. `NaN`, `Infinity` and an integer that does not
    /// fit 64 bits are not JSON here (decision D1).
    pub fn json(&self) -> Option<Value> {
        let text = decode_json_bytes(&self.body).ok()?;
        let text = scrub_lone_surrogates_in_json_text(&text).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// The body as text, with bytes that are not UTF-8 replaced.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Percent-encode everything except letters, digits and `_.-~`, as `urllib.parse.quote(s, safe="")`.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The header rule of the token wall: no token to a Web UI on this computer or one that listens on
/// every address, the configured token to any other.
pub fn token_for_host(host: &str, token: &str) -> Option<String> {
    let text = crate::pycompat::strip(host).trim_matches(['[', ']']);
    if is_loopback_address_text(text) || super::urls::is_wildcard_host(text) {
        return None;
    }
    (!token.is_empty()).then(|| token.to_owned())
}

#[derive(Clone)]
pub struct WebClient {
    http: reqwest::Client,
}

impl WebClient {
    pub fn new() -> Result<Self, reqwest::Error> {
        Self::with_connect_timeout(CONNECT_TIMEOUT)
    }

    /// A client that gives up connecting after `connect_timeout`.
    pub fn with_connect_timeout(connect_timeout: Duration) -> Result<Self, reqwest::Error> {
        // httpx does not follow a redirect unless it is told to, and the checks of the service
        // manager read the status of the first answer, so a program that redirects is not the
        // Web UI.
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(connect_timeout)
            .user_agent(concat!(
                "ai-intervention-agent-mcp/",
                env!("CARGO_PKG_VERSION")
            ))
            .build()?;
        Ok(Self { http })
    }

    fn prepare(
        &self,
        target: &Target,
        method: reqwest::Method,
        path: &str,
        timeout: Option<Duration>,
    ) -> reqwest::RequestBuilder {
        let mut request = self.http.request(method, target.url(path));
        if let Some(token) = &target.token {
            request = request.header(TOKEN_HEADER, token);
        }
        if let Some(limit) = timeout {
            request = request.timeout(limit);
        }
        request
    }

    /// Send the request, trying a refused connection again.
    async fn send(
        &self,
        target: &Target,
        build: impl Fn() -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, HttpError> {
        let mut attempt: u32 = 0;
        loop {
            match build().send().await {
                Ok(response) => return Ok(response),
                Err(err) => {
                    let error = HttpError::from_reqwest(&err);
                    let retryable = matches!(
                        error.kind,
                        HttpErrorKind::Connect | HttpErrorKind::ConnectTimeout
                    );
                    if !retryable || attempt >= target.max_retries {
                        return Err(error);
                    }
                    let pause = if attempt == 0 {
                        0.0
                    } else {
                        RETRY_BACKOFF_FACTOR * f64::from(2_u32.pow(attempt - 1))
                    };
                    attempt += 1;
                    if pause > 0.0 {
                        tokio::time::sleep(Duration::from_secs_f64(pause)).await;
                    }
                }
            }
        }
    }

    async fn read(&self, response: reqwest::Response) -> Result<Reply, HttpError> {
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
        let body = response
            .bytes()
            .await
            .map_err(|err| HttpError::from_reqwest(&err))?;
        Ok(Reply {
            status,
            body: body.to_vec(),
            retry_after,
        })
    }

    pub async fn get(
        &self,
        target: &Target,
        path: &str,
        timeout: Option<Duration>,
    ) -> Result<Reply, HttpError> {
        let response = self
            .send(target, || {
                self.prepare(target, reqwest::Method::GET, path, timeout)
            })
            .await?;
        self.read(response).await
    }

    pub async fn post_json(
        &self,
        target: &Target,
        path: &str,
        body: &Value,
        timeout: Option<Duration>,
    ) -> Result<Reply, HttpError> {
        let payload = serde_json::to_vec(body).unwrap_or_default();
        let response = self
            .send(target, || {
                self.prepare(target, reqwest::Method::POST, path, timeout)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(payload.clone())
            })
            .await?;
        self.read(response).await
    }

    pub async fn post_empty(
        &self,
        target: &Target,
        path: &str,
        timeout: Option<Duration>,
    ) -> Result<Reply, HttpError> {
        let response = self
            .send(target, || {
                self.prepare(target, reqwest::Method::POST, path, timeout)
            })
            .await?;
        self.read(response).await
    }

    /// `GET /api/health`: is the answer the one of this service?
    pub async fn health(&self, target: &Target) -> Result<Reply, HttpError> {
        self.get(target, "/api/health", Some(Duration::from_secs(2)))
            .await
    }

    /// `POST /api/tasks`.
    pub async fn create_task(
        &self,
        target: &Target,
        payload: &Value,
        timeout: Duration,
    ) -> Result<Reply, HttpError> {
        self.post_json(target, "/api/tasks", payload, Some(timeout))
            .await
    }

    /// `GET /api/tasks/<id>`.
    pub async fn get_task(&self, target: &Target, task_id: &str) -> Result<Reply, HttpError> {
        self.get(
            target,
            &format!("/api/tasks/{}", quote(task_id)),
            Some(Duration::from_secs(2)),
        )
        .await
    }

    /// `POST /api/tasks/<id>/close`.
    pub async fn close_task(
        &self,
        target: &Target,
        task_id: &str,
        timeout: Duration,
    ) -> Result<Reply, HttpError> {
        self.post_empty(
            target,
            &format!("/api/tasks/{}/close", quote(task_id)),
            Some(timeout),
        )
        .await
    }

    /// `POST /api/lease` or `/api/lease/release` for `holder`.
    pub async fn lease(
        &self,
        target: &Target,
        release: bool,
        holder: &str,
    ) -> Result<Reply, HttpError> {
        let path = if release {
            "/api/lease/release"
        } else {
            "/api/lease"
        };
        self.post_json(
            target,
            path,
            &serde_json::json!({ "holder": holder }),
            Some(Duration::from_secs(2)),
        )
        .await
    }

    /// Open `GET /api/events`. The stream has no time limit once it is open.
    pub async fn events(&self, target: &Target) -> Result<EventStream, HttpError> {
        let response = self
            .send(target, || {
                self.prepare(target, reqwest::Method::GET, "/api/events", None)
            })
            .await?;
        Ok(EventStream {
            response,
            buffer: Vec::new(),
        })
    }

    pub fn describe(error: &HttpError) -> String {
        if error.message.is_empty() {
            error.type_name().to_owned()
        } else {
            format!("{}: {}", error.type_name(), error.message)
        }
    }
}

/// The lines of a server-sent event stream.
pub struct EventStream {
    response: reqwest::Response,
    buffer: Vec<u8>,
}

impl EventStream {
    /// The next line without its line end, or `None` when the stream ended.
    pub async fn next_line(&mut self) -> Result<Option<String>, HttpError> {
        loop {
            if let Some(position) = self.buffer.iter().position(|&byte| byte == b'\n') {
                let mut line: Vec<u8> = self.buffer.drain(..=position).collect();
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
            }
            match self.response.chunk().await {
                Ok(Some(chunk)) => self.buffer.extend_from_slice(&chunk),
                Ok(None) => {
                    if self.buffer.is_empty() {
                        return Ok(None);
                    }
                    let line = std::mem::take(&mut self.buffer);
                    return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
                }
                Err(err) => return Err(HttpError::from_reqwest(&err)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use axum::Router;
    use axum::body::Body;
    use axum::extract::Path;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::{get, post};
    use futures_util::StreamExt;

    use super::*;

    async fn serve(router: Router) -> SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        address
    }

    fn target(address: SocketAddr, token: Option<&str>) -> Target {
        Target {
            host: "127.0.0.1".to_owned(),
            target_host: "127.0.0.1".to_owned(),
            port: i64::from(address.port()),
            base_url: format!("http://{address}"),
            token: token.map(str::to_owned),
            timeout: Duration::from_secs(5),
            max_retries: 3,
        }
    }

    #[tokio::test]
    async fn a_task_is_posted_as_json_with_the_token() {
        let router = Router::new().route(
            "/api/tasks",
            post(|headers: HeaderMap, body: String| async move {
                let token = headers
                    .get(TOKEN_HEADER)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("none")
                    .to_owned();
                let content_type = headers
                    .get("content-type")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("")
                    .to_owned();
                (
                    StatusCode::CREATED,
                    serde_json::json!({"token": token, "type": content_type, "body": body})
                        .to_string(),
                )
            }),
        );
        let address = serve(router).await;
        let client = WebClient::new().expect("client");
        let payload = serde_json::json!({"task_id": "a", "prompt": "项目"});
        let reply = client
            .create_task(
                &target(address, Some("secret")),
                &payload,
                Duration::from_secs(5),
            )
            .await
            .expect("reply");
        assert_eq!(reply.status, 201);
        let body = reply.json().expect("json");
        assert_eq!(body["token"], "secret");
        assert_eq!(body["type"], "application/json");
        assert_eq!(body["body"], r#"{"task_id":"a","prompt":"项目"}"#);
    }

    #[tokio::test]
    async fn the_task_id_is_quoted_in_the_path() {
        let router = Router::new().route(
            "/api/tasks/{id}",
            get(|Path(id): Path<String>| async move { id }),
        );
        let address = serve(router).await;
        let client = WebClient::new().expect("client");
        let reply = client
            .get_task(&target(address, None), "a/b c")
            .await
            .expect("reply");
        assert_eq!(reply.text(), "a/b c");
    }

    #[tokio::test]
    async fn a_refused_connection_is_tried_again_with_growing_pauses() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        drop(listener);
        let client = WebClient::new().expect("client");
        let mut web = target(address, None);
        web.max_retries = 2;
        let started = std::time::Instant::now();
        let error = client
            .get(&web, "/api/health", None)
            .await
            .expect_err("nothing listens");
        let waited = started.elapsed();
        assert!(error.is_connect_refused());
        assert_eq!(error.type_name(), "ConnectError");
        assert!(waited >= Duration::from_millis(450), "{waited:?}");
        assert!(waited < Duration::from_millis(1200), "{waited:?}");
        assert!(error.message.starts_with("[Errno "), "{}", error.message);
    }

    #[tokio::test]
    async fn no_retry_when_the_count_is_zero() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        drop(listener);
        let client = WebClient::new().expect("client");
        let mut web = target(address, None);
        web.max_retries = 0;
        let started = std::time::Instant::now();
        let _ = client.get(&web, "/", None).await;
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[tokio::test]
    async fn event_lines_are_cut_at_line_ends_across_chunks() {
        let router = Router::new().route(
            "/api/events",
            get(|| async {
                let chunks: Vec<Result<&'static str, std::io::Error>> = vec![
                    Ok("data: {\"a\":"),
                    Ok("1}\r\n\r\n: keep"),
                    Ok("alive\ndata: last"),
                ];
                let stream = futures_util::stream::iter(chunks).then(|chunk| async move {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    chunk
                });
                (
                    [("content-type", "text/event-stream")],
                    Body::from_stream(stream),
                )
                    .into_response()
            }),
        );
        let address = serve(router).await;
        let client = WebClient::new().expect("client");
        let mut stream = client.events(&target(address, None)).await.expect("open");
        let mut lines = Vec::new();
        while let Some(line) = stream.next_line().await.expect("line") {
            lines.push(line);
        }
        assert_eq!(lines, ["data: {\"a\":1}", "", ": keepalive", "data: last"]);
    }

    #[test]
    fn a_missing_answer_text_names_the_class() {
        let timeout = HttpError {
            kind: HttpErrorKind::ReadTimeout,
            message: String::new(),
        };
        assert_eq!(WebClient::describe(&timeout), "ReadTimeout");
        let refused = HttpError {
            kind: HttpErrorKind::Connect,
            message: "[Errno 61] Connection refused".to_owned(),
        };
        assert_eq!(
            WebClient::describe(&refused),
            "ConnectError: [Errno 61] Connection refused"
        );
    }

    #[tokio::test]
    async fn a_redirect_is_the_answer_and_is_not_followed() {
        let router = Router::new()
            .route(
                "/api/health",
                get(|| async { (StatusCode::FOUND, [("location", "/elsewhere")], "") }),
            )
            .route("/elsewhere", get(|| async { "found" }));
        let address = serve(router).await;
        let reply = WebClient::new()
            .expect("client")
            .health(&target(address, None))
            .await
            .expect("reply");
        assert_eq!(reply.status, 302);
    }

    #[test]
    fn quote_keeps_only_the_unreserved_characters() {
        assert_eq!(quote("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(quote("a b/c?d"), "a%20b%2Fc%3Fd");
        assert_eq!(quote("项目"), "%E9%A1%B9%E7%9B%AE");
    }

    #[test]
    fn the_token_goes_only_beyond_this_computer() {
        let token = "t".repeat(20);
        assert_eq!(token_for_host("127.0.0.1", &token), None);
        assert_eq!(token_for_host("localhost", &token), None);
        assert_eq!(token_for_host("[::1]", &token), None);
        assert_eq!(token_for_host("0.0.0.0", &token), None);
        assert_eq!(token_for_host("", &token), None);
        assert_eq!(token_for_host("192.168.1.5", &token), Some(token.clone()));
        assert_eq!(token_for_host("192.168.1.5", ""), None);
        assert_eq!(token_for_host("ai.local", &token), Some(token));
    }
}
