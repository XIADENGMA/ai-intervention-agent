//! Replays `contract/vectors/pages_templates.json.gz`: the two pages as Jinja2 renders them.
//!
//! The recorder stores a base page and, for every other page, the lines that differ. The test
//! rebuilds each page from them and compares with the Rust engine, byte for byte.

use ai_intervention_agent::assets::embedded::Root;
use ai_intervention_agent::assets::template::{self, Index};
use aiia_contract::vectors;
use serde_json::Value;

fn lines(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| line.as_str().expect("line text"))
        .collect()
}

/// The page that the base lines and the differences describe.
fn rebuild(base: &[&str], ops: &Value) -> String {
    let index = |value: &Value| usize::try_from(value.as_u64().expect("index")).expect("index");
    let mut page = String::new();
    let mut cursor = 0;
    for op in ops.as_array().expect("ops") {
        let (first, last) = (index(&op[0]), index(&op[1]));
        base[cursor..first]
            .iter()
            .for_each(|line| page.push_str(line));
        lines(&op[2]).iter().for_each(|line| page.push_str(line));
        cursor = last;
    }
    base[cursor..].iter().for_each(|line| page.push_str(line));
    page
}

/// Where two pages first differ, in a few words, so that a failure does not print 100 KB.
fn first_difference(got: &str, want: &str) -> String {
    let (mut got_lines, mut want_lines) = (got.split('\n'), want.split('\n'));
    for number in 1.. {
        let (a, b) = (got_lines.next(), want_lines.next());
        if a != b {
            let clip = |line: Option<&str>| {
                line.map_or("<end>".to_owned(), |line| line.chars().take(160).collect())
            };
            return format!(
                "line {number}\n  rust:   {:?}\n  jinja2: {:?}",
                clip(a),
                clip(b)
            );
        }
        if a.is_none() {
            break;
        }
    }
    "no difference".to_owned()
}

fn pinned(pin: &str) -> impl Fn(Root, &str) -> String + '_ {
    move |root, path| pin.replace("{dir}", root.dir()).replace("{path}", path)
}

#[test]
fn the_main_page_matches_jinja2() {
    let data = vectors::load("pages_templates").expect("load vectors");
    let pin = data["pin"].as_str().expect("pin");
    let versions = pinned(pin);
    let base = lines(&data["index_base"]);
    let cases = data["index"].as_array().expect("cases");
    assert!(cases.len() >= 40, "the vectors hold {} pages", cases.len());
    for case in cases {
        let language = case["language"].as_str().expect("language");
        let nonce = case["nonce"].as_str().expect("nonce");
        let dismissed = case["dismissed"].as_bool().expect("dismissed");
        let want = rebuild(&base, &case["ops"]);
        let got = template::render_index_with(
            &Index {
                nonce,
                language,
                ios_a2hs_dismissed: dismissed,
                wasm_version: None,
            },
            &versions,
        )
        .expect("render");
        assert!(
            got == want,
            "language {language:?}, dismissed {dismissed}, nonce {nonce:?}: {}",
            first_difference(&got, &want)
        );
    }
}

#[test]
fn the_offline_page_matches_jinja2() {
    let data = vectors::load("pages_templates").expect("load vectors");
    let base = lines(&data["offline_base"]);
    for case in data["offline"].as_array().expect("cases") {
        let nonce = case["nonce"].as_str().expect("nonce");
        let want = rebuild(&base, &case["ops"]);
        let got = template::render_offline(nonce).expect("render");
        assert!(
            got == want,
            "nonce {nonce:?}: {}",
            first_difference(&got, &want)
        );
    }
}

#[test]
fn the_version_is_the_one_python_reports() {
    let data = vectors::load("pages_templates").expect("load vectors");
    assert_eq!(data["version"].as_str(), Some(env!("CARGO_PKG_VERSION")));
}
