//! The numbers and the key names that the configuration pages and the template state, checked
//! against the section models.
//!
//! This is the Rust form of three Python tests that read the Pydantic models of the removed
//! package:
//!
//! - `tests/test_config_docs_range_parity.py`: the `Range [lo, hi]` text of the two guides.
//! - `tests/test_default_config_range_parity.py`: the `range [lo, hi]` comments of
//!   `config.toml.default`.
//! - `tests/test_config_docs_inline_parity.py`: every `section.key` that a page names in
//!   backticks is a key of the template.
//!
//! It also locks `TestTheCountdownRangeIsStatedWithItsFloor` of
//! `tests/test_docs_say_what_the_code_does.py`.
//!
//! The Python tests read each bound out of the closure of the clamp function. The bounds of the
//! Rust model are private constants, so the test asks the model instead. A stated range
//! `[lo, hi]` is right when the model keeps both edges and moves a value one step outside each
//! edge back to that edge. That rule needs no knowledge of how a field treats zero. A field that
//! reads a value of 0 or less as "off" (`feedback.frontend_countdown`) still clamps a positive
//! value, and the lower edge is probed with `lo - 1`, which is 9 and not 0. What zero does is
//! checked on its own in the countdown case.
//!
//! The recorded behavior of the model, for every field and for many values around each edge, is
//! `contract/vectors/config_sections.json.gz`, replayed by `vectors_config_sections.rs`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ai_intervention_agent::config::sections::validate_section;
use ai_intervention_agent::config::utils::LEGACY_KEY_ALIASES;
use regex::Regex;
use serde_json::{Value, json};
use toml_edit::DocumentMut;

const TEMPLATE: &str = include_str!("../../../config.toml.default");
const GUIDES: [(&str, &str); 2] = [
    ("en", "docs/configuration.md"),
    ("zh-CN", "docs/configuration.zh-CN.md"),
];

/// `(section, key, lower edge, upper edge)` of the fields that the Python test named as its
/// anchors (the numbers of `shared_types.py` at v1.5.22).
const ANCHORS: [(&str, &str, f64, f64); 7] = [
    ("notification", "web_timeout", 1.0, 600_000.0),
    ("notification", "sound_volume", 0.0, 100.0),
    ("notification", "bark_timeout", 1.0, 300.0),
    ("web_ui", "port", 1.0, 65_535.0),
    ("web_ui", "http_max_retries", 0.0, 20.0),
    ("feedback", "backend_max_wait", 10.0, 7200.0),
    ("feedback", "frontend_countdown", 10.0, 3600.0),
];

/// Names that end a backticked `section.key` and are file suffixes, not keys: `server.rs`,
/// `app.js`, `en.json`.
const FILE_SUFFIXES: [&str; 28] = [
    "py", "rs", "js", "ts", "tsx", "jsx", "mjs", "cjs", "md", "rst", "txt", "json", "toml", "yaml",
    "yml", "ini", "cfg", "html", "htm", "css", "scss", "svg", "lock", "log", "tmp", "bak", "d",
    "sh",
];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    let path = repository().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn number(value: f64) -> Value {
    if value.fract() == 0.0 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// What the model keeps of `value` for `key`, as the loader of the config file would.
fn through_the_model(section: &str, key: &str, value: f64) -> f64 {
    let kept = validate_section(section, &json!({ key: number(value) }));
    kept.get(key)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("the model of [{section}] has no number {key}"))
}

/// What is wrong with the claim that the model clamps `key` to `[lo, hi]`, or `None`.
fn wrong_edges(section: &str, key: &str, lo: f64, hi: f64) -> Option<String> {
    let probes = [
        (lo - 1.0, lo, "one below the lower edge"),
        (lo, lo, "the lower edge"),
        (hi, hi, "the upper edge"),
        (hi + 1.0, hi, "one above the upper edge"),
    ];
    let wrong: Vec<String> = probes
        .iter()
        .filter_map(|&(given, want, what)| {
            let got = through_the_model(section, key, given);
            (got != want).then(|| format!("{what}: {given} became {got}, not {want}"))
        })
        .collect();
    (!wrong.is_empty()).then(|| wrong.join("; "))
}

/// A range that a page or the template states for `[section] key`.
struct Stated {
    section: String,
    key: String,
    lo: f64,
    hi: f64,
    line: usize,
}

fn parse_edge(text: &str) -> f64 {
    text.parse()
        .unwrap_or_else(|error| panic!("{text:?} is not a number: {error}"))
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset].matches('\n').count() + 1
}

/// The `Range [lo, hi]` and `范围 [lo, hi]` of the table rows under the `### `section`` headings
/// of a guide. A row belongs to the last heading that names a section, as in the Python scan.
fn ranges_of_a_guide(text: &str) -> Vec<Stated> {
    let heading = Regex::new(r"(?m)^###\s+`([a-z_]+)`(?:\s*[（(].*?[）)])?\s*$")
        .expect("the heading pattern is valid");
    let row = |word: &str| {
        Regex::new(&format!(
            r"(?m)^\|\s*`([a-z_][a-z0-9_]*)`.*?{word}\s*`\[\s*([0-9.]+)\s*,\s*([0-9.]+)\s*\]`"
        ))
        .expect("the range pattern is valid")
    };
    let patterns = [row("[Rr]ange"), row("范围")];
    let headings: Vec<_> = heading.captures_iter(text).collect();
    let mut found = Vec::new();
    for (index, head) in headings.iter().enumerate() {
        let whole = head.get(0).expect("group 0 always exists");
        let end = headings
            .get(index + 1)
            .and_then(|next| next.get(0))
            .map_or(text.len(), |next| next.start());
        let body = &text[whole.end()..end];
        for pattern in &patterns {
            for hit in pattern.captures_iter(body) {
                let at = whole.end() + hit.get(0).expect("group 0 always exists").start();
                found.push(Stated {
                    section: head[1].to_owned(),
                    key: hit[1].to_owned(),
                    lo: parse_edge(&hit[2]),
                    hi: parse_edge(&hit[3]),
                    line: line_of(text, at),
                });
            }
        }
    }
    found
}

/// The `range [lo, hi]` and `范围 [lo, hi]` of the comments of the template. The range belongs
/// to the first `key = value` line within six lines below the comment.
fn ranges_of_the_template(text: &str) -> Vec<Stated> {
    let range =
        Regex::new(r#"(?i)(?:range|范围)\s*[`'"]?\[\s*([0-9.]+)\s*,\s*([0-9.]+)\s*\][`'"]?"#)
            .expect("the range pattern is valid");
    let key = Regex::new(r"^\s*([a-z_][a-z0-9_]*)\s*=").expect("the key pattern is valid");
    let header =
        Regex::new(r"^\s*\[\[?([a-z_][a-z0-9_]*)\]\]?\s*$").expect("the header pattern is valid");
    let lines: Vec<&str> = text.lines().collect();
    let mut section: Option<String> = None;
    let mut found = Vec::new();
    for (index, raw) in lines.iter().enumerate() {
        if let Some(head) = header.captures(raw) {
            section = Some(head[1].to_owned());
            continue;
        }
        let (Some(hit), Some(section)) = (range.captures(raw), section.as_ref()) else {
            continue;
        };
        let below = lines.iter().skip(index + 1).take(6);
        if let Some(named) = below.filter_map(|line| key.captures(line)).next() {
            found.push(Stated {
                section: section.clone(),
                key: named[1].to_owned(),
                lo: parse_edge(&hit[1]),
                hi: parse_edge(&hit[2]),
                line: index + 1,
            });
        }
    }
    found
}

/// The mismatches between the stated ranges and the model, one line each.
fn mismatches(source: &str, stated: &[Stated]) -> Vec<String> {
    stated
        .iter()
        .filter_map(|range| {
            wrong_edges(&range.section, &range.key, range.lo, range.hi).map(|why| {
                format!(
                    "{source}:{}: [{}] {} is stated as [{}, {}], but the model {why}",
                    range.line, range.section, range.key, range.lo, range.hi
                )
            })
        })
        .collect()
}

fn check_ranges(source: &str, stated: &[Stated]) {
    assert!(
        stated.len() > 5,
        "{source} states only {} ranges, so the scan may be reading nothing",
        stated.len()
    );
    let wrong = mismatches(source, stated);
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn the_english_guide_states_the_bounds_the_model_clamps_to() {
    let (name, path) = GUIDES[0];
    check_ranges(name, &ranges_of_a_guide(&read(path)));
}

#[test]
fn the_chinese_guide_states_the_bounds_the_model_clamps_to() {
    let (name, path) = GUIDES[1];
    check_ranges(name, &ranges_of_a_guide(&read(path)));
}

#[test]
fn the_template_comments_state_the_bounds_the_model_clamps_to() {
    check_ranges("config.toml.default", &ranges_of_the_template(TEMPLATE));
}

#[test]
fn the_known_fields_keep_the_bounds_that_the_guides_were_written_for() {
    let wrong: Vec<String> = ANCHORS
        .iter()
        .filter_map(|&(section, key, lo, hi)| {
            wrong_edges(section, key, lo, hi)
                .map(|why| format!("[{section}] {key} is not [{lo}, {hi}]: {why}"))
        })
        .collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn every_anchor_is_stated_in_each_page() {
    let guides: Vec<(String, Vec<Stated>)> = GUIDES
        .iter()
        .map(|&(name, path)| (name.to_owned(), ranges_of_a_guide(&read(path))))
        .chain([(
            "config.toml.default".to_owned(),
            ranges_of_the_template(TEMPLATE),
        )])
        .collect();
    let mut missing = Vec::new();
    for (source, stated) in &guides {
        for &(section, key, lo, hi) in &ANCHORS {
            let said = stated
                .iter()
                .any(|r| r.section == section && r.key == key && r.lo == lo && r.hi == hi);
            if !said {
                missing.push(format!(
                    "{source} does not state [{section}] {key} as [{lo}, {hi}]"
                ));
            }
        }
    }
    assert!(missing.is_empty(), "\n{}", missing.join("\n"));
}

#[test]
fn a_small_positive_countdown_is_raised_to_ten_and_zero_turns_it_off() {
    let given = [0.0, -5.0, 1.0, 9.0, 10.0, 3600.0, 4000.0];
    let kept: Vec<f64> = given
        .iter()
        .map(|&value| through_the_model("feedback", "frontend_countdown", value))
        .collect();
    assert_eq!(kept, [0.0, 0.0, 10.0, 10.0, 10.0, 3600.0, 3600.0]);

    for (name, sentence) in [
        (
            "docs/configuration.md",
            "(a positive value below 10 is raised to 10)",
        ),
        (
            "docs/configuration.zh-CN.md",
            "（小于 10 的正数按 10 处理）",
        ),
    ] {
        let text = read(name);
        let rows: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("| `frontend_countdown`"))
            .collect();
        assert_eq!(
            rows.len(),
            1,
            "{name}: {} rows for frontend_countdown",
            rows.len()
        );
        assert!(rows[0].contains(sentence), "{name} lacks {sentence:?}");
    }
    let said = "range [10, 3600] (a positive value below 10 becomes 10), 0=off";
    assert!(
        TEMPLATE.contains(said),
        "config.toml.default lacks {said:?}"
    );
}

/// `{section: {keys}}` of the template, in the file's order. Arrays of tables count as keys of
/// their parent, as `tomllib` shows them.
fn template_sections() -> Vec<(String, BTreeSet<String>)> {
    let document: DocumentMut = TEMPLATE.parse().expect("the template is valid TOML");
    document
        .iter()
        .filter_map(|(name, item)| {
            let table = item.as_table()?;
            Some((
                name.to_owned(),
                table.iter().map(|(key, _)| key.to_owned()).collect(),
            ))
        })
        .collect()
}

#[test]
fn the_template_declares_the_core_sections() {
    let names: Vec<String> = template_sections()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    for required in ["web_ui", "feedback", "notification"] {
        assert!(
            names.iter().any(|name| name == required),
            "the section [{required}] is missing from config.toml.default: {names:?}"
        );
    }
}

/// Every Markdown page under `docs/` that the inline scan reads. The two configuration guides
/// are checked by their own tests, the changelog keeps old names on purpose, and the generated
/// API pages copy docstrings.
fn scanned_pages() -> Vec<PathBuf> {
    fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                found.push(path);
            }
        }
    }
    let mut pages = Vec::new();
    walk(&repository().join("docs"), &mut pages);
    pages.retain(|path| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let shown = path.to_string_lossy().replace('\\', "/");
        !matches!(
            name.as_deref(),
            Some("configuration.md" | "configuration.zh-CN.md" | "CHANGELOG.md")
        ) && !shown.contains("/api/")
            && !shown.contains("/api.zh-CN/")
    });
    pages.sort();
    pages
}

/// `(page, line number, line)` of every line of every scanned page.
fn page_lines() -> Vec<(String, usize, String)> {
    let root = repository();
    scanned_pages()
        .into_iter()
        .filter_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            let shown = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            Some(
                text.lines()
                    .enumerate()
                    .map(|(index, line)| (shown.clone(), index + 1, line.to_owned()))
                    .collect::<Vec<_>>(),
            )
        })
        .flatten()
        .collect()
}

/// A backticked `section.key`, with an optional ` = value` after the key.
fn reference_pattern(sections: impl Iterator<Item = String>) -> Regex {
    let names: Vec<String> = sections.map(|name| regex::escape(&name)).collect();
    Regex::new(&format!(
        r"`({})\.([a-z_][a-z0-9_]*)(?:\s*=[^`]*)?`",
        names.join("|")
    ))
    .expect("the reference pattern is valid")
}

#[test]
fn a_section_dot_key_in_a_page_is_a_key_of_the_template() {
    let sections = template_sections();
    let pattern = reference_pattern(sections.iter().map(|(name, _)| name.clone()));
    let legacy: BTreeSet<String> = LEGACY_KEY_ALIASES
        .iter()
        .map(|(section, old, _)| format!("{section}.{old}"))
        .collect();
    let mut drifts: Vec<String> = Vec::new();
    for (page, number, line) in page_lines() {
        for hit in pattern.captures_iter(&line) {
            let (section, key) = (&hit[1], &hit[2]);
            if FILE_SUFFIXES.contains(&key) || legacy.contains(&format!("{section}.{key}")) {
                continue;
            }
            let declared = sections
                .iter()
                .any(|(name, keys)| name == section && keys.contains(key));
            if declared {
                continue;
            }
            let owners: Vec<&str> = sections
                .iter()
                .filter(|(_, keys)| keys.contains(key))
                .map(|(name, _)| name.as_str())
                .collect();
            let advice = match owners.first() {
                Some(owner) => format!(
                    "`{key}` is declared in [{}]: write `{owner}.{key}`",
                    owners.join(", ")
                ),
                None => format!("`{key}` is declared in no section: a typo, or a removed key"),
            };
            drifts.push(format!(
                "{page}:{number}: `{section}.{key}` is not in config.toml.default ({advice})"
            ));
        }
    }
    assert!(drifts.is_empty(), "\n{}", drifts.join("\n"));
}

#[test]
fn a_section_name_in_a_page_is_not_written_in_the_plural() {
    let plural = reference_pattern(
        template_sections()
            .into_iter()
            .map(|(name, _)| format!("{name}s")),
    );
    let mut found = Vec::new();
    for (page, number, line) in page_lines() {
        for hit in plural.captures_iter(&line) {
            if !FILE_SUFFIXES.contains(&&hit[2]) {
                let singular = &hit[1][..hit[1].len() - 1];
                found.push(format!(
                    "{page}:{number}: {} (write `{singular}.{}`)",
                    &hit[0], &hit[2]
                ));
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn the_scan_reads_pages_and_sees_the_keys_it_checks() {
    // The two scans above pass when they read nothing. They read the pages of `docs/`, and at
    // least one of them names a key of a section in backticks.
    let sections = template_sections();
    let pattern = reference_pattern(sections.iter().map(|(name, _)| name.clone()));
    let lines = page_lines();
    assert!(
        lines.len() > 1000,
        "the scan read only {} lines",
        lines.len()
    );
    let hits = lines
        .iter()
        .filter(|(_, _, line)| pattern.is_match(line))
        .count();
    assert!(hits > 10, "only {hits} lines name a section.key");
}
