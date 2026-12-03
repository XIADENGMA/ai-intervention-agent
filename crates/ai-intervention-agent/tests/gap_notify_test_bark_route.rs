//! Mirrors of the tests of `POST /api/test-bark`, run against the route of the crate in process.
//!
//! Python locks, by file:
//!
//! - `test_write_routes_unusable_values_r797.py`, `TestTestBarkRoute` (36 cases).
//! - `test_bark_url_whitespace_r823.py`, `TestTheTestButtonOfTheSettingsPage` (10 cases).
//! - `test_test_bark_aiia_test_sentinel_r63a.py`, `TestTestBarkUrlTemplateAppendsSentinel`
//!   (4 cases). The other four cases of that file read the source of a JS file.
//! - `test_test_bark_closes_its_provider_r909.py` (10 of 12 cases). Two cases make the provider
//!   raise or make the event fail to build. The Bark provider of the port has no such path: its
//!   `send` returns a `Delivery` for every failure, and the event is built from fixed values.
//! - `test_blank_bark_url_means_the_default_on_both_pages_r1093.py`, `TestTheServerKeepsWhatItIsGiven`
//!   (4 cases).
//!
//! The Python tests replace the provider class with a mock and read what the route handed to it.
//! A Rust route builds its provider inside, so these tests start a stand-in Bark server and read
//! what reached it. Each test says which Python tests it mirrors.

mod gap_notify_support;

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ai_intervention_agent::config::sections::section_defaults;
use ai_intervention_agent::web::routes::notify::bark_test::provider_config;
use aiia_contract::fake_bark::{FakeBark, Reply};
use gap_notify_support::Rig;
use serde_json::{Map, Value, json};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const TEST_BARK: &str = "/api/test-bark";
const UPDATE: &str = "/api/update-notification-config";
const GET: &str = "/api/get-notification-config";

const DEFAULT_URL: &str = "https://api.day.app/push";
const DEFAULT_TEMPLATE: &str = "{base_url}/?task_id={task_id}";

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("an object was expected, got {other}"),
    }
}

fn stand_in() -> FakeBark {
    FakeBark::start(Vec::new()).expect("a capture server")
}

fn push_url(server: &FakeBark) -> String {
    format!("{}/push", server.base_url())
}

/// An answer of a Bark server that refuses the push with a reason.
fn refusal(status: u16, message: &str) -> Reply {
    Reply {
        status,
        content_type: Some("application/json".to_owned()),
        body: json!({"code": status, "message": message}).to_string(),
        delay_ms: 0,
        abort: false,
    }
}

/// Values of JSON types that are no text.
fn not_text() -> Vec<Value> {
    vec![
        json!(5),
        json!(1.5),
        json!(-1),
        json!(true),
        json!([1]),
        json!(["a"]),
        json!({"a": 1}),
    ]
}

fn push_body(server: &FakeBark, index: usize) -> Value {
    let seen = server.wait_for(index + 1, Duration::from_secs(10));
    serde_json::from_str(&seen[index].body).expect("a JSON push")
}

// r797: the route turns a caller's mistake into a 400 and a failed send into a 500.

/// `TestTestBarkRoute::test_a_field_that_is_not_text_is_a_400_before_any_provider_exists`:
/// four fields times seven values. The address of the stand-in is in each request, so a route
/// that went on would show in the log of the server. Python asserts that the provider class was
/// not called.
#[tokio::test]
async fn a_field_that_is_not_text_is_a_400_before_any_provider_exists() {
    let server = stand_in();
    for field in ["bark_device_key", "bark_url", "bark_icon", "bark_action"] {
        for bad in not_text() {
            let rig = Rig::in_memory();
            let mut body = object(json!({
                "bark_device_key": "key",
                "bark_url": push_url(&server),
            }));
            body.insert(field.to_owned(), bad.clone());
            let answer = rig.post(TEST_BARK, &Value::Object(body)).await;
            let what = format!("{field}={bad}");
            assert_eq!(answer.status, 400, "{what}: {}", answer.text);
            let payload = answer.json();
            assert_eq!(payload["status"], json!("error"), "{what}");
            assert_eq!(payload["error"], json!("invalid_value"), "{what}");
            assert_eq!(payload["fields"], json!([field]), "{what}");
            let message = payload["message"].as_str().unwrap_or_default();
            assert!(message.contains(field), "{what}: {message}");
        }
    }
    assert!(server.seen().is_empty(), "nothing is sent");
}

/// `test_a_request_with_text_fields_still_reaches_the_provider`.
#[tokio::test]
async fn a_request_with_text_fields_still_reaches_the_provider() {
    let server = stand_in();
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            TEST_BARK,
            &json!({
                "bark_url": push_url(&server),
                "bark_device_key": "device-key",
                "bark_icon": "https://example/icon.png",
                "bark_action": "none",
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let body = push_body(&server, 0);
    assert_eq!(server.seen().len(), 1);
    assert_eq!(body["device_key"], json!("device-key"));
    assert_eq!(body["icon"], json!("https://example/icon.png"));
}

/// `test_a_missing_device_key_is_still_a_400`: six kinds of empty.
#[tokio::test]
async fn a_missing_device_key_is_still_a_400() {
    let server = stand_in();
    for empty in [
        json!(null),
        json!(""),
        json!(false),
        json!(0),
        json!([]),
        json!({}),
    ] {
        let rig = Rig::in_memory();
        let answer = rig
            .post(
                TEST_BARK,
                &json!({"bark_device_key": empty, "bark_url": push_url(&server)}),
            )
            .await;
        assert_eq!(answer.status, 400, "{empty}: {}", answer.text);
    }
    assert!(server.seen().is_empty(), "nothing is sent");
}

/// `test_a_failed_send_is_still_reported_as_one`: the refusal is about the request, and a send
/// that fails stays a 500.
#[tokio::test]
async fn a_failed_send_is_still_reported_as_one() {
    let server = FakeBark::start(vec![refusal(500, "the server said no")]).expect("a server");
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            TEST_BARK,
            &json!({"bark_device_key": "device-key", "bark_url": push_url(&server)}),
        )
        .await;
    assert_eq!(answer.status, 500, "{}", answer.text);
    assert_eq!(answer.json()["status"], json!("error"));
}

// r823: the test button with blanks around the address and an empty key.

/// `test_it_succeeds_with_blanks_around_the_address`: four paddings.
#[tokio::test]
async fn the_test_button_succeeds_with_blanks_around_the_address() {
    for padding in ["{u} ", " {u}", "{u}\n", "\t{u}  "] {
        let server = stand_in();
        let rig = Rig::in_memory();
        let answer = rig
            .post(
                TEST_BARK,
                &json!({
                    "bark_device_key": "KEY123",
                    "bark_url": padding.replace("{u}", &push_url(&server)),
                }),
            )
            .await;
        assert_eq!(answer.status, 200, "{padding:?}: {}", answer.text);
        assert_eq!(answer.json()["status"], json!("success"), "{padding:?}");
        let seen = server.wait_for(1, Duration::from_secs(10));
        let paths: Vec<&str> = seen.iter().map(|request| request.path.as_str()).collect();
        assert_eq!(paths, ["/push"], "{padding:?}");
    }
}

/// `test_a_key_of_blanks_is_an_empty_key_not_a_failed_send`,
/// `test_every_kind_of_empty_key_is_the_same_400`: `null` counts as absent for the check "is it
/// text" and must reach the answer that asks for the key.
#[tokio::test]
async fn every_kind_of_empty_key_is_the_same_400() {
    let server = stand_in();
    for empty in [
        json!(" \t\n"),
        json!(null),
        json!(""),
        json!(" "),
        json!("\n\t "),
    ] {
        let rig = Rig::in_memory();
        let answer = rig
            .post(
                TEST_BARK,
                &json!({"bark_device_key": empty, "bark_url": push_url(&server)}),
            )
            .await;
        assert_eq!(answer.status, 400, "{empty}: {}", answer.text);
        assert_eq!(answer.json()["status"], json!("error"), "{empty}");
    }
    assert!(server.seen().is_empty(), "nothing is sent");
}

/// `test_the_icon_with_blanks_is_sent_clean`.
#[tokio::test]
async fn the_icon_with_blanks_is_sent_clean() {
    let server = stand_in();
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            TEST_BARK,
            &json!({
                "bark_device_key": "KEY123",
                "bark_url": push_url(&server),
                "bark_icon": " https://example.test/icon.png\n",
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(
        push_body(&server, 0)["icon"],
        json!("https://example.test/icon.png")
    );
}

// r63a: the click link of a test push ends with `aiia_test=1`.

/// A rig whose Web UI has an address that another device can open. A click link that names a
/// loopback address is left out of the push, so the template shows on the wire only with this.
fn rig_with_an_outside_address() -> Rig {
    let rig = Rig::in_memory();
    rig.set_section(
        "web_ui",
        &json!({"external_base_url": "https://aiia.example.test"}),
    );
    rig
}

/// Press the test button with a template and read the click link of the push. `None` when the
/// push has no link.
async fn click_link_for(template: &str) -> Option<String> {
    let server = stand_in();
    let rig = rig_with_an_outside_address();
    let answer = rig
        .post(
            TEST_BARK,
            &json!({
                "bark_device_key": "k",
                "bark_url": push_url(&server),
                "bark_action": "url",
                "bark_url_template": template,
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    push_body(&server, 0)["url"].as_str().map(str::to_owned)
}

/// `test_default_template_gets_sentinel_query_appended`.
#[tokio::test]
async fn the_default_template_gets_the_sentinel_query_appended() {
    let link = click_link_for(DEFAULT_TEMPLATE).await.expect("a link");
    assert!(link.ends_with("aiia_test=1"), "{link}");
    assert!(link.contains('?'), "{link}");
    assert_eq!(
        link,
        "https://aiia.example.test/?task_id=test-task-id&aiia_test=1"
    );
}

/// `test_template_without_query_string_uses_question_mark`: the sentinel starts the query.
#[tokio::test]
async fn a_template_without_a_query_string_gets_a_question_mark() {
    let link = click_link_for("{base_url}/tasks").await.expect("a link");
    assert!(link.ends_with("?aiia_test=1"), "{link}");
    assert_eq!(link, "https://aiia.example.test/tasks?aiia_test=1");
}

/// `test_idempotent_when_template_already_has_sentinel`: one `aiia_test=` and no more.
#[tokio::test]
async fn a_template_that_has_the_sentinel_does_not_get_a_second() {
    let link = click_link_for("{base_url}/?aiia_test=1&task_id={task_id}")
        .await
        .expect("a link");
    assert_eq!(link.matches("aiia_test=").count(), 1, "{link}");
}

/// `test_empty_template_does_not_get_sentinel`: no link at all, so nothing to mark.
#[tokio::test]
async fn an_empty_template_does_not_get_the_sentinel() {
    assert_eq!(click_link_for("").await, None);
}

// r1093: what the server does with a blank address and a blank template.

/// `test_the_defaults_the_server_declares_are_blank_for_the_address`: the section has an empty
/// address and the default template, and so has the default config file.
#[test]
fn the_defaults_the_server_declares_are_blank_for_the_address() {
    let section = section_defaults("notification").expect("the notification section");
    assert_eq!(section["bark_url"], json!(""));
    assert_eq!(section["bark_url_template"], json!(DEFAULT_TEMPLATE));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let toml = std::fs::read_to_string(root.join("config.toml.default")).expect("the default file");
    assert!(
        toml.lines().any(|line| line == r#"bark_url = """#),
        "the default file has a blank address"
    );
    assert!(
        toml.contains(&format!("bark_url_template = \"{DEFAULT_TEMPLATE}\"")),
        "the default file has the default template"
    );
}

/// `test_the_rest_route_stores_a_blank_address_and_template_as_blank`: the route keeps what it
/// is given, and the read route gives it back.
#[tokio::test]
async fn the_rest_route_stores_a_blank_address_and_template_as_blank() {
    let rig = Rig::in_memory();
    let before = rig.get(GET).await.json();
    assert_eq!(before["config"]["bark_url"], json!(""));
    let answer = rig
        .post(UPDATE, &json!({"barkUrl": "", "barkUrlTemplate": ""}))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let stored = rig.get(GET).await.json();
    assert_eq!(stored["config"]["bark_url"], json!(""));
    assert_eq!(stored["config"]["bark_url_template"], json!(""));
}

/// `test_test_bark_takes_the_default_address_only_for_an_absent_key`: the test route fills in the
/// address of day.app when the key is absent. Python reads the config that the route hands to the
/// provider, and so does this test.
#[test]
fn the_test_route_takes_the_default_address_only_for_an_absent_key() {
    let config =
        provider_config(&object(json!({"bark_device_key": "KEY"}))).expect("the request is usable");
    assert_eq!(config.bark_url, DEFAULT_URL);
}

/// `test_test_bark_cannot_send_with_an_explicit_empty_address`: an address that is there and
/// empty is no address, and the answer says that the send failed.
#[tokio::test]
async fn the_test_route_cannot_send_with_an_explicit_empty_address() {
    let config = provider_config(&object(json!({"bark_device_key": "KEY", "bark_url": ""})))
        .expect("the request is usable");
    assert_eq!(
        config.bark_url, "",
        "the route does not fill the address in"
    );
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            TEST_BARK,
            &json!({"bark_device_key": "KEY", "bark_url": ""}),
        )
        .await;
    assert_eq!(answer.status, 500, "{}", answer.text);
    assert_eq!(answer.json()["status"], json!("error"));
}

// r909: the provider of a press is closed whatever became of the push.

/// A Bark stand-in that keeps a connection open between requests, as an HTTP/1.1 server does,
/// and counts the connections that were opened and the ones that have ended. The client must
/// end its own connection: that is what `close` is for.
struct KeepAlive {
    port: u16,
    opened: Arc<AtomicUsize>,
    ended: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<(String, Value)>>>,
    stop: Arc<AtomicBool>,
}

impl KeepAlive {
    fn start(status: u16, answer: &Value) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let server = Self {
            port,
            opened: Arc::default(),
            ended: Arc::default(),
            requests: Arc::default(),
            stop: Arc::default(),
        };
        let (opened, ended) = (Arc::clone(&server.opened), Arc::clone(&server.ended));
        let (requests, stop) = (Arc::clone(&server.requests), Arc::clone(&server.stop));
        let answer = answer.to_string();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (opened, ended) = (Arc::clone(&opened), Arc::clone(&ended));
                let (requests, answer) = (Arc::clone(&requests), answer.clone());
                std::thread::spawn(move || {
                    opened.fetch_add(1, Ordering::SeqCst);
                    serve(stream, status, &answer, &requests);
                    ended.fetch_add(1, Ordering::SeqCst);
                });
            }
        });
        server
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/push", self.port)
    }

    fn opened(&self) -> usize {
        self.opened.load(Ordering::SeqCst)
    }

    fn open_now(&self) -> usize {
        self.opened()
            .saturating_sub(self.ended.load(Ordering::SeqCst))
    }

    fn paths(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        requests.iter().map(|(path, _)| path.clone()).collect()
    }

    fn first_body(&self) -> Value {
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        requests
            .first()
            .map(|(_, body)| body.clone())
            .expect("a request")
    }

    /// `wait_until_every_connection_has_ended`. The wait is async so that the runtime of the
    /// test keeps driving the tasks of the client that close the connections.
    async fn every_connection_has_ended(&self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while self.open_now() > 0 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.open_now() == 0
    }
}

impl Drop for KeepAlive {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(TcpStream::connect(("127.0.0.1", self.port)));
    }
}

/// Read requests from one connection and answer each, until the client ends it.
fn serve(mut stream: TcpStream, status: u16, answer: &str, requests: &Mutex<Vec<(String, Value)>>) {
    drop(stream.set_read_timeout(Some(Duration::from_secs(10))));
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        let Some(head_end) = fill_until_head_ends(&mut stream, &mut buffer) else {
            return;
        };
        let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
        let path = head
            .lines()
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .unwrap_or_default()
            .to_owned();
        let length = head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let body_start = head_end + 4;
        while buffer.len() < body_start + length {
            let mut chunk = [0u8; 4096];
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(count) => buffer.extend_from_slice(&chunk[..count]),
            }
        }
        let body: Value =
            serde_json::from_slice(&buffer[body_start..body_start + length]).unwrap_or(Value::Null);
        buffer.drain(..body_start + length);
        requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((path, body));
        let reply = format!(
            "HTTP/1.1 {status} Reply\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}",
            answer.len()
        );
        if stream.write_all(reply.as_bytes()).is_err() {
            return;
        }
    }
}

/// Read until the head of a request is complete. `None` when the client ended the connection.
fn fill_until_head_ends(stream: &mut TcpStream, buffer: &mut Vec<u8>) -> Option<usize> {
    loop {
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            return Some(position);
        }
        let mut chunk = [0u8; 4096];
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

fn success_answer() -> Value {
    json!({"code": 200, "message": "success"})
}

/// Press the test button of a rig that is new, with the usual fields and some more.
async fn press(rig: &Rig, bark_url: &str, more: Value) -> gap_notify_support::Answer {
    let mut body = object(json!({
        "bark_url": bark_url,
        "bark_device_key": "KEY123",
        "bark_action": "none",
    }));
    body.extend(object(more));
    rig.post(TEST_BARK, &Value::Object(body)).await
}

/// `TestTheClientOfEveryPressIsClosed::test_after_a_push_that_goes_through`.
#[tokio::test]
async fn the_connection_ends_after_a_push_that_goes_through() {
    let server = KeepAlive::start(200, &success_answer());
    let answer = press(&Rig::in_memory(), &server.url(), json!({})).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(server.paths(), ["/push"]);
    assert_eq!(server.opened(), 1);
    assert!(server.every_connection_has_ended().await);
}

/// `test_after_a_push_the_server_refuses_with_a_reason`, and
/// `TestTheAnswerIsStillTheSame::test_a_refusal_with_a_reason_is_a_500_that_carries_the_reason`.
#[tokio::test]
async fn the_connection_ends_after_a_push_the_server_refuses_and_the_reason_is_in_the_answer() {
    let server = KeepAlive::start(
        500,
        &json!({"code": 500, "message": "device key is invalid"}),
    );
    let answer = press(&Rig::in_memory(), &server.url(), json!({})).await;
    assert_eq!(answer.status, 500, "{}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("error"));
    let message = body["message"].as_str().unwrap_or_default();
    assert!(message.contains("(HTTP 500)"), "{message}");
    assert!(message.contains("device key is invalid"), "{message}");
    assert!(server.every_connection_has_ended().await);
}

/// `test_after_a_push_that_is_rejected_before_anything_leaves`, and
/// `test_an_address_that_is_not_http_is_a_500_and_nothing_is_sent`.
#[tokio::test]
async fn an_address_that_is_not_http_is_a_500_and_no_connection_is_opened() {
    let server = KeepAlive::start(200, &success_answer());
    let answer = press(&Rig::in_memory(), "ftp://bark.test/push", json!({})).await;
    assert_eq!(answer.status, 500, "{}", answer.text);
    assert_eq!(answer.json()["status"], json!("error"));
    assert_eq!(server.opened(), 0);
    assert!(server.paths().is_empty());
}

/// `test_every_press_has_a_client_of_its_own_and_closes_it`,
/// `test_the_server_sees_the_connection_end_without_the_garbage_collector`: three presses open
/// three connections, and all three end. A Rust value is dropped when it goes out of scope, so
/// the second Python test needs no separate case.
#[tokio::test]
async fn every_press_has_a_connection_of_its_own_and_ends_it() {
    let server = KeepAlive::start(200, &success_answer());
    let rig = Rig::in_memory();
    for _ in 0..3 {
        let answer = press(&rig, &server.url(), json!({})).await;
        assert_eq!(answer.status, 200, "{}", answer.text);
    }
    assert_eq!(server.opened(), 3);
    assert!(server.every_connection_has_ended().await);
}

/// What a layer saw: the events at `ERROR`.
#[derive(Clone, Default)]
struct Errors(Arc<Mutex<Vec<String>>>);

impl<S: Subscriber> Layer<S> for Errors {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event.metadata().target().to_owned());
        }
    }
}

/// `test_a_push_that_goes_through_is_a_200_with_the_body_of_the_test`: the answer, the body of
/// the push, and no line at `ERROR` in the log of the route.
#[tokio::test]
async fn a_push_that_goes_through_is_a_200_with_the_body_of_the_test() {
    let errors = Errors::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(errors.clone()));
    let server = KeepAlive::start(200, &success_answer());
    let answer = press(&Rig::in_memory(), &server.url(), json!({})).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(answer.json()["status"], json!("success"));
    assert_eq!(server.paths(), ["/push"]);
    let body = server.first_body();
    assert_eq!(body["device_key"], json!("KEY123"));
    assert!(
        body["title"]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty())
    );
    assert!(
        body["body"]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty())
    );
    let lines = errors.0.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(lines.is_empty(), "error lines: {lines:?}");
}

/// `test_a_key_of_blanks_is_a_400_and_no_provider_is_built`.
#[tokio::test]
async fn a_key_of_blanks_is_a_400_and_no_connection_is_opened() {
    let server = KeepAlive::start(200, &success_answer());
    let answer = press(
        &Rig::in_memory(),
        &server.url(),
        json!({"bark_device_key": "   "}),
    )
    .await;
    assert_eq!(answer.status, 400, "{}", answer.text);
    assert_eq!(server.opened(), 0);
}

/// `test_a_field_that_is_not_text_is_a_400_and_no_provider_is_built`.
#[tokio::test]
async fn a_field_that_is_not_text_is_a_400_and_no_connection_is_opened() {
    let server = KeepAlive::start(200, &success_answer());
    let answer = press(&Rig::in_memory(), &server.url(), json!({"bark_icon": 5})).await;
    assert_eq!(answer.status, 400, "{}", answer.text);
    assert_eq!(answer.json()["error"], json!("invalid_value"));
    assert_eq!(server.opened(), 0);
}
