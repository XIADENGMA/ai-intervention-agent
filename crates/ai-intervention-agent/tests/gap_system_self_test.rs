//! The tests r141 of the self-test route `POST /api/system/notifications/test`, at the level of
//! the crate.
//!
//! The Python tests replace the notification manager with a mock and read what the route passes
//! to `send_notification`. Here the whole app answers on a real notifier. Its four channels are
//! recorders that a test owns, so what the route handed to the manager is what each channel was
//! given: the event id, the channels, the title, the text and the metadata. The settings come from
//! the config file, which is where the route reads them from. Each test below names the Python
//! tests that it locks.
//!
//! Two Python tests make `send_notification` raise, or leave no manager at all. The Rust manager
//! has no such path (`api/notify-send.md`), so they have no counterpart here. The scenario
//! `gap_system_self_test_failing_bark` shows the nearest real case on both sides.

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::sync::{Arc, Mutex};

use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use chrono::TimeZone as _;
use futures_util::future::BoxFuture;
use rig::{Rig, Setup};
use serde_json::{Map, Value, json};

const PATH: &str = "/api/system/notifications/test";

const ALL_KINDS: [NotificationType; 4] = [
    NotificationType::Bark,
    NotificationType::Web,
    NotificationType::Sound,
    NotificationType::System,
];

/// What a channel was given for one event.
#[derive(Debug, Clone)]
struct Seen {
    kind: NotificationType,
    id: String,
    title: String,
    message: String,
    types: Vec<NotificationType>,
    metadata: Map<String, Value>,
}

type Log = Arc<Mutex<Vec<Seen>>>;

/// A channel that delivers and writes down what it was given.
struct Channel {
    kind: NotificationType,
    log: Log,
}

impl NotificationProvider for Channel {
    fn notification_type(&self) -> NotificationType {
        self.kind
    }

    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        self.log.lock().expect("the log").push(Seen {
            kind: self.kind,
            id: event.id.clone(),
            title: event.title.clone(),
            message: event.message.clone(),
            types: event.types.clone(),
            metadata: event.metadata.clone(),
        });
        Box::pin(std::future::ready(Ok(Delivery::sent())))
    }
}

/// The switches of `_make_mock_manager`: every one on, and the sound not muted.
#[derive(Clone, Copy)]
struct Switches {
    enabled: bool,
    bark: bool,
    web: bool,
    sound: bool,
    mute: bool,
    system: bool,
}

const ON: Switches = Switches {
    enabled: true,
    bark: true,
    web: true,
    sound: true,
    mute: false,
    system: true,
};

impl Switches {
    fn config_text(self) -> String {
        format!(
            "[notification]\nenabled = {}\nbark_enabled = {}\nweb_enabled = {}\n\
             sound_enabled = {}\nsound_mute = {}\nsystem_enabled = {}\nretry_count = 0\n",
            self.enabled, self.bark, self.web, self.sound, self.mute, self.system
        )
    }
}

/// A Web UI whose config file has `switches` and whose four channels write down what they get.
fn desk(switches: Switches) -> (Rig, Log) {
    let rig = Setup {
        config_text: switches.config_text(),
        ..Setup::default()
    }
    .build();
    let log: Log = Arc::default();
    for kind in ALL_KINDS {
        rig.state.notifier.register_provider(
            kind,
            Arc::new(Channel {
                kind,
                log: Arc::clone(&log),
            }),
        );
    }
    (rig, log)
}

fn seen(log: &Log) -> Vec<Seen> {
    log.lock().expect("the log").clone()
}

/// The names of the channels, sorted.
fn sorted_names(kinds: &[NotificationType]) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = kinds.iter().map(|kind| kind.as_str()).collect();
    names.sort_unstable();
    names
}

/// The `providers_dispatched` of an answer, sorted.
fn dispatched(answer: &Value) -> Vec<String> {
    let mut names: Vec<String> = answer["providers_dispatched"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|name| name.as_str().expect("a name").to_owned())
        .collect();
    names.sort_unstable();
    names
}

async fn post(rig: &Rig, body: &str) -> Value {
    let reply = rig.local("POST", PATH, body).await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

/// The local time of the start of a rig, as the default text of the route names it.
fn start_time() -> String {
    chrono::Local
        .timestamp_opt(1_700_000_000, 0)
        .single()
        .expect("the time exists in the zone of the machine")
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

/// r141 `test_route_responds_to_post`, `test_get_method_not_allowed`,
/// `test_route_registered_in_source`.
#[tokio::test]
async fn the_route_takes_a_post_and_refuses_the_other_methods() {
    let (rig, _) = desk(ON);
    assert_eq!(rig.local("POST", PATH, "{}").await.status, 200);
    for method in ["GET", "PUT", "DELETE", "PATCH"] {
        let reply = rig.local(method, PATH, "").await;
        assert_eq!(reply.status, 405, "{method}");
        assert_eq!(
            reply.json(),
            json!({"error": "method_not_allowed", "success": false})
        );
    }
}

/// r141 `test_no_body_dispatches_all_enabled`. A request with no body at all is `provider = all`.
/// One event goes to the four channels, and the answer carries its id.
#[tokio::test]
async fn no_body_sends_one_event_to_every_channel_that_is_on() {
    let (rig, log) = desk(ON);
    let answer = post(&rig, "").await;
    assert_eq!(answer["success"], true);
    let id = answer["event_id"].as_str().expect("an id");
    assert!(id.starts_with("notification_1700000000500_"), "{id}");
    assert_eq!(dispatched(&answer), ["bark", "sound", "system", "web"]);

    let got = seen(&log);
    assert_eq!(got.len(), 4, "one hit for each channel, from one event");
    assert!(got.iter().all(|hit| hit.id == id));
    assert_eq!(
        sorted_names(&got[0].types),
        ["bark", "sound", "system", "web"]
    );
}

/// r141 `test_explicit_all_param_dispatches_all_enabled`.
#[tokio::test]
async fn all_sends_to_the_channels_that_are_on_and_to_no_other() {
    let (rig, log) = desk(Switches {
        bark: false,
        sound: false,
        ..ON
    });
    let answer = post(&rig, r#"{"provider": "all"}"#).await;
    assert_eq!(answer["success"], true);
    assert_eq!(dispatched(&answer), ["system", "web"]);
    let kinds: Vec<NotificationType> = seen(&log).iter().map(|hit| hit.kind).collect();
    assert_eq!(sorted_names(&kinds), ["system", "web"]);
}

/// r141 `test_metadata_marker_set_for_self_test`, `test_self_test_metadata_marker_is_set`.
#[tokio::test]
async fn the_event_carries_the_marks_of_a_self_test() {
    let (rig, log) = desk(ON);
    post(&rig, "{}").await;
    let got = seen(&log);
    assert!(!got.is_empty());
    for hit in &got {
        assert_eq!(hit.metadata.get("r141_self_test"), Some(&json!(true)));
        assert_eq!(hit.metadata.get("provider_param"), Some(&json!("all")));
    }
    post(&rig, r#"{"provider": "Web"}"#).await;
    let last = seen(&log).pop().expect("a hit");
    assert_eq!(last.metadata.get("provider_param"), Some(&json!("web")));
}

/// r141 `test_provider_bark_only`, `test_provider_web_only`, `test_provider_sound_only`,
/// `test_provider_system_only`, `test_swagger_enum_lists_all_providers`. The last one reads the
/// docstring for the five names. Here each of them is accepted, and one channel gets the event.
#[tokio::test]
async fn one_provider_sends_to_that_channel_alone() {
    for kind in ALL_KINDS {
        let (rig, log) = desk(ON);
        let name = kind.as_str();
        let answer = post(&rig, &format!(r#"{{"provider": "{name}"}}"#)).await;
        assert_eq!(answer["success"], true, "{name}");
        assert_eq!(answer["providers_dispatched"], json!([name]));
        let got = seen(&log);
        assert_eq!(got.len(), 1, "{name}");
        assert_eq!(got[0].types, [kind], "{name}");
    }
}

/// r141 `test_uppercase_provider`, `test_provider_trim_whitespace`.
#[tokio::test]
async fn a_provider_is_read_in_lower_case_and_trimmed() {
    let (rig, _) = desk(ON);
    let answer = post(&rig, r#"{"provider": "BARK"}"#).await;
    assert_eq!(answer["providers_dispatched"], json!(["bark"]));
    let answer = post(&rig, r#"{"provider": "  Web  "}"#).await;
    assert_eq!(answer["providers_dispatched"], json!(["web"]));
}

/// r141 `test_unknown_provider_returns_400`, `test_empty_provider_falls_back_to_all`.
#[tokio::test]
async fn a_provider_that_is_none_of_them_is_refused_and_an_empty_one_is_all() {
    let (rig, log) = desk(ON);
    let reply = rig.local("POST", PATH, r#"{"provider": "weibo"}"#).await;
    assert_eq!(reply.status, 400);
    let answer = reply.json();
    assert_eq!(answer["success"], false);
    assert_eq!(answer["error"], "invalid_provider");
    assert!(answer["message"].as_str().expect("text").contains("weibo"));
    assert!(seen(&log).is_empty(), "nothing is sent for a refused name");

    let answer = post(&rig, r#"{"provider": ""}"#).await;
    assert_eq!(answer["success"], true);
    assert_eq!(dispatched(&answer), ["bark", "sound", "system", "web"]);
}

/// r141 `test_global_disabled_returns_success_false_no_dispatch`.
#[tokio::test]
async fn the_global_switch_that_is_off_sends_nothing() {
    let (rig, log) = desk(Switches {
        enabled: false,
        ..ON
    });
    let answer = post(&rig, r#"{"provider": "all"}"#).await;
    assert_eq!(answer["success"], false);
    assert_eq!(answer["event_id"], "");
    assert_eq!(answer["providers_dispatched"], json!([]));
    assert!(answer["message"].as_str().expect("text").contains("禁用"));
    assert!(seen(&log).is_empty());
}

/// r141 `test_specific_provider_not_enabled`, `test_all_providers_disabled`.
#[tokio::test]
async fn a_channel_that_is_off_is_not_sent_to() {
    let (rig, log) = desk(Switches { bark: false, ..ON });
    let answer = post(&rig, r#"{"provider": "bark"}"#).await;
    assert_eq!(answer["success"], false);
    assert_eq!(answer["providers_dispatched"], json!([]));
    assert!(seen(&log).is_empty());

    let (rig, log) = desk(Switches {
        bark: false,
        web: false,
        sound: false,
        system: false,
        ..ON
    });
    let answer = post(&rig, r#"{"provider": "all"}"#).await;
    assert_eq!(answer["success"], false);
    assert_eq!(answer["providers_dispatched"], json!([]));
    assert!(seen(&log).is_empty());
}

/// r141 `test_only_muted_sound_left_names_sound_mute_in_the_message`,
/// `test_sound_mute_excludes_sound_provider`.
#[tokio::test]
async fn a_muted_sound_channel_is_left_out_and_named_when_it_was_the_last() {
    let (rig, log) = desk(Switches {
        bark: false,
        web: false,
        system: false,
        mute: true,
        ..ON
    });
    let answer = post(&rig, r#"{"provider": "all"}"#).await;
    assert_eq!(answer["success"], false);
    assert_eq!(answer["providers_dispatched"], json!([]));
    assert!(
        answer["message"]
            .as_str()
            .expect("text")
            .contains("notification.sound_mute")
    );
    assert!(seen(&log).is_empty());

    let (rig, log) = desk(Switches { mute: true, ..ON });
    let answer = post(&rig, r#"{"provider": "all"}"#).await;
    assert_eq!(dispatched(&answer), ["bark", "system", "web"]);
    let kinds: Vec<NotificationType> = seen(&log).iter().map(|hit| hit.kind).collect();
    assert_eq!(sorted_names(&kinds), ["bark", "system", "web"]);
}

/// r141 `test_custom_title_and_message_passed_through`, `test_default_title_when_omitted`,
/// `test_blank_title_falls_back_to_default`. The default text names the local time of the request.
#[tokio::test]
async fn the_title_and_the_text_are_the_callers_or_the_defaults() {
    let (rig, log) = desk(ON);
    post(
        &rig,
        r#"{"provider": "bark", "title": "Custom Title", "message": "Custom Body"}"#,
    )
    .await;
    post(&rig, r#"{"provider": "bark"}"#).await;
    post(&rig, r#"{"provider": "bark", "title": "   "}"#).await;
    let got = seen(&log);
    assert_eq!(got.len(), 3);
    assert_eq!(
        (got[0].title.as_str(), got[0].message.as_str()),
        ("Custom Title", "Custom Body")
    );
    let default_text = format!(
        "System notification self-test triggered at {} via /api/system/notifications/test",
        start_time()
    );
    for hit in &got[1..] {
        assert_eq!(hit.title, "System self-test");
        assert_eq!(hit.message, default_text);
    }
}

/// r141 `test_rate_limit_present`. The Python test looks for `6 per minute` in the source. The
/// seventh request in a minute is turned away, and a minute later the count starts again.
#[tokio::test]
async fn the_route_stops_at_six_a_minute() {
    let (rig, _) = desk(ON);
    for n in 1..=6 {
        let reply = rig.local("POST", PATH, "{}").await;
        assert_eq!(reply.status, 200, "request {n}");
    }
    let refused = rig.local("POST", PATH, "{}").await;
    assert_eq!(refused.status, 429);
    assert_eq!(refused.json(), json!({"error": "rate_limit_exceeded"}));
    rig.clock.advance(61.0);
    assert_eq!(rig.local("POST", PATH, "{}").await.status, 200);
}
