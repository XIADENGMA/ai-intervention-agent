//! The service worker is not changed for the WebAssembly page. Its cache-first rule already takes
//! everything below `/static/js/`, so the three files are cached like the project scripts were.
//!
//! The rule is read from the source of the worker, so that a change of the list in the worker
//! shows up here.

use ai_intervention_agent::assets::embedded::Root;
use ai_intervention_agent::assets::wasm::SERVED;
use regex::Regex;

/// The regular expressions of `CACHE_FIRST_PATTERNS`, in the order of the list. Each line of the
/// list is a literal without flags, such as `/^\/static\/js\//`.
fn cache_first_patterns() -> Vec<(String, Regex)> {
    let worker = Root::Static
        .get("js/notification-service-worker.js")
        .expect("the worker is embedded");
    let text = worker.text().expect("the worker is UTF-8");
    let list = text
        .split_once("const CACHE_FIRST_PATTERNS = [")
        .and_then(|(_, rest)| rest.split_once("\n]"))
        .map(|(list, _)| list)
        .expect("the list of patterns");
    list.lines()
        .map(|line| line.trim().trim_end_matches(','))
        .filter(|line| !line.is_empty())
        .map(|line| {
            let body = line
                .strip_prefix('/')
                .and_then(|rest| rest.strip_suffix('/'))
                .unwrap_or_else(|| panic!("{line} is a literal without flags"));
            let source = body.replace("\\/", "/");
            let pattern = Regex::new(&source).unwrap_or_else(|error| panic!("{line}: {error}"));
            (line.to_owned(), pattern)
        })
        .collect()
}

#[test]
fn the_list_is_read_whole() {
    let patterns = cache_first_patterns();
    assert!(patterns.len() >= 5, "{} patterns", patterns.len());
    let takes = |path: &str| patterns.iter().any(|(_, pattern)| pattern.is_match(path));
    assert!(takes("/static/css/main.css"));
    assert!(takes("/icons/icon-192.png"));
    assert!(takes("/manifest.webmanifest"));
    assert!(!takes("/api/health"));
    assert!(!takes("/"));
    assert!(!takes("/manifest.webmanifest.map"));
}

#[test]
fn the_three_files_fall_under_the_cache_first_rule_of_the_scripts() {
    let patterns = cache_first_patterns();
    for (name, _) in SERVED {
        // The worker tests the pathname of the request, so the query of the loader is not part of it.
        let path = format!("/static/js/wasm/{name}");
        let rules: Vec<&str> = patterns
            .iter()
            .filter(|(_, pattern)| pattern.is_match(&path))
            .map(|(line, _)| line.as_str())
            .collect();
        assert_eq!(rules, ["/^\\/static\\/js\\//"], "{path}");
    }
}
