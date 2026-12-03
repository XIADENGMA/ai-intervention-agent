//! The checks that `tests/test_integration.py` makes on the pages and scripts that the Web UI
//! serves, asked of the Rust server with the same words.
//!
//! The Python tests fetch a file and look for a name in its text. The names are what the page
//! needs to work: the fallback of the sprout, the guards of the editor, the polling rules, the
//! deep links and the lazy load of MathJax. A server that serves a stale or wrong file would keep
//! every status code and lose these names. `contract/vectors/assets_files.json.gz` already says
//! that each file has the length and checksum of Python's copy, so these tests do not repeat the
//! bytes. They keep the assertion of the Python test next to its name.
//!
//! Locks, by the name of the Python test:
//!
//! - `test_index_contains_zero_host_redirect`
//! - `test_app_js_has_sprout_fallback`
//! - `test_app_js_has_code_insert_and_paste_guards`
//! - `test_main_css_has_markdown_code_wrapping_rules`
//! - `test_multi_task_polling_governance_present`
//! - `test_multi_task_supports_task_deep_links`
//! - `test_multi_task_mathjax_lazy_load_present`

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use rig::Setup;

/// One check of the Python file: the test, the URL it fetches and the words that must be in it.
struct Check {
    test: &'static str,
    url: &'static str,
    words: &'static [&'static str],
}

const SCRIPT_CHECKS: &[Check] = &[
    Check {
        test: "test_app_js_has_sprout_fallback",
        url: "/static/js/app.js",
        words: &[
            "renderSproutFallback",
            "sproutGrow",
            "/static/lottie/sprout.json",
        ],
    },
    Check {
        test: "test_app_js_has_sprout_fallback",
        url: "/static/js/notification-manager.js",
        words: &[
            "/notification-service-worker.js",
            "bindAutoPermissionRequest",
            "showSystemNotification",
        ],
    },
    Check {
        test: "test_app_js_has_code_insert_and_paste_guards",
        url: "/static/js/app.js",
        words: &[
            "buildMarkdownCodeFence",
            "needsTrailingNewline",
            "ClipboardReadTimeout",
        ],
    },
    Check {
        test: "test_app_js_has_code_insert_and_paste_guards",
        url: "/static/js/image-upload.js",
        words: &["dataUriOnly"],
    },
    Check {
        test: "test_multi_task_polling_governance_present",
        url: "/static/js/multi_task.js",
        words: &["AbortController", "visibilitychange", "no-store"],
    },
    Check {
        test: "test_multi_task_supports_task_deep_links",
        url: "/static/js/multi_task.js",
        words: &[
            "getDeepLinkedTaskIdFromUrl",
            "tryApplyDeepLinkedTask",
            "task_id",
            "switchTask(targetTaskId)",
        ],
    },
    Check {
        test: "test_multi_task_mathjax_lazy_load_present",
        url: "/static/js/multi_task.js",
        words: &["loadMathJaxIfNeeded"],
    },
];

#[tokio::test]
async fn the_scripts_keep_the_names_that_the_page_needs() {
    let rig = Setup::default().build();
    for check in SCRIPT_CHECKS {
        let reply = rig.local("GET", check.url, "").await;
        assert_eq!(
            reply.status, 200,
            "{}: {} is not served",
            check.test, check.url
        );
        for word in check.words {
            assert!(
                reply.body.contains(word),
                "{}: {} has no `{word}`",
                check.test,
                check.url
            );
        }
    }
}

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
