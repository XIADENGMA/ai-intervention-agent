//! The model of `images_scan_model` against the regex engine that the validator uses.
//!
//! These are the three tests of `TestTheModelAgreesWithTheRegexEngine` in
//! `tests/test_upload_scan_does_not_drop_clean_images_r869.py`, which check the Python model against
//! Python's `re`. Here the model is the Rust port and the engine is the `regex` crate, built as the
//! validator builds its patterns, without Unicode so that a class matches single bytes. The random
//! bytes are splitmix64 with the seed of the Python tests, 869. The bounds are those of the Python
//! tests.

mod images_scan_model;
mod images_support;

use images_scan_model::chance_at_a_position;
use images_support::SplitMix;
use regex::bytes::{Regex, RegexBuilder};

const SEED: u64 = 869;

fn engine(pattern: &str) -> Regex {
    RegexBuilder::new(pattern)
        .unicode(false)
        .build()
        .unwrap_or_else(|error| panic!("{pattern}: {error}"))
}

#[test]
fn for_the_old_three_byte_pattern() {
    // One scan reads three windows, which is the size of a buffer here.
    let size: usize = 3 * 64 * 1024;
    let chance = chance_at_a_position(r"<\?=").expect("readable");
    let expected_per_buffer = 1.0 - (1.0 - chance).powf(size as f64);
    let runs = 3000;
    let search = engine(r"<\?=");
    let mut rng = SplitMix::new(SEED);
    let mut buffer = vec![0; size];
    let mut hits = 0;
    for _ in 0..runs {
        rng.fill(&mut buffer);
        if search.is_match(&buffer) {
            hits += 1;
        }
    }
    let expected = f64::from(runs) * expected_per_buffer;
    let hits = f64::from(hits);
    assert!(
        expected * 0.5 < hits && hits < expected * 1.6,
        "{hits} hits, {expected} expected"
    );
}

#[test]
fn for_a_pattern_whose_length_varies() {
    let pattern = r"\x00[^\x01]{1,3}\x01";
    let data = SplitMix::new(SEED).bytes(16 * 1024 * 1024);
    let measured = engine(pattern).find_iter(&data).count() as f64;
    let expected = chance_at_a_position(pattern).expect("readable") * data.len() as f64;
    assert!(
        expected * 0.85 < measured && measured < expected * 1.15,
        "{measured} matches, {expected} expected"
    );
}

#[test]
fn for_a_pattern_that_waits_for_its_end() {
    let source = r"\x00[^\x01]*\x01";
    // Anchored at the start of the slice, as `compiled.match(data, position)` is in Python.
    let anchored = engine(&format!("^(?:{source})"));
    let data = SplitMix::new(SEED).bytes(1024 * 1024);
    // From the first half, so that a "\x01" is certain to follow: a start matches when it is "\x00".
    let half = (data.len() / 2) as u64;
    let samples = 200_000;
    let mut rng = SplitMix::new(SEED + 1);
    let hits = (0..samples)
        .filter(|_| {
            let start = usize::try_from(rng.next_u64() % half).expect("a position");
            anchored.is_match(&data[start..])
        })
        .count() as f64;
    let chance = chance_at_a_position(source).expect("readable");
    let expected = f64::from(samples) * chance;
    assert!(
        (chance - 1.0 / 256.0).abs() <= 1e-6 / 256.0,
        "the chance is one in 256, not {chance}"
    );
    assert!(
        expected * 0.85 < hits && hits < expected * 1.15,
        "{hits} hits, {expected} expected"
    );
}
