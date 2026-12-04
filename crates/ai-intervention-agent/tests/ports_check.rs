//! What the port helper of the tests promises (`tests/ports/mod.rs`).
//!
//! Two tests start child processes. The first one is the case that failed before the helper: many
//! threads pick a port and start a child on it at the same moment, as the tests that start the Web
//! UI do. With a port from `bind("127.0.0.1:0")` that is dropped, a few children in a thousand find
//! their port still bound, because a child that a thread started in that moment holds a copy of the
//! open listener until its `exec`. The second one shows that a number that this process holds is
//! not given to another test program.

mod ports;

use std::collections::HashSet;
use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

/// A child process runs one of the two tests below that are not tests of their own. The test name
/// and the variable that tells it what to do. In an ordinary run the variable is not set and the
/// test does nothing.
const CHILD_BIND: &str = "a_child_binds_the_port_that_the_environment_names";
const CHILD_HOLD: &str = "a_child_tries_to_hold_the_number_that_the_environment_names";
const BIND_PORT: &str = "AIIA_PORTS_CHECK_CHILD_PORT";
const HOLD_PORT: &str = "AIIA_PORTS_CHECK_CHILD_HOLD";

/// Run one test of this program in a child process, with one variable. True when the test ran and
/// passed. A name that no test has makes the harness run nothing and end with success, which is why
/// the report must say that one test passed.
fn child_passes(test: &str, variable: &str, value: &str) -> bool {
    let executable = std::env::current_exe().expect("this test program");
    let output = Command::new(executable)
        .args(["--exact", test, "--test-threads=1", "--quiet"])
        .env(variable, value)
        .output()
        .expect("the child starts");
    output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed")
}

#[test]
fn a_number_is_in_the_range_and_nothing_holds_it() {
    for _ in 0..200 {
        let port = ports::free_port();
        assert!(
            (ports::FIRST..ports::FIRST + ports::COUNT).contains(&port),
            "{port} is outside the range"
        );
        // A TCP socket that was bound on the number would make this fail.
        TcpListener::bind(("127.0.0.1", port)).expect("the number can be bound at once");
        ports::release(port);
    }
}

#[test]
fn threads_that_ask_at_once_get_numbers_that_differ() {
    const THREADS: usize = 8;
    const EACH: usize = 16;
    let all: Vec<u16> = thread::scope(|scope| {
        let handles: Vec<_> = (0..THREADS)
            .map(|_| scope.spawn(|| (0..EACH).map(|_| ports::free_port()).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("a thread ends"))
            .collect()
    });
    let different: HashSet<u16> = all.iter().copied().collect();
    assert_eq!(
        different.len(),
        THREADS * EACH,
        "a number was given out twice"
    );
    for port in all {
        ports::release(port);
    }
}

#[test]
fn a_listener_makes_a_number_one_that_is_in_use_and_its_end_frees_it() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a listener");
    let port = listener.local_addr().expect("an address").port();
    assert!(
        !ports::nobody_listens(port),
        "a listener on {port} was not seen"
    );
    drop(listener);
    assert!(
        ports::nobody_listens(port),
        "{port} counts as in use after the end of the listener"
    );
}

#[test]
fn a_number_that_this_process_holds_is_not_free_for_another_process() {
    let port = ports::free_port();
    // The same process cannot hold it twice either: this is what keeps the numbers apart when two
    // includes of the helper live in one program.
    assert!(!ports::hold(port), "{port} was held a second time");
    assert!(
        child_passes(CHILD_HOLD, HOLD_PORT, &format!("{port}:held")),
        "another process could hold {port} while this one held it"
    );
    ports::release(port);
    assert!(
        child_passes(CHILD_HOLD, HOLD_PORT, &format!("{port}:free")),
        "another process could not hold {port} after this one let it go"
    );
}

/// Not a test of its own. A child process of the test above runs it: it tries to hold the number
/// from the environment, and says what it expects: `held` when another process holds the number,
/// `free` when nobody does.
#[test]
fn a_child_tries_to_hold_the_number_that_the_environment_names() {
    let Ok(text) = std::env::var(HOLD_PORT) else {
        return;
    };
    let (number, expected) = text.split_once(':').expect("a number and what to expect");
    let port: u16 = number.parse().expect("a port number");
    let held = ports::hold(port);
    match expected {
        "held" => assert!(!held, "the number {port} could be held by a second process"),
        "free" => assert!(held, "the free number {port} could not be held"),
        other => panic!("what to expect is held or free, not {other}"),
    }
}

/// Not a test of its own. A child process of the test below runs it with the port in the
/// environment: it binds the port the way the Web UI does and holds it for a moment.
#[test]
fn a_child_binds_the_port_that_the_environment_names() {
    let Ok(text) = std::env::var(BIND_PORT) else {
        return;
    };
    let port: u16 = text.parse().expect("a port number");
    let listener = TcpListener::bind(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("the port {port} could not be bound: {error}"));
    thread::sleep(Duration::from_millis(5));
    drop(listener);
}

#[test]
fn children_that_start_at_once_on_the_numbers_find_them_free() {
    const THREADS: usize = 8;
    const EACH: usize = 40;
    let failed = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                for _ in 0..EACH {
                    let port = ports::free_port();
                    if !child_passes(CHILD_BIND, BIND_PORT, &port.to_string()) {
                        failed.fetch_add(1, Ordering::SeqCst);
                    }
                    ports::release(port);
                }
            });
        }
    });
    assert_eq!(
        failed.load(Ordering::SeqCst),
        0,
        "children could not bind the number that they were given"
    );
}
