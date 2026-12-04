//! Two TOML values that Python and Rust read differently (review round 3, findings B2 and B4).
//!
//! Python reads the file with `tomllib`, which keeps an integer of any size. The TOML
//! specification says an integer is 64 bits wide and that a reader must refuse one that does not
//! fit. `toml_edit` follows the specification, so a file with such a number anywhere, even under
//! a key that no part of the program reads, counts as unreadable: the log says what is wrong and
//! where, and the program runs on its defaults. Python keeps every other setting and holds the
//! number to the range of its key (a port of 99999999999999999999999999 becomes 65535).
//!
//! A TOML date or time becomes its text in Rust. In Python `--print-config` stops with a
//! `TypeError`, because `json.dumps` cannot write a `datetime`.
//!
//! No client of the program writes either value. The two differences are recorded as decided
//! (`decisions.tsv`, phase `review`, and the list in `audit.md`). These tests pin the Rust side,
//! so that a change of either behavior is a decision and not an accident.

use ai_intervention_agent::config::toml_engine::parse_toml;
use serde_json::json;

#[test]
fn an_integer_beyond_64_bits_makes_the_whole_text_unreadable() {
    for text in [
        "[web_ui]\nport = 9223372036854775808\n",
        "[web_ui]\nport = 5001\nunknown = 99999999999999999999999999\n",
        "[unknown_section]\nx = -9223372036854775809\n",
        "x = 1\ny = [1, 2, 340282366920938463463374607431768211456]\n",
    ] {
        let error = parse_toml(text).expect_err(text);
        let message = error.to_string();
        assert!(
            message.contains("overflow") && message.contains("line "),
            "{text:?} gave {message:?}"
        );
    }
}

#[test]
fn the_limits_of_64_bits_themselves_are_read() {
    let map = parse_toml("high = 9223372036854775807\nlow = -9223372036854775808\n")
        .expect("the limits are integers");
    assert_eq!(map["high"], json!(i64::MAX));
    assert_eq!(map["low"], json!(i64::MIN));
}

#[test]
fn a_date_or_time_becomes_its_text() {
    let map = parse_toml(
        "[web_ui]\nport = 5001\nx = 2026-01-01T00:00:00Z\nd = 2026-01-01\nt = 07:32:00\n",
    )
    .expect("dates and times are values");
    assert_eq!(map["web_ui"]["x"], json!("2026-01-01T00:00:00Z"));
    assert_eq!(map["web_ui"]["d"], json!("2026-01-01"));
    assert_eq!(map["web_ui"]["t"], json!("07:32:00"));
}
