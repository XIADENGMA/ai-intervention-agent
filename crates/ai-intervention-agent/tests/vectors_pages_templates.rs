//! Replays `contract/vectors/pages_templates.json.gz`: the offline page as Jinja2 renders it.
//!
//! The recorder stores a base page and, for every other page, the lines that differ. The test
//! rebuilds each page from them and compares with the Rust engine, byte for byte.
//!
//! The recording also holds the main page of the Python server, with its project scripts. The
//! Rust server has no such page any more, so nothing replays it. `vectors_s1b_template.rs`
//! replays the main page that the Rust server has.

use ai_intervention_agent::assets::template;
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

/// The recording holds the version of the Python release that rendered it. The offline page does
/// not name a version, so no replay above reads it as the version of this program.
#[test]
fn the_version_is_the_one_python_reports() {
    let data = vectors::load("pages_templates").expect("load vectors");
    assert_eq!(
        data["version"].as_str(),
        Some(aiia_contract::ORACLE_VERSION)
    );
    let page = template::render_offline("NONCE").expect("render");
    assert!(
        !page.contains(aiia_contract::ORACLE_VERSION) && !page.contains(env!("CARGO_PKG_VERSION")),
        "the offline page names a version, so a replay has to read it as the version of this program"
    );
}
