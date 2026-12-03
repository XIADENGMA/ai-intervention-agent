//! Replays `contract/vectors/routes_swagger.json`, recorded with the inputs of
//! `tests/test_lazy_swagger_optin_r23_3.py`.
//!
//! The switch has eighteen values in the Python tests, five of them with white space or an
//! unknown word, and the page has seven checks. The replay reads each value through
//! `swagger_enabled` and asks the router for `/apidocs/` and `/apidocs`, then compares the facts
//! that the Python tests read from the answer.
//!
//! Locks `TestEnvTruthyParsing` (ten cases) and `TestFallbackHtmlBody` (seven cases), except the
//! three words of the page that changed at the cutover: the Python page told the reader to set a
//! variable and restart, and the Rust page says that the docs are not available (decision
//! `cutover-apidocs-text`). The cases that need a live Swagger UI have no replay: see
//! `routes_swagger_switch_on.rs` and the decision `swagger-live-open`.

use std::sync::Arc;

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::tasks::TaskQueue;
use ai_intervention_agent::web::routes::apidocs::swagger_enabled;
use aiia_contract::vectors::{self, Replay};
use routes_support::{Answer, app_with, get};
use serde_json::{Value, json};

mod routes_support;

fn recorded<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn the_switch_reads_the_values_of_the_python_tests() {
    let data = vectors::load("routes_swagger").expect("load vectors");
    let mut replay = Replay::new();
    for case in recorded(&data, "switch") {
        // A variable that is not set reads as the empty text.
        let raw = case[0].as_str().unwrap_or("");
        replay.check(
            "_is_swagger_enabled_via_env",
            &case[0],
            &json!(swagger_enabled(raw)),
            &case[1],
        );
    }
    replay.finish("routes_swagger switch");
}

/// What the Python tests read from one answer of the page.
fn facts(answer: &Answer) -> Value {
    let text = &answer.text;
    json!({
        "status": answer.status,
        "content_type": answer.content_type,
        "names_the_variable": text.contains("AI_AGENT_ENABLE_SWAGGER"),
        "shows_the_value_one": text.contains("=1"),
        "says_restart": text.contains("restart"),
        "says_reload": text.contains("reload"),
        "links_to_github": text.contains("github.com/XIADENGMA/ai-intervention-agent"),
        "bytes": text.len(),
        "under_two_kilobytes": text.len() < 2048,
    })
}

/// The facts that did not change at the cutover. The others are the three words of the Python page
/// (`names_the_variable`, `shows_the_value_one`, `says_restart`) and its length, which the Rust page
/// states the other way round, and they are checked below.
fn kept(facts: &Value) -> Value {
    json!({
        "status": facts["status"],
        "content_type": facts["content_type"],
        "says_reload": facts["says_reload"],
        "links_to_github": facts["links_to_github"],
        "under_two_kilobytes": facts["under_two_kilobytes"],
    })
}

#[tokio::test]
async fn the_page_answers_both_paths_with_the_facts_of_the_python_tests() {
    let data = vectors::load("routes_swagger").expect("load vectors");
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000.0));
    let queue = Arc::new(TaskQueue::new(10, None, clock.clone()));
    let app = app_with(clock, queue, Arc::new(ConfigHandle::new(Config::default())));
    let mut replay = Replay::new();

    for path in ["/apidocs/", "/apidocs"] {
        let first = get(&app, path).await;
        let seen = facts(&first);
        replay.check(
            "the page",
            &json!(path),
            &kept(&seen),
            &kept(&data["page"][path]),
        );
        // What the Python page said and the Rust page no longer says.
        assert_eq!(seen["names_the_variable"], false, "{path}");
        assert_eq!(seen["shows_the_value_one"], false, "{path}");
        assert_eq!(seen["says_restart"], false, "{path}");
        assert!(first.text.contains("API docs are not available"), "{path}");
        // The Python test sets the variable after the start and reads the same page. A process
        // cannot change its own variable here, so the check is that two answers are one page.
        if path == "/apidocs/" {
            let second = get(&app, path).await;
            replay.check(
                "the page does not change",
                &json!(path),
                &json!(first.text == second.text),
                &data["page"]["same_after_the_variable_is_set"],
            );
        }
    }
    replay.finish("routes_swagger page");
}
