//! Replays `contract/vectors/s1b_template.json.gz`: the main page as Jinja2 renders it with the
//! switch of `web_ui.html`.
//!
//! With the switch on, the recorder stores a base page and the lines that differ, and the test
//! rebuilds each page and compares it with the Rust engine. With the switch off, the recorder
//! stores a hash and a length, because that page is the old page and `pages_templates` already
//! holds it in full.

use ai_intervention_agent::assets::embedded::Root;
use ai_intervention_agent::assets::template::{self, Index};
use aiia_contract::vectors;
use serde_json::Value;
use sha2::{Digest, Sha256};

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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn the_page_with_the_switch_on_matches_jinja2() {
    let data = vectors::load("s1b_template").expect("load vectors");
    let pin = data["pin"].as_str().expect("pin");
    let version = data["version"].as_str().expect("version");
    let versions = pinned(pin);
    let base = lines(&data["on_base"]);
    let cases = data["on"].as_array().expect("cases");
    assert!(cases.len() >= 20, "the vectors hold {} pages", cases.len());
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
                wasm_version: Some(version),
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
fn the_page_with_the_switch_off_is_the_page_jinja2_renders_without_it() {
    let data = vectors::load("s1b_template").expect("load vectors");
    let pin = data["pin"].as_str().expect("pin");
    let versions = pinned(pin);
    let cases = data["off"].as_array().expect("cases");
    assert!(cases.len() >= 20, "the vectors hold {} pages", cases.len());
    for case in cases {
        let language = case["language"].as_str().expect("language");
        let nonce = case["nonce"].as_str().expect("nonce");
        let dismissed = case["dismissed"].as_bool().expect("dismissed");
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
        let label = format!("language {language:?}, dismissed {dismissed}, nonce {nonce:?}");
        assert_eq!(
            got.len() as u64,
            case["bytes"].as_u64().expect("bytes"),
            "{label}"
        );
        assert_eq!(
            hex(&Sha256::digest(got.as_bytes())),
            case["sha256"].as_str().expect("sha256"),
            "{label}"
        );
    }
}

#[test]
fn the_page_with_the_switch_off_is_the_old_page_of_pages_templates() {
    let old = vectors::load("pages_templates").expect("load vectors");
    let new = vectors::load("s1b_template").expect("load vectors");
    assert_eq!(
        old["pin"], new["pin"],
        "both recorders pin the file versions alike"
    );
    let versions = pinned(old["pin"].as_str().expect("pin"));
    let base = lines(&old["index_base"]);
    let mut compared = 0;
    for case in old["index"].as_array().expect("cases") {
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
        let recorded = new["off"].as_array().expect("cases").iter().find(|other| {
            other["language"] == case["language"]
                && other["dismissed"] == case["dismissed"]
                && other["nonce"] == case["nonce"]
        });
        if let Some(recorded) = recorded {
            assert_eq!(
                hex(&Sha256::digest(want.as_bytes())),
                recorded["sha256"].as_str().expect("sha256"),
                "the old page and the page with the switch off are one page for {language:?}"
            );
            compared += 1;
        }
    }
    assert!(compared >= 10, "only {compared} pages are in both vectors");
}

#[test]
fn the_loader_is_the_only_new_line_and_the_version_is_the_recorded_one() {
    let data = vectors::load("s1b_template").expect("load vectors");
    let version = data["version"].as_str().expect("version");
    let base = lines(&data["on_base"]).concat();
    let loader = format!(
        "<script type=\"module\" src=\"/static/js/wasm/boot.js?v={version}\" nonce=\"NONCE\"></script>"
    );
    assert_eq!(base.matches(&loader).count(), 1);
    assert_eq!(base.matches("/static/js/wasm/").count(), 1);
}
