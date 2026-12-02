//! Replays `contract/vectors/notify_providers.json.gz`, recorded from the runtime
//! `NotificationConfig` and from the web, sound and system channels of Python.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::sound::SoundNotificationProvider;
use ai_intervention_agent::notify::providers::system::{
    DesktopNotifier, SystemNotificationProvider,
};
use ai_intervention_agent::notify::providers::web::WebNotificationProvider;
use ai_intervention_agent::notify::providers::{
    NotificationProvider, create_notification_providers,
};
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn section(values: &Value) -> NotificationConfig {
    serde_json::from_value(values.clone()).expect("section values")
}

fn event_from(fields: &Value) -> NotificationEvent {
    let mut event = NotificationEvent::new(
        fields["id"].as_str().expect("id"),
        fields["title"].as_str().expect("title"),
        fields["message"].as_str().expect("message"),
        NotificationTrigger::Immediate,
        fields["timestamp"].as_f64().expect("timestamp"),
    );
    event.metadata = fields["metadata"].as_object().expect("metadata").clone();
    event
}

/// Send `repeat` times, as the recorder did, and return what each send left behind.
async fn run_sends(
    provider: &dyn NotificationProvider,
    fields: &Value,
    steps: usize,
) -> Vec<Value> {
    let mut event = event_from(fields);
    let mut out = Vec::new();
    for _ in 0..steps {
        let delivery = provider.send(&event).await.expect("send");
        for (key, value) in delivery.metadata {
            event.metadata.insert(key, value);
        }
        out.push(json!({"ok": delivery.ok, "metadata": event.metadata}));
    }
    out
}

#[test]
fn settings_are_checked_as_python_checks_them() {
    let data = vectors::load("notify_providers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "settings") {
        let stored = SettingsHandle::new(section(&case["in"])).snapshot();
        let dumped = serde_json::to_value(&*stored).expect("dump");
        let want = case["out"].as_object().expect("out");
        let got: Map<String, Value> = want
            .keys()
            .map(|key| (key.clone(), dumped[key].clone()))
            .collect();
        replay.check("settings", &case["in"], &Value::Object(got), &case["out"]);
    }
    replay.finish("notify_providers settings");
}

#[tokio::test]
async fn web_channel_matches_python() {
    let data = vectors::load("notify_providers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "web") {
        let settings = SettingsHandle::new(section(&case["config"]));
        let provider = WebNotificationProvider::new(settings, Arc::new(ManualClock::new(0.0)));
        let want = case["steps"].as_array().expect("steps");
        let got = run_sends(&provider, &case["event"], want.len()).await;
        replay.check(
            "web send",
            &json!({"config": case["config"], "event": case["event"]}),
            &Value::Array(got),
            &case["steps"],
        );
    }
    replay.finish("notify_providers web");
}

#[tokio::test]
async fn sound_channel_matches_python() {
    let data = vectors::load("notify_providers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "sound") {
        let provider =
            SoundNotificationProvider::new(SettingsHandle::new(section(&case["config"])));
        let want = case["steps"].as_array().expect("steps");
        let got = run_sends(&provider, &case["event"], want.len()).await;
        replay.check(
            "sound send",
            &json!({"config": case["config"], "event": case["event"]}),
            &Value::Array(got),
            &case["steps"],
        );
    }
    replay.finish("notify_providers sound");
}

#[test]
fn web_clients_match_python() {
    let data = vectors::load("notify_providers").expect("load vectors");
    let mut replay = Replay::new();
    for run in cases(&data, "clients") {
        let clock = Arc::new(ManualClock::new(1000.0));
        let provider = WebNotificationProvider::new(SettingsHandle::default(), clock.clone());
        let mut now = 1000.0;
        for step in run.as_array().expect("steps") {
            let next = step["now"].as_f64().expect("now");
            clock.advance(next - now);
            now = next;
            let id = step["id"].as_str().expect("id");
            match step["op"].as_str().expect("op") {
                "register" => {
                    let info = step["info"].as_object().expect("info").clone();
                    provider.register_client(id, info);
                }
                _ => provider.unregister_client(id),
            }
            replay.check(
                "web clients",
                &json!({"op": step["op"], "id": step["id"]}),
                &Value::Object(provider.clients()),
                &step["clients"],
            );
        }
    }
    replay.finish("notify_providers clients");
}

#[test]
fn the_factory_creates_the_channels_that_are_on() {
    let data = vectors::load("notify_providers").expect("load vectors");
    let mut replay = Replay::new();
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(0.0));
    for case in cases(&data, "factory") {
        let settings = SettingsHandle::new(section(&case["in"]));
        let created = create_notification_providers(&settings, &clock);
        // The recorder cannot say whether the system channel exists in its environment, so
        // only the other three are compared. Here the system channel is there when it can
        // show a notification, which is always.
        let types: Vec<Value> = created
            .keys()
            .filter(|kind| **kind != NotificationType::System)
            .map(|kind| json!(kind))
            .collect();
        replay.check("factory", &case["in"], &Value::Array(types), &case["types"]);
        assert!(created.contains_key(&NotificationType::System));
        for (kind, provider) in &created {
            assert_eq!(provider.notification_type(), *kind);
        }
    }
    replay.finish("notify_providers factory");
}

/// A stand-in for the system: it records each call and fails when told to.
struct FakeDesktop {
    calls: Mutex<Vec<Value>>,
    fail: bool,
}

impl DesktopNotifier for FakeDesktop {
    fn show(
        &self,
        title: &str,
        message: &str,
        app_name: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.calls.lock().expect("calls").push(json!({
            "title": title,
            "message": message,
            "app_name": app_name,
            "timeout": timeout.as_secs(),
        }));
        if self.fail {
            Err("no service".to_owned())
        } else {
            Ok(())
        }
    }
}

#[tokio::test]
async fn system_channel_matches_python() {
    let data = vectors::load("notify_providers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "system") {
        let mode = case["mode"].as_str().expect("mode");
        let desktop = Arc::new(FakeDesktop {
            calls: Mutex::new(Vec::new()),
            fail: mode == "raise",
        });
        let provider = match mode {
            "unsupported" | "no_handle" => SystemNotificationProvider::with_notifier(None),
            _ => SystemNotificationProvider::with_notifier(Some(desktop.clone())),
        };
        let event = event_from(&case["event"]);
        let delivery = provider.send(&event).await.expect("send");
        let got = json!({
            "ok": delivery.ok,
            "calls": desktop.calls.lock().expect("calls").clone(),
        });
        let want = json!({"ok": case["ok"], "calls": case["calls"]});
        replay.check(
            "system send",
            &json!({"mode": case["mode"], "event": case["event"]}),
            &got,
            &want,
        );
    }
    replay.finish("notify_providers system");
}

#[tokio::test]
async fn system_channel_turns_itself_off_after_a_failure() {
    let desktop = Arc::new(FakeDesktop {
        calls: Mutex::new(Vec::new()),
        fail: true,
    });
    let provider = SystemNotificationProvider::with_notifier(Some(desktop.clone()));
    let event = NotificationEvent::new("e", "t", "m", NotificationTrigger::Immediate, 1.0);
    assert!(provider.supported());
    assert!(!provider.send(&event).await.expect("send").ok);
    assert!(!provider.supported());
    assert!(!provider.send(&event).await.expect("send").ok);
    assert_eq!(desktop.calls.lock().expect("calls").len(), 1);
}
