//! The locks of
//! `tests/test_the_answer_counter_counts_bytes_against_the_servers_limit_r1037.py` that are not
//! a recorded request: where the limit is written, and what the page tells the counter.
//!
//! The route half, where the server takes a text field of exactly the limit and refuses one byte
//! more, replays in `submit_routes.rs` from `contract/vectors/submit_limit.json`. The counter that
//! reads the limit from the page is in `aiia-ui-core/tests/answer_counter.rs`.
//!
//! Not ported: `test_the_configured_limit_follows_the_constant` and the part of
//! `test_the_page_carries_the_limit_the_server_enforces` that sets
//! `app.config["MAX_FORM_MEMORY_SIZE"]` to other values read the Flask configuration, and the
//! Rust server has none: the limit is one constant that the form reader and the page both use.
//! `test_a_bare_instance_without_an_app_gives_an_empty_limit` builds a Python object without its
//! constructor.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::TaskQueue;
use ai_intervention_agent::web::body::{MAX_FORM_MEMORY_SIZE, MAX_TEXT_FIELD_BYTES};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::uploads::form::FormConfig;
use ai_intervention_agent::web::{self, AppState};
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use regex::Regex;
use tower::ServiceExt;

mod page_build;

/// `test_the_limit_is_written_down_once_and_configured_explicitly`: the limit is 500,000 bytes,
/// and the reader of forms takes its limit from the same constant that the page prints.
#[test]
fn the_limit_is_written_down_once_and_configured_explicitly() {
    assert_eq!(MAX_TEXT_FIELD_BYTES, 500_000);
    assert_eq!(MAX_FORM_MEMORY_SIZE, MAX_TEXT_FIELD_BYTES);
    assert_eq!(
        FormConfig::WEB_UI.max_form_memory_size as u64,
        MAX_TEXT_FIELD_BYTES
    );
}

/// The first half of `test_the_page_carries_the_limit_the_server_enforces`: the counter under
/// the answer box carries the limit.
#[tokio::test]
async fn the_page_carries_the_limit_the_server_enforces() {
    let clock = Arc::new(ManualClock::new(1_700_000_000.25));
    let queue = Arc::new(TaskQueue::new(10, None, clock.clone()));
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        8081,
        Arc::new(ConfigHandle::new(Config::default())),
        WebSettings {
            wasm_ui: page_build::ui(),
            ..WebSettings::default()
        },
        clock.clone(),
        Arc::new(FixedCards::default()),
        queue,
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    );
    let mut request = Request::builder()
        .uri("/")
        .header("host", "127.0.0.1:8081")
        .header("accept-language", "en")
        .body(Body::empty())
        .expect("a request");
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let response = web::app(state).oneshot(request).await.expect("served");
    let (parts, body) = response.into_parts();
    assert_eq!(parts.status, StatusCode::OK);
    let bytes = to_bytes(body, 1 << 24).await.expect("a body");
    let html = String::from_utf8(bytes.to_vec()).expect("a text page");

    let tag = Regex::new(r#"<span[^>]*id="feedback-char-counter"[^>]*>"#)
        .expect("pattern")
        .find(&html)
        .expect("the page has a counter under the answer box")
        .as_str();
    assert!(tag.contains(r#"data-max-bytes="500000""#), "{tag}");
}
