//! Replays `contract/vectors/images_scan.json`, recorded by `tools/golden/vectors/images_scan.py`
//! from `tests/test_upload_scan_does_not_drop_clean_images_r869.py`.
//!
//! The Python file asks how likely the content scan is to refuse a clean image, and checks that a
//! tag still is refused. The images of the Python tests come from `random.Random(869)`, which Rust
//! has no copy of. The recorder uses splitmix64 instead, with the seed in the vector, so that the
//! two sides see the same bytes. The images differ from those of the Python tests, and so do the
//! odds of a chance match, which the budget tests below bound in the same way.
//!
//! The windows that the scan reads are measured as the Python test measures them, but through the
//! validator: a marker is written at the edges of each window, and it is found only when it lies
//! inside one. The model of the chance of a refusal is ported in `images_scan_model`. Its answers,
//! and the answers of the test's own tables, are the recorded ones.

mod images_scan_model;
mod images_support;

use std::ops::Range;

use ai_intervention_agent::web::uploads::validator::{FileValidator, MALICIOUS_PATTERNS};
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use images_scan_model::{chance_at_a_position, pieces};
use images_support::SplitMix;
use serde_json::{Value, json};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const WINDOW: usize = 64 * 1024;
/// A marker that one pattern finds and that no other pattern shares a byte with.
const PROBE: &[u8] = b"javascript:";

fn data() -> Value {
    vectors::load("images_scan").expect("load vectors")
}

fn count(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("a number")).expect("a count")
}

fn decode(text: &str) -> Vec<u8> {
    STANDARD.decode(text).expect("base64")
}

fn verdict(bytes: &[u8]) -> Value {
    let result = FileValidator::default().validate_file(Some(bytes), "picture.png", None);
    json!([result.valid, result.errors])
}

/// A PNG header and the generated body, with `marker` written over the body at `place`.
fn image(data: &Value, marker: &[u8], place: Option<&str>, seed: u64) -> Vec<u8> {
    let mut body = SplitMix::new(seed).bytes(count(&data["body_bytes"]));
    if let Some(place) = place {
        let offset = count(&data["offsets"][place]);
        body[offset..offset + marker.len()].copy_from_slice(marker);
    }
    let mut bytes = PNG.to_vec();
    bytes.extend(body);
    bytes
}

fn pieces_json(source: &str) -> Value {
    match pieces(source) {
        Ok(found) => json!(found),
        Err(error) => json!({ "error": error }),
    }
}

fn close(got: f64, want: f64, relative: f64) -> bool {
    (got - want).abs() <= relative * want.abs()
}

#[test]
fn every_image_of_the_scan_test_gets_the_python_verdict() {
    let data = data();
    let mut replay = Replay::new();
    for case in vectors_cases(&data, "images") {
        let marker = case["marker"].as_str().map(decode);
        let bytes = image(
            &data,
            marker.as_deref().unwrap_or_default(),
            case["where"].as_str(),
            case["seed"].as_u64().expect("seed"),
        );
        let got = verdict(&bytes);
        replay.check(
            "validate_file",
            &json!({"note": case["note"], "seed": case["seed"]}),
            &got,
            &case["out"],
        );

        // The claim of the Python test, which the recorder has checked against Python.
        match case["claim"].as_str().expect("a claim") {
            "kept" => assert_eq!(got, json!([true, []]), "{}", case["note"]),
            "refused" => {
                assert_eq!(got[0], json!(false), "{}", case["note"]);
                assert!(
                    got[1]
                        .as_array()
                        .expect("errors")
                        .iter()
                        .any(|error| error.as_str().is_some_and(|e| e.contains("可疑内容模式"))),
                    "{}",
                    case["note"]
                );
            }
            other => panic!("unknown claim {other}"),
        }
    }
    replay.finish("images_scan images");
}

#[test]
fn files_around_the_two_echo_tag_patterns_get_the_python_verdict() {
    let data = data();
    let mut replay = Replay::new();
    for case in vectors_cases(&data, "tags") {
        let bytes = decode(case["data"].as_str().expect("data"));
        replay.check(
            "validate_file",
            &case["note"],
            &verdict(&bytes),
            &case["out"],
        );
    }
    replay.finish("images_scan tags");
}

fn vectors_cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// Whether the validator finds `PROBE` in a PNG of `size` bytes that has it at `offset`.
fn probe_is_found(size: usize, offset: usize) -> bool {
    let mut bytes = vec![0; size];
    bytes[..PNG.len()].copy_from_slice(PNG);
    bytes[offset..offset + PROBE.len()].copy_from_slice(PROBE);
    FileValidator::default()
        .validate_file(Some(&bytes), "probe.png", None)
        .errors
        .iter()
        .any(|error| error.ends_with("javascript:"))
}

/// The window is read from its first byte to its last and no further: a marker whose last byte is
/// the last byte of the window is found, and one that starts a byte before it, or ends a byte after
/// it, is not. A window that reaches an end of the file has no edge to probe on that side.
fn assert_window(size: usize, span: Range<usize>) {
    let first = span.start.max(PNG.len());
    let last = span.end - PROBE.len();
    assert!(probe_is_found(size, first), "{span:?}: its first place");
    assert!(probe_is_found(size, last), "{span:?}: its last place");
    if span.start > PNG.len() {
        assert!(
            !probe_is_found(size, span.start - 1),
            "{span:?}: a byte before it"
        );
    }
    if span.end < size {
        assert!(!probe_is_found(size, last + 1), "{span:?}: a byte after it");
    }
}

fn windows_recorded(data: &Value, size: usize) -> Vec<usize> {
    let entry = vectors_cases(data, "scan_sizes")
        .iter()
        .find(|entry| count(&entry["size"]) == size)
        .unwrap_or_else(|| panic!("no recorded size {size}"));
    entry["windows"]
        .as_array()
        .expect("windows")
        .iter()
        .map(count)
        .collect()
}

#[test]
fn the_scan_reads_three_windows_of_a_large_upload() {
    let size = 2 * 1024 * 1024;
    let windows = windows_recorded(&data(), size);
    assert_eq!(windows.iter().sum::<usize>(), 3 * WINDOW);
    assert_eq!(windows, [WINDOW; 3]);

    let middle = size / 2 - WINDOW / 2;
    assert_window(size, 0..WINDOW);
    assert_window(size, middle..middle + WINDOW);
    assert_window(size, size - WINDOW..size);
}

#[test]
fn it_reads_one_window_of_a_small_one() {
    let size = 40 * 1024;
    assert_eq!(windows_recorded(&data(), size), [size]);

    assert_window(size, 0..size);
    assert!(probe_is_found(size, size / 2));
}

#[test]
fn each_marker_of_the_fixture_lies_in_exactly_one_scan_window() {
    let data = data();
    let marker = b"<script>";
    let size = PNG.len() + count(&data["body_bytes"]);
    let spans = [
        ("head", 0..WINDOW),
        ("middle", size / 2 - WINDOW / 2..size / 2 + WINDOW / 2),
        ("tail", size - WINDOW..size),
    ];
    for place in ["head", "middle", "tail"] {
        let bytes = image(&data, marker, Some(place), 869);
        let offset = bytes
            .windows(marker.len())
            .position(|chunk| chunk == marker)
            .expect("the marker is in the image");
        let covering: Vec<&str> = spans
            .iter()
            .filter(|(_, span)| {
                span.contains(&offset) && span.contains(&(offset + marker.len() - 1))
            })
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(covering, [place]);
    }
}

#[test]
fn the_patterns_are_those_of_python() {
    let data = data();
    let recorded: Vec<&str> = data["patterns"]
        .as_array()
        .expect("patterns")
        .iter()
        .map(|pattern| pattern.as_str().expect("a pattern"))
        .collect();
    assert_eq!(MALICIOUS_PATTERNS.to_vec(), recorded);
    assert!(
        !MALICIOUS_PATTERNS.contains(&data["budget"]["old_pattern"].as_str().expect("old")),
        "the old three-byte pattern is not in the list"
    );
}

#[test]
fn the_model_reads_each_piece_of_a_pattern_as_python_does() {
    let data = data();
    let model = &data["model"];
    let mut replay = Replay::new();
    for case in vectors_cases(model, "pieces") {
        let source = case["source"].as_str().expect("source");
        let got = pieces_json(source);
        replay.check("pieces", &case["source"], &got, &case["out"]);
        assert_eq!(got, case["want"], "the table of the test: {source}");
    }
    for case in vectors_cases(model, "patterns_read") {
        let source = case["source"].as_str().expect("source");
        replay.check(
            "pieces",
            &case["source"],
            &pieces_json(source),
            &case["out"],
        );
    }
    replay.finish("images_scan model pieces");
}

#[test]
fn what_the_model_cannot_read_is_an_error_not_a_guess() {
    let data = data();
    let cases = vectors_cases(&data["model"], "unreadable");
    assert_eq!(cases.len(), 9);
    for case in cases {
        let source = case["source"].as_str().expect("source");
        let reason = case["reason"].as_str().expect("reason");
        let error = pieces(source).expect_err(source);
        assert!(error.contains(reason), "{source}: {error}");
        let python = case["out"]["error"].as_str().expect("Python's message");
        assert!(python.contains(reason), "{source}: {python}");
    }
}

#[test]
fn the_model_gives_the_chances_of_python() {
    let data = data();
    for case in vectors_cases(&data["model"], "chance") {
        let pattern = case["pattern"].as_str().expect("pattern");
        let got = chance_at_a_position(pattern).unwrap_or_else(|error| panic!("{error}"));
        assert!(
            close(got, case["out"].as_f64().expect("out"), 1e-9),
            "{pattern}: {got} against Python's {}",
            case["out"]
        );
        if let Some(want) = case["want"].as_f64() {
            assert!(close(got, want, 1e-6), "{pattern}: {got} against {want}");
        }
    }
    let certain = chance_at_a_position("a*").expect("readable");
    assert_eq!(
        certain, 1.0,
        "a pattern that matches nothing longer than nothing is certain"
    );
}

/// `(share, pattern)` for each pattern of the validator, biggest first: the chance at one position
/// times the positions that the scan reads.
fn shares(positions: f64) -> Vec<(f64, &'static str)> {
    let mut shares: Vec<(f64, &str)> = MALICIOUS_PATTERNS
        .iter()
        .map(|pattern| {
            let chance = chance_at_a_position(pattern).expect("readable");
            (chance * positions, *pattern)
        })
        .collect();
    shares.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(a.1)));
    shares
}

fn positions_of(data: &Value) -> f64 {
    let positions = windows_recorded(data, 2 * 1024 * 1024)
        .iter()
        .sum::<usize>();
    assert_eq!(positions, count(&data["budget"]["positions"]));
    positions as f64
}

#[test]
fn every_pattern_can_be_read_by_the_model() {
    for pattern in MALICIOUS_PATTERNS {
        let chance = chance_at_a_position(pattern).expect("readable");
        assert!(0.0 < chance && chance < 1.0, "{pattern}: {chance}");
    }
}

#[test]
fn a_clean_upload_is_refused_by_chance_less_than_once_in_ten_thousand() {
    let data = data();
    let budget = &data["budget"];
    let limit = budget["limit"].as_f64().expect("limit");
    assert_eq!(limit, 1e-4);
    let shares = shares(positions_of(&data));
    let total: f64 = shares.iter().map(|(share, _)| share).sum();
    assert!(
        total < limit,
        "{total:e} per upload; the biggest shares: {:?}",
        &shares[..4]
    );
    assert!(
        close(total, budget["total"].as_f64().expect("total"), 1e-9),
        "{total} against Python's {}",
        budget["total"]
    );
}

#[test]
fn the_shares_are_listed_biggest_first() {
    let data = data();
    let shares = shares(positions_of(&data));
    assert_eq!(shares.len(), MALICIOUS_PATTERNS.len());
    assert!(shares.windows(2).all(|pair| pair[0].0 >= pair[1].0));

    let recorded = data["budget"]["shares"].as_array().expect("shares");
    assert_eq!(recorded.len(), shares.len());
    for ((share, pattern), python) in shares.iter().zip(recorded) {
        assert_eq!(json!(pattern), python[1], "the order of the patterns");
        assert!(
            close(*share, python[0].as_f64().expect("share"), 1e-9),
            "{pattern}: {share} against Python's {}",
            python[0]
        );
    }
}

#[test]
fn no_single_pattern_takes_half_of_the_budget() {
    let data = data();
    let limit = data["budget"]["limit"].as_f64().expect("limit");
    let shares = shares(positions_of(&data));
    assert!(shares[0].0 < limit / 2.0, "{:?}", shares[0]);
}

#[test]
fn the_old_pattern_was_one_refusal_in_eighty_five() {
    let data = data();
    let old = data["budget"]["old_pattern"].as_str().expect("old");
    let expected = chance_at_a_position(old).expect("readable") * positions_of(&data);
    assert!(
        1.0 / 100.0 < expected && expected < 1.0 / 80.0,
        "{expected}"
    );
    assert!(close(
        expected,
        data["budget"]["old_expected"].as_f64().expect("expected"),
        1e-9
    ));
}
