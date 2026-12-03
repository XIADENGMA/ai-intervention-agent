//! Replays `contract/vectors/routes_skill_catalog.json`, recorded from the inputs of
//! `tests/test_skill_catalog_r721.py`: the documents of the front matter tests, the arguments of
//! the token test, the calls of the row tests and the values of the `skill_dirs` setting.
//!
//! The trees and calls of the same file are in the `scenarios` set. They are replayed by
//! `vectors_misc_skill_scan.rs`, which owns the code that builds a tree.
//!
//! The tests at the end need no recording. They name the Python tests that they lock.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ai_intervention_agent::config::dirs::{safe_cwd, safe_home};
use ai_intervention_agent::config::model::FeedbackConfig;
use ai_intervention_agent::config::sections::validate_section;
use ai_intervention_agent::skills::{
    self, CACHE_TTL_SECONDS, Kind, SkillCache, normalize_skill_dirs,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a recorded text")
}

/// A home and a project folder under `base`, with one skill called `one` in the home.
fn world(base: &Path) -> (PathBuf, PathBuf) {
    let home = base.join("home");
    let project = base.join("project");
    let skill = home.join(".cursor/skills/one");
    fs::create_dir_all(&skill).expect("skill folder");
    fs::create_dir_all(&project).expect("project folder");
    fs::write(skill.join("SKILL.md"), "---\nname: one\n---\nBody\n").expect("skill file");
    (home, project)
}

fn kind_of(value: &Value) -> Kind {
    match text(value) {
        "skill" => Kind::Skill,
        "command" => Kind::Command,
        other => panic!("unknown kind {other}"),
    }
}

#[test]
fn the_front_matter_documents_of_the_python_tests_read_the_same() {
    let data = vectors::load("routes_skill_catalog").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "frontmatter") {
        let (meta, body) = skills::parse_frontmatter(text(&case[0]));
        let pairs: Vec<Value> = meta
            .iter()
            .map(|(key, value)| json!([key, value]))
            .collect();
        replay.check(
            "parse_frontmatter",
            &case[0],
            &json!([pairs, body]),
            &json!([case[1], case[2]]),
        );
    }
    replay.finish("routes_skill_catalog frontmatter");
}

#[test]
fn the_rows_of_the_python_tests_come_out_the_same() {
    let data = vectors::load("routes_skill_catalog").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "entries") {
        let got = skills::build_entry(
            text(&case[0]),
            text(&case[1]),
            kind_of(&case[2]),
            text(&case[3]),
        )
        .map(|entry| entry.to_json());
        replay.check(
            "build_entry",
            &json!([case[0], case[1], case[2], case[3]]),
            &json!(got),
            &case[4],
        );
    }
    replay.finish("routes_skill_catalog entries");
}

#[test]
fn the_names_of_the_python_tests_give_the_same_slash_word() {
    let data = vectors::load("routes_skill_catalog").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "tokens") {
        let got = skills::slash_token(text(&case[0]), text(&case[1]), text(&case[2]));
        replay.check(
            "slash_token",
            &json!([case[0], case[1], case[2]]),
            &json!(got),
            &case[3],
        );
    }
    replay.finish("routes_skill_catalog tokens");
}

#[test]
fn the_skill_dirs_values_of_the_python_tests_are_cleaned_the_same() {
    let data = vectors::load("routes_skill_catalog").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "normalize_skill_dirs") {
        let got = json!(normalize_skill_dirs(&case["in"]));
        replay.check("normalize_skill_dirs", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "config_model") {
        // `FeedbackSectionConfig.model_validate(raw).skill_dirs` is the validated section here.
        let section = validate_section("feedback", &case["in"]);
        let got = section.get("skill_dirs").cloned().unwrap_or(Value::Null);
        replay.check("feedback section", &case["in"], &got, &case["out"]);
    }
    replay.finish("routes_skill_catalog settings");
}

/// Locks `test_frontmatter_hostile_input_stays_linear`. The documents are too long for a vector.
/// The Python test has no time limit, and a quadratic reader would not finish this one.
#[test]
fn hostile_front_matter_is_read_and_finishes() {
    let long_line = format!("a: {}\n", "x".repeat(200_000));
    let indented = format!("  {}\n", "y".repeat(50)).repeat(5_000);
    let (meta, _) = skills::parse_frontmatter(&format!("---\n{long_line}{indented}---\n"));
    assert!(
        meta.get("a").is_some_and(|value| value.starts_with("xxx")),
        "the long value is kept"
    );

    let backslashes = format!("---\nname: \"{}", "\\".repeat(100_001));
    let (meta, _) = skills::parse_frontmatter(&backslashes);
    assert!(meta.get("name").is_some_and(|value| !value.is_empty()));
}

/// Locks `test_concurrent_requests_scan_once`. Python counts the calls of `scan_roots`. Here the
/// scan cannot be swapped, so the reads of the clock count it: one scan reads the clock a fixed
/// number of times, and a caller that finds the answer ready reads it once.
#[test]
fn concurrent_requests_scan_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (home, project) = world(dir.path());
    let configured = json!(["auto"]);

    let reads = AtomicUsize::new(0);
    let clock = || {
        reads.fetch_add(1, Ordering::SeqCst);
        100.0
    };
    SkillCache::new().get_catalog(
        &configured,
        Some(&home),
        Some(&project),
        CACHE_TTL_SECONDS,
        &clock,
    );
    let one_scan = reads.swap(0, Ordering::SeqCst);
    assert!(one_scan > 1, "a scan reads the clock");

    let cache = SkillCache::new();
    let results: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    cache.get_catalog(
                        &configured,
                        Some(&home),
                        Some(&project),
                        CACHE_TTL_SECONDS,
                        &clock,
                    )
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().expect("a thread"))
            .collect()
    });

    assert_eq!(results.len(), 8);
    assert!(
        results
            .iter()
            .all(|result| Arc::ptr_eq(result, &results[0]))
    );
    assert_eq!(reads.load(Ordering::SeqCst), one_scan + 7);
}

/// Locks `test_scan_failure_degrades_to_an_empty_catalog`. Python makes `scan_roots` raise. The
/// clock that the scan reads fails at the first read of the scan, which is the second read of the
/// call, after the one that looks at the cache.
#[test]
fn a_scan_that_fails_gives_an_empty_catalog() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (home, project) = world(dir.path());
    let reads = AtomicUsize::new(0);
    let clock = || {
        assert_ne!(reads.fetch_add(1, Ordering::SeqCst), 1, "disk on fire");
        0.0
    };

    let catalog = SkillCache::new().get_catalog(
        &json!(["auto"]),
        Some(&home),
        Some(&project),
        CACHE_TTL_SECONDS,
        &clock,
    );

    assert_eq!(catalog.to_json(), json!({"skills": [], "truncated": false}));
}

/// Locks `test_config_model_default_is_not_shared_between_instances`. A Python default list is
/// one object unless the model copies it. Each Rust default builds its own list.
#[test]
fn a_default_setting_is_not_shared_between_instances() {
    let mut first = FeedbackConfig::default();
    let second = FeedbackConfig::default();
    first.skill_dirs.push("mutated".to_owned());
    assert_eq!(second.skill_dirs, ["auto"]);
    assert_eq!(FeedbackConfig::default().skill_dirs, ["auto"]);
}

/// Locks `test_real_defaults_path_does_not_raise_without_injection`: the home and the working
/// directory of the process give a catalog with its two keys.
#[test]
fn the_real_home_and_working_directory_give_a_catalog() {
    let catalog = SkillCache::new().get_catalog(
        &json!(["auto"]),
        safe_home().as_deref(),
        safe_cwd().as_deref(),
        CACHE_TTL_SECONDS,
        &|| 0.0,
    );
    let value = catalog.to_json();
    let keys: BTreeSet<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, BTreeSet::from(["skills", "truncated"]));
}
