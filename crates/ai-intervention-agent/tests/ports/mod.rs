//! A port number for a child process, found without opening a TCP socket on it.
//!
//! The usual way to get a free port is `TcpListener::bind("127.0.0.1:0")`, read the number, and drop
//! the listener. It has a gap. While the listener is open, any other thread of the same test binary
//! that starts a child process gives the child a copy of every open descriptor, and the child keeps
//! the copy until its `exec`. For those milliseconds the port is still bound, although the test
//! dropped the listener. A child that starts on the number in that time stops with
//! "Address already in use". On a busy machine this failed one run of the `web_process` tests in
//! ten (`docs/rust-rewrite/evidence/test-port-race.txt` has the counts and the way to repeat them).
//!
//! `free_port` here takes a number from a range that no system hands out as an ephemeral port
//! (macOS and Windows start at 49152, Linux at 32768), so no connection of this computer uses one
//! by chance. It opens no TCP socket on the number. It asks the number with a connection, and only
//! a refusal says that nobody listens.
//!
//! Two test programs that run at once pick numbers at random, and could pick the same one in the
//! same few milliseconds. So the process also holds the number as a UDP socket, for as long as it
//! lives. UDP and TCP numbers are separate, so the UDP socket does not stop the child from binding
//! the TCP number, and a copy of it in a child does no harm. A second process, or a second include
//! of this module in the same process, cannot hold the number and takes another one. The system
//! lets the number go when the process ends.
//!
//! What a number does not promise. The probe asks `127.0.0.1` only, so a listener that is bound to
//! another address of this computer is not seen. A socket that is bound and does not listen makes
//! Linux refuse the connection, so it counts as free. The range is free of ephemeral ports where
//! the default ranges apply, and a system that widens them can hand the number to a connection.
//! A program that is not a test of this crate can still take the number between the pick and the
//! start of the child. Each held number keeps one descriptor until `release` or the end of the
//! process, so a loop that takes many numbers should release them.
//!
//! The module is included by `mod ports;` in the root of a test file, or with a `#[path]` from a
//! support module that many files share.

#![allow(dead_code)]

use std::io;
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The first number of the range, and how many numbers it has.
pub const FIRST: u16 = 20_000;
pub const COUNT: u16 = 10_000;

/// How long to wait for the refusal. A refusal on this computer is immediate. A socket that is
/// bound and does not listen makes macOS drop the connection without an answer, and that counts as
/// in use.
const REFUSAL_WITHIN: Duration = Duration::from_millis(250);

/// The numbers that this process holds, each with the UDP socket that holds it.
static HELD: Mutex<Vec<(u16, UdpSocket)>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Does nobody listen on the number? Only a refused connection says yes. A connection that is
/// accepted, that times out, or that fails in another way counts as a number in use.
pub fn nobody_listens(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    match TcpStream::connect_timeout(&address, REFUSAL_WITHIN) {
        Ok(_) => false,
        Err(error) => error.kind() == io::ErrorKind::ConnectionRefused,
    }
}

/// Take the number for this process. It fails when another process or an earlier call holds the
/// number, and when something listens on it. The number stays held until `release` or the end of
/// the process.
pub fn hold(port: u16) -> bool {
    let Ok(socket) = UdpSocket::bind(("127.0.0.1", port)) else {
        return false;
    };
    if !nobody_listens(port) {
        return false;
    }
    lock(&HELD).push((port, socket));
    true
}

/// Give a number back. The tests that start a server do not need this: the end of the process
/// does it. The tests of this module use it to keep few descriptors open.
pub fn release(port: u16) {
    lock(&HELD).retain(|(held, _)| *held != port);
}

/// The next number to try: the finish of SplitMix64 over the clock, the process and a counter.
fn candidate() -> u16 {
    const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_nanos()).unwrap_or(0));
    let mut z = nanos ^ u64::from(process::id()).rotate_left(32) ^ call.wrapping_mul(GOLDEN);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    FIRST + u16::try_from(z % u64::from(COUNT)).expect("below the count")
}

/// A port that nobody listens on and that no other test program holds.
///
/// No TCP socket holds the number. The caller starts a server on it at once.
pub fn free_port() -> u16 {
    for _ in 0..2_000 {
        let port = candidate();
        if hold(port) {
            return port;
        }
    }
    panic!(
        "no free port between {FIRST} and {}",
        u32::from(FIRST) + u32::from(COUNT)
    );
}
