//! The checks that `tests/test_integration.py` makes on the pages and files that the Web UI
//! serves, asked of the Rust server with the same words.
//!
//! The Python tests fetch a file and look for a name in its text. A server that serves a stale or
//! wrong file would keep every status code and lose these names.
//! `contract/vectors/assets_files.json.gz` already says that each file has the length and
//! checksum of Python's copy, so these tests do not repeat the bytes.
//!
//! Locks, by the name of the Python test:
//!
//! - `test_index_contains_zero_host_redirect`
//! - `test_main_css_has_markdown_code_wrapping_rules`
//!
//! Not kept: `test_app_js_has_sprout_fallback`, `test_app_js_has_code_insert_and_paste_guards`,
//! `test_multi_task_polling_governance_present`, `test_multi_task_supports_task_deep_links` and
//! `test_multi_task_mathjax_lazy_load_present` looked for names in `app.js`, `multi_task.js`,
//! `notification-manager.js` and `image-upload.js`. Those scripts are gone, and the Rust page has
//! its own tests for the sprout, the code fence, the poll rules, the deep links and the MathJax
//! load.

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use rig::Setup;

#[tokio::test]
async fn the_style_sheet_lets_markdown_code_wrap() {
    // test_main_css_has_markdown_code_wrapping_rules: the Python test drops every space first,
    // because the served file may be the minified copy.
    let rig = Setup::default().build();
    let reply = rig.local("GET", "/static/css/main.css", "").await;
    assert_eq!(reply.status, 200);
    let css = reply.body.replace(' ', "");
    for rule in [
        "overflow-wrap:anywhere",
        "white-space:pre-wrap",
        "white-space:break-spaces",
    ] {
        assert!(css.contains(rule), "main.css has no `{rule}`");
    }
}

#[tokio::test]
async fn the_index_page_sends_a_zero_host_to_the_loopback_at_once() {
    // test_index_contains_zero_host_redirect
    let rig = Setup::default().build();
    let reply = rig.local("GET", "/", "").await;
    assert_eq!(reply.status, 200);
    assert!(reply.body.contains("redirectZeroHostToLoopback"));
    assert!(reply.body.contains("0.0.0.0"));
}
