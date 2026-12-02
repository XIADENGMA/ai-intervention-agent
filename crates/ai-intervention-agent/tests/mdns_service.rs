//! `MdnsService` on a real runtime: the first publish in the background, the watcher that
//! follows the network, and a stop that leaves nothing behind. The network, the responder and
//! the settings are fakes. Time is a clock that moves a little on every read, so the watcher
//! sees the seconds that its rules count without the test waiting for them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::service::mdns::fakes::{
    FakePublisher, FakeSettings, PublisherEvent, RecordingConsole, ScriptedNetwork,
};
use ai_intervention_agent::service::mdns::{
    Card, CardAddress, Family, Lifecycle, MdnsService, MdnsSettings, OpenError, Publisher,
    Responder,
};
use serde_json::{Value, json};

/// A clock that advances on every read, so a watcher that reads it twice per look sees a second
/// or two pass per look, whatever the speed of the machine.
struct SteppingClock {
    step: f64,
    readings: Mutex<(f64, f64)>,
}

impl SteppingClock {
    fn new(step: f64) -> Self {
        Self {
            step,
            readings: Mutex::new((5_000.0, 1_800_000_000.0)),
        }
    }
}

impl Clock for SteppingClock {
    fn unix_seconds(&self) -> f64 {
        let mut readings = self.readings.lock().expect("clock lock");
        readings.1 += self.step;
        readings.1
    }

    fn monotonic_seconds(&self) -> f64 {
        let mut readings = self.readings.lock().expect("clock lock");
        readings.0 += self.step;
        readings.0
    }
}

fn card(name: &str, address: &str) -> Card {
    Card {
        name: name.to_owned(),
        up: Some(true),
        addresses: vec![CardAddress {
            family: Family::V4,
            address: address.to_owned(),
        }],
    }
}

fn settings(auto_refresh: bool) -> MdnsSettings {
    MdnsSettings {
        enabled: Value::Bool(true),
        hostname: json!("ai.local"),
        service_name: json!("AI Intervention Agent"),
        auto_refresh: Value::Bool(auto_refresh),
    }
}

struct Rig {
    service: MdnsService,
    publisher: Arc<FakePublisher>,
    network: Arc<ScriptedNetwork>,
    console: Arc<RecordingConsole>,
}

fn rig(host: &str, auto_refresh: bool) -> Rig {
    let network = Arc::new(ScriptedNetwork::new(
        vec![card("en0", "192.168.1.10")],
        Some("192.168.1.10".to_owned()),
    ));
    let publisher = Arc::new(FakePublisher::new());
    let console = Arc::new(RecordingConsole::new());
    let lifecycle = Lifecycle::new(
        host,
        8081,
        Arc::new(FakeSettings::new(settings(auto_refresh))),
    )
    .with_publisher(publisher.clone())
    .with_network(network.clone())
    .with_console(console.clone());
    let service = MdnsService::new(lifecycle)
        .with_clock(Arc::new(SteppingClock::new(0.7)))
        .with_interval(0.01);
    Rig {
        service,
        publisher,
        network,
        console,
    }
}

async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("gave up waiting for {what}");
}

/// The events as short words, with the address of each registration.
fn words(events: &[PublisherEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            PublisherEvent::Open => "open".to_owned(),
            PublisherEvent::Register(record) => format!("register {}", record.addresses()[0]),
            PublisherEvent::Unregister(record) => format!("unregister {}", record.addresses()[0]),
            PublisherEvent::Close => "close".to_owned(),
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn start_publishes_in_the_background_and_stop_withdraws() {
    let rig = rig("0.0.0.0", true);
    rig.service.start();
    eventually("the first publish", || {
        rig.publisher
            .events()
            .iter()
            .any(|event| matches!(event, PublisherEvent::Register(_)))
    })
    .await;
    assert!(rig.service.lifecycle().view().active);

    rig.service.stop().await;

    assert_eq!(
        words(&rig.publisher.events()),
        [
            "open",
            "register 192.168.1.10",
            "unregister 192.168.1.10",
            "close"
        ]
    );
    assert!(!rig.service.lifecycle().view().active);
    assert_eq!(
        rig.console.lines(),
        ["mDNS 已发布: http://ai.local:8081 (IP: 192.168.1.10)"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_ends_the_watcher_so_that_the_network_is_not_read_again() {
    let rig = rig("0.0.0.0", true);
    rig.service.start();
    eventually("the first publish", || rig.publisher.events().len() >= 2).await;
    // The publish read the network before it opened the responder. Now only the watcher reads.
    rig.network.reset_calls();
    eventually("a look of the watcher", || !rig.network.calls().is_empty()).await;

    rig.service.stop().await;
    rig.network.reset_calls();
    // The interval is 10 ms, so a watcher that still ran would read the network many times.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(rig.network.calls(), Vec::<&str>::new());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_watcher_publishes_again_on_the_new_network() {
    let rig = rig("0.0.0.0", true);
    rig.service.start();
    eventually("the first publish", || rig.publisher.events().len() >= 2).await;

    rig.network.set_cards(vec![card("eth0", "10.20.30.40")]);
    rig.network.set_route(Some("10.20.30.40".to_owned()));
    eventually("the second publish", || {
        words(&rig.publisher.events()).contains(&"register 10.20.30.40".to_owned())
    })
    .await;
    rig.service.stop().await;

    assert_eq!(
        words(&rig.publisher.events()),
        [
            "open",
            "register 192.168.1.10",
            "unregister 192.168.1.10",
            "close",
            "open",
            "register 10.20.30.40",
            "unregister 10.20.30.40",
            "close"
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_auto_refresh_the_network_is_not_followed() {
    let rig = rig("0.0.0.0", false);
    rig.service.start();
    eventually("the first publish", || rig.publisher.events().len() >= 2).await;

    rig.network.set_cards(vec![card("eth0", "10.20.30.40")]);
    rig.network.set_route(Some("10.20.30.40".to_owned()));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        words(&rig.publisher.events()),
        ["open", "register 192.168.1.10"]
    );

    rig.service.stop().await;
    assert_eq!(rig.publisher.events().len(), 4, "the stop still withdraws");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_loopback_host_publishes_nothing_and_stops_cleanly() {
    let rig = rig("127.0.0.1", true);
    rig.service.start();
    tokio::time::sleep(Duration::from_millis(100)).await;
    rig.service.stop().await;
    assert!(rig.publisher.events().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_twice_and_start_again_work() {
    let rig = rig("0.0.0.0", true);
    rig.service.start();
    eventually("the first publish", || rig.publisher.events().len() >= 2).await;
    rig.service.stop().await;
    rig.service.stop().await;
    assert!(!rig.service.lifecycle().view().active);

    rig.service.start();
    eventually("the publish after the restart", || {
        rig.service.lifecycle().view().active
    })
    .await;
    rig.service.stop().await;
    assert!(!rig.service.lifecycle().view().active);
}

/// A publisher that blocks in `open` until the test lets it go.
struct GatedPublisher {
    entered: Mutex<mpsc::Sender<()>>,
    gate: Mutex<mpsc::Receiver<()>>,
    inner: Arc<FakePublisher>,
}

impl Publisher for GatedPublisher {
    fn open(&self) -> Result<Box<dyn Responder>, OpenError> {
        self.entered
            .lock()
            .expect("entered lock")
            .send(())
            .expect("the test listens");
        self.gate
            .lock()
            .expect("gate lock")
            .recv()
            .expect("the test opens the gate");
        self.inner.open()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_publish_that_ends_after_the_stop_withdraws_itself() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (gate_tx, gate_rx) = mpsc::channel();
    let inner = Arc::new(FakePublisher::new());
    let gated = Arc::new(GatedPublisher {
        entered: Mutex::new(entered_tx),
        gate: Mutex::new(gate_rx),
        inner: inner.clone(),
    });
    let lifecycle = Lifecycle::new("0.0.0.0", 8081, Arc::new(FakeSettings::new(settings(true))))
        .with_publisher(gated)
        .with_network(Arc::new(ScriptedNetwork::new(
            vec![card("en0", "192.168.1.10")],
            Some("192.168.1.10".to_owned()),
        )))
        .with_console(Arc::new(RecordingConsole::new()));
    let service = Arc::new(MdnsService::new(lifecycle).with_interval(0.01));

    service.start();
    tokio::task::spawn_blocking(move || entered_rx.recv().expect("open was called"))
        .await
        .expect("join");

    let released = Arc::new(AtomicBool::new(false));
    let stopper = tokio::spawn({
        let service = Arc::clone(&service);
        let released = Arc::clone(&released);
        async move {
            service.stop().await;
            released.load(Ordering::SeqCst)
        }
    });
    // The stop is waiting for the publish. Let the publish go on after it has begun to wait.
    tokio::time::sleep(Duration::from_millis(200)).await;
    released.store(true, Ordering::SeqCst);
    gate_tx.send(()).expect("open waits");

    assert!(
        stopper.await.expect("join"),
        "the stop must not end before the publish does"
    );
    assert_eq!(
        words(&inner.events()),
        [
            "open",
            "register 192.168.1.10",
            "unregister 192.168.1.10",
            "close"
        ]
    );
    assert!(!service.lifecycle().view().active);
}
