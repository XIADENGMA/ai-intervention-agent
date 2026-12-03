//! Replays `contract/vectors/gap_system_age.json`: the stamps of r208, with the clock held still.
//!
//! - `test_empty_string_returns_none`, `test_random_gibberish`, `test_partial_iso`,
//!   `test_alphabetic_in_timestamp`: the stamps that do not parse.
//! - `test_utc_z_suffix_30_seconds_ago`, `test_explicit_offset_plus_0000`, `test_45_days_ago`,
//!   `test_just_now_returns_small_int`, `test_returns_int_type_not_float`,
//!   `test_fractional_seconds_in_timestamp_still_returns_int`: the stamps in the past. Python
//!   accepts a range because its clock moves. Here the age is one number, and Rust must give it.
//! - `test_one_second_in_future_returns_none`, `test_one_day_in_future_returns_none`.
//!
//! The recorder adds a few stamps that the tests leave out: no offset, a date alone, a lower case
//! `z`, other offsets, and a stamp less than a second ahead.

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::web::system_common::compute_age_seconds_from_iso;
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn every_stamp_of_the_tests_gives_the_age_python_gave() {
    let data = vectors::load("gap_system_age").expect("load vectors");
    let clock = ManualClock::new(data["now"].as_f64().expect("the time of the clock"));
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let stamp = case["in"].as_str().expect("text");
        let got = json!(compute_age_seconds_from_iso(stamp, &clock));
        replay.check("age", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_system_age");
}
