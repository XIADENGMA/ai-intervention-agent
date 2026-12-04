//! What the port helper of the tests promises (`tests/ports/mod.rs`).
//!
//! Three tests start child processes. The first one is the case that failed before the helper: many
//! threads pick a port and start a child on it at the same moment, as the tests that start the Web
//! UI do. With a port from `bind("127.0.0.1:0")` that is dropped, a few children in a thousand find
//! their port still bound, because a child that a thread started in that moment holds a copy of the
//! open listener until its `exec`. The second one shows that a number that this process holds is
//! not given to another test program. The third one puts a listener on a number of the range:
//! while it is open the helper must not hold that number, and after its end it must.

mod ports;

use std::collections::HashSet;
use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// A child process runs one of the three tests below that are not tests of their own. The test name
/// and the variable that tells it what to do. In an ordinary run the variable is not set and the
/// test does nothing.
const CHILD_BIND: &str = "a_child_binds_the_port_that_the_environment_names";
const CHILD_HOLD: &str = "a_child_tries_to_hold_the_number_that_the_environment_names";
const CHILD_LISTENER: &str = "a_child_puts_a_listener_on_a_number_of_the_range";
const BIND_PORT: &str = "AIIA_PORTS_CHECK_CHILD_PORT";
const HOLD_PORT: &str = "AIIA_PORTS_CHECK_CHILD_HOLD";
const LISTENER_RUN: &str = "AIIA_PORTS_CHECK_CHILD_LISTENER";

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

/// Wait until nobody listens on the number, for two seconds at most. A child process that another
/// thread of this program started while a listener was open keeps a copy of the listener until its
/// `exec`. So in this program the end of a listener frees its number a few milliseconds later.
fn nobody_listens_soon(port: u16) -> bool {
    let end = Instant::now() + Duration::from_secs(2);
    while !ports::nobody_listens(port) {
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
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
        nobody_listens_soon(port),
        "{port} counts as in use after the end of the listener"
    );
}

/// [`child_passes`] again and again, for three seconds at most, until it says yes. A child process
/// that another thread of this program started while the number was held keeps a copy of the
/// socket that holds it until its `exec`. So in this program a number that was let go is free for
/// another process a few milliseconds later. A helper that never lets a number go says no every
/// time, and the wait ends.
fn child_passes_soon(test: &str, variable: &str, value: &str) -> bool {
    let end = Instant::now() + Duration::from_secs(3);
    while !child_passes(test, variable, value) {
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

#[test]
fn a_number_of_the_range_with_a_listener_on_it_is_not_taken() {
    // `hold` must see the listener, and nothing else may be the reason why it says no. In this
    // program another test starts children, and a child that starts while the number is held or
    // listened on keeps a copy of the socket until its `exec`, which makes `hold` say no for
    // another reason. So a child process of its own makes the check, with no other thread in it.
    assert!(
        child_passes(CHILD_LISTENER, LISTENER_RUN, "1"),
        "a listener on a number of the range did not stop `hold`, or its end did not free the number"
    );
}

/// Not a test of its own. A child process of the test above runs it: a listener goes on a number
/// of the range, `hold` must say no, and after the end of the listener it must say yes.
///
/// Another program can take the number at two moments: after `release`, so that the listener
/// cannot bind, and after the end of the listener, so that `hold` says no for a good reason. Both
/// are another number and another try, up to 20 in all. A helper that is wrong fails every try.
/// While the listener is open nobody else can make `hold` say yes, so that check has no second
/// try.
#[test]
fn a_child_puts_a_listener_on_a_number_of_the_range() {
    if std::env::var(LISTENER_RUN).is_err() {
        return;
    }
    let mut last = String::from("no try ran");
    for _ in 0..20 {
        let port = ports::free_port();
        ports::release(port);
        let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) else {
            last = format!("{port} could not be bound for the listener");
            continue;
        };
        assert!(
            !ports::hold(port),
            "{port} was taken while a listener was on it"
        );
        drop(listener);
        if ports::hold(port) {
            ports::release(port);
            return;
        }
        last = format!("{port} was not free after the end of the listener");
    }
    panic!("no try of 20 got through: {last}");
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
        child_passes_soon(CHILD_HOLD, HOLD_PORT, &format!("{port}:free")),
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
