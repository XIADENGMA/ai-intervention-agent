//! Mirrors of `tests/test_bark_ignores_proxy_environment_r833.py`: the Bark push ignores the
//! proxy variables of the environment, the settings have no proxy knob, and the documentation
//! says so.
//!
//! Python sets the variables with `monkeypatch.setenv`. A Rust test cannot call `set_var`
//! (it is unsafe in edition 2024, and other tests run in the same process), so the push runs in
//! a child process, which is this same test binary started with the variables set. The parent
//! owns the stand-in proxy and the stand-in Bark server, so it can read what each of them saw
//! after the child has ended.
//!
//! `TestTheBarkPushIgnoresTheProxyEnvironment::test_the_client_declares_it` reads the attribute
//! `trust_env` of the HTTP client of the provider. A Rust client has no such attribute, and the
//! promise it stands for is what the wire test shows: with every variable set, the push reaches
//! the Bark server and the proxy sees nothing of it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::fake_bark::FakeBark;
use regex::Regex;
use serde_json::json;

const PROXY_VARIABLES: [&str; 6] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
];
/// The ones that decide for an `http://` address, which is what a loopback stand-in can be.
const HTTP_ADDRESS_VARIABLES: [&str; 4] = ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];

const CHILD_TEST: &str = "r833_child_pushes_with_the_proxy_environment_set";
/// The address of the Bark server, which tells the child test that it is a child.
const BARK_ADDRESS: &str = "AIIA_R833_BARK";
const MARKER: &str = "r833 child finished its push";

/// An HTTP proxy on a loopback port that writes down the request line of everything it is sent
/// and answers `502`.
struct FakeProxy {
    port: u16,
    request_lines: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl FakeProxy {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (keep, halt) = (Arc::clone(&lines), Arc::clone(&stop));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if halt.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let keep = Arc::clone(&keep);
                std::thread::spawn(move || answer(stream, &keep));
            }
        });
        Self {
            port,
            request_lines: lines,
            stop,
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn lines(&self) -> Vec<String> {
        self.request_lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for FakeProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(TcpStream::connect(("127.0.0.1", self.port)));
    }
}

fn answer(mut stream: TcpStream, lines: &Mutex<Vec<String>>) {
    drop(stream.set_read_timeout(Some(Duration::from_secs(10))));
    let mut head = Vec::new();
    let mut chunk = [0u8; 2048];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => head.extend_from_slice(&chunk[..count]),
        }
    }
    let first = String::from_utf8_lossy(&head)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    lines
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(first);
    drop(
        stream.write_all(
            b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ),
    );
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

/// The work of the child: a default HTTP client and the provider each post to the Bark address.
/// The test does nothing in a normal run. The parent starts this binary again with the proxy
/// variables set and the address of the Bark stand-in, and this is the test that it asks for.
#[tokio::test]
async fn r833_child_pushes_with_the_proxy_environment_set() {
    let Ok(address) = std::env::var(BARK_ADDRESS) else {
        return;
    };
    // The control: a client that trusts the environment goes to the proxy, which says 502.
    let control = reqwest::Client::new()
        .post(&address)
        .json(&json!({}))
        .send()
        .await
        .expect("the control reaches the proxy");
    assert_eq!(control.status().as_u16(), 502, "the answer of the proxy");

    let settings = NotificationConfig {
        bark_enabled: true,
        bark_url: address,
        bark_device_key: "KEY123".to_owned(),
        ..NotificationConfig::default()
    };
    let provider =
        BarkNotificationProvider::new(SettingsHandle::new(settings), Arc::new(SystemClock::new()));
    let delivery = provider.send(&event()).await.expect("the channel answers");
    provider.close();
    assert!(delivery.ok, "the push was not sent");
    println!("{MARKER}");
}

/// Start the child with these variables set to the proxy and no `NO_PROXY`.
fn run_child(variables: &[&str], proxy: &FakeProxy, bark: &FakeBark) {
    let mut command = Command::new(std::env::current_exe().expect("the path of this program"));
    command
        .args(["--exact", CHILD_TEST, "--nocapture", "--test-threads=1"])
        .env(BARK_ADDRESS, format!("{}/push", bark.base_url()))
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    for name in PROXY_VARIABLES {
        command.env_remove(name);
    }
    for name in variables {
        command.env(name, proxy.url());
    }
    let output = command.output().expect("the child starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(MARKER),
        "the child did not run its test: {stdout}"
    );
}

fn stand_ins() -> (FakeProxy, FakeBark) {
    (
        FakeProxy::start(),
        FakeBark::start(Vec::new()).expect("a capture server"),
    )
}

// A. The behavior that the documentation describes.

/// `test_the_control_a_default_client_does_use_the_proxy`, `test_the_push_goes_straight_to_the_bark_server`
/// and `test_the_client_declares_it`: with every variable set, the control request goes to the
/// proxy and never to Bark, and the push goes to Bark and never to the proxy.
#[test]
fn the_push_goes_straight_to_the_bark_server() {
    let (proxy, bark) = stand_ins();
    run_child(&PROXY_VARIABLES, &proxy, &bark);
    let lines = proxy.lines();
    assert_eq!(
        lines.len(),
        1,
        "only the control reached the proxy: {lines:?}"
    );
    assert!(
        lines[0].contains(&format!("127.0.0.1:{}/push", bark.port())),
        "{}",
        lines[0]
    );
    let paths: Vec<String> = bark.seen().into_iter().map(|seen| seen.path).collect();
    assert_eq!(paths, ["/push"], "only the push reached Bark");
}

/// `test_each_variable_alone_changes_nothing`: four variables, each set alone.
#[test]
fn each_variable_alone_changes_nothing() {
    for variable in HTTP_ADDRESS_VARIABLES {
        let (proxy, bark) = stand_ins();
        run_child(&[variable], &proxy, &bark);
        assert_eq!(proxy.lines().len(), 1, "{variable}: the control only");
        assert_eq!(bark.seen().len(), 1, "{variable}: the push only");
    }
}

// B. There is no proxy setting.

/// `TestThereIsNoProxyOption::test_no_notification_setting_is_about_a_proxy`.
#[test]
fn no_notification_setting_is_about_a_proxy() {
    let value = serde_json::to_value(NotificationConfig::default()).expect("the config serializes");
    let names: Vec<&String> = value.as_object().expect("an object").keys().collect();
    assert!(
        !names.is_empty(),
        "the config has no fields: the check would pass for the wrong reason"
    );
    assert!(
        names
            .iter()
            .all(|name| !name.to_lowercase().contains("proxy")),
        "{names:?}"
    );
    assert!(names.iter().any(|name| name.as_str() == "bark_url"));
}

// C. The documentation.

struct Docs {
    language: &'static str,
    troubleshooting: &'static str,
    configuration: &'static str,
    /// How the language says "does not read".
    does_not_read: &'static str,
}

const LANGUAGES: [Docs; 2] = [
    Docs {
        language: "en",
        troubleshooting: "troubleshooting.md",
        configuration: "configuration.md",
        does_not_read: "does not read",
    },
    Docs {
        language: "zh-CN",
        troubleshooting: "troubleshooting.zh-CN.md",
        configuration: "configuration.zh-CN.md",
        does_not_read: "不读",
    },
];

/// The section "No notifications arrive": the table of channels, Bark's row included.
const SECTION: &str = r"(?m)^## 4\. ";
const NEXT_SECTION: &str = r"(?m)^## 5\. ";
/// The last row of the notification table of the reference.
const TABLE_END: &str = "| `bark_timeout`";
const VARIABLES: [&str; 3] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"];

fn docs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(docs_dir().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn troubleshooting_section(docs: &Docs) -> String {
    let text = read(docs.troubleshooting);
    let start = Regex::new(SECTION)
        .expect("a pattern")
        .find(&text)
        .expect("the section starts");
    let end = Regex::new(NEXT_SECTION)
        .expect("a pattern")
        .find(&text)
        .expect("the next section starts");
    assert!(start.start() < end.start());
    text[start.start()..end.start()].to_owned()
}

/// The one paragraph of the section that is about proxy variables. The table of the section names
/// `bark_url` and the check with `curl` by itself, so the section as a whole proves nothing.
fn the_proxy_paragraph(docs: &Docs) -> String {
    let section = troubleshooting_section(docs);
    let found: Vec<&str> = section
        .split("\n\n")
        .filter(|paragraph| paragraph.contains("_PROXY"))
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found[0].to_owned()
}

fn paragraph_after_the_notification_table(docs: &Docs) -> String {
    let text = read(docs.configuration);
    let from = text.find(TABLE_END).expect("the table ends here");
    let after = &text[from..];
    // The last row of the table ends at the first blank line, and the paragraph runs to the next.
    let (_, rest) = after
        .split_once("\n\n")
        .expect("a blank line after the table");
    let paragraph = rest.split("\n\n").next().unwrap_or_default();
    assert!(
        !paragraph.trim().is_empty(),
        "nothing follows the notification table"
    );
    assert!(
        !paragraph.trim_start().starts_with('#'),
        "the notification table is followed by a heading, not by the note"
    );
    paragraph.to_owned()
}

/// The anchor GitHub gives a heading: lower case, punctuation dropped, blanks to hyphens.
fn slug(heading: &str) -> String {
    let text = heading.trim_start_matches('#').trim().to_lowercase();
    let kept = Regex::new(r"[^\w\s-]")
        .expect("a pattern")
        .replace_all(&text, "")
        .into_owned();
    Regex::new(r"\s")
        .expect("a pattern")
        .replace_all(&kept, "-")
        .into_owned()
}

/// `TestTheDocumentationSaysSo::test_the_troubleshooting_section_names_the_variables_and_the_setting`.
#[test]
fn the_troubleshooting_section_names_the_variables_and_the_setting() {
    for docs in &LANGUAGES {
        let paragraph = the_proxy_paragraph(docs);
        for name in VARIABLES.iter().chain(&["bark_url"]) {
            assert!(paragraph.contains(name), "{}: {name}", docs.language);
        }
        assert!(paragraph.contains(docs.does_not_read), "{}", docs.language);
    }
}

/// `test_the_troubleshooting_section_tells_the_symptom`: the check that the table already
/// recommends, which works where the push does not.
#[test]
fn the_troubleshooting_section_tells_the_symptom() {
    for docs in &LANGUAGES {
        assert!(
            the_proxy_paragraph(docs).contains(r#"curl -v "$BARK_URL/$DEVICE_KEY/test""#),
            "{}",
            docs.language
        );
    }
}

/// `test_the_configuration_reference_says_it_under_the_table`.
#[test]
fn the_configuration_reference_says_it_under_the_table() {
    for docs in &LANGUAGES {
        let paragraph = paragraph_after_the_notification_table(docs);
        for name in VARIABLES.iter().chain(&["bark_url"]) {
            assert!(paragraph.contains(name), "{}: {name}", docs.language);
        }
        assert!(paragraph.contains(docs.does_not_read), "{}", docs.language);
    }
}

/// `test_the_link_leads_to_the_section`.
#[test]
fn the_link_leads_to_the_section() {
    let link = Regex::new(r"\]\((troubleshooting[^)#]*\.md)#([^)]+)\)").expect("a pattern");
    let heading = Regex::new(SECTION).expect("a pattern");
    for docs in &LANGUAGES {
        let paragraph = paragraph_after_the_notification_table(docs);
        let found = link
            .captures(&paragraph)
            .unwrap_or_else(|| panic!("{}: no link in {paragraph}", docs.language));
        assert_eq!(&found[1], docs.troubleshooting, "{}", docs.language);
        let headings: Vec<String> = read(&found[1])
            .lines()
            .filter(|line| heading.is_match(line))
            .map(str::to_owned)
            .collect();
        assert_eq!(headings.len(), 1, "{}", docs.language);
        assert_eq!(&found[2], slug(&headings[0]), "{}", docs.language);
    }
}
