//! Replays `contract/vectors/mcp_notifier.json.gz`: what `_dispatch_new_task_notification` of
//! `server_feedback.py` hands to `send_notification` when the tool creates a task. The Python side
//! ran the real function against a manager that only wrote down its arguments.
//!
//! Three sets: the title for every language setting and system language, prompts around the cut of
//! the message (100 characters) and of the full prompt (4000 characters), and random input.

use ai_intervention_agent::i18n;
use ai_intervention_agent::mcp::notifier::{NewTask, external_base_url, new_task_request};
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::web::system_host::base_url::Sections;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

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

/// The settings that the task reads are the address, the port and the language. The rest has no
/// part in the notification, so it keeps the defaults.
fn web_ui(input: &Value) -> WebUiSettings {
    WebUiSettings {
        host: text(&input["host"], "host").to_owned(),
        port: input["port"].as_i64().expect("a port"),
        language: text(&input["language"], "language").to_owned(),
        external_base_url: text(&input["external_base_url"], "external_base_url").to_owned(),
        timeout: 30,
        max_retries: 3,
        retry_delay: 1.0,
        mdns_hostname: String::new(),
        trusted_hosts: Vec::new(),
        replace_older_web_ui: true,
    }
}

fn system_language(value: &Value) -> Option<&'static str> {
    value.as_str().map(|tag| {
        i18n::supported_lang(tag).unwrap_or_else(|| panic!("{tag} is not a supported language"))
    })
}

fn replay_set(set: &str) {
    let data = vectors::load("mcp_notifier").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data[set], set) {
        let input = &case["in"];
        let settings = web_ui(&input["web_ui"]);
        let sections = Sections {
            web_ui: section(&input["sections"], "web_ui"),
            mdns: section(&input["sections"], "mdns"),
            network_security: section(&input["sections"], "network_security"),
        };
        let base_url = external_base_url(&settings, &sections);
        let task = NewTask {
            task_id: text(&input["task_id"], "task_id"),
            message: text(&input["message"], "message"),
            web_ui: &settings,
        };
        let system = system_language(&input["system_lang"]);
        let request = new_task_request(
            &task,
            input["bark_markdown"].as_bool().expect("a flag"),
            &base_url,
            || system,
        );
        let types: Vec<&str> = request
            .types
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|kind| kind.as_str())
            .collect();
        let got = json!({
            "title": request.title,
            "message": request.message,
            "metadata": request.metadata,
            "trigger": request.trigger.as_str(),
            "types": types,
            "skip_unavailable": request.skip_unavailable,
        });
        replay.check("new_task_request", input, &got, &case["out"]);
    }
    replay.finish(&format!("mcp_notifier {set}"));
}

#[test]
fn the_title_matches_python() {
    replay_set("title");
}

#[test]
fn the_cut_message_and_the_full_prompt_match_python() {
    replay_set("message");
}

#[test]
fn random_tasks_match_python() {
    replay_set("random");
}
