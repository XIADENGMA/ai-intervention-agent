//! Replays `contract/vectors/local_images_text.json.gz`: the text rules that `local_images.py`
//! takes from Python itself, `re`, `str`, `html` and `urllib.parse`.
//!
//! The scanner of the port has no regular expressions. These tests compare the helpers and the
//! character rules of the scanner with Python on recorded texts and on every code point.

use std::collections::HashMap;

use ai_intervention_agent::mcp::local_images::encode::image_url;
use ai_intervention_agent::mcp::local_images::html::{escape, unescape};
use ai_intervention_agent::mcp::local_images::scan::{
    find_src, has_image_candidates, html_attribute, tag_at,
};
use ai_intervention_agent::mcp::local_images::text::{is_word, quote, unquote};
use ai_intervention_agent::pycompat::is_space;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

const CODE_POINTS: usize = 0x11_0000;

fn set<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string"))
}

#[test]
fn candidates_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "candidates") {
        let got = has_image_candidates(text(case, "prompt"));
        replay.check(
            "has_image_candidates",
            &case["prompt"],
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("local_images_text candidates");
}

#[test]
fn image_addresses_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "image_url") {
        let index = usize::try_from(case["index"].as_u64().expect("index")).expect("index");
        let got = image_url(text(case, "task_id"), index);
        replay.check("image_url", case, &json!(got), &case["out"]);
    }
    replay.finish("local_images_text image_url");
}

#[test]
fn unquote_matches_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "unquote") {
        let got = unquote(text(case, "text"));
        replay.check("unquote", &case["text"], &json!(got), &case["out"]);
    }
    replay.finish("local_images_text unquote");
}

#[test]
fn unescape_and_escape_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "unescape") {
        let got = unescape(text(case, "text"));
        replay.check("html.unescape", &case["text"], &json!(got), &case["out"]);
    }
    for case in set(&data, "escape") {
        let got = escape(text(case, "text"));
        replay.check("html.escape", &case["text"], &json!(got), &case["out"]);
    }
    replay.finish("local_images_text html");
}

/// Every number gives `chr(N)` except those that `html.unescape` repairs or drops. The recorder
/// lists the others, for the decimal and the hexadecimal form, which it found to be equal.
#[test]
fn numeric_references_match_python_for_every_number() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let last = usize::try_from(data["numeric_refs"]["last"].as_u64().expect("last")).expect("last");
    let exceptions: HashMap<usize, &str> = data["numeric_refs"]["exceptions"]
        .as_array()
        .expect("exceptions")
        .iter()
        .map(|pair| {
            let number = usize::try_from(pair[0].as_u64().expect("number")).expect("number");
            (number, pair[1].as_str().expect("replacement"))
        })
        .collect();
    assert!(exceptions.len() > 2000, "the table of repairs is empty");
    let mut wrong = Vec::new();
    for number in 0..=last {
        let want = exceptions.get(&number).map_or_else(
            || {
                u32::try_from(number)
                    .ok()
                    .and_then(char::from_u32)
                    .map(String::from)
                    .expect("a number without an exception is a character")
            },
            |text| (*text).to_owned(),
        );
        for (form, reference) in [
            ("decimal", format!("&#{number};")),
            ("hex", format!("&#x{number:x};")),
        ] {
            let got = unescape(&reference);
            if got != want {
                wrong.push(format!("{form} {number:#x}: Rust {got:?}, Python {want:?}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} numbers differ from Python. First ones:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// A list of inclusive ranges as one flag per code point.
fn members(ranges: &Value) -> Vec<bool> {
    let mut table = vec![false; CODE_POINTS];
    for range in ranges.as_array().expect("ranges") {
        let first = usize::try_from(range[0].as_u64().expect("first")).expect("first");
        let last = usize::try_from(range[1].as_u64().expect("last")).expect("last");
        table[first..=last].fill(true);
    }
    table
}

/// Compare `rule` with the recorded set on every character. Surrogates are not characters.
fn every_char(name: &str, ranges: &Value, rule: impl Fn(char) -> bool) {
    let python = members(ranges);
    let wrong: Vec<String> = (0..CODE_POINTS)
        .filter_map(|code| {
            let c = char::from_u32(u32::try_from(code).ok()?)?;
            let got = rule(c);
            (got != python[code]).then(|| {
                format!(
                    "U+{code:04X}: Rust says {got}, Python says {}",
                    python[code]
                )
            })
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{name}: {} code points differ from Python. First ones:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn word_and_space_characters_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let chars = &data["chars"];
    every_char("\\w", &chars["word"], is_word);
    every_char("\\s", &chars["space"], is_space);
}

#[test]
fn tag_and_attribute_characters_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let chars = &data["chars"];
    // `<img` + c + ` >` is a tag when `\b` holds after `img`, and `c` is not `<`.
    every_char("after <img", &chars["after_img"], |c| {
        tag_at(&['<', 'i', 'm', 'g', c, ' ', '>'], 0).is_some()
    });
    // `c` + `src=x` holds a `src` attribute unless `c` is a word character, `:`, `.` or `-`.
    every_char("before src", &chars["before_src"], |c| {
        find_src(&[c, 's', 'r', 'c', '=', 'x']).is_none()
    });
}

#[test]
fn case_twins_of_the_letters_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let twins = &data["chars"]["twins"];
    for (letter, build) in [
        ("i", (|c| ['<', c, 'm', 'g', '>']) as fn(char) -> [char; 5]),
        ("m", |c| ['<', 'i', c, 'g', '>']),
        ("g", |c| ['<', 'i', 'm', c, '>']),
    ] {
        every_char(&format!("`{letter}` of img"), &twins[letter], |c| {
            tag_at(&build(c), 0).is_some()
        });
    }
    for (letter, build) in [
        ("s", (|c| [c, 'r', 'c', '=', 'x']) as fn(char) -> [char; 5]),
        ("r", |c| ['s', c, 'c', '=', 'x']),
        ("c", |c| ['s', 'r', c, '=', 'x']),
    ] {
        every_char(&format!("`{letter}` of src"), &twins[letter], |c| {
            find_src(&build(c)).is_some()
        });
    }
}

#[test]
fn case_twins_in_the_candidate_check_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    let twins = &data["chars"]["candidate_twins"];
    every_char("`i` of <img", &twins["i"], |c| {
        has_image_candidates(&format!("<{c}mg"))
    });
    every_char("`m` of <img", &twins["m"], |c| {
        has_image_candidates(&format!("<i{c}g"))
    });
    every_char("`g` of <img", &twins["g"], |c| {
        has_image_candidates(&format!("<im{c}"))
    });
    every_char("`<` of <img", &twins["lt"], |c| {
        has_image_candidates(&format!("{c}img"))
    });
}

/// Python lower-cases the name of an attribute before it compares it with `alt`, `src` and the
/// rest. Only the Kelvin sign has an ASCII lower case outside ASCII, and it is `k`. An attribute
/// that is named by one character is therefore `k` for `k`, `K` and the Kelvin sign, and nothing
/// else.
#[test]
fn only_the_kelvin_sign_lowers_to_ascii() {
    let data = vectors::load("local_images_text").expect("load vectors");
    assert_eq!(
        data["chars"]["lower_to_ascii"],
        json!([[0x212a, 0x212a]]),
        "the recorder found more than the Kelvin sign"
    );
    let named_k = json!([[0x4b, 0x4b], [0x6b, 0x6b], [0x212a, 0x212a]]);
    let value_of = |c: char, wanted: &str| {
        let tag = ['<', 'i', 'm', 'g', ' ', c, '=', 'x', '>'];
        html_attribute(&tag, wanted) == "x"
    };
    every_char("an attribute named `k`", &named_k, |c| value_of(c, "k"));
    for wanted in ['i', 's', 'a', 'x'] {
        let (lower, upper) = (u32::from(wanted), u32::from(wanted.to_ascii_uppercase()));
        every_char(
            &format!("an attribute named `{wanted}`"),
            &json!([[upper, upper], [lower, lower]]),
            |c| value_of(c, &wanted.to_string()),
        );
    }
    for wanted in ["alt", "src"] {
        every_char(
            &format!("an attribute named `{wanted}` by one character"),
            &json!([]),
            |c| value_of(c, wanted),
        );
    }
}

#[test]
fn unreserved_characters_match_python() {
    let data = vectors::load("local_images_text").expect("load vectors");
    every_char("quote(safe='')", &data["chars"]["unreserved"], |c| {
        quote(&c.to_string()) == c.to_string()
    });
}
