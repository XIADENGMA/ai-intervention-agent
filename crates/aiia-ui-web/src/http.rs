//! `fetch` behind the [`Http`] trait: an abort timeout, JSON in and out, and errors as values.
//!
//! The page code takes a `&dyn Http`. [`WebHttp`] is the browser, [`ScriptedHttp`] is a stand-in
//! that answers from a script and records what it was asked.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::future::{Future, ready};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use js_sys::Reflect;
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, Blob, File, FormData, Headers, RequestCache, RequestInit, Response,
};

use crate::dom;
use crate::timers::Timeout;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

/// A file that goes into a form. In the browser it is the `File` that the page holds. A test on
/// the host names one, because no `File` can be made there.
#[derive(Debug, Clone)]
pub enum FilePart {
    Browser(File),
    Named(String),
}

impl FilePart {
    /// The name that the part shows in the form: the file's own name.
    pub fn name(&self) -> String {
        match self {
            Self::Browser(file) => file.name(),
            Self::Named(name) => name.clone(),
        }
    }

    fn append_to(&self, form: &FormData, field: &str) -> Result<(), JsValue> {
        match self {
            Self::Browser(file) => form.append_with_blob(field, file),
            Self::Named(name) => {
                let blob = Blob::new()?;
                form.append_with_blob_and_filename(field, &blob, name)
            }
        }
    }
}

/// One field of a multipart form.
#[derive(Debug, Clone)]
pub enum FormPart {
    Text { name: String, value: String },
    File { name: String, file: FilePart },
}

impl FormPart {
    pub fn text(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self::Text {
            name: name.into(),
            value: value.into(),
        }
    }

    pub fn file(name: impl Into<String>, file: FilePart) -> Self {
        Self::File {
            name: name.into(),
            file,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Body {
    None,
    /// Sent as `application/json` unless the request names a type.
    Json(String),
    /// Sent as the browser builds it: `multipart/form-data` with its own boundary.
    Form(FormData),
    /// The same, from a list that a test can read. The browser's `FormData` is built when the
    /// request is sent.
    Multipart(Vec<FormPart>),
}

/// A way to stop a request from outside, as `controller.abort()` does for a `fetch`.
///
/// Put a clone into the request with [`HttpRequest::with_abort`] and keep the handle. Calling
/// [`AbortHandle::abort`] ends the request with a network error, whether it is in flight or not
/// sent yet. A handle that was aborted once stays aborted.
#[derive(Debug, Clone, Default)]
pub struct AbortHandle {
    state: Rc<AbortState>,
}

#[derive(Debug, Default)]
struct AbortState {
    aborted: Cell<bool>,
    /// The controller of the request that carries the handle, from the moment it is sent.
    controller: RefCell<Option<AbortController>>,
}

impl AbortHandle {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stop the request that carries this handle.
    pub fn abort(&self) {
        self.state.aborted.set(true);
        // Taken out first, so that a controller is aborted once and never under a borrow.
        let controller = self.state.controller.borrow_mut().take();
        if let Some(controller) = controller {
            controller.abort();
        }
    }

    pub fn is_aborted(&self) -> bool {
        self.state.aborted.get()
    }

    /// Called by the browser's `fetch` when the controller exists.
    fn attach(&self, controller: &AbortController) {
        if self.is_aborted() {
            controller.abort();
        } else {
            *self.state.controller.borrow_mut() = Some(controller.clone());
        }
    }

    /// The request ended, so the handle lets go of its controller.
    fn detach(&self) {
        self.state.controller.borrow_mut().take();
    }
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
    /// The request is aborted after this long, body included.
    pub timeout_ms: Option<u32>,
    /// Ask for `cache: "no-store"`, as the polling reads do.
    pub no_store: bool,
    /// Let the request outlive the page, as the iOS hint dismissal does.
    pub keepalive: bool,
    /// Lets the caller stop the request.
    pub abort: Option<AbortHandle>,
}

impl HttpRequest {
    fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Body::None,
            timeout_ms: None,
            no_store: false,
            keepalive: false,
            abort: None,
        }
    }

    pub fn with_abort(mut self, handle: &AbortHandle) -> Self {
        self.abort = Some(handle.clone());
        self
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::Post, url)
    }

    pub fn post_json<T: Serialize>(url: impl Into<String>, value: &T) -> Result<Self, HttpError> {
        let text =
            serde_json::to_string(value).map_err(|error| HttpError::Build(error.to_string()))?;
        Ok(Self::post(url).with_body(Body::Json(text)))
    }

    pub fn with_body(mut self, body: Body) -> Self {
        self.body = body;
        self
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn with_timeout(mut self, ms: u32) -> Self {
        self.timeout_ms = Some(ms);
        self
    }

    pub fn with_no_store(mut self) -> Self {
        self.no_store = true;
        self
    }

    pub fn with_keepalive(mut self) -> Self {
        self.keepalive = true;
        self
    }

    /// Header names are case-insensitive.
    pub fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(have, _)| have.eq_ignore_ascii_case(name))
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(have, _)| have.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    /// The URL after redirects.
    pub url: String,
    pub redirected: bool,
    pub body: String,
}

impl HttpResponse {
    pub fn new(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            url: String::new(),
            redirected: false,
            body: body.into(),
        }
    }

    /// The status is 2xx.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T, HttpError> {
        serde_json::from_str(&self.body).map_err(|error| HttpError::Json(error.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HttpError {
    #[error("the request to {url} timed out after {after_ms} ms")]
    Timeout { url: String, after_ms: u32 },
    #[error("the request to {url} failed: {reason}")]
    Network { url: String, reason: String },
    #[error("the answer of {url} could not be read: {reason}")]
    Body { url: String, reason: String },
    #[error("the answer is not the JSON that was expected: {0}")]
    Json(String),
    #[error("the request could not be built: {0}")]
    Build(String),
}

pub type HttpFuture<'a> = Pin<Box<dyn Future<Output = Result<HttpResponse, HttpError>> + 'a>>;

pub trait Http {
    fn send(&self, request: HttpRequest) -> HttpFuture<'_>;
}

/// Where the page lives, which decides what counts as one of its own API URLs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageOrigin {
    pub origin: String,
}

/// Whether `url` names a route of this server's own API, as `isOwnApiUrl` in `i18n.js` decides.
///
/// A URL that starts with `/` is own when it starts with `/api/`. Any other URL goes to `resolve`,
/// which returns its origin and path as the browser's `URL` reads them against the page address.
/// The URL is own when the origin is the page's and the path starts with `/api/`.
pub fn is_own_api_url(
    url: &str,
    page: &PageOrigin,
    resolve: impl FnOnce(&str) -> Option<(String, String)>,
) -> bool {
    if url.is_empty() {
        return false;
    }
    if url.starts_with('/') {
        return url.starts_with("/api/");
    }
    resolve(url).is_some_and(|(origin, path)| origin == page.origin && path.starts_with("/api/"))
}

/// The browser's `fetch`. When a language is set, a request to the page's own API that names no
/// `Accept-Language` gets one, so what the server writes back is in the language on screen.
#[derive(Clone, Default)]
pub struct WebHttp {
    language: Option<Rc<dyn Fn() -> String>>,
}

impl WebHttp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_language(mut self, language: impl Fn() -> String + 'static) -> Self {
        self.language = Some(Rc::new(language));
        self
    }

    fn language_for(&self, request: &HttpRequest) -> Option<String> {
        let language = self.language.as_ref()?;
        if request.has_header("Accept-Language") {
            return None;
        }
        let location = dom::window().ok()?.location();
        let page = PageOrigin {
            origin: location.origin().ok()?,
        };
        let own = is_own_api_url(&request.url, &page, |url| {
            let base = location.href().ok()?;
            let parsed = web_sys::Url::new_with_base(url, &base).ok()?;
            Some((parsed.origin(), parsed.pathname()))
        });
        own.then(|| language())
    }
}

impl Http for WebHttp {
    fn send(&self, mut request: HttpRequest) -> HttpFuture<'_> {
        if let Some(language) = self.language_for(&request) {
            request
                .headers
                .push(("Accept-Language".to_owned(), language));
        }
        Box::pin(fetch(request))
    }
}

fn build_error(error: JsValue) -> HttpError {
    HttpError::Build(crate::error::describe(&error))
}

/// Lets go of the controller of a request when the request ends, whichever way it ends.
struct Detach(AbortHandle);

impl Drop for Detach {
    fn drop(&mut self) {
        self.0.detach();
    }
}

/// The error of a request that its caller stopped. The host doubles answer with it, and the
/// browser's own message for an abort says the same in other words.
fn aborted_error(url: &str) -> HttpError {
    HttpError::Network {
        url: url.to_owned(),
        reason: "the request was aborted".to_owned(),
    }
}

async fn fetch(request: HttpRequest) -> Result<HttpResponse, HttpError> {
    let window = dom::window().map_err(|error| HttpError::Build(error.to_string()))?;
    let controller = AbortController::new().map_err(build_error)?;
    // Held to the end of the request, so that a handle never keeps the controller of a request
    // that is over.
    let _attached = request.abort.as_ref().map(|handle| {
        handle.attach(&controller);
        Detach(handle.clone())
    });
    let init = RequestInit::new();
    init.set_method(request.method.as_str());
    init.set_cache(if request.no_store {
        RequestCache::NoStore
    } else {
        RequestCache::Default
    });
    init.set_signal(Some(&controller.signal()));
    let headers = Headers::new().map_err(build_error)?;
    for (name, value) in &request.headers {
        headers.set(name, value).map_err(build_error)?;
    }
    match &request.body {
        Body::None => {}
        Body::Json(text) => {
            if !request.has_header("Content-Type") {
                headers
                    .set("Content-Type", "application/json")
                    .map_err(build_error)?;
            }
            init.set_body_opt_str(Some(text));
        }
        Body::Form(form) => init.set_body_opt_form_data(Some(form)),
        Body::Multipart(parts) => {
            let form = FormData::new().map_err(build_error)?;
            for part in parts {
                match part {
                    FormPart::Text { name, value } => form.append_with_str(name, value),
                    FormPart::File { name, file } => file.append_to(&form, name),
                }
                .map_err(build_error)?;
            }
            init.set_body_opt_form_data(Some(&form));
        }
    }
    init.set_headers_headers(&headers);
    if request.keepalive {
        Reflect::set(
            init.as_ref(),
            &JsValue::from_str("keepalive"),
            &JsValue::TRUE,
        )
        .map_err(build_error)?;
    }

    let timed_out = Rc::new(Cell::new(false));
    let _timer = match request.timeout_ms {
        Some(ms) => {
            let controller = controller.clone();
            let flag = Rc::clone(&timed_out);
            let timer = Timeout::after(ms, move || {
                flag.set(true);
                controller.abort();
            })
            .map_err(|error| HttpError::Build(error.to_string()))?;
            Some(timer)
        }
        None => None,
    };

    let failed = |error: JsValue| -> HttpError {
        match request.timeout_ms {
            Some(after_ms) if timed_out.get() => HttpError::Timeout {
                url: request.url.clone(),
                after_ms,
            },
            _ => HttpError::Network {
                url: request.url.clone(),
                reason: crate::error::describe(&error),
            },
        }
    };

    let answer = JsFuture::from(window.fetch_with_str_and_init(&request.url, &init))
        .await
        .map_err(failed)?;
    let response: Response = answer.dyn_into().map_err(|_| HttpError::Network {
        url: request.url.clone(),
        reason: "fetch did not return a Response".to_owned(),
    })?;
    let promise = response.text().map_err(|error| HttpError::Body {
        url: request.url.clone(),
        reason: crate::error::describe(&error),
    })?;
    let text = JsFuture::from(promise)
        .await
        .map_err(|error| match failed(error) {
            HttpError::Network { url, reason } => HttpError::Body { url, reason },
            other => other,
        })?;
    Ok(HttpResponse {
        status: response.status(),
        url: response.url(),
        redirected: response.redirected(),
        body: text.as_string().unwrap_or_default(),
    })
}

struct Scripted {
    method: Method,
    url: String,
    answer: Result<HttpResponse, HttpError>,
}

/// A stand-in for the browser. Each request must be the next one in the script, in order. A
/// request that is not answers with a network error and is recorded all the same.
#[derive(Default)]
pub struct ScriptedHttp {
    script: RefCell<VecDeque<Scripted>>,
    seen: RefCell<Vec<HttpRequest>>,
}

impl ScriptedHttp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn expect(
        &self,
        method: Method,
        url: &str,
        answer: Result<HttpResponse, HttpError>,
    ) -> &Self {
        self.script.borrow_mut().push_back(Scripted {
            method,
            url: url.to_owned(),
            answer,
        });
        self
    }

    /// The next request is `GET url` and gets this status and body.
    pub fn expect_get(&self, url: &str, status: u16, body: &str) -> &Self {
        self.expect(Method::Get, url, Ok(HttpResponse::new(status, body)))
    }

    /// The next request is `POST url` and gets this status and body.
    pub fn expect_post(&self, url: &str, status: u16, body: &str) -> &Self {
        self.expect(Method::Post, url, Ok(HttpResponse::new(status, body)))
    }

    /// Every request that arrived, in order, including the ones the script did not expect.
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.seen.borrow().clone()
    }

    /// How many scripted answers have not been asked for.
    pub fn remaining(&self) -> usize {
        self.script.borrow().len()
    }
}

impl Http for ScriptedHttp {
    fn send(&self, request: HttpRequest) -> HttpFuture<'_> {
        if request.abort.as_ref().is_some_and(AbortHandle::is_aborted) {
            let answer = aborted_error(&request.url);
            self.seen.borrow_mut().push(request);
            return Box::pin(ready(Err(answer)));
        }
        let mut script = self.script.borrow_mut();
        let matches = script
            .front()
            .is_some_and(|next| next.method == request.method && next.url == request.url);
        let answer = if matches {
            script.pop_front().map(|next| next.answer)
        } else {
            None
        }
        .unwrap_or_else(|| {
            Err(HttpError::Network {
                url: request.url.clone(),
                reason: format!(
                    "the script has no answer for {} {}",
                    request.method.as_str(),
                    request.url
                ),
            })
        });
        self.seen.borrow_mut().push(request);
        Box::pin(ready(answer))
    }
}

/// A stand-in that answers by URL, in any order, as often as asked, and that can hold an answer
/// back until a test releases it. [`ScriptedHttp`] fits a fixed sequence. This one fits a page
/// whose requests overlap, such as two language switches in a row.
#[derive(Default)]
pub struct RoutedHttp {
    routes: RefCell<HashMap<String, Result<HttpResponse, HttpError>>>,
    held: RefCell<HashMap<String, Rc<Cell<bool>>>>,
    seen: RefCell<Vec<HttpRequest>>,
}

impl RoutedHttp {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every request to `url` gets this status and body, whatever its method.
    pub fn answer(&self, url: &str, status: u16, body: &str) -> &Self {
        self.routes
            .borrow_mut()
            .insert(url.to_owned(), Ok(HttpResponse::new(status, body)));
        self
    }

    /// Every request to `url` fails with this error.
    pub fn fail(&self, url: &str, error: HttpError) -> &Self {
        self.routes.borrow_mut().insert(url.to_owned(), Err(error));
        self
    }

    /// Requests to `url` stay pending until [`RoutedHttp::release`].
    pub fn hold(&self, url: &str) -> &Self {
        self.held
            .borrow_mut()
            .insert(url.to_owned(), Rc::new(Cell::new(true)));
        self
    }

    /// Let the held requests to `url` finish, and the ones that come later too.
    pub fn release(&self, url: &str) -> &Self {
        if let Some(gate) = self.held.borrow().get(url) {
            gate.set(false);
        }
        self
    }

    /// Every request that arrived, in order.
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.seen.borrow().clone()
    }

    /// How many requests went to `url`.
    pub fn count(&self, url: &str) -> usize {
        self.seen
            .borrow()
            .iter()
            .filter(|request| request.url == url)
            .count()
    }
}

/// Pending while its flag is set, then ready with the answer. A request that its caller aborts
/// ends at once with the abort error, held or not.
struct Held {
    gate: Option<Rc<Cell<bool>>>,
    answer: Option<Result<HttpResponse, HttpError>>,
    abort: Option<AbortHandle>,
    url: String,
}

impl Future for Held {
    type Output = Result<HttpResponse, HttpError>;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        if self.abort.as_ref().is_some_and(AbortHandle::is_aborted) {
            self.answer = None;
            return Poll::Ready(Err(aborted_error(&self.url)));
        }
        if self.gate.as_ref().is_some_and(|gate| gate.get()) {
            return Poll::Pending;
        }
        Poll::Ready(self.answer.take().unwrap_or_else(|| {
            Err(HttpError::Network {
                url: String::new(),
                reason: "the answer was already taken".to_owned(),
            })
        }))
    }
}

impl Http for RoutedHttp {
    fn send(&self, request: HttpRequest) -> HttpFuture<'_> {
        let answer = self
            .routes
            .borrow()
            .get(&request.url)
            .cloned()
            .unwrap_or_else(|| {
                Err(HttpError::Network {
                    url: request.url.clone(),
                    reason: format!("no route for {} {}", request.method.as_str(), request.url),
                })
            });
        let gate = self.held.borrow().get(&request.url).cloned();
        let abort = request.abort.clone();
        let url = request.url.clone();
        self.seen.borrow_mut().push(request);
        Box::pin(Held {
            gate,
            answer: Some(answer),
            abort,
            url,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll, Waker};

    use super::*;

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let mut context = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("a scripted answer is ready at once"),
        }
    }

    fn poll_once<T>(future: &mut Pin<Box<dyn Future<Output = T> + '_>>) -> Option<T> {
        let mut context = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => Some(value),
            Poll::Pending => None,
        }
    }

    #[test]
    fn a_routed_answer_repeats_and_an_unknown_url_is_a_network_error() {
        let http = RoutedHttp::new();
        http.answer("/a.json", 200, "{}")
            .answer("/b.json", 404, "no");
        for _ in 0..2 {
            let reply = block_on(http.send(HttpRequest::get("/a.json"))).unwrap();
            assert_eq!(reply.status, 200);
        }
        assert_eq!(
            block_on(http.send(HttpRequest::get("/b.json")))
                .unwrap()
                .status,
            404
        );
        let error = block_on(http.send(HttpRequest::get("/c.json"))).unwrap_err();
        assert!(matches!(error, HttpError::Network { .. }), "{error:?}");
        assert_eq!(http.count("/a.json"), 2);
        assert_eq!(http.count("/c.json"), 1);
        assert_eq!(http.requests().len(), 4);
    }

    #[test]
    fn a_held_answer_waits_until_it_is_released() {
        let http = RoutedHttp::new();
        http.answer("/slow", 200, "late").hold("/slow");
        http.answer("/fast", 200, "now");
        let mut slow = http.send(HttpRequest::get("/slow"));
        let mut fast = http.send(HttpRequest::get("/fast"));
        assert!(poll_once(&mut slow).is_none(), "held");
        assert_eq!(poll_once(&mut fast).unwrap().unwrap().body, "now");
        assert!(poll_once(&mut slow).is_none(), "still held");
        http.release("/slow");
        assert_eq!(poll_once(&mut slow).unwrap().unwrap().body, "late");
    }

    #[test]
    fn an_aborted_request_ends_with_the_abort_error_while_it_is_held_and_before_it_is_sent() {
        let http = RoutedHttp::new();
        http.answer("/slow", 200, "late").hold("/slow");
        let handle = AbortHandle::new();
        let mut slow = http.send(HttpRequest::get("/slow").with_abort(&handle));
        assert!(poll_once(&mut slow).is_none(), "held");
        assert!(!handle.is_aborted());
        handle.abort();
        let error = poll_once(&mut slow).unwrap().unwrap_err();
        assert!(
            matches!(&error, HttpError::Network { url, reason }
                if url == "/slow" && reason.contains("aborted")),
            "{error:?}"
        );

        // The handle stays aborted, so a request that carries it later never gets an answer.
        http.release("/slow");
        let mut later = http.send(HttpRequest::get("/slow").with_abort(&handle));
        assert!(poll_once(&mut later).unwrap().is_err());
        // Another request with no handle is not touched.
        let mut free = http.send(HttpRequest::get("/slow"));
        assert_eq!(poll_once(&mut free).unwrap().unwrap().body, "late");
    }

    #[test]
    fn the_script_keeps_its_answer_for_a_request_that_was_aborted_before_it_went() {
        let http = ScriptedHttp::new();
        http.expect_get("/api/tasks", 200, "{}");
        let handle = AbortHandle::new();
        handle.abort();
        let error =
            block_on(http.send(HttpRequest::get("/api/tasks").with_abort(&handle))).unwrap_err();
        assert!(matches!(error, HttpError::Network { .. }), "{error:?}");
        assert_eq!(
            http.remaining(),
            1,
            "the answer waits for a request that goes"
        );
        assert_eq!(http.requests().len(), 1, "the aborted request is recorded");
        assert!(
            block_on(http.send(HttpRequest::get("/api/tasks")))
                .unwrap()
                .ok()
        );
    }

    #[test]
    fn the_script_answers_in_order_and_records_what_it_saw() {
        let http = ScriptedHttp::new();
        http.expect_get("/api/config", 200, r#"{"prompt":"hi"}"#)
            .expect_post("/api/x", 409, "{}");
        let first = block_on(http.send(HttpRequest::get("/api/config"))).unwrap();
        assert!(first.ok());
        assert_eq!(first.body, r#"{"prompt":"hi"}"#);
        let second = block_on(http.send(HttpRequest::post("/api/x"))).unwrap();
        assert_eq!(second.status, 409);
        assert!(!second.ok());
        assert_eq!(http.remaining(), 0);
        assert_eq!(http.requests().len(), 2);
    }

    #[test]
    fn a_request_out_of_order_is_a_network_error() {
        let http = ScriptedHttp::new();
        http.expect_get("/api/a", 200, "{}");
        let error = block_on(http.send(HttpRequest::get("/api/b"))).unwrap_err();
        assert!(
            matches!(&error, HttpError::Network { url, .. } if url == "/api/b"),
            "{error:?}"
        );
        assert_eq!(http.remaining(), 1, "the script still waits for /api/a");
        assert_eq!(http.requests().len(), 1);
    }

    #[test]
    fn a_scripted_failure_comes_back_as_a_value() {
        let http = ScriptedHttp::new();
        http.expect(
            Method::Get,
            "/api/slow",
            Err(HttpError::Timeout {
                url: "/api/slow".into(),
                after_ms: 6000,
            }),
        );
        let error =
            block_on(http.send(HttpRequest::get("/api/slow").with_timeout(6000))).unwrap_err();
        assert_eq!(
            error.to_string(),
            "the request to /api/slow timed out after 6000 ms"
        );
        assert_eq!(http.requests()[0].timeout_ms, Some(6000));
    }

    #[test]
    fn json_answers_parse_and_bad_json_is_an_error() {
        #[derive(serde::Deserialize, Debug, PartialEq)]
        struct Reply {
            ok: bool,
        }
        assert_eq!(
            HttpResponse::new(200, r#"{"ok":true,"extra":1}"#).json::<Reply>(),
            Ok(Reply { ok: true })
        );
        let error = HttpResponse::new(200, "<html>")
            .json::<Reply>()
            .unwrap_err();
        assert!(matches!(error, HttpError::Json(_)));
    }

    #[test]
    fn post_json_writes_the_body_and_leaves_the_content_type_to_fetch() {
        let request = HttpRequest::post_json("/api/x", &serde_json::json!({"a": 1})).unwrap();
        assert_eq!(request.method, Method::Post);
        assert!(matches!(&request.body, Body::Json(text) if text == r#"{"a":1}"#));
        assert!(!request.has_header("content-type"));
    }

    #[test]
    fn header_lookup_ignores_case() {
        let request = HttpRequest::get("/x").with_header("Accept-Language", "zh-CN");
        assert!(request.has_header("accept-language"));
        assert_eq!(request.header("ACCEPT-LANGUAGE"), Some("zh-CN"));
        assert_eq!(request.header("x-other"), None);
    }

    #[test]
    fn own_api_urls_need_the_api_prefix_and_the_page_origin() {
        let page = PageOrigin {
            origin: "http://127.0.0.1:8080".into(),
        };
        let none = |_: &str| -> Option<(String, String)> { None };
        assert!(is_own_api_url("/api/config", &page, none));
        assert!(!is_own_api_url("/api", &page, none));
        assert!(!is_own_api_url("//127.0.0.1:8080/api/x", &page, none));
        assert!(!is_own_api_url("", &page, none));
        let same = |_: &str| Some(("http://127.0.0.1:8080".to_owned(), "/api/x".to_owned()));
        assert!(is_own_api_url("api/x", &page, same));
        let other = |_: &str| Some(("https://example.com".to_owned(), "/api/x".to_owned()));
        assert!(!is_own_api_url("https://example.com/api/x", &page, other));
        let static_path =
            |_: &str| Some(("http://127.0.0.1:8080".to_owned(), "/static/x".to_owned()));
        assert!(!is_own_api_url(
            "http://127.0.0.1:8080/static/x",
            &page,
            static_path
        ));
    }
}
