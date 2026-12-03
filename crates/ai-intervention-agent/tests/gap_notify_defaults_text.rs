//! The cases of `tests/test_blank_bark_url_means_the_default_on_both_pages_r1093.py` that read
//! files which stay in the repository: the locale texts, the configuration pages, and the
//! spelling of the two defaults in the page, locales, template and docs. The page is Rust now, so
//! its spelling is read from `settings_rules/settings.rs` and not from `settings-manager.js`.
//!
//! The Python scan also reads three Python files (the notification route, the manager and the
//! shared types). The Rust defaults are typed values, and the route tests in
//! `gap_notify_test_bark_route.rs` lock that an absent key gives the default address and the
//! default template. So the scan here reads the files that stay.
//!
//! Cases with no test here:
//!
//! - `test_the_scan_sees_the_spellings_it_is_meant_to_check` and `test_the_scans_refuse_a_variant`
//!   test the scanner of the Python file, which is a test of another test. The scanner below has
//!   its own check of both, `the_scan_refuses_a_variant_and_sees_the_spellings`.
//! - `test_the_openapi_document_says_what_the_route_and_the_screens_do` reads the live Swagger
//!   document, which the port does not serve (decision `swagger-live-open`).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

const DEFAULT_URL: &str = "https://api.day.app/push";
const DEFAULT_TEMPLATE: &str = "{base_url}/?task_id={task_id}";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    let path = root().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

const STATIC: &str = "src/ai_intervention_agent/static";
const PAGE: &str = "crates/aiia-ui-core/src/settings_rules/settings.rs";
const VSCODE: &str = "packages/vscode";

/// The files of the scan that stay: the Python files of the Python list are not here.
const SCANNED: [&str; 13] = [
    "crates/aiia-ui-core/src/settings_rules/settings.rs",
    "src/ai_intervention_agent/static/locales/en.json",
    "src/ai_intervention_agent/static/locales/zh-CN.json",
    "src/ai_intervention_agent/static/locales/zh-TW.json",
    "src/ai_intervention_agent/templates/web_ui.html",
    "packages/vscode/webview-settings-ui.js",
    "packages/vscode/webview-notify-core.js",
    "packages/vscode/locales/en.json",
    "packages/vscode/locales/zh-CN.json",
    "packages/vscode/locales/zh-TW.json",
    "config.toml.default",
    "docs/configuration.md",
    "docs/configuration.zh-CN.md",
];

/// The characters that end a spelling of the address: `[^\s"'<>，。）)`]*` of the Python scan is
/// what follows `push` when the spelling is longer.
fn ends_a_spelling(next: Option<char>) -> bool {
    next.is_none_or(|c| c.is_whitespace() || "\"'<>，。）)`".contains(c))
}

/// The ways the address is spelled wrong in `text`: a scheme that is not `https://`, no scheme,
/// or more after `push`. Each is the text of the offending spelling.
fn bad_url_spellings(text: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let needle = "api.day.app/push";
    for (at, _) in text.match_indices(needle) {
        let before = &text[..at];
        let after = &text[at + needle.len()..];
        let scheme_ok = before.ends_with("https://") && !before.ends_with("http://");
        if !scheme_ok || !ends_a_spelling(after.chars().next()) {
            let from = at.saturating_sub(8);
            bad.push(
                text[from..at + needle.len() + after.chars().next().map_or(0, char::len_utf8)]
                    .to_owned(),
            );
        }
    }
    bad
}

/// The spellings of the template that have more after `task_id}`.
fn bad_template_spellings(text: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for (at, _) in text.match_indices(DEFAULT_TEMPLATE) {
        let after = &text[at + DEFAULT_TEMPLATE.len()..];
        let next = after.chars().next();
        let ends = next.is_none_or(|c| c.is_whitespace() || "\"'`".contains(c));
        if !ends {
            bad.push(
                text[at..at + DEFAULT_TEMPLATE.len() + next.map_or(0, char::len_utf8)].to_owned(),
            );
        }
    }
    bad
}

/// `test_every_spelling_of_the_default_address_is_the_same_text`.
#[test]
fn every_spelling_of_the_default_address_is_the_same_text() {
    for path in SCANNED {
        let bad = bad_url_spellings(&read(path));
        assert!(bad.is_empty(), "{path}: {bad:?}");
    }
}

/// `test_every_spelling_of_the_default_template_is_the_same_text`.
#[test]
fn every_spelling_of_the_default_template_is_the_same_text() {
    for path in SCANNED {
        let bad = bad_template_spellings(&read(path));
        assert!(bad.is_empty(), "{path}: {bad:?}");
    }
}

/// `test_each_surface_spells_the_defaults_it_applies`, for the surfaces that stay: the page, the
/// panel and the notify core of the extension.
#[test]
fn each_surface_spells_the_defaults_it_applies() {
    let page = read(PAGE);
    assert!(page.contains(&format!("DEFAULT_BARK_URL: &str = \"{DEFAULT_URL}\";")));
    assert!(page.contains(&format!(
        "DEFAULT_BARK_URL_TEMPLATE: &str = \"{DEFAULT_TEMPLATE}\";"
    )));
    let panel = read(&format!("{VSCODE}/webview-settings-ui.js"));
    assert!(panel.contains(&format!("|| \"{DEFAULT_URL}\"")));
    assert!(panel.contains(DEFAULT_TEMPLATE));
    let core = read(&format!("{VSCODE}/webview-notify-core.js"));
    assert!(core.contains(&format!("|| '{DEFAULT_URL}'")));
    assert!(core.contains(&format!("|| '{DEFAULT_TEMPLATE}'")));
}

/// The two tests of the Python file that check its own scanner: a variant is refused, the right
/// spelling is not, and the scan finds spellings in the files it reads.
#[test]
fn the_scan_refuses_a_variant_and_sees_the_spellings() {
    for variant in [
        "\"http://api.day.app/push\"",
        "\"api.day.app/push\"",
        "\"https://api.day.app/push/\"",
        "\"https://api.day.app/push?x=1\"",
    ] {
        assert!(!bad_url_spellings(variant).is_empty(), "{variant}");
    }
    assert!(bad_url_spellings(&format!("\"{DEFAULT_URL}\"")).is_empty());
    assert!(!bad_template_spellings(&format!("{DEFAULT_TEMPLATE}&x=1")).is_empty());
    assert!(bad_template_spellings(&format!("\"{DEFAULT_TEMPLATE}\"")).is_empty());
    let urls: usize = SCANNED
        .iter()
        .map(|path| read(path).matches("api.day.app/push").count())
        .sum();
    let templates: usize = SCANNED
        .iter()
        .map(|path| read(path).matches(DEFAULT_TEMPLATE).count())
        .sum();
    // The Python file asks for 10 and 14 over its 16 files. The three Python files that are not
    // read here hold 5 of the 14 spellings of the template.
    assert!(urls >= 10, "{urls} spellings of the address");
    assert!(templates >= 9, "{templates} spellings of the template");
}

fn paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                out.push(current.join("\n"));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        out.push(current.join("\n"));
    }
    out
}

/// `test_the_configuration_page_names_the_defaults_the_screens_fill_in`, for both pages: one
/// paragraph names the two keys, the default address and the VS Code panel.
#[test]
fn the_configuration_page_names_the_defaults_the_screens_fill_in() {
    for name in ["configuration.md", "configuration.zh-CN.md"] {
        let wanted = ["`bark_url`", "`bark_url_template`", DEFAULT_URL, "VS Code"];
        let found = paragraphs(&read(&format!("docs/{name}")))
            .into_iter()
            .filter(|paragraph| wanted.iter().all(|word| paragraph.contains(word)))
            .count();
        assert_eq!(found, 1, "{name}");
    }
}

/// `test_the_warning_names_the_device_key_and_not_the_address`: the line that says the key is
/// missing names the key in every language, and no address, push or URL.
#[test]
fn the_warning_names_the_device_key_and_not_the_address() {
    for language in ["en", "zh-CN", "zh-TW"] {
        let locale: Value =
            serde_json::from_str(&read(&format!("{STATIC}/locales/{language}.json")))
                .expect("a locale");
        let text = locale["status"]["configureBark"].as_str().expect("a text");
        assert!(text.contains("Key"), "{language}: {text}");
        for word in [
            "URL", "Push", "地址", "网址", "網址", "位址", "推送", "推播",
        ] {
            assert!(!text.contains(word), "{language}: {text} has {word}");
        }
    }
}
