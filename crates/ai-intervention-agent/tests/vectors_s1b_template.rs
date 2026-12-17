//! Replays `contract/vectors/s1b_template.json.gz`: the main page as Jinja2 renders it with the
//! switch of `web_ui.html` on.
//!
//! The recorder stored a base page and the lines that differ, and the test rebuilds each page and
//! compares it with the Rust engine. The recording also holds the page with the switch off, which
//! is the page of the Python scripts. The switch is gone, so that half has no peer in the Rust
//! server and nothing replays it. It stays in the file as the record of what Python rendered.

use ai_intervention_agent::assets::embedded::Root;
use ai_intervention_agent::assets::template::{self, Index};
use aiia_contract::{as_this_version, vectors};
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
fn the_page_matches_what_jinja2_renders_with_the_switch_on() {
    let data = vectors::load("s1b_template").expect("load vectors");
    let pin = data["pin"].as_str().expect("pin");
    // Jinja2 wrote the version of the Python release into the page, in the `?v=` of the icon and
    // of the loader. The page of this program carries its own version there.
    let version = as_this_version(data["version"].as_str().expect("version"));
    let versions = pinned(pin);
    let base = lines(&data["on_base"]);
    let cases = data["on"].as_array().expect("cases");
    assert!(cases.len() >= 20, "the vectors hold {} pages", cases.len());
    for case in cases {
        let language = case["language"].as_str().expect("language");
        let nonce = case["nonce"].as_str().expect("nonce");
        let dismissed = case["dismissed"].as_bool().expect("dismissed");
        let want = as_this_version(&rebuild(&base, &case["ops"]));
        let got = template::render_index_with(
            &Index {
                nonce,
                language,
                ios_a2hs_dismissed: dismissed,
                wasm_version: &version,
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
