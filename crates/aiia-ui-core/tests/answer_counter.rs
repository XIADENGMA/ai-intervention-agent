//! The counter cases of
//! `tests/test_the_answer_counter_counts_bytes_against_the_servers_limit_r1037.py`, with the exact
//! inputs of the Python tests.
//!
//! The Python file runs `feedback_char_counter.js` in Node. `vectors_ui_bytes.rs` already replays
//! 455 counts, 41 limits, 282 levels, 504 labels and 492 counter updates that were recorded from
//! the same file, but none of them is an input that the Python tests name. The cases here are
//! those inputs. The route half of the file, where the server takes a field of exactly the limit
//! and refuses one byte more, replays in `ai-intervention-agent/tests/submit_routes.rs` from
//! `contract/vectors/submit_limit.json`.
//!
//! Not ported: `test_the_count_is_the_size_of_the_field_a_browser_puts_in_the_body` compares the
//! counter with the `FormData` of Node, which is a fact about the browser, and the two
//! `_readLimit` calls that pass a counter with no `getAttribute` or none at all, which test the
//! shape of a JavaScript object. The names that the module exports are a JavaScript matter; the
//! constants that the page and the tests use are checked in `the_constants_of_the_module`.

use std::cell::Cell;

use aiia_ui_core::bytes::{self, CounterView, Level};
use aiia_ui_core::intl::NumberFormat;

const LIMIT: u64 = 500_000;

/// The digit grouping that the Python harness pins in place of the browser's: a comma before
/// every group of three digits.
struct Grouped;

impl NumberFormat for Grouped {
    fn format(&self, lang: Option<&str>, n: f64) -> Option<String> {
        assert!(lang.is_none(), "the counter uses the default locale");
        let digits = format!("{n}");
        let mut grouped = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                grouped.push(',');
            }
            grouped.push(digit);
        }
        Some(grouped)
    }
}

/// `type`: what the box shows after the person has typed `text`, with no translator.
fn typed(text: &str, limit: Option<&str>) -> CounterView {
    bytes::counter_view(text, limit, &Grouped, &|_| None)
}

fn classes(view: &CounterView) -> Vec<&'static str> {
    view.level.class().into_iter().collect()
}

fn limit_attribute() -> String {
    LIMIT.to_string()
}

#[test]
fn the_count_is_bytes_not_characters() {
    // test_the_count_is_bytes_not_characters
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let table: Vec<(&str, Vec<u16>, u64)> = vec![
        ("ascii", units("hello"), 5),
        ("twoBytes", units("ééé"), 6),
        ("cjk", units("中文"), 6),
        ("emoji", units("😀"), 4),
        ("mixed", units("a😀é中"), 10),
        ("loneHigh", vec![0xD83D], 3),
        ("loneLow", vec![0xDE00], 3),
        ("highThenLetter", vec![0xD83D, u16::from(b'x')], 4),
        ("lowThenHigh", vec![0xDE00, 0xD83D], 6),
    ];
    for (name, units, want) in table {
        assert_eq!(bytes::wire_bytes_utf16(&units), want, "{name}");
        // A lone surrogate crosses the browser boundary as U+FFFD, which is three bytes too.
        let text = String::from_utf16_lossy(&units);
        assert_eq!(
            typed(&text, Some(&limit_attribute())).bytes,
            want,
            "{name} after the boundary"
        );
    }
}

#[test]
fn a_line_break_is_two_bytes_because_a_form_sends_it_as_crlf() {
    // test_a_line_break_is_two_bytes_because_a_form_sends_it_as_crlf
    let table = [
        ("lf", "a\nb", 4),
        ("blank", "a\n\nb", 6),
        ("crlf", "a\r\nb", 4),
        ("cr", "a\rb", 4),
        ("two", "a\r\n\r\nb", 6),
        ("mixed", "a\n\r\rb", 8),
    ];
    for (name, text, want) in table {
        assert_eq!(typed(text, Some(&limit_attribute())).bytes, want, "{name}");
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(bytes::wire_bytes_utf16(&units), want, "{name} over units");
    }
}

#[test]
fn the_text_is_measured_as_the_page_sends_it_trimmed() {
    // test_the_text_is_measured_as_the_page_sends_it_trimmed
    let limit = limit_attribute();
    assert_eq!(typed("  hi  \n", Some(&limit)).bytes, 2);
    // "a \n b" inside: a, space, CR LF, space, b
    assert_eq!(typed(" a \n b ", Some(&limit)).bytes, 6);
    assert_eq!(typed("   \n\t ", Some(&limit)).bytes, 0);
}

#[test]
fn a_box_with_nothing_to_send_hides_the_counter() {
    // test_a_box_with_nothing_to_send_hides_the_counter
    let limit = limit_attribute();
    let shown = typed("abc", Some(&limit));
    assert_eq!(shown.bytes, 3);
    assert!(!shown.hidden);
    assert_eq!(shown.text, "3 bytes");
    assert!(classes(&shown).is_empty());
    for blank in [" \n ", ""] {
        let view = typed(blank, Some(&limit));
        assert_eq!(view.bytes, 0, "{blank:?}");
        assert!(view.hidden, "{blank:?}");
        assert_eq!(view.text, "", "{blank:?}");
        assert!(classes(&view).is_empty(), "{blank:?}");
    }
}

#[test]
fn the_label_and_the_colour_follow_the_limit_the_server_wrote() {
    // test_the_label_and_the_colour_follow_the_limit_the_server_wrote
    let table: [(usize, &str, &[&str]); 7] = [
        (1, "1 bytes", &[]),
        (799, "799 bytes", &[]),
        (800, "800 / 1,000 bytes", &["warn"]),
        (999, "999 / 1,000 bytes", &["warn"]),
        (1000, "1,000 / 1,000 bytes", &["warn"]),
        (1001, "1,001 / 1,000 bytes", &["danger"]),
        (5000, "5,000 / 1,000 bytes", &["danger"]),
    ];
    for (bytes_typed, text, want) in table {
        let view = typed(&"x".repeat(bytes_typed), Some("1000"));
        assert_eq!(view.text, text, "{bytes_typed} bytes");
        assert_eq!(classes(&view), want, "{bytes_typed} bytes");
    }
}

#[test]
fn the_warning_starts_at_exactly_eighty_percent_for_any_limit() {
    // test_the_warning_starts_at_exactly_eighty_percent_for_any_limit
    for limit in [5usize, 10, 15, 100, 123, 1000, 1234] {
        let attribute = limit.to_string();
        let first_warn = (1..=limit)
            .find(|bytes_typed| {
                typed(&"x".repeat(*bytes_typed), Some(&attribute)).level == Level::Warn
            })
            .expect("a warning before the limit");
        // the smallest whole number of bytes that is at least four fifths of the limit
        assert_eq!(first_warn, (limit * 4).div_ceil(5), "limit {limit}");
    }
}

#[test]
fn without_a_usable_limit_the_counter_only_counts() {
    // test_without_a_usable_limit_the_counter_only_counts, with its ten limits
    let big = "x".repeat(5_000_000);
    let limits = [
        None,
        Some(""),
        Some("abc"),
        Some("0"),
        Some("-5"),
        Some("1.5"),
        Some("1e3"),
        Some("NaN"),
        Some("99999999999999999999"),
        Some("5 0"),
    ];
    for limit in limits {
        let small = typed("xxx", limit);
        assert_eq!(small.bytes, 3, "{limit:?}");
        assert!(!small.hidden, "{limit:?}");
        assert_eq!(small.text, "3 bytes", "{limit:?}");
        assert!(classes(&small).is_empty(), "{limit:?}");

        let large = typed(&big, limit);
        assert_eq!(large.text, "5,000,000 bytes", "{limit:?}");
        assert!(classes(&large).is_empty(), "{limit:?}");
    }
}

#[test]
fn only_a_whole_number_of_bytes_above_zero_is_a_limit() {
    // test_only_a_whole_number_of_bytes_above_zero_is_a_limit
    let table: [(&str, Option<&str>, Option<u64>); 14] = [
        ("plain", Some("500000"), Some(500_000)),
        ("one", Some("1"), Some(1)),
        ("padded", Some(" 500000 "), Some(500_000)),
        ("empty", Some(""), None),
        ("missing", None, None),
        ("zero", Some("0"), None),
        ("negative", Some("-5"), None),
        ("decimal", Some("1.5"), None),
        ("exponent", Some("1e3"), None),
        ("hex", Some("0x10"), None),
        ("words", Some("many"), None),
        ("inside", Some("5 0"), None),
        ("huge", Some("99999999999999999999"), None),
        (
            "largestSafe",
            Some("9007199254740991"),
            Some(9_007_199_254_740_991),
        ),
    ];
    for (name, raw, want) in table {
        assert_eq!(bytes::read_limit(raw), want, "{name}");
    }
}

#[test]
fn the_colour_goes_away_when_the_text_shrinks() {
    // test_the_colour_goes_away_when_the_text_shrinks
    let over = typed(&"x".repeat(1200), Some("1000"));
    let near = typed(&"x".repeat(900), Some("1000"));
    let fine = typed(&"x".repeat(100), Some("1000"));
    let emptied = typed("", Some("1000"));
    let again = typed(&"x".repeat(1200), Some("1000"));
    let hidden_again = typed("", Some("1000")).hidden;
    assert_eq!(classes(&over), ["danger"]);
    assert_eq!(classes(&near), ["warn"]);
    assert!(classes(&fine).is_empty());
    assert!(classes(&emptied).is_empty());
    assert_eq!(classes(&again), ["danger"]);
    assert!(hidden_again);
}

#[test]
fn the_label_comes_from_the_language_files() {
    // test_the_label_comes_from_the_language_files
    let calls = Cell::new(0);
    let translate = |size: &str| {
        calls.set(calls.get() + 1);
        Some(format!("<{}|{size}>", bytes::I18N_KEY))
    };
    let small = bytes::counter_view("hello", Some("1000"), &Grouped, &translate);
    let near = bytes::counter_view(&"x".repeat(900), Some("1000"), &Grouped, &translate);
    assert_eq!(small.text, "<feedback.byteCounter|5>");
    assert_eq!(near.text, "<feedback.byteCounter|900 / 1,000>");
    assert_eq!(calls.get(), 2);
}

#[test]
fn a_missing_translation_falls_back_to_the_english_words() {
    // test_a_missing_translation_falls_back_to_the_english_words: the translator gives the key
    let view = bytes::counter_view("hello", Some(&limit_attribute()), &Grouped, &|_| {
        Some(bytes::I18N_KEY.to_owned())
    });
    assert_eq!(view.text, "5 bytes");
}

#[test]
fn the_constants_of_the_module() {
    // test_the_module_exports_what_the_page_and_the_tests_use
    assert_eq!(bytes::WARN_PERCENT, 80);
    assert_eq!([bytes::WARN_CLASS, bytes::DANGER_CLASS], ["warn", "danger"]);
    assert_eq!(bytes::I18N_KEY, "feedback.byteCounter");
    assert_eq!(bytes::TARGET_ID, "feedback-text");
    assert_eq!(bytes::COUNTER_ID, "feedback-char-counter");
}

#[test]
fn the_counter_turns_red_exactly_where_the_server_starts_to_refuse() {
    // test_the_counter_turns_red_exactly_where_the_server_starts_to_refuse: the counter half. The
    // text has every kind of line break and character, and the field in the body of a browser has
    // exactly `target` bytes, with every break written as CR LF.
    let base = "first line\nsecond line é 中 😀\n\nlast line";
    let on_the_wire = base.replace('\n', "\r\n").len();
    let cases: [(u64, &[&str]); 3] = [
        (LIMIT - 1, &["warn"]),
        (LIMIT, &["warn"]),
        (LIMIT + 1, &["danger"]),
    ];
    for (target, want) in cases {
        let padding = usize::try_from(target).expect("fits") - on_the_wire;
        let text = format!("{base}{}", "x".repeat(padding));
        let view = typed(&text, Some(&limit_attribute()));
        assert_eq!(view.bytes, target, "target {target}");
        assert_eq!(classes(&view), want, "target {target}");
    }
}
