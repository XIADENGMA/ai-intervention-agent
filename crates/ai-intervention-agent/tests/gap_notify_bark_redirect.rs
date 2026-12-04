//! The Bark push follows no redirect. `httpx` follows none unless the caller asks for it, and the
//! answer of the first server is the answer of the push: a `302` is a refusal, and no other
//! address is asked. A client that followed it could be sent to an address on the private
//! network by a `bark_url` that a user pastes in.
//!
//! One stand-in answers every request with a `302` that names the second. The second is a Bark
//! stand-in that writes down what reaches it. Nothing may reach it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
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

/// A server on a loopback port that answers every request with `302` and a `Location`, and
/// writes down the request line of each.
struct Redirector {
    port: u16,
    request_lines: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Redirector {
    fn start(location: String) -> Self {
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
                let (keep, location) = (Arc::clone(&keep), location.clone());
                std::thread::spawn(move || redirect(stream, &location, &keep));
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

impl Drop for Redirector {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(TcpStream::connect(("127.0.0.1", self.port)));
    }
}

fn redirect(mut stream: TcpStream, location: &str, lines: &Mutex<Vec<String>>) {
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
    let answer = format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    drop(stream.write_all(answer.as_bytes()));
}

fn event() -> NotificationEvent {
    let mut event = NotificationEvent::new(
        "redirect",
        "Title",
        "Message",
        NotificationTrigger::Immediate,
        1_700_000_000.0,
    );
    event.types = vec![NotificationType::Bark];
    event
}

fn provider_for(bark_url: String) -> BarkNotificationProvider {
    let settings = NotificationConfig {
        bark_enabled: true,
        bark_url,
        bark_device_key: "KEY123".to_owned(),
        ..NotificationConfig::default()
    };
    BarkNotificationProvider::new(SettingsHandle::new(settings), Arc::new(SystemClock::new()))
}

/// A `302` is the answer of the push. It is no success, the first server is asked once, and the
/// address in `Location` is never asked.
#[tokio::test]
async fn a_redirect_is_an_answer_and_not_a_place_to_go() {
    let target = FakeBark::start(Vec::new()).expect("a target server");
    let redirector = Redirector::start(format!("{}/target", target.base_url()));
    let provider = provider_for(format!("{}/push", redirector.url()));

    let delivery = provider.send(&event()).await.expect("the channel answers");
    provider.close();

    assert!(!delivery.ok, "a 302 is no success");
    let lines = redirector.lines();
    assert_eq!(lines.len(), 1, "the first server is asked once: {lines:?}");
    assert!(lines[0].starts_with("POST /push "), "{}", lines[0]);
    // A client that followed the redirect would reach the target within milliseconds. The wait
    // is the longest that a late follow-up is given.
    let seen = target.wait_for(1, Duration::from_millis(500));
    assert!(seen.is_empty(), "the redirect was followed: {seen:?}");
}
