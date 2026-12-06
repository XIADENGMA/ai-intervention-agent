//! The Bark channel: a push to an iOS device through a Bark server.
//!
//! A push is one `POST` with a JSON body. The body holds the title, the text, the device key and
//! the options, in the order that the Python channel writes them, and the bytes must be the same
//! so that a Bark server (and a proxy in front of it) sees what it saw before. A request that
//! cannot connect is tried again three times, after 0, 0.5 and 1 second, as `httpx` does.
//!
//! A push that belongs to a task carries an `id`. When the task ends, a second request with the
//! same `id` and `delete=1` takes the notification off the phone. The ledger in
//! [`super::super::retract`] keeps the order right: a delete never goes out before the push that
//! it deletes has returned.

use std::collections::HashMap;
use std::error::Error as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HOST, HeaderMap, HeaderValue};
use serde_json::{Map, Value, json};
use tokio::sync::watch;
use tokio::time::Instant;
use tracing::{debug, error, info, warn};
use unicode_general_category::{GeneralCategory, get_general_category};

use super::{Delivery, NotificationProvider, ProviderError};
use crate::clock::Clock;
use crate::config::NotificationConfig;
use crate::notify::bark_options;
use crate::notify::httpx_url;
use crate::notify::models::{NotificationEvent, NotificationType};
use crate::notify::pyjson::{dumps_compact, truthy};
use crate::notify::pyrepr::str_value;
use crate::notify::retract::{RetractionLedger, Target, push_id};
use crate::notify::settings::SettingsHandle;
use crate::notify::template::{coerce_bark_format_value, render_bark_url_template};
use crate::notify::urls::{bark_url_is_loopback, is_acceptable_bark_click_url, quote_component};
use crate::pycompat::strip;

/// The `User-Agent` of every request.
pub const USER_AGENT: &str = "AI-Intervention-Agent";
/// How many times a connection that failed is tried again.
const CONNECT_RETRIES: usize = 3;
/// The first wait after a failed connect is zero, then this many seconds, doubling.
const BACKOFF_FACTOR: f64 = 0.5;
/// The most characters of an error text that are kept in a log or in the event.
const DETAIL_CHARS: usize = 800;
/// A delete that has a time limit waits at least this long for each request.
const MIN_RETRACT_TIMEOUT: Duration = Duration::from_millis(100);

/// Keys of the event metadata that never replace a field of the body.
const RESERVED_KEYS: [&str; 7] = [
    "title",
    "body",
    "device_key",
    "icon",
    "action",
    "url",
    "copy",
];

/// The scalar fields of the event metadata that go into the body.
const ALLOWED_METADATA_KEYS: [&str; 9] = [
    "group",
    "level",
    "badge",
    "autoCopy",
    "isArchive",
    "sound",
    "event",
    "count",
    "source",
];

const APNS_DEVICE_URL: &str = "https://api.push.apple.com/3/device/";

/// Cut the secrets out of an error text: the device token in an APNs address, a run of 32 or
/// more hex digits that stands alone as a word, and a bracketed token of 16 or more letters and
/// digits.
pub fn sanitize_error_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let text = redact_apns_device_urls(text);
    let text = redact_long_hex_words(&text);
    redact_bracket_tokens(&text)
}

/// `(https://api\.push\.apple\.com/3/device/)[0-9a-fA-F]{16,}` becomes the address and
/// `<redacted>`.
fn redact_apns_device_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(APNS_DEVICE_URL) {
        let after = start + APNS_DEVICE_URL.len();
        let digits = rest[after..]
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        if digits >= 16 {
            out.push_str(&rest[..after]);
            out.push_str("<redacted>");
            rest = &rest[after + digits..];
        } else {
            let step = rest[start..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&rest[..start + step]);
            rest = &rest[start + step..];
        }
    }
    out.push_str(rest);
    out
}

/// Python's `\w`: a letter, a digit of any kind, or an underscore.
fn is_word_char(c: char) -> bool {
    c == '_'
        || matches!(
            get_general_category(c),
            GeneralCategory::UppercaseLetter
                | GeneralCategory::LowercaseLetter
                | GeneralCategory::TitlecaseLetter
                | GeneralCategory::ModifierLetter
                | GeneralCategory::OtherLetter
                | GeneralCategory::DecimalNumber
                | GeneralCategory::LetterNumber
                | GeneralCategory::OtherNumber
        )
}

/// `\b[0-9a-fA-F]{32,}\b`. Word boundaries sit at both ends of the match, so only a whole word
/// qualifies: one that is made of hex digits alone and has 32 or more of them.
fn redact_long_hex_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word_start: Option<usize> = None;
    let flush = |out: &mut String, start: usize, end: usize| {
        let word = &text[start..end];
        if word.len() >= 32 && word.bytes().all(|b| b.is_ascii_hexdigit()) {
            out.push_str("<redacted_hex>");
        } else {
            out.push_str(word);
        }
    };
    for (index, c) in text.char_indices() {
        if is_word_char(c) {
            word_start.get_or_insert(index);
        } else {
            if let Some(start) = word_start.take() {
                flush(&mut out, start, index);
            }
            out.push(c);
        }
    }
    if let Some(start) = word_start {
        flush(&mut out, start, text.len());
    }
    out
}

/// `\[([A-Za-z0-9]{16,})\]` becomes `[<redacted_key>]`.
fn redact_bracket_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let token = rest[open + 1..]
            .bytes()
            .take_while(u8::is_ascii_alphanumeric)
            .count();
        let close = open + 1 + token;
        if token >= 16 && rest[close..].starts_with(']') {
            out.push_str(&rest[..open]);
            out.push_str("[<redacted_key>]");
            rest = &rest[close + 1..];
        } else {
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// What a Bark server answered.
#[derive(Debug)]
struct Answer {
    status: u16,
    content_type: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    /// `response.text`: the charset of `Content-Type` when it is one that is known here, else
    /// UTF-8, and a replacement character for a byte that does not decode.
    fn text(&self) -> String {
        let charset = self.content_type.as_deref().and_then(charset_of);
        match charset.as_deref() {
            Some("latin-1" | "latin1" | "iso-8859-1" | "iso8859-1" | "l1" | "8859") => {
                self.body.iter().map(|b| char::from(*b)).collect()
            }
            Some("ascii" | "us-ascii") => self
                .body
                .iter()
                .map(|b| {
                    if b.is_ascii() {
                        char::from(*b)
                    } else {
                        '\u{fffd}'
                    }
                })
                .collect(),
            _ => String::from_utf8_lossy(&self.body).into_owned(),
        }
    }

    /// `str(response.json())` when the body is JSON, else `response.text`.
    fn detail(&self) -> String {
        let body = self
            .body
            .strip_prefix(&[0xef, 0xbb, 0xbf])
            .unwrap_or(&self.body);
        match serde_json::from_slice::<Value>(body) {
            Ok(value) => str_value(&value),
            Err(_) => self.text(),
        }
    }
}

/// The `charset` parameter of a `Content-Type` value, lower case, without quotes.
fn charset_of(content_type: &str) -> Option<String> {
    content_type.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        if name.trim().eq_ignore_ascii_case("charset") {
            Some(value.trim().trim_matches('"').to_ascii_lowercase())
        } else {
            None
        }
    })
}

/// A request that did not give an answer.
#[derive(Debug)]
struct SendFailure {
    /// Whether the push may have reached the server. A request that could not connect, or that
    /// was refused before it was sent, cannot have.
    may_have_reached: bool,
    message: String,
}

impl SendFailure {
    fn never_sent(message: impl Into<String>) -> Self {
        Self {
            may_have_reached: false,
            message: message.into(),
        }
    }

    fn from_reqwest(error: &reqwest::Error) -> Self {
        let mut message = error.to_string();
        // reqwest writes the address after the kind of the failure: `error sending request for
        // url (…)`. The address of a Bark server often holds a secret: the device key as a path
        // segment, a token in the query, a password in the user info. httpx never names the
        // address in the text of a failure, so the log of the Python release holds no secret.
        // This one must hold none either, and `sanitize_error_text` cannot find a key of 22
        // letters in a path. The same text goes to the log file, the standard error of the Web
        // UI and the recent-logs route.
        if let Some(url) = error.url() {
            message = message.replace(&format!(" for url ({url})"), "");
        }
        let mut source = error.source();
        while let Some(cause) = source {
            message.push_str(": ");
            message.push_str(&cause.to_string());
            source = cause.source();
        }
        Self {
            may_have_reached: !(error.is_connect() || error.is_builder()),
            message,
        }
    }
}

/// Whether a push may be on the phone after the server answered with `status`.
///
/// A 2xx is an accepted push. A 5xx is not sure: Bark itself answers 500 when APNs fails, but a
/// reverse proxy in front of it answers 502 or 504 when the push already went on. 1xx, 3xx and
/// 4xx mean that the request was not handled. An extra delete costs little. A push that stays on
/// the phone for ever costs more.
fn status_may_have_reached(status: u16) -> bool {
    (200..300).contains(&status) || status >= 500
}

/// The seconds that a request may wait in each phase.
fn timeout_seconds(config: &NotificationConfig) -> u64 {
    u64::try_from(config.bark_timeout.max(1)).unwrap_or(1)
}

/// How long each request of a delete waits. Without a time limit it is `base`, which is
/// `bark_timeout`. With one it is that limit, never less than `MIN_RETRACT_TIMEOUT` and never
/// more than `base`. The cap wins when `base` is below the floor, which cannot happen because
/// `bark_timeout` is at least one second. Python: `min(seconds, max(timeout, 0.1))`.
fn retract_limit(base: Duration, requested: Option<Duration>) -> Duration {
    match requested {
        Some(requested) => base.min(requested.max(MIN_RETRACT_TIMEOUT)),
        None => base,
    }
}

/// The wait before retry number `retry` (counted from zero): `0, 0.5, 1.0` seconds.
fn retry_delay(retry: usize) -> Duration {
    if retry == 0 {
        return Duration::ZERO;
    }
    let power = i32::try_from(retry - 1).unwrap_or(i32::MAX);
    Duration::from_secs_f64(BACKOFF_FACTOR * 2f64.powi(power))
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The shared part of the channel. Background withdrawals own a handle to it.
struct Inner {
    settings: SettingsHandle,
    ledger: RetractionLedger,
    /// One client for each timeout, because a client holds its timeouts.
    clients: Mutex<HashMap<Duration, reqwest::Client>>,
    closed: AtomicBool,
    /// The withdrawals that run in the background. Each one holds the sender of its `watch` and
    /// removes itself when it ends.
    retractions: Mutex<IndexMap<u64, watch::Receiver<bool>>>,
    next_retraction: AtomicU64,
}

/// A push of a task that is on its way. If the future is dropped before the request returns,
/// the ledger must not wait for it for ever.
struct InFlight {
    inner: Arc<Inner>,
    task_id: String,
    target: Target,
    returned: bool,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if self.returned {
            return;
        }
        let owed = self.inner.ledger.finish(&self.task_id, &self.target, true);
        if owed.is_empty() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let inner = Arc::clone(&self.inner);
        let id = push_id(&self.task_id);
        runtime.spawn(async move {
            for target in owed {
                inner.delete_push(&target, &id, None).await;
            }
        });
    }
}

/// A background withdrawal on the list. Dropping it takes it off and wakes the waiters.
struct Registered {
    inner: Arc<Inner>,
    id: u64,
    done: watch::Sender<bool>,
}

impl Drop for Registered {
    fn drop(&mut self) {
        locked(&self.inner.retractions).shift_remove(&self.id);
        let _ = self.done.send(true);
    }
}

impl Inner {
    fn client(&self, timeout: Duration) -> Result<reqwest::Client, SendFailure> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(SendFailure {
                may_have_reached: true,
                message: "RuntimeError: Cannot send a request, as the client has been closed."
                    .to_owned(),
            });
        }
        let mut clients = locked(&self.clients);
        if let Some(client) = clients.get(&timeout) {
            return Ok(client.clone());
        }
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        // A proxy from the environment is never used: the push goes to `bark_url`. A redirect
        // is an answer, not a place to go.
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(timeout)
            .read_timeout(timeout)
            .user_agent(USER_AGENT)
            .default_headers(headers)
            .build()
            .map_err(|error| SendFailure::never_sent(format!("ClientBuilder: {error}")))?;
        clients.insert(timeout, client.clone());
        Ok(client)
    }

    /// `POST` `body` to `url`. A failed connect is tried again, as `httpx` does. Any other
    /// failure ends the request.
    async fn post(
        &self,
        url: &str,
        body: &Value,
        timeout: Duration,
    ) -> Result<Answer, SendFailure> {
        let target = httpx_url::parse(url)
            .map_err(|invalid| SendFailure::never_sent(format!("InvalidURL: {invalid}")))?;
        let destination = target.connect_url().map_err(|invalid| {
            SendFailure::never_sent(format!("UnsupportedProtocol: {invalid}"))
        })?;
        let client = self.client(timeout)?;
        let payload = dumps_compact(body);
        let host = HeaderValue::from_str(&target.netloc())
            .map_err(|error| SendFailure::never_sent(format!("InvalidURL: {error}")))?;
        let authorization = match target.basic_authorization() {
            Some(value) => Some(
                HeaderValue::from_str(&value)
                    .map_err(|error| SendFailure::never_sent(format!("InvalidURL: {error}")))?,
            ),
            None => None,
        };
        let mut retry = 0;
        loop {
            let mut request = client
                .post(destination.clone())
                .header(HOST, host.clone())
                .body(payload.clone());
            if let Some(value) = &authorization {
                request = request.header(AUTHORIZATION, value.clone());
            }
            match request.send().await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let content_type = response
                        .headers()
                        .get(CONTENT_TYPE)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned);
                    let body = response
                        .bytes()
                        .await
                        .map_err(|error| SendFailure::from_reqwest(&error))?;
                    return Ok(Answer {
                        status,
                        content_type,
                        body: body.to_vec(),
                    });
                }
                Err(error) if error.is_connect() && retry < CONNECT_RETRIES => {
                    let wait = retry_delay(retry);
                    retry += 1;
                    if !wait.is_zero() {
                        tokio::time::sleep(wait).await;
                    }
                }
                Err(error) => return Err(SendFailure::from_reqwest(&error)),
            }
        }
    }

    /// Judge an answer. A failure is logged with the secrets cut out. For a test push or in
    /// debug mode the status and the detail also go to the event, so that the settings page can
    /// show them.
    fn handle_response(
        config: &NotificationConfig,
        event: &NotificationEvent,
        answer: &Answer,
        patch: &mut Vec<(String, Value)>,
    ) -> bool {
        if (200..300).contains(&answer.status) {
            info!(event = %event.id, status = answer.status, "Bark push sent");
            return true;
        }
        let detail: String = sanitize_error_text(&answer.detail())
            .chars()
            .take(DETAIL_CHARS)
            .collect();
        let is_test_event = event.metadata.get("test").is_some_and(truthy);
        if config.debug || is_test_event {
            patch.push((
                "bark_error".to_owned(),
                json!({"status_code": answer.status, "detail": detail}),
            ));
        }
        error!(event = %event.id, status = answer.status, %detail, "Bark push failed");
        false
    }

    /// Send a silent delete for `push_id` to `target`. Never fails: `false` says that the
    /// server did not accept it. With `timeout`, each request waits no longer than that (and
    /// no longer than `bark_timeout`).
    async fn delete_push(&self, target: &Target, push_id: &str, timeout: Option<Duration>) -> bool {
        let config = self.settings.snapshot();
        let limit = retract_limit(Duration::from_secs(timeout_seconds(&config)), timeout);
        let body = json!({"device_key": target.device_key, "id": push_id, "delete": "1"});
        match self.post(&target.url, &body, limit).await {
            Err(failure) => {
                warn!(
                    reason = %sanitize_error_text(&failure.message),
                    "withdrawing a Bark push failed"
                );
                false
            }
            Ok(answer) if (200..300).contains(&answer.status) => {
                info!(%push_id, "Bark push withdrawn");
                true
            }
            Ok(answer) => {
                warn!(
                    status = answer.status,
                    "the Bark server refused the withdrawal"
                );
                false
            }
        }
    }

    async fn retract(&self, task_id: &str, timeout: Option<Duration>) -> bool {
        let owed = self.ledger.retract(task_id);
        let id = push_id(task_id);
        // Every target gets its request. The first success does not stop the others.
        let mut accepted = false;
        for target in owed {
            accepted |= self.delete_push(&target, &id, timeout).await;
        }
        accepted
    }

    /// Send the push of a task and write it into the ledger. The ledger decides what happens
    /// if the task ends before, during or after the request.
    async fn post_for_task(
        self: &Arc<Self>,
        task_id: &str,
        url: &str,
        body: &Map<String, Value>,
        event: &NotificationEvent,
        config: &NotificationConfig,
        patch: &mut Vec<(String, Value)>,
    ) -> bool {
        let device_key = body
            .get("device_key")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target = Target::new(url, device_key);
        if !self.ledger.begin(task_id, &target) {
            info!(task = task_id, event = %event.id, "the task has ended, so its Bark push is not sent");
            return true;
        }
        let mut in_flight = InFlight {
            inner: Arc::clone(self),
            task_id: task_id.to_owned(),
            target: target.clone(),
            returned: false,
        };
        let timeout = Duration::from_secs(timeout_seconds(config));
        let outcome = self.post(url, &Value::Object(body.clone()), timeout).await;
        let (reached, ok) = match &outcome {
            Ok(answer) => (
                status_may_have_reached(answer.status),
                Self::handle_response(config, event, answer, patch),
            ),
            Err(failure) => {
                log_failure(failure);
                (failure.may_have_reached, false)
            }
        };
        in_flight.returned = true;
        for owed in self.ledger.finish(task_id, &target, reached) {
            self.delete_push(&owed, &push_id(task_id), None).await;
        }
        ok
    }

    async fn deliver(self: &Arc<Self>, event: &NotificationEvent) -> Delivery {
        let config = self.settings.snapshot();
        if !config.bark_enabled {
            debug!("Bark is off");
            return Delivery::failed();
        }
        let Some((url, mut body)) = validated_payload(&config, event) else {
            return Delivery::failed();
        };

        apply_click_action(&config, &mut body, event);
        // The settings go in first, so the metadata of the event can replace them one by one.
        // Volume and markdown depend on the level and the bytes left after that.
        for (key, value) in bark_options::payload_options(config.as_ref()) {
            body.insert(key, value);
        }
        apply_metadata_fields(&mut body, event);
        let task = retractable_task(&config, event);
        if let Some(task_id) = &task {
            // The id is in the body before the byte budget is measured.
            body.insert("id".to_owned(), Value::from(push_id(task_id)));
        }
        bark_options::finish_payload(&mut body, config.as_ref(), Some(&event.metadata));

        let mut patch = Vec::new();
        let ok = match task {
            None => {
                let timeout = Duration::from_secs(timeout_seconds(&config));
                match self.post(&url, &Value::Object(body), timeout).await {
                    Ok(answer) => Self::handle_response(&config, event, &answer, &mut patch),
                    Err(failure) => {
                        log_failure(&failure);
                        false
                    }
                }
            }
            Some(task_id) => {
                self.post_for_task(&task_id, &url, &body, event, &config, &mut patch)
                    .await
            }
        };
        Delivery {
            ok,
            metadata: patch,
        }
    }
}

fn log_failure(failure: &SendFailure) {
    error!(reason = %sanitize_error_text(&failure.message), "Bark push could not be sent");
}

/// Check the settings and the text of the event. Return the push address and the first fields
/// of the body, or `None` after a log line that says which check failed.
fn validated_payload(
    config: &NotificationConfig,
    event: &NotificationEvent,
) -> Option<(String, Map<String, Value>)> {
    // A pasted address often ends in a blank or a line break. A blank would become
    // `POST /push%20` and a line break is no address at all.
    let bark_url = strip(&config.bark_url);
    if bark_url.is_empty() || config.bark_device_key.is_empty() {
        warn!("the Bark settings are not complete, so nothing is sent");
        return None;
    }
    let lower = bark_url.to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        error!("the Bark address does not start with http:// or https://");
        return None;
    }
    let device_key = strip(&config.bark_device_key);
    let title = strip(&event.title);
    let message = strip(&event.message);
    if device_key.is_empty() {
        error!("the Bark device key is blank");
        return None;
    }
    if title.is_empty() {
        warn!(event = %event.id, "the Bark title is blank, so nothing is sent");
        return None;
    }
    if message.is_empty() {
        warn!(event = %event.id, "the Bark message is blank, so nothing is sent");
        return None;
    }
    let mut body = Map::new();
    body.insert("title".to_owned(), Value::from(title));
    body.insert("body".to_owned(), Value::from(message));
    body.insert("device_key".to_owned(), Value::from(device_key));
    let icon = strip(&config.bark_icon);
    if !icon.is_empty() {
        body.insert("icon".to_owned(), Value::from(icon));
    }
    Some((bark_url.to_owned(), body))
}

/// Add what happens on a tap, as `bark_action` says: `url`, `copy`, or an address to open.
fn apply_click_action(
    config: &NotificationConfig,
    body: &mut Map<String, Value>,
    event: &NotificationEvent,
) {
    let action = strip(&config.bark_action);
    if action.is_empty() || action == "none" {
        return;
    }
    let lower = action.to_lowercase();
    if action == "url" {
        match click_url(config, event) {
            Some(url) => {
                body.insert("url".to_owned(), Value::from(url));
            }
            None => debug!(event = %event.id, "the action is url, but there is no usable link"),
        }
    } else if action == "copy" {
        let text = copy_text(event).unwrap_or_else(|| {
            body.get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        });
        body.insert("copy".to_owned(), Value::from(text));
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        if bark_url_is_loopback(action) {
            warn!("bark_action is a loopback address, so the url field is left out");
        } else {
            body.insert("url".to_owned(), Value::from(action));
        }
    } else {
        debug!(event = %event.id, "unknown bark_action, ignored");
    }
}

/// The link of the event comes first. If it has none that is usable, the template makes one.
fn click_url(config: &NotificationConfig, event: &NotificationEvent) -> Option<String> {
    click_url_from_event(event).or_else(|| click_url_from_template(config, event))
}

/// The first of `url`, `web_ui_url`, `action_url` and `link` in the metadata that is a link
/// and does not point to this machine.
fn click_url_from_event(event: &NotificationEvent) -> Option<String> {
    for key in ["url", "web_ui_url", "action_url", "link"] {
        let Some(Value::String(value)) = event.metadata.get(key) else {
            continue;
        };
        let candidate = strip(value);
        if candidate.is_empty() {
            continue;
        }
        if !is_acceptable_bark_click_url(candidate) {
            warn!(
                key,
                "a metadata value is not a usable link, so it is skipped"
            );
            continue;
        }
        if bark_url_is_loopback(candidate) {
            warn!(
                key,
                "a metadata link points to this machine, so it is skipped"
            );
            continue;
        }
        return Some(candidate.to_owned());
    }
    None
}

/// Render `bark_url_template`. It gives `None` unless the result is a link that is not on
/// this machine.
fn click_url_from_template(
    config: &NotificationConfig,
    event: &NotificationEvent,
) -> Option<String> {
    let template = config.bark_url_template.as_str();
    if template.is_empty() {
        return None;
    }
    let base_url = match event.metadata.get("base_url") {
        Some(Value::String(text)) => text.as_str(),
        _ => "",
    };
    let task_id = coerce_bark_format_value(event.metadata.get("task_id").unwrap_or(&Value::Null));
    let mut params = Map::new();
    // The task id is one part of the link. A `#`, `&` or blank in it would send the tap
    // somewhere else.
    params.insert("task_id".to_owned(), Value::from(quote_component(&task_id)));
    params.insert("event_id".to_owned(), Value::from(event.id.as_str()));
    params.insert(
        "base_url".to_owned(),
        Value::from(base_url.trim_end_matches('/')),
    );
    let rendered = render_bark_url_template(template, &params);

    if is_acceptable_bark_click_url(&rendered) {
        if bark_url_is_loopback(&rendered) {
            warn!(
                "the rendered bark_url_template points to this machine, so the url field is left out"
            );
            return None;
        }
        return Some(rendered);
    }
    if !rendered.is_empty() {
        let hint = if template.contains("{base_url}") && base_url.is_empty() {
            "; base_url is empty: set web_ui.external_base_url or turn on mDNS"
        } else {
            ""
        };
        // Python shows what the template came to, which is what a user needs to fix it.
        warn!(%rendered, "the rendered bark_url_template is not a link, so it is ignored{hint}");
    }
    None
}

/// The text to copy that the event names in `copy`, `copy_text` or `copyContent`.
fn copy_text(event: &NotificationEvent) -> Option<String> {
    ["copy", "copy_text", "copyContent"]
        .into_iter()
        .find_map(|key| match event.metadata.get(key) {
            Some(Value::String(value)) if !strip(value).is_empty() => Some(strip(value).to_owned()),
            _ => None,
        })
}

/// Merge the scalar fields of the event metadata that may go to the server.
fn apply_metadata_fields(body: &mut Map<String, Value>, event: &NotificationEvent) {
    for (key, value) in &event.metadata {
        if RESERVED_KEYS.contains(&key.as_str()) || !ALLOWED_METADATA_KEYS.contains(&key.as_str()) {
            continue;
        }
        if matches!(
            value,
            Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null
        ) {
            body.insert(key.clone(), value.clone());
        }
    }
}

/// The task whose end must withdraw this push: `bark_retract` is on, the event names a task,
/// and it is not a test push from the settings page (which belongs to no task).
fn retractable_task(config: &NotificationConfig, event: &NotificationEvent) -> Option<String> {
    if !config.bark_retract || event.metadata.get("test").is_some_and(truthy) {
        return None;
    }
    match event.metadata.get("task_id") {
        Some(Value::String(task_id)) if !task_id.is_empty() => Some(task_id.clone()),
        _ => None,
    }
}

/// The Bark channel.
pub struct BarkNotificationProvider {
    inner: Arc<Inner>,
}

impl BarkNotificationProvider {
    pub fn new(settings: SettingsHandle, clock: Arc<dyn Clock>) -> Self {
        Self {
            inner: Arc::new(Inner {
                settings,
                ledger: RetractionLedger::new(clock),
                clients: Mutex::new(HashMap::new()),
                closed: AtomicBool::new(false),
                retractions: Mutex::new(IndexMap::new()),
                next_retraction: AtomicU64::new(0),
            }),
        }
    }
}

impl NotificationProvider for BarkNotificationProvider {
    fn notification_type(&self) -> NotificationType {
        NotificationType::Bark
    }

    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(async move { Ok(self.inner.deliver(event).await) })
    }

    fn close(&self) {
        self.inner.closed.store(true, Ordering::SeqCst);
        locked(&self.inner.clients).clear();
    }

    fn retract_in_background(&self, task_id: &str) -> Result<(), ProviderError> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|error| ProviderError {
            type_name: "RuntimeError".to_owned(),
            message: error.to_string(),
        })?;
        let inner = Arc::clone(&self.inner);
        let task_id = task_id.to_owned();
        let id = inner.next_retraction.fetch_add(1, Ordering::SeqCst);
        let (done, waiting) = watch::channel(false);
        locked(&inner.retractions).insert(id, waiting);
        let registered = Registered {
            inner: Arc::clone(&inner),
            id,
            done,
        };
        runtime.spawn(async move {
            let _registered = registered;
            inner.retract(&task_id, None).await;
        });
        Ok(())
    }

    fn retract<'a>(&'a self, task_id: &'a str, timeout: Option<Duration>) -> BoxFuture<'a, bool> {
        Box::pin(self.inner.retract(task_id, timeout))
    }

    fn wait_for_retractions(&self, timeout: Duration) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let now = Instant::now();
            let deadline = now
                .checked_add(timeout)
                .unwrap_or_else(|| now + Duration::from_secs(365 * 24 * 3600));
            loop {
                let running: Vec<watch::Receiver<bool>> =
                    locked(&self.inner.retractions).values().cloned().collect();
                if running.is_empty() {
                    return true;
                }
                for mut worker in running {
                    let now = Instant::now();
                    if now >= deadline {
                        // The ones still running are waited for this once. The next call
                        // does not wait for them again.
                        locked(&self.inner.retractions).clear();
                        return false;
                    }
                    let _ =
                        tokio::time::timeout(deadline - now, worker.wait_for(|done| *done)).await;
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn the_floor_of_a_time_limit_is_100_ms_as_in_python() {
        assert_eq!(MIN_RETRACT_TIMEOUT, ms(100));
    }

    #[test]
    fn a_delete_without_a_time_limit_waits_for_bark_timeout() {
        assert_eq!(retract_limit(Duration::from_secs(10), None), ms(10_000));
    }

    #[test]
    fn a_time_limit_below_the_floor_is_lifted_to_it() {
        let base = Duration::from_secs(10);
        for requested in [ms(0), ms(1), ms(50), ms(99)] {
            assert_eq!(
                retract_limit(base, Some(requested)),
                ms(100),
                "{requested:?}"
            );
        }
    }

    #[test]
    fn a_time_limit_from_the_floor_up_is_kept_and_bark_timeout_caps_it() {
        let base = Duration::from_secs(3);
        assert_eq!(retract_limit(base, Some(ms(100))), ms(100));
        assert_eq!(retract_limit(base, Some(ms(101))), ms(101));
        assert_eq!(retract_limit(base, Some(ms(2_999))), ms(2_999));
        assert_eq!(retract_limit(base, Some(ms(3_000))), base);
        assert_eq!(retract_limit(base, Some(Duration::from_secs(60))), base);
    }

    #[test]
    fn the_floor_lifts_a_time_limit_and_never_bark_timeout() {
        // A `bark_timeout` below the floor cannot happen: it is at least one second. If it did, the
        // cap would still win, because Python lifts the limit first and caps it after.
        let base = ms(50);
        assert_eq!(retract_limit(base, None), ms(50));
        for requested in [ms(0), ms(70), ms(500)] {
            assert_eq!(
                retract_limit(base, Some(requested)),
                ms(50),
                "{requested:?}"
            );
        }
    }
}
