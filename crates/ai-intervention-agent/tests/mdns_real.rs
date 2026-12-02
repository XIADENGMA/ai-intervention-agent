//! The real `mdns-sd` responder and the real network of this computer.
//!
//! The publish tests send multicast packets on the local interfaces. Each uses a port of its
//! own, so it never meets the mDNS responder of the system, and names that hold the process id,
//! so two runs at once do not see each other. A computer or a sandbox without working multicast
//! cannot run them. A control run with `mdns-sd` alone comes first: when even that does not find
//! its own service, the test says so and stops, and it does not fail.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_intervention_agent::service::mdns::fakes::{FakeSettings, RecordingConsole};
use ai_intervention_agent::service::mdns::utils::parse_ipv4;
use ai_intervention_agent::service::mdns::{
    Family, Lifecycle, MDNS_SERVICE_TYPE_HTTP, MdnsOutcome, MdnsSdPublisher, MdnsSettings,
    NetworkProbe, Publisher, ServiceRecord, SystemNetwork, detect_best_publish_ipv4,
};
use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent, ServiceInfo};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(8);

/// A port that only this run and this test use, as far as two runs at once can tell.
fn own_port(slot: u16) -> u16 {
    let process = u16::try_from(std::process::id() % 10_000).expect("below 10000");
    20_000 + process * 2 + slot
}

/// Wait for the first event that `pick` takes, or give up after `WAIT`.
fn wait_for<T>(
    events: &mdns_sd::Receiver<ServiceEvent>,
    mut pick: impl FnMut(ServiceEvent) -> Option<T>,
) -> Option<T> {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        match events.recv_timeout(left) {
            Ok(event) => {
                if let Some(found) = pick(event) {
                    return Some(found);
                }
            }
            Err(_) => return None,
        }
    }
}

fn resolved(full_name: &str) -> impl FnMut(ServiceEvent) -> Option<Box<ResolvedService>> + '_ {
    move |event| match event {
        ServiceEvent::ServiceResolved(service) if service.get_fullname() == full_name => {
            Some(service)
        }
        _ => None,
    }
}

fn removed(full_name: &str) -> impl FnMut(ServiceEvent) -> Option<()> + '_ {
    move |event| match event {
        ServiceEvent::ServiceRemoved(_, name) if name == full_name => Some(()),
        _ => None,
    }
}

/// Whether two daemons on `port` can find a service that one of them registers for `ip`.
fn multicast_works(port: u16, ip: Ipv4Addr) -> bool {
    let pid = std::process::id();
    let service_type = "_aiiacontrol._tcp.local.";
    let Ok(publisher) = ServiceDaemon::new_with_port(port) else {
        return false;
    };
    let Ok(browser) = ServiceDaemon::new_with_port(port) else {
        return false;
    };
    let Ok(info) = ServiceInfo::new(
        service_type,
        &format!("control-{pid}"),
        &format!("control-{pid}.local."),
        IpAddr::V4(ip),
        9,
        None::<std::collections::HashMap<String, String>>,
    ) else {
        return false;
    };
    let full_name = info.get_fullname().to_owned();
    if publisher.register(info).is_err() {
        return false;
    }
    let Ok(events) = browser.browse(service_type) else {
        return false;
    };
    let found = wait_for(&events, resolved(&full_name)).is_some();
    let _ = publisher.shutdown();
    let _ = browser.shutdown();
    found
}

fn skip(reason: &str) {
    eprintln!("skipped: {reason}");
}

#[test]
fn a_published_record_is_found_by_a_browser_and_withdrawn() {
    let port = own_port(0);
    let ip = Ipv4Addr::LOCALHOST;
    if !multicast_works(port, ip) {
        skip("mdns-sd cannot find its own service on loopback, so there is no multicast");
        return;
    }

    let pid = std::process::id();
    let record = ServiceRecord::new(
        &format!("AIIA real test {pid}"),
        &format!("aiia-test-{pid}.local"),
        &ip.to_string(),
        18_081,
    )
    .expect("the record is valid");
    let browser = ServiceDaemon::new_with_port(port).expect("the browser starts");
    let events = browser
        .browse(MDNS_SERVICE_TYPE_HTTP)
        .expect("the browse starts");

    let mut responder = MdnsSdPublisher::on_port(port)
        .open()
        .expect("the responder starts");
    responder.register(&record).expect("the record registers");

    let full_name = record.full_name();
    let service =
        wait_for(&events, resolved(&full_name)).expect("the browser resolves the service");
    assert_eq!(service.get_hostname(), format!("aiia-test-{pid}.local."));
    assert_eq!(service.get_port(), 18_081);
    assert!(service.get_addresses_v4().contains(&ip));
    assert_eq!(service.get_property_val_str("path"), Some("/"));
    assert_eq!(
        service.get_property_val_str("hostname"),
        Some(format!("aiia-test-{pid}.local").as_str())
    );
    assert_eq!(
        service.get_property_val_str("publish_ip"),
        Some(ip.to_string().as_str())
    );

    responder
        .unregister(&record)
        .expect("the record is withdrawn");
    assert!(
        wait_for(&events, removed(&full_name)).is_some(),
        "the browser hears the goodbye"
    );

    responder.close().expect("the responder closes");
    let _ = browser.shutdown();
}

#[test]
fn the_lifecycle_publishes_the_address_of_this_computer_and_withdraws_it() {
    let port = own_port(1);
    let Some(ip) =
        detect_best_publish_ipv4("0.0.0.0", &SystemNetwork).and_then(|text| parse_ipv4(&text))
    else {
        skip("this computer has no address that the local network could reach");
        return;
    };
    if !multicast_works(port, ip) {
        skip("mdns-sd cannot find its own service on the network interface, so no multicast");
        return;
    }

    let pid = std::process::id();
    let hostname = format!("aiia-life-{pid}.local");
    let settings = MdnsSettings {
        enabled: Value::Bool(true),
        hostname: json!(hostname),
        service_name: json!(format!("AIIA life {pid}")),
        auto_refresh: Value::Bool(true),
    };
    let lifecycle = Lifecycle::new("0.0.0.0", 18_082, Arc::new(FakeSettings::new(settings)))
        .with_publisher(Arc::new(MdnsSdPublisher::on_port(port)))
        .with_console(Arc::new(RecordingConsole::new()));
    let browser = ServiceDaemon::new_with_port(port).expect("the browser starts");
    let events = browser
        .browse(MDNS_SERVICE_TYPE_HTTP)
        .expect("the browse starts");

    assert_eq!(lifecycle.publish(None), MdnsOutcome::Published);

    let full_name = format!("AIIA life {pid}.{MDNS_SERVICE_TYPE_HTTP}");
    let service =
        wait_for(&events, resolved(&full_name)).expect("the browser resolves the service");
    assert_eq!(service.get_hostname(), format!("{hostname}."));
    assert_eq!(service.get_port(), 18_082);
    assert!(service.get_addresses_v4().contains(&ip));

    lifecycle.teardown();
    assert!(
        wait_for(&events, removed(&full_name)).is_some(),
        "the browser hears the goodbye"
    );
    let _ = browser.shutdown();
}

#[test]
fn the_system_lists_its_cards_with_a_loopback_one() {
    let cards = SystemNetwork.cards().expect("the system lists its cards");
    let has_loopback = cards.iter().any(|card| {
        card.addresses
            .iter()
            .any(|entry| entry.family == Family::V4 && entry.address == "127.0.0.1")
    });
    assert!(has_loopback, "no card has 127.0.0.1 in {cards:?}");
}

#[test]
fn the_route_source_is_an_ipv4_address_or_nothing() {
    if let Some(text) = SystemNetwork.route_source() {
        assert!(parse_ipv4(&text).is_some(), "not an IPv4 address: {text}");
    }
}
