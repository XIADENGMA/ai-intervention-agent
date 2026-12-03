//! Replays `contract/vectors/service_gap_lease_numbers.json`: the numbers that the lease tests of
//! Python lean on.
//!
//! Locks `TestTheDefaults` of `tests/test_web_ui_lease_book.py` (the numbers fit together, and a
//! book made without arguments uses them) and the numbers behind the tests of the lease routes and
//! the keeper. The numbers of Python are the recorded ones. The program must hold the same, and
//! the sums that the Python tests make over them must come out the same.

use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::constants::{
    WEB_UI_EXIT_GRACE_SECONDS, WEB_UI_LEASE_RENEW_SECONDS, WEB_UI_LEASE_TTL_SECONDS,
    WEB_UI_STARTUP_GRACE_SECONDS,
};
use ai_intervention_agent::web::lease::{Graces, LeaseBook};
use ai_intervention_agent::web::routes::lease::EXIT_DELAY;
use aiia_contract::vectors;
use serde_json::{Value, json};

fn load() -> Value {
    vectors::load("service_gap_lease_numbers").expect("load the service_gap_lease_numbers vectors")
}

#[test]
fn the_numbers_are_the_ones_of_python() {
    let want = &load()["numbers"];
    let got = json!({
        "renew_seconds": WEB_UI_LEASE_RENEW_SECONDS,
        "ttl_seconds": WEB_UI_LEASE_TTL_SECONDS,
        "exit_grace_seconds": WEB_UI_EXIT_GRACE_SECONDS,
        "startup_grace_seconds": WEB_UI_STARTUP_GRACE_SECONDS,
        "exit_delay_seconds": EXIT_DELAY.as_secs_f64(),
    });
    for (name, value) in got.as_object().expect("an object") {
        assert_eq!(value, &want[name], "{name}");
    }
}

/// `test_the_numbers_fit_together`: the sums come out as Python's do, and each one holds.
#[test]
fn the_numbers_fit_together() {
    let want = &load()["fit"];
    let got = json!({
        "three_renewals_in_one_lease":
            WEB_UI_LEASE_TTL_SECONDS >= 3.0 * WEB_UI_LEASE_RENEW_SECONDS,
        "the_exit_grace_is_positive": WEB_UI_EXIT_GRACE_SECONDS > 0.0,
        "a_new_web_ui_waits_a_lease_time":
            WEB_UI_STARTUP_GRACE_SECONDS >= WEB_UI_LEASE_TTL_SECONDS,
    });
    for (name, value) in got.as_object().expect("an object") {
        assert_eq!(value, &want[name], "{name}");
        assert_eq!(value, &json!(true), "{name} holds");
    }
}

/// `test_a_book_made_without_arguments_uses_them`: the lease time and the graces of a book that
/// is told nothing are the recorded defaults of Python. The lease time shows in how long a lease
/// lives, and the graces are in the value of `Graces::default()`.
#[test]
fn a_book_made_without_arguments_uses_the_defaults_of_python() {
    let want = &load()["book_defaults"];
    let ttl = want["ttl_seconds"].as_f64().expect("a lease time");
    let clock = Arc::new(ManualClock::new(1_000.0));
    let book = LeaseBook::new(clock.clone());

    assert_eq!(book.renew("holder-aaaa"), Ok(1));
    assert!(!book.should_exit(Graces::default()));
    clock.advance(ttl - 0.5);
    assert_eq!(book.live_count(), 1, "just before the end of the lease");
    clock.advance(0.5);
    assert_eq!(book.live_count(), 0, "at the end of the lease");

    let graces = Graces::default();
    assert_eq!(
        graces.exit,
        want["exit_grace_seconds"].as_f64().expect("exit")
    );
    assert_eq!(
        graces.startup,
        want["startup_grace_seconds"].as_f64().expect("startup")
    );
}
