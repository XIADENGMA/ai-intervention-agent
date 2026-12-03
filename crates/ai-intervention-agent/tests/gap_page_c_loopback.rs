//! The loopback rules of `tests/test_bark_loopback_pwa_redirect_r42.py`, against the Python
//! answers.
//!
//! `tools/golden/vectors/gap_page_c_loopback.py` runs the baseline on the inputs of that file and
//! on a few that sit next to them: `is_loopback_url`, `resolve_external_base_url` with and without
//! `for_external_use`, `suggest_lan_base_url`, and the Bark provider with a loopback link in the
//! metadata, in the template or in `bark_action`. The call that the MCP tool makes with the flag
//! on has its own test.
//!
//! A value that is not text (`None`, `12345`, `"not-an-int"`) has no way into a Rust function
//! that takes `&str` or an `i64`. Those inputs are in the vector, and the replay gives them the
//! answer of a typed API: not a loopback address, and no suggestion.
//!
//! The warnings of the provider are in English in Rust, with the same facts as in Python: which
//! metadata key, which setting. The Python test matches `bark_url_template.*回环地址`, a pattern
//! that also fits the hint for an empty base URL. The vector keeps the three warnings that name a
//! loopback address apart.

mod gap_notify_support;

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::mcp::notifier::external_base_url;
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::mcp::urls as mcp_urls;
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::notify::urls as notify_urls;
use ai_intervention_agent::service::mdns::fakes::ScriptedNetwork;
use ai_intervention_agent::service::mdns::{Card, CardAddress, Family};
use ai_intervention_agent::web::system_host::base_url::{
    OwnAddress, Sections, resolve_external_base_url, suggest_lan_base_url,
};
use aiia_contract::fake_bark::FakeBark;
use aiia_contract::vectors::{self, Replay};
use gap_notify_support::Logs;
use serde_json::{Map, Value, json};
use tracing::Level;

fn data() -> Value {
    vectors::load("gap_page_c_loopback").expect("load vectors")
}

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is not text: {value}"))
}

fn section<'a>(sections: &'a Value, name: &str) -> &'a Map<String, Value> {
    sections[name]
        .as_object()
        .unwrap_or_else(|| panic!("section {name} is missing"))
}

fn family(name: &str) -> Family {
    match name {
        "inet" => Family::V4,
        "inet6" => Family::V6,
        "link" => Family::Other,
        other => panic!("unknown family {other}"),
    }
}

fn cards(list: &Value) -> Vec<Card> {
    list.as_array()
        .expect("cards are a list")
        .iter()
        .map(|entry| Card {
            name: text(&entry["name"], "name").to_owned(),
            up: entry["isup"].as_bool(),
            addresses: entry["addresses"]
                .as_array()
                .expect("addresses are a list")
                .iter()
                .map(|address| CardAddress {
                    family: family(text(&address["family"], "family")),
                    address: text(&address["address"], "address").to_owned(),
                })
                .collect(),
        })
        .collect()
}

#[test]
fn a_loopback_address_is_one_for_both_ports_of_the_helper() {
    // TestIsLoopbackUrl. The helper exists twice in Rust, once for the notifier and once for the
    // MCP tool, because each process had its own copy in Python.
    let mut replay = Replay::new();
    for case in list(&data()["loopback"], "loopback") {
        let url = case["in"].as_str();
        let notifier = url.is_some_and(notify_urls::is_loopback_url);
        let tool = url.is_some_and(mcp_urls::is_loopback_url);
        replay.check(
            "notify::urls::is_loopback_url",
            &case["in"],
            &json!(notifier),
            &case["out"],
        );
        replay.check(
            "mcp::urls::is_loopback_url",
            &case["in"],
            &json!(tool),
            &case["out"],
        );
    }
    replay.finish("gap_page_c_loopback loopback");
}

#[test]
fn the_address_for_other_devices_drops_a_loopback_address_as_python_does() {
    // TestResolveExternalBaseUrlForExternalUse
    let mut replay = Replay::new();
    for case in list(&data()["resolve"], "resolve") {
        let input = &case["in"];
        let own = input["own"].as_object().map(|own| OwnAddress {
            host: text(&own["host"], "host"),
            port: own["port"].as_i64().expect("a port"),
            external_base_url: text(&own["external_base_url"], "external_base_url"),
        });
        let sections = Sections {
            web_ui: section(&input["sections"], "web_ui"),
            mdns: section(&input["sections"], "mdns"),
            network_security: section(&input["sections"], "network_security"),
        };
        let for_external_use = input["for_external_use"].as_bool().expect("a flag");
        let got = resolve_external_base_url(own.as_ref(), &sections, for_external_use);
        replay.check(
            text(&case["name"], "name"),
            input,
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("gap_page_c_loopback resolve");
}

#[test]
fn the_tool_asks_for_the_address_that_a_phone_can_open() {
    // TestServerFeedbackUsesForExternalUse: `server_feedback.py` calls
    // `resolve_external_base_url(config, for_external_use=True)`, so a loopback address never
    // reaches the push. The Rust tool has one function for that call. It has to give the answer of
    // Python with the flag on, for every address of the vector that has one.
    let mut replay = Replay::new();
    for case in list(&data()["resolve"], "resolve") {
        let input = &case["in"];
        let Some(own) = input["own"].as_object() else {
            continue;
        };
        if input["for_external_use"] != json!(true) {
            continue;
        }
        let settings = WebUiSettings {
            host: text(&own["host"], "host").to_owned(),
            port: own["port"].as_i64().expect("a port"),
            language: "en".to_owned(),
            timeout: 30,
            max_retries: 3,
            retry_delay: 1.0,
            external_base_url: text(&own["external_base_url"], "external_base_url").to_owned(),
            mdns_hostname: "ai.local".to_owned(),
            trusted_hosts: Vec::new(),
            replace_older_web_ui: true,
        };
        let sections = Sections {
            web_ui: section(&input["sections"], "web_ui"),
            mdns: section(&input["sections"], "mdns"),
            network_security: section(&input["sections"], "network_security"),
        };
        let got = external_base_url(&settings, &sections);
        replay.check(
            text(&case["name"], "name"),
            input,
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("gap_page_c_loopback tool");
}

#[test]
fn the_lan_suggestion_follows_the_probe_as_python_does() {
    // TestSuggestLanBaseUrl: a port that is no port, a LAN card, no card, and a card list that
    // cannot be read. The reads of the probe are those of the Python run.
    let mut replay = Replay::new();
    for case in list(&data()["suggest"], "suggest") {
        let input = &case["in"];
        let Some(port) = input["port"].as_i64() else {
            // A value that is no integer cannot be given to a typed port: no suggestion.
            replay.check(
                text(&case["name"], "name"),
                input,
                &Value::Null,
                &case["out"],
            );
            continue;
        };
        let sections = Sections {
            web_ui: section(&input["sections"], "web_ui"),
            mdns: section(&input["sections"], "mdns"),
            network_security: section(&input["sections"], "network_security"),
        };
        let network = ScriptedNetwork::new(
            cards(&input["network"]["cards"]),
            input["network"]["route"].as_str().map(str::to_owned),
        );
        network.fail_cards_from(
            input["fail_from"]
                .as_u64()
                .map(|read| usize::try_from(read).expect("a read count")),
        );
        let got = suggest_lan_base_url(port, &sections, &network);
        let label = text(&case["name"], "name");
        replay.check(label, input, &json!(got), &case["out"]);
        replay.check(
            &format!("{label}: reads"),
            input,
            &json!(network.calls()),
            &case["reads"],
        );
    }
    replay.finish("gap_page_c_loopback suggest");
}

/// What the provider did with one event: the answer, the `url` of the push, and the warnings that
/// name a loopback address.
async fn push(action: &str, template: &str, metadata: &Value) -> Value {
    let server = FakeBark::start(Vec::new()).expect("a stand-in Bark server");
    let config = NotificationConfig {
        bark_enabled: true,
        bark_url: format!("{}/push", server.base_url()),
        bark_device_key: "device-key-stub".to_owned(),
        bark_action: action.to_owned(),
        bark_url_template: template.to_owned(),
        ..NotificationConfig::default()
    };
    let provider =
        BarkNotificationProvider::new(SettingsHandle::new(config), Arc::new(SystemClock::new()));
    let mut event = NotificationEvent::new(
        "evt",
        "t",
        "m",
        NotificationTrigger::Immediate,
        1_700_000_000.0,
    );
    event.types = vec![NotificationType::Bark];
    for (key, value) in metadata.as_object().cloned().unwrap_or_default() {
        event.metadata.insert(key, value);
    }

    let (logs, guard) = Logs::capture();
    let delivery = provider.send(&event).await.expect("the channel answers");
    drop(guard);
    provider.close();
    let seen = server.wait_for(1, Duration::from_secs(10));
    assert_eq!(seen.len(), 1, "one push");
    let pushed: Value = serde_json::from_str(&seen[0].body).expect("a JSON push");
    let warnings: Vec<String> = logs
        .at_least(Level::WARN)
        .into_iter()
        .map(|line| line.text)
        .collect();
    let metadata_key = ["url", "web_ui_url", "action_url", "link"]
        .into_iter()
        .find(|key| {
            warnings.iter().any(|line| {
                line.contains("a metadata link points to this machine")
                    && line.contains(&format!("key=\"{key}\""))
            })
        });
    json!({
        "ok": delivery.ok,
        "url": pushed.get("url").cloned().unwrap_or(Value::Null),
        "metadata_warning": metadata_key,
        "template_warning": warnings
            .iter()
            .any(|line| line.contains("the rendered bark_url_template points to this machine")),
        "action_warning": warnings
            .iter()
            .any(|line| line.contains("bark_action is a loopback address")),
    })
}

#[tokio::test]
async fn the_bark_push_leaves_out_a_loopback_link_and_says_why_as_python_does() {
    // TestBarkProviderLoopbackSuppression, TestBarkProviderExistingBehaviorIntact and
    // TestLoopbackSuppressionLogsWarning.
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["bark"], "bark") {
        let input = &case["in"];
        let got = push(
            text(&input["action"], "action"),
            text(&input["template"], "template"),
            &input["metadata"],
        )
        .await;
        replay.check(text(&case["name"], "name"), input, &got, &case["out"]);
    }
    replay.finish("gap_page_c_loopback bark");
}
