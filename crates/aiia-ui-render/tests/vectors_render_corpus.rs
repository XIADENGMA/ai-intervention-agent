//! Replays `contract/vectors/ui_render_corpus.json.gz`, `ui_render_fuzz.json.gz` and
//! `ui_render_lines.json.gz`, recorded from the old page.
//!
//! Each case is a message and the markup that the old pipeline left in `#description`. The
//! pipeline of this crate must give the same tokens, the same copy texts, the same zoomable
//! images and the same answer to "does MathJax have work". The Markdown parsers are not the
//! same program, so the white space between blocks may differ (see `common::Mode::Loose`).
//!
//! A case that still differs is listed in `accepted_render_differences.tsv` with the check
//! that explains it. The check is run, so a listed case cannot hide a new kind of difference.
//! The test also fails when a listed case starts to match, so that the list cannot grow stale.

mod common;

use std::collections::BTreeMap;

use aiia_contract::vectors;
use aiia_ui_render::render;
use common::{Mode, Page, tokens};
use serde_json::{Value, json};

const ACCEPTED: &str = include_str!("accepted_render_differences.tsv");

/// What has to hold for a case that differs from the old page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Check {
    /// The difference is a rule of the new parser that has no smaller description. The row of
    /// `decisions/ui-render.tsv` that the case names says what the rule is.
    Rule,
    /// The pages differ only in the links that a parser made of a bare address.
    Autolinks,
    /// The pages show the same words. Only the blocks and the inline markup around them differ.
    Words,
}

impl Check {
    fn mode(self) -> Option<Mode> {
        match self {
            Self::Rule => None,
            Self::Autolinks => Some(Mode::LooseWithoutAutolinks),
            Self::Words => Some(Mode::Words),
        }
    }
}

/// The accepted cases, by name. Each line is the name, the check and the reason.
fn accepted() -> BTreeMap<&'static str, (Check, &'static str)> {
    let mut list = BTreeMap::new();
    for line in ACCEPTED.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.splitn(3, '\t');
        let name = fields.next().expect("case name");
        let check = match fields.next().expect("check") {
            "rule" => Check::Rule,
            "autolinks" => Check::Autolinks,
            "words" => Check::Words,
            other => panic!("unknown check {other:?} for {name}"),
        };
        let why = fields.next().expect("reason");
        assert!(list.insert(name, (check, why)).is_none(), "{name} twice");
    }
    list
}

/// The old page left `&word;` as it was, and the browser read the legacy name at the start of
/// it: `&notit;` came out as `¬it;`. The new output shows the text as it was written. The random
/// documents carry `&notit;` as a trap, so the expected side is put back to the written text.
fn undo_entity_quirk(text: &str, expected: &mut [String]) {
    if text.contains("&notit;") {
        for token in expected {
            *token = token.replace("¬it;", "&notit;");
        }
    }
}

fn clip(text: &str) -> String {
    let shown: String = text.chars().take(300).collect();
    format!("{shown:?}")
}

fn window(list: &[String], at: usize) -> &[String] {
    let from = at.saturating_sub(1).min(list.len());
    let to = (at + 3).min(list.len());
    &list[from..to]
}

/// What differs from the old page when the markup is compared in `mode`.
fn difference(case: &Value, mode: Mode) -> Option<String> {
    let text = case["text"].as_str().expect("text");
    let shown = render(text);
    let mut want_tokens = tokens(
        case["html"].as_str().expect("html"),
        mode,
        Page::DropAdditions,
    );
    undo_entity_quirk(text, &mut want_tokens);
    let got_tokens = tokens(&shown.html, mode, Page::Keep);
    if got_tokens != want_tokens {
        let at = got_tokens
            .iter()
            .zip(&want_tokens)
            .position(|(got, want)| got != want)
            .unwrap_or_else(|| got_tokens.len().min(want_tokens.len()));
        return Some(format!(
            "tokens differ at {at}\n  input: {}\n  rust: {:?}\n  old:  {:?}",
            clip(text),
            window(&got_tokens, at),
            window(&want_tokens, at),
        ));
    }
    if shown.has_math != case["has_math"].as_bool().expect("has_math") {
        return Some(format!(
            "has_math is {}\n  input: {}",
            shown.has_math,
            clip(text)
        ));
    }
    let copied: Vec<&str> = shown
        .code_blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect();
    let want_copied: Vec<&str> = case["copied"]
        .as_array()
        .expect("copied")
        .iter()
        .map(|item| item.as_str().expect("copied text"))
        .collect();
    if copied != want_copied {
        return Some(format!(
            "copy texts differ\n  input: {}\n  rust: {copied:?}\n  old:  {want_copied:?}",
            clip(text)
        ));
    }
    let zoomable: Vec<Value> = shown
        .images
        .iter()
        .filter(|image| image.zoomable)
        .map(|image| json!({ "src": image.src, "alt": image.alt }))
        .collect();
    let want_zoomable = case["zoomable"].as_array().expect("zoomable");
    if &zoomable != want_zoomable {
        return Some(format!(
            "zoomable images differ\n  input: {}\n  rust: {zoomable:?}\n  old:  {want_zoomable:?}",
            clip(text)
        ));
    }
    None
}

/// The first check, from the narrowest, that explains the difference of a case.
fn suggestion(case: &Value) -> &'static str {
    if difference(case, Mode::LooseWithoutAutolinks).is_none() {
        "autolinks"
    } else if difference(case, Mode::Words).is_none() {
        "words"
    } else {
        "none"
    }
}

fn check_set(file: &str, set: &str) {
    let data = vectors::load(file).expect("load vectors");
    let cases = data[set].as_array().expect("cases");
    let accepted = accepted();
    let mut unexpected = Vec::new();
    let mut unexplained = Vec::new();
    let mut fixed = Vec::new();
    let mut differing = 0;
    for case in cases {
        let name = case["name"].as_str().expect("name");
        match (difference(case, Mode::Loose), accepted.get(name)) {
            (Some(detail), None) => {
                unexpected.push(format!("{name} (check: {})\n  {detail}", suggestion(case)));
            }
            (Some(_), Some((check, _))) => {
                let broken = check.mode().and_then(|mode| difference(case, mode));
                match broken {
                    None => differing += 1,
                    Some(detail) => unexplained.push(format!("{name}\n  {detail}")),
                }
            }
            (None, Some(_)) => fixed.push(name.to_owned()),
            (None, None) => {}
        }
    }
    eprintln!(
        "{file}/{set}: {} cases, {} match, {differing} accepted, {} unexpected",
        cases.len(),
        cases.len() - differing - unexpected.len() - unexplained.len(),
        unexpected.len()
    );
    assert!(
        fixed.is_empty(),
        "{file}/{set}: these accepted cases now match, remove them from the list: {fixed:?}"
    );
    assert!(
        unexplained.is_empty(),
        "{file}/{set}: the check of these accepted cases no longer holds:\n{}",
        unexplained.join("\n")
    );
    assert!(
        unexpected.is_empty(),
        "{file}/{set}: {} cases differ from the old page:\n{}",
        unexpected.len(),
        unexpected.join("\n")
    );
}

#[test]
fn corpus_matches_the_old_page() {
    check_set("ui_render_corpus", "corpus");
}

#[test]
fn hand_written_cases_match_the_old_page() {
    check_set("ui_render_corpus", "extra");
}

#[test]
fn fuzz_cases_match_the_old_page() {
    check_set("ui_render_fuzz", "fuzz");
}

#[test]
fn line_mixtures_match_the_old_page() {
    check_set("ui_render_lines", "lines");
}
