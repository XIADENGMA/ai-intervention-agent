//! Mirrors of `tests/test_bark_url_whitespace_r823.py` that run against the provider, the
//! settings of the notifier and the settings route. The cases of the test button are in
//! `gap_notify_test_bark_route.rs`.
//!
//! The Python provider tests hand it a plain object with no model behind it, so the provider
//! has to trim by itself. A Rust provider reads its settings from a handle that runs the
//! validators of the model on every value it stores, so a blank is gone before the provider sees
//! it, and the provider trims once more. What both languages promise is the same: a stray blank
//! or a line break never reaches the wire, the scheme is not case sensitive, and the rest of
//! the address is sent as typed. The tests below check that on the wire.
//!
//! The Python model tests construct and assign a pydantic model. The doors of a Rust value are
//! the section reader of the config file, the validators that the manager runs on a change, and
//! serde for a value that is no text.

mod gap_notify_support;

use std::net::TcpListener;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::fake_bark::{FakeBark, Reply};
use gap_notify_support::Rig;
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const UPDATE: &str = "/api/update-notification-config";

fn stand_in(replies: Vec<Reply>) -> FakeBark {
    FakeBark::start(replies).expect("a capture server")
}

/// What a Bark server says to a path it does not know.
fn page_not_found() -> Reply {
    Reply {
        status: 404,
        content_type: Some("application/json".to_owned()),
        body: r#"{"code":404,"message":"page not found"}"#.to_owned(),
        delay_ms: 0,
        abort: false,
    }
}

fn url_of(server: &FakeBark, path: &str) -> String {
    format!("{}{path}", server.base_url())
}

/// `PlainConfig` of the Python test: Bark is on, the key is `KEY123`, no icon, no click action.
fn config(url: &str) -> NotificationConfig {
    NotificationConfig {
        bark_enabled: true,
        bark_url: url.to_owned(),
        bark_device_key: "KEY123".to_owned(),
        bark_icon: String::new(),
        bark_action: "none".to_owned(),
        bark_url_template: String::new(),
        ..NotificationConfig::default()
    }
}

fn event() -> NotificationEvent {
    let mut event = NotificationEvent::new(
        "r823",
        "Title",
        "Message",
        NotificationTrigger::Immediate,
        1_700_000_000.0,
    );
    event.types = vec![NotificationType::Bark];
    event
}

/// `_send`: one provider, one push, the provider closed.
async fn send(config: NotificationConfig) -> bool {
    let provider =
        BarkNotificationProvider::new(SettingsHandle::new(config), Arc::new(SystemClock::new()));
    let delivery = provider.send(&event()).await.expect("the channel answers");
    provider.close();
    delivery.ok
}

fn paths(server: &FakeBark) -> Vec<String> {
    server.seen().into_iter().map(|seen| seen.path).collect()
}

fn pushed(server: &FakeBark, index: usize) -> Value {
    let seen = server.wait_for(index + 1, Duration::from_secs(10));
    serde_json::from_str(&seen[index].body).expect("a JSON push")
}

// An address with blanks around it is sent to the address that was meant.

/// `TestAnAddressWithBlanksAroundItIsSent::test_the_request_goes_to_the_address_that_was_meant`:
/// six paddings.
#[tokio::test]
async fn the_request_goes_to_the_address_that_was_meant() {
    for padding in [
        "{u} ",
        " {u}",
        "{u}\n",
        "{u}\r\n",
        "\t{u}\t",
        "  \n {u} \t ",
    ] {
        let server = stand_in(Vec::new());
        let url = padding.replace("{u}", &url_of(&server, "/push"));
        assert!(send(config(&url)).await, "{padding:?}");
        assert_eq!(paths(&server), ["/push"], "{padding:?}");
    }
}

/// `test_the_body_is_the_same_as_for_a_clean_address`.
#[tokio::test]
async fn the_body_is_the_same_as_for_a_clean_address() {
    let server = stand_in(Vec::new());
    let clean = url_of(&server, "/push");
    assert!(send(config(&clean)).await);
    assert!(send(config(&format!("  {clean}\n"))).await);
    let (first, second) = (pushed(&server, 0), pushed(&server, 1));
    assert_eq!(second, first);
    assert_eq!(first["device_key"], json!("KEY123"));
    assert_eq!(first["title"], json!("Title"));
}

/// `test_a_query_string_survives_and_only_the_ends_are_trimmed`.
#[tokio::test]
async fn a_query_string_survives_and_only_the_ends_are_trimmed() {
    let server = stand_in(vec![page_not_found()]);
    send(config(&format!(
        " {} ",
        url_of(&server, "/push?group=aiia")
    )))
    .await;
    assert_eq!(paths(&server), ["/push?group=aiia"]);
}

/// `test_a_blank_inside_the_address_is_left_to_the_http_library`.
#[tokio::test]
async fn a_blank_inside_the_address_is_left_to_the_http_library() {
    let server = stand_in(vec![page_not_found()]);
    let url = url_of(&server, "/push?group=my group");
    send(config(&format!("  {url}\n"))).await;
    assert_eq!(paths(&server), ["/push?group=my%20group"]);
}

/// `test_a_trailing_slash_and_a_missing_path_are_not_rewritten`: the server knows `/push` only.
#[tokio::test]
async fn a_trailing_slash_and_a_missing_path_are_not_rewritten() {
    let server = stand_in(vec![page_not_found(), page_not_found(), page_not_found()]);
    assert!(!send(config(&url_of(&server, "/push/"))).await);
    assert!(!send(config(&format!("http://127.0.0.1:{}", server.port()))).await);
    // A path is case sensitive: only the ends and the scheme are looked at.
    assert!(!send(config(&url_of(&server, "/PuSh"))).await);
    assert_eq!(paths(&server), ["/push/", "/", "/PuSh"]);
}

// The scheme is not case sensitive.

/// `TestTheSchemeIsNotCaseSensitive::test_an_upper_case_http_scheme_is_sent`.
#[tokio::test]
async fn an_upper_case_http_scheme_is_sent() {
    for scheme in ["HTTP", "Http", "hTTp"] {
        let server = stand_in(Vec::new());
        let url = url_of(&server, "/push").replacen("http", scheme, 1);
        assert!(url.starts_with(&format!("{scheme}://")), "{url}");
        assert!(send(config(&url)).await, "{scheme}");
        assert_eq!(paths(&server), ["/push"], "{scheme}");
    }
}

/// A listener that counts the connections that arrive and says nothing.
struct Listener {
    port: u16,
    arrived: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Listener {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let (arrived, stop) = (
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let (count, halt) = (Arc::clone(&arrived), Arc::clone(&stop));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if halt.load(Ordering::SeqCst) {
                    break;
                }
                if stream.is_ok() {
                    count.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        Self {
            port,
            arrived,
            stop,
        }
    }

    async fn connections(&self, at_least: usize) -> usize {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.arrived.load(Ordering::SeqCst) < at_least && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.arrived.load(Ordering::SeqCst)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(TcpStream::connect(("127.0.0.1", self.port)));
    }
}

/// `test_the_https_check_ignores_case_too`. Python stubs the session and reads the address that
/// the provider would post to. A Rust provider has no stub to read, and a TLS server is more
/// than the test needs. The check that passes is the one that lets the provider try: an
/// `HTTPS` address opens a connection, and an `ftp` address on the same port does not.
#[tokio::test]
async fn the_https_check_ignores_case_too() {
    let listener = Listener::start();
    let refused = format!("ftp://127.0.0.1:{}/push", listener.port);
    assert!(!send(config(&refused)).await);
    assert_eq!(
        listener.connections(1).await,
        0,
        "an ftp address is refused"
    );

    let accepted = format!("HTTPS://127.0.0.1:{}/push", listener.port);
    assert!(
        !send(config(&accepted)).await,
        "the handshake cannot finish"
    );
    assert!(
        listener.connections(1).await >= 1,
        "an HTTPS address is tried"
    );
}

// The click action given as an address.

/// `TestTheClickActionGivenAsAnAddress::test_the_scheme_is_not_case_sensitive`.
#[tokio::test]
async fn a_click_action_address_may_have_any_case_of_the_scheme() {
    for scheme in ["https", "HTTPS", "Https"] {
        let server = stand_in(Vec::new());
        let mut settings = config(&url_of(&server, "/push"));
        settings.bark_action = format!("{scheme}://example.test/open");
        assert!(send(settings).await, "{scheme}");
        assert_eq!(
            pushed(&server, 0)["url"],
            json!(format!("{scheme}://example.test/open")),
            "{scheme}"
        );
    }
}

/// `test_an_address_with_blanks_around_it_is_trimmed_by_the_model`,
/// `test_something_that_is_not_an_address_still_becomes_none`: the manager runs the validators
/// when settings change.
#[tokio::test]
async fn a_click_action_is_trimmed_and_what_is_no_address_becomes_none() {
    let rig = Rig::in_memory();
    let action_after = |text: &str| {
        let text = text.to_owned();
        rig.state
            .notifier
            .update_config(move |config| config.bark_action = text);
        rig.manager_config()["bark_action"].clone()
    };
    assert_eq!(
        action_after("  HTTPS://example.test/open \n"),
        json!("HTTPS://example.test/open")
    );
    assert_eq!(action_after("ftp://example.test"), json!("none"));
    assert_eq!(action_after("open it"), json!("none"));
}

// An address that is not HTTP is refused.

/// `TestAnAddressThatIsNotHttpIsStillRefused::test_nothing_is_requested_and_nothing_is_raised`:
/// eight addresses. Python hands them to a server that is up and sees no request.
#[tokio::test]
async fn nothing_is_requested_for_an_address_that_is_not_http() {
    let server = stand_in(Vec::new());
    for url in [
        "",
        "   ",
        "\n",
        "ftp://127.0.0.1/push",
        "127.0.0.1:9/push",
        "//127.0.0.1/push",
        "https:/missing-slash/push",
        "javascript:alert(1)",
    ] {
        assert!(!send(config(url)).await, "{url:?}");
    }
    assert!(server.seen().is_empty());
}

/// `test_it_is_refused_before_a_request_is_attempted`: the provider says what is wrong with the
/// address and builds no request. The addresses carry the port of the stand-in, so that a
/// provider which tried them in any way would be seen.
#[tokio::test]
async fn it_is_refused_before_a_request_is_attempted() {
    let server = stand_in(Vec::new());
    let port = server.port();
    for url in [
        format!("ftp://127.0.0.1:{port}/push"),
        format!("127.0.0.1:{port}/push"),
        format!("//127.0.0.1:{port}/push"),
        format!("  ftp://127.0.0.1:{port}/push "),
    ] {
        assert!(!send(config(&url)).await, "{url:?}");
    }
    assert!(server.seen().is_empty(), "no request was attempted");
}

// The key and the icon are trimmed too.

/// `TestTheKeyAndTheIconAreTrimmedToo`: the key, an icon address, an icon of blanks and no icon.
#[tokio::test]
async fn the_key_and_the_icon_are_trimmed_too() {
    let server = stand_in(Vec::new());
    let url = url_of(&server, "/push");

    let mut padded_key = config(&url);
    padded_key.bark_device_key = "  KEY123 \n".to_owned();
    send(padded_key).await;
    assert_eq!(pushed(&server, 0)["device_key"], json!("KEY123"));

    let mut icon = config(&url);
    icon.bark_icon = "  https://example.test/icon.png \n".to_owned();
    send(icon).await;
    assert_eq!(
        pushed(&server, 1)["icon"],
        json!("https://example.test/icon.png")
    );

    let mut blanks = config(&url);
    blanks.bark_icon = "   ".to_owned();
    send(blanks).await;
    assert!(pushed(&server, 2).get("icon").is_none());

    // A Python plain object may carry `None` for the icon. A Rust field holds text, so "no icon
    // at all" is the empty text.
    assert!(send(config(&url)).await);
    assert!(pushed(&server, 3).get("icon").is_none());
}

// The model trims what it holds.

/// What the manager holds after a config is built: the validators of the model have run.
fn held(config: NotificationConfig) -> NotificationConfig {
    NotificationConfig::clone(&SettingsHandle::new(config).snapshot())
}

/// `TestTheConfigModelTrimsWhatItHolds::test_construction`.
#[test]
fn a_new_config_trims_what_it_holds() {
    let config = held(NotificationConfig {
        bark_url: "  https://api.day.app/push \n".to_owned(),
        bark_device_key: " abc123\t".to_owned(),
        bark_icon: " https://example.test/i.png ".to_owned(),
        ..NotificationConfig::default()
    });
    assert_eq!(config.bark_url, "https://api.day.app/push");
    assert_eq!(config.bark_device_key, "abc123");
    assert_eq!(config.bark_icon, "https://example.test/i.png");
}

/// `test_assignment`: `refresh_config_from_file` and `update_config_without_save` assign, and the
/// manager runs the validators of the model on the change.
#[test]
fn the_manager_trims_what_is_assigned() {
    let rig = Rig::in_memory();
    rig.state.notifier.update_config(|config| {
        config.bark_url = "\thttps://api.day.app/push  ".to_owned();
        config.bark_device_key = "  key ".to_owned();
        config.bark_icon = " icon ".to_owned();
    });
    let now = rig.manager_config();
    assert_eq!(
        (&now["bark_url"], &now["bark_device_key"], &now["bark_icon"]),
        (
            &json!("https://api.day.app/push"),
            &json!("key"),
            &json!("icon")
        )
    );
}

/// `test_blanks_alone_become_empty`.
#[test]
fn blanks_alone_become_empty() {
    let config = held(NotificationConfig {
        bark_url: "  \n".to_owned(),
        bark_device_key: "\t ".to_owned(),
        ..NotificationConfig::default()
    });
    assert_eq!(config.bark_url, "");
    assert_eq!(config.bark_device_key, "");
}

/// `test_the_inside_of_a_value_is_not_touched`.
#[test]
fn the_inside_of_a_value_is_not_touched() {
    let config = held(NotificationConfig {
        bark_url: "https://h/push?a=1 &b=2".to_owned(),
        ..NotificationConfig::default()
    });
    assert_eq!(config.bark_url, "https://h/push?a=1 &b=2");
}

/// `test_the_letter_case_is_kept`: a device key and a path are case sensitive.
#[test]
fn the_letter_case_is_kept() {
    let config = held(NotificationConfig {
        bark_url: " HTTPS://H.test/PuSh?A=1 ".to_owned(),
        bark_device_key: " AbC123xyz ".to_owned(),
        bark_icon: " HTTPS://H.test/I.PNG ".to_owned(),
        ..NotificationConfig::default()
    });
    assert_eq!(config.bark_url, "HTTPS://H.test/PuSh?A=1");
    assert_eq!(config.bark_device_key, "AbC123xyz");
    assert_eq!(config.bark_icon, "HTTPS://H.test/I.PNG");
}

/// `test_a_value_that_is_not_text_is_refused_as_before`: three fields times four values. A typed
/// value holds text, so the constructor of a Rust config is serde, and it refuses what is no text.
///
/// The settings route sits in front of the model and is gentler, in Python too: a number or a
/// flag is written as text, and a list or an object is a 400 that leaves the field as it was.
#[tokio::test]
async fn a_value_that_is_not_text_is_refused_as_before() {
    let bad_values = [json!(null), json!(123), json!(["x"]), json!({"a": 1})];
    for field in ["bark_url", "bark_device_key", "bark_icon"] {
        for bad in &bad_values {
            let built = serde_json::from_value::<NotificationConfig>(json!({ field: bad }));
            assert!(built.is_err(), "{field}={bad} was taken: {built:?}");
        }
        for bad in [json!(["x"]), json!({"a": 1})] {
            let rig = Rig::in_memory();
            let answer = rig.post(UPDATE, &json!({ field: bad })).await;
            assert_eq!(answer.status, 400, "{field}={bad}: {}", answer.text);
            assert_eq!(answer.json()["fields"], json!([field]), "{field}={bad}");
            assert_eq!(rig.manager_config()[field], json!(""), "{field}={bad}");
        }
        let rig = Rig::in_memory();
        let answer = rig.post(UPDATE, &json!({ field: 123 })).await;
        assert_eq!(answer.status, 200, "{field}: {}", answer.text);
        assert_eq!(rig.manager_config()[field], json!("123"), "{field}");
    }
}

// The warning of the model agrees with the provider.

#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<Vec<String>>>);

struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for Warnings {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() != Level::WARN {
            return;
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(message.0);
    }
}

/// The warnings about the address that building a config logs.
fn warnings_for(url: &str) -> Vec<String> {
    let warnings = Warnings::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(warnings.clone()));
    drop(SettingsHandle::new(config(url)));
    let lines = warnings.0.lock().unwrap_or_else(PoisonError::into_inner);
    lines
        .iter()
        .filter(|line| line.contains("bark_url is not valid"))
        .cloned()
        .collect()
}

/// `TestTheModelsWarningAgreesWithTheProvider::test_no_warning_for_an_address_the_provider_accepts`.
#[test]
fn no_warning_for_an_address_the_provider_accepts() {
    for url in [
        "HTTPS://api.day.app/push",
        " https://api.day.app/push ",
        "Http://lan.test/push\n",
        "https://api.day.app/push",
        "",
    ] {
        assert!(warnings_for(url).is_empty(), "{url:?}");
    }
}

/// `test_a_warning_for_an_address_it_refuses`.
#[test]
fn a_warning_for_an_address_it_refuses() {
    for url in ["ftp://x/push", "api.day.app/push"] {
        assert!(!warnings_for(url).is_empty(), "{url:?}");
    }
}

// The settings route saves and applies the clean values.

/// `TestTheSettingsRouteSavesAndAppliesTheCleanValues::
/// test_the_file_and_the_manager_get_the_trimmed_values`: the same two bodies, in camel case and
/// in snake case.
#[tokio::test]
async fn the_file_and_the_manager_get_the_trimmed_values() {
    let bodies = [
        json!({
            "barkUrl": "  https://h.test/push \n",
            "barkDeviceKey": " key\t",
            "barkIcon": " https://h.test/i.png ",
        }),
        json!({
            "bark_url": "\nhttps://h.test/push",
            "bark_device_key": "key  ",
            "bark_icon": "\thttps://h.test/i.png",
        }),
    ];
    for body in &bodies {
        let rig = Rig::in_memory();
        let answer = rig.post(UPDATE, body).await;
        assert_eq!(answer.status, 200, "{}", answer.text);
        let saved = rig.section("notification");
        let held = rig.manager_config();
        for (key, want) in [
            ("bark_url", "https://h.test/push"),
            ("bark_device_key", "key"),
            ("bark_icon", "https://h.test/i.png"),
        ] {
            assert_eq!(saved[key], json!(want), "saved {key}");
            assert_eq!(held[key], json!(want), "held {key}");
        }
    }
}

/// `test_the_other_text_fields_are_saved_as_typed`: the template and the web icon keep their
/// blanks.
#[tokio::test]
async fn the_other_text_fields_are_saved_as_typed() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            UPDATE,
            &json!({
                "barkUrlTemplate": " {base_url}/?task_id={task_id} ",
                "webIcon": " x.png ",
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let saved = rig.section("notification");
    assert_eq!(
        saved["bark_url_template"],
        json!(" {base_url}/?task_id={task_id} ")
    );
    assert_eq!(saved["web_icon"], json!(" x.png "));
}

/// `test_a_field_that_is_null_is_still_the_empty_string`.
#[tokio::test]
async fn a_field_that_is_null_is_still_the_empty_string() {
    let rig = Rig::in_memory();
    rig.start_manager(&json!({"bark_url": "https://h.test/push", "bark_icon": "x"}));
    let answer = rig
        .post(UPDATE, &json!({"barkUrl": null, "barkIcon": null}))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let saved = rig.section("notification");
    assert_eq!(saved["bark_url"], json!(""));
    assert_eq!(saved["bark_icon"], json!(""));
    assert_eq!(rig.manager_config()["bark_url"], json!(""));
}
