//! The tests of `tests/test_local_image_code_spans_stay_linear_r1122.py`, on the Rust scan.
//!
//! The Python file pins two things. The spans of a paragraph are the ones that the simple scan
//! finds, and the cost of the scan grows with the text and not with its square. The first part
//! is held to Python itself here: `contract/vectors/images_code_spans.json.gz` keeps what
//! `_inline_code_spans` answered on the texts of the file, and the exhaustive set of short texts
//! is held by the digest of its answers. The reference scan is ported from the test file, so that
//! a failure shows the text and not only a digest.
//!
//! The cost tests run the long texts of the Python file and check the answer against Python. A
//! linear scan of those texts is faster in Rust than the limit of Python can tell from a scan
//! that reads the rest of the paragraph for every run, so the complexity is checked on texts
//! that are thirteen times as long. A scan that is quadratic needs minutes on them.

use std::time::Duration;

#[cfg(unix)]
use ai_intervention_agent::mcp::local_images::prepare::prepare_prompt_images;
#[cfg(unix)]
use ai_intervention_agent::mcp::local_images::read::RealDisk;
use ai_intervention_agent::mcp::local_images::scan::inline_code_spans;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

mod local_images_support;

use local_images_support::{hex, set};

/// The limit of the cost tests. A linear scan needs well under a second, and a machine that
/// runs a hundred processes needs a few more. A scan that is quadratic needs minutes.
const LIMIT: Duration = Duration::from_secs(30);

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// The spans as the vector writes them.
fn spans_json(spans: &[(usize, usize)]) -> Value {
    Value::Array(
        spans
            .iter()
            .map(|(start, end)| json!([start, end]))
            .collect(),
    )
}

/// The spans as JSON without blanks: `[[0,3],[4,7]]`.
fn compact(spans: &[(usize, usize)]) -> String {
    let inner: Vec<String> = spans
        .iter()
        .map(|(start, end)| format!("[{start},{end}]"))
        .collect();
    format!("[{}]", inner.join(","))
}

/// The reference of the test file: for every opener, look at every later run until one has the
/// same length. It is slow and plainly right.
fn simple_scan(paragraph: &[char], offset: usize) -> Vec<(usize, usize)> {
    let length = paragraph.len();
    let next_tick = |from: usize| {
        paragraph[from..]
            .iter()
            .position(|&c| c == '`')
            .map(|at| from + at)
    };
    let run_end = |from: usize| {
        let mut end = from;
        while end < length && paragraph[end] == '`' {
            end += 1;
        }
        end
    };
    let mut spans = Vec::new();
    let mut index = 0;
    while let Some(opener) = next_tick(index) {
        let opened_to = run_end(opener);
        let run = opened_to - opener;
        let mut scan = opened_to;
        let mut close = None;
        while let Some(candidate) = next_tick(scan) {
            let candidate_end = run_end(candidate);
            if candidate_end - candidate == run {
                close = Some(candidate_end);
                break;
            }
            scan = candidate_end;
        }
        match close {
            None => index = opened_to,
            Some(close) => {
                spans.push((offset + opener, offset + close));
                index = close;
            }
        }
    }
    spans
}

/// Runs of 1, 2, 3 ... backticks, each followed by a space. No run has a partner.
fn growing_runs(size: usize) -> String {
    let mut text = String::new();
    let mut length = 1;
    while text.len() < size {
        text.push_str(&"`".repeat(length));
        text.push(' ');
        length += 1;
    }
    text
}

/// Runs `work` on another thread and fails the test when it takes longer than `LIMIT`, so that
/// a scan that is quadratic does not hold the test run for minutes.
fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
        .recv_timeout(LIMIT)
        .unwrap_or_else(|_| panic!("the scan took longer than {LIMIT:?}"))
}

fn vector() -> Value {
    vectors::load("images_code_spans").expect("load vectors")
}

/// `TestKnownTexts` and `test_the_spans_move_by_the_offset`: the texts of the file, each at the
/// offsets of the file, with the spans that Python finds.
#[test]
fn known_texts_have_the_spans_that_python_found() {
    let data = vector();
    let mut replay = Replay::new();
    for case in set(&data, "known") {
        let text = case["text"].as_str().expect("text");
        let offset = usize::try_from(case["offset"].as_u64().expect("offset")).expect("offset");
        let got = spans_json(&inline_code_spans(&chars(text), offset));
        replay.check("_inline_code_spans", case, &got, &case["spans"]);
    }
    replay.finish("images_code_spans known");
}

/// `test_every_text_of_up_to_fourteen_characters`. Python writes `product("`x", repeat=size)`, so
/// the first letter changes the slowest and a backtick comes before `x`.
#[test]
fn every_text_of_up_to_fourteen_characters_has_the_spans_of_the_simple_scan() {
    let mut digest = Sha256::new();
    let mut count = 0_u64;
    for size in 0..=14_usize {
        for number in 0..(1_u32 << size) {
            let text: Vec<char> = (0..size)
                .map(|place| {
                    if number >> (size - 1 - place) & 1 == 0 {
                        '`'
                    } else {
                        'x'
                    }
                })
                .collect();
            let spans = inline_code_spans(&text, 0);
            assert_eq!(
                spans,
                simple_scan(&text, 0),
                "{}",
                text.iter().collect::<String>()
            );
            let line = format!("{}\t{}\n", text.iter().collect::<String>(), compact(&spans));
            digest.update(line.as_bytes());
            count += 1;
        }
    }
    let data = vector();
    assert_eq!(count, data["exhaustive"]["count"].as_u64().expect("count"));
    assert_eq!(
        hex(&digest.finalize()),
        data["exhaustive"]["sha256"].as_str().expect("sha256"),
        "the answers differ from the ones of Python on some text of up to fourteen characters"
    );
}

/// `test_random_texts_with_runs_of_several_lengths`: the 3000 texts of `random.Random(1122)`,
/// each at offset 0 and 13, with the spans that Python finds and the ones of the simple scan.
#[test]
fn random_texts_have_the_spans_that_python_found() {
    let data = vector();
    let mut replay = Replay::new();
    for case in set(&data, "random") {
        let text = chars(case["text"].as_str().expect("text"));
        for (offset, key) in [(0, "at_0"), (13, "at_13")] {
            let spans = inline_code_spans(&text, offset);
            assert_eq!(
                spans,
                simple_scan(&text, offset),
                "{}",
                text.iter().collect::<String>()
            );
            replay.check(
                "_inline_code_spans",
                &json!([case["text"], offset]),
                &spans_json(&spans),
                &case[key],
            );
        }
    }
    replay.finish("images_code_spans random");
}

fn summary(spans: &[(usize, usize)], chars: usize) -> Value {
    json!({
        "spans": spans.len(),
        "sha256": hex(&Sha256::digest(compact(spans).as_bytes())),
        "chars": chars,
    })
}

/// The three long texts of `TestTheCostStaysSmall`, at the size that the Python file uses, with
/// the answer of Python.
#[test]
fn the_long_texts_of_the_cost_tests_have_the_spans_that_python_found() {
    let data = vector();
    let half = growing_runs(300_000);
    let head: String = (2..402)
        .map(|length| format!("{} ", "`".repeat(length)))
        .collect();
    let texts = [
        ("runs_of_every_length", growing_runs(600_000)),
        ("partner_comes_late", format!("{half}{half}")),
        (
            "openers_before_a_long_tail",
            format!("{head}{}", "` ".repeat(100_000)),
        ),
    ];
    let mut replay = Replay::new();
    for (name, text) in texts {
        let text = chars(&text);
        let length = text.len();
        let spans = within(move || inline_code_spans(&text, 0));
        replay.check(
            name,
            &json!(length),
            &summary(&spans, length),
            &data["long"][name],
        );
    }
    replay.finish("images_code_spans long");
}

/// `test_runs_of_every_length_do_not_make_the_scan_quadratic`, on a text thirteen times as long.
#[test]
fn runs_of_every_length_do_not_make_the_scan_quadratic() {
    let text = chars(&growing_runs(8_000_000));
    let spans = within(move || inline_code_spans(&text, 0));
    assert!(spans.is_empty());
}

/// `test_the_same_holds_when_the_partner_comes_late`: runs of 1 to N twice, and the first run
/// pairs with the first run of the second half.
#[test]
fn the_same_holds_when_the_partner_comes_late() {
    let half = growing_runs(4_000_000);
    let text = chars(&format!("{half}{half}"));
    let spans = within(move || inline_code_spans(&text, 0));
    assert_eq!(spans, [(0, half.chars().count() + 1)]);
}

/// `test_unmatched_openers_in_front_of_a_long_tail`: runs of 2 to 2000 backticks have no partner
/// and a million single runs follow. A scan that reads the whole tail for each of the openers
/// needs minutes.
#[test]
fn unmatched_openers_in_front_of_a_long_tail_do_not_read_the_tail_again() {
    let head: String = (2..2001)
        .map(|length| format!("{} ", "`".repeat(length)))
        .collect();
    let text = chars(&format!("{head}{}", "` ".repeat(1_000_000)));
    let spans = within(move || inline_code_spans(&text, 0));
    assert_eq!(spans.len(), 500_000);
}

/// `test_a_prompt_with_such_a_paragraph_still_finds_the_image_behind_it`.
#[cfg(unix)]
#[test]
fn a_prompt_with_such_a_paragraph_still_finds_the_image_behind_it() {
    let (_folder, base) = local_images_support::fresh_root();
    let root = base.join("root");
    std::fs::create_dir(&root).expect("root");
    std::fs::write(
        root.join("shot.png"),
        b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89",
    )
    .expect("shot.png");
    let roots = vec![root];
    let prompt = format!("{}![shot](shot.png)", growing_runs(600_000));
    let result =
        within(move || prepare_prompt_images(&prompt, "proj-1234", &roots, None, &RealDisk));
    assert_eq!(result.images.len(), 1);
    assert!(
        result
            .prompt
            .ends_with("![shot](/api/tasks/proj-1234/images/0)"),
        "{}",
        &result.prompt[result.prompt.len().saturating_sub(80)..]
    );
}
