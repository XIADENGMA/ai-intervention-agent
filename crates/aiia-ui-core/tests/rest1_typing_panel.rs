//! The typing extension in the page of the port and in the script of the editor panel.
//!
//! The panel (`packages/vscode/webview-ui.js`) stays JavaScript and keeps its own copy of the
//! rules. The server answers both front ends, so they must ask for the same thing and wait the
//! same times. The Python test of r883 compares the numbers of the old page script with the
//! numbers of the panel. The page of the port replaces the old script, so these tests compare the
//! constants of the port with the text of the panel.
//!
//! Locks the cases of `TestNumbersAgree` in
//! `tests/test_typing_extension_keeps_the_task_alive_r883.py` that compare the two front ends.
//! The class `TestVscodePanel` of that file runs the functions of the panel, which this port
//! does not touch, and has no counterpart.

use std::path::PathBuf;

use aiia_types::{ExtendReason, ExtendRequest};
use aiia_ui_core::countdown::{
    TYPING_EXTEND_MIN_GAP_MS, TYPING_EXTEND_SECONDS, TYPING_HOLD_IDLE_MS, TYPING_HOLD_TRIGGER_S,
};
use serde_json::json;

/// What the route allows: ten requests in a minute.
const ROUTE_LIMIT_PER_MINUTE: f64 = 10.0;

fn panel() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("packages/vscode/webview-ui.js");
    std::fs::read_to_string(&path).expect("the script of the editor panel")
}

/// The number that the panel gives `name`: `const NAME = 10 * 1000` is 10000. A product of
/// plain numbers is all the panel writes there.
fn declared(source: &str, name: &str) -> f64 {
    let prefix = format!("const {name} = ");
    let rest = source
        .lines()
        .find_map(|line| line.trim_start().strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("the panel declares no {name}"));
    let expression = rest.split("//").next().unwrap_or(rest);
    expression
        .split('*')
        .map(|factor| {
            factor
                .trim()
                .parse::<f64>()
                .unwrap_or_else(|_| panic!("{name} is not a product of numbers: {rest}"))
        })
        .product()
}

/// Locks `test_both_front_ends_send_the_same_typing_extension`. The body that the page sends is
/// the one that the panel writes in its own source.
#[test]
fn the_panel_sends_the_typing_extension_that_the_page_sends() {
    let sent = serde_json::to_value(ExtendRequest {
        seconds: TYPING_EXTEND_SECONDS,
        reason: ExtendReason::Typing,
    })
    .expect("a request writes JSON");
    assert_eq!(sent, json!({"seconds": 60, "reason": "typing"}));
    let literal = format!(
        "JSON.stringify({{ seconds: {}, reason: '{}' }})",
        sent["seconds"],
        sent["reason"].as_str().expect("a reason")
    );
    assert!(
        panel().contains(&literal),
        "the panel does not send {literal}"
    );
}

/// Locks `test_the_trigger_window_is_the_same_in_both`.
#[test]
fn the_panel_asks_in_the_same_last_seconds() {
    assert_eq!(
        declared(&panel(), "TYPING_HOLD_TRIGGER_S"),
        TYPING_HOLD_TRIGGER_S
    );
}

/// Locks `test_typing_counts_as_recent_for_the_same_time_in_both`.
#[test]
fn a_key_counts_as_recent_for_the_same_time_in_the_panel() {
    let idle = declared(&panel(), "TYPING_HOLD_IDLE_MS");
    assert_eq!(idle, TYPING_HOLD_IDLE_MS);
    assert_eq!(idle, 10_000.0);
}

/// Locks `test_the_minimum_gap_is_the_same_and_fits_the_route_limit`.
#[test]
fn the_panel_waits_the_same_gap_and_stays_under_the_limit_of_the_route() {
    let gap = declared(&panel(), "TYPING_EXTEND_MIN_GAP_MS");
    assert_eq!(gap, TYPING_EXTEND_MIN_GAP_MS);
    assert!(
        60_000.0 / gap <= ROUTE_LIMIT_PER_MINUTE,
        "a gap of {gap} ms"
    );
}
