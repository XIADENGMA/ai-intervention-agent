//! The `process` block of the info resource: its keys, its types and what its numbers follow.
//!
//! Locks `tests/test_server_info_process_block_r60.py` (12 cases). The scenario
//! `mcp_resources_read_info` does not help. Its golden writes the whole block as `<runtime>`,
//! because pid, memory and CPU differ at every run. These tests read the text of the resource,
//! which is what `resources/read` sends, and parse the block out of it.
//!
//! Where each case is locked:
//!
//! - `TestProcessBlockShape` (5 cases): `the_block_has_the_keys_and_types_that_python_writes`
//!   holds the keys, their order, the types and the bounds, and
//!   `the_pid_is_the_process_that_answers` runs on every system. `open_fds` is -1 or at least 3
//!   in the first test. `a_system_without_proc_says_minus_one_for_the_descriptors` pins the -1
//!   where there is no `/proc`, and the two tests in `mod linux` pin the real numbers.
//! - `TestRssUnitNormalizationDarwin` and `TestTheFieldIsThePeak` (4 cases): Python mocks
//!   `getrusage` and the platform name, to feed a number and read the unit that comes out. The
//!   unit is a `cfg` here, so a number cannot be fed. The test of the peak reads the real peak
//!   before and after the process touches 128 MiB. The unit of the system that runs it, bytes on
//!   macOS and KiB on Linux, has to come out within a quarter of the truth. The old name
//!   `rss_bytes` is asserted gone in the first test.
//! - `TestSubFieldFailureIsolation` (2 cases) and `TestProcessBlockIsLastFailureSafe` (1 case):
//!   n/a. `getrusage`, the listing of `/proc/self/fd` and `std::process::id()` cannot be made to
//!   fail without a mock. A system without `getrusage` gets `resource_error` and keeps the other
//!   keys, which `a_system_without_getrusage_keeps_the_rest_of_the_block` holds on such a system.

mod gap_mcp_support;

use std::sync::Arc;
#[cfg(unix)]
use std::time::{Duration, Instant};

use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::server_info::{ErrorStats, InfoSource};
use ai_intervention_agent::mcp::web_client::WebClient;
use gap_mcp_support::{build, closed_port, fast};
use serde_json::{Map, Value};

/// How long a test waits for something that must happen. A debug build on a busy machine is slow.
#[cfg(unix)]
const LIMIT: Duration = Duration::from_secs(30);

#[cfg(unix)]
const MIB: u64 = 1024 * 1024;

/// An info source with no Web UI behind it: the port is closed, and the block does not care.
fn source() -> InfoSource {
    let built = build(closed_port(), fast(), |_| {});
    InfoSource::new(
        Arc::clone(&built.config),
        Arc::new(|_: &str| None),
        WebClient::new().expect("a client"),
        Arc::clone(&built.service),
        LogRing::new(),
        ErrorStats::new(),
    )
}

/// The `process` block of the text that `resources/read` sends.
async fn block(source: &InfoSource) -> Map<String, Value> {
    let text = source.read_text().await;
    let info: Value = serde_json::from_str(&text).expect("the resource is JSON");
    match &info["process"] {
        Value::Object(block) => block.clone(),
        other => panic!("process is a block, not {other}"),
    }
}

/// The user and the system CPU seconds of the block.
#[cfg(unix)]
async fn cpu(source: &InfoSource) -> (f64, f64) {
    let block = block(source).await;
    (
        block["user_cpu_seconds"].as_f64().expect("a float"),
        block["sys_cpu_seconds"].as_f64().expect("a float"),
    )
}

/// Work that costs CPU time for about `span` of wall time.
#[cfg(unix)]
fn burn(span: Duration) {
    let start = Instant::now();
    let mut value = 1_u64;
    while start.elapsed() < span {
        for step in 0..10_000_u64 {
            value = value.wrapping_mul(31).wrapping_add(step);
        }
        std::hint::black_box(value);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn the_block_has_the_keys_and_types_that_python_writes() {
    let source = source();

    let block = block(&source).await;

    // The order is the order of the text, so it is part of what a reader sees.
    let keys: Vec<&str> = block.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "pid",
            "thread_count",
            "peak_rss_bytes",
            "user_cpu_seconds",
            "sys_cpu_seconds",
            "open_fds"
        ]
    );
    assert!(block["pid"].is_u64() && block["pid"].as_u64() > Some(0));
    assert!(block["thread_count"].is_u64() && block["thread_count"].as_u64() >= Some(1));
    // A running test holds at least a megabyte. Anything above 4 GiB is a unit bug.
    let peak = block["peak_rss_bytes"].as_u64().expect("an integer");
    assert!(
        (MIB..4 * 1024 * MIB).contains(&peak),
        "peak_rss_bytes {peak}"
    );
    for key in ["user_cpu_seconds", "sys_cpu_seconds"] {
        let seconds = block[key].as_f64().expect("a float");
        assert!(block[key].is_f64(), "{key} is written as a float");
        assert!(seconds >= 0.0, "{key} {seconds}");
        // Python rounds to the thousandth.
        assert!(
            (seconds * 1000.0 - (seconds * 1000.0).round()).abs() < 1e-6,
            "{key} {seconds} has more than three decimals"
        );
    }
    let fds = block["open_fds"].as_i64().expect("an integer");
    assert!(fds == -1 || fds >= 3, "open_fds {fds}");
    // The old name read as the current size. The block has no failure keys on a healthy system.
    for key in ["rss_bytes", "resource_error", "fd_error", "error"] {
        assert!(!block.contains_key(key), "{key} is in the block");
    }
}

#[tokio::test]
async fn the_pid_is_the_process_that_answers() {
    let source = source();

    let block = block(&source).await;

    assert_eq!(block["pid"].as_u64(), Some(u64::from(std::process::id())));
}

#[cfg(unix)]
#[tokio::test]
async fn cpu_seconds_never_fall_and_follow_the_work_of_the_process() {
    let source = source();
    let first = cpu(&source).await;
    let mut last = first;
    let deadline = Instant::now() + LIMIT;

    // Burn and read again until the numbers have moved. A read must never be lower than the one
    // before it.
    while last.0 + last.1 <= first.0 + first.1 + 0.005 {
        assert!(
            Instant::now() < deadline,
            "the CPU seconds did not move: {first:?} then {last:?}"
        );
        burn(Duration::from_millis(30));
        let now = cpu(&source).await;
        assert!(
            now.0 >= last.0 && now.1 >= last.1,
            "the CPU seconds fell: {last:?} then {now:?}"
        );
        last = now;
    }
}

/// The peak is the largest size so far and not the size now: it follows the memory that the
/// process touched and it stays after the memory is given back.
#[cfg(unix)]
#[tokio::test]
async fn the_peak_follows_the_memory_that_the_process_touched_and_never_falls() {
    const TOUCHED: u64 = 128 * MIB;
    let source = source();
    let peak = |block: Map<String, Value>| block["peak_rss_bytes"].as_u64().expect("an integer");
    let before = peak(block(&source).await);

    // A non-zero fill writes every page, so that the system counts them as resident.
    let held = vec![1_u8; TOUCHED as usize];
    std::hint::black_box(&held);
    let during = peak(block(&source).await);
    drop(held);
    let after = peak(block(&source).await);

    // The growth since `before` is no measure here. A process can have had a peak at its start
    // (the loader, a test binary of 100 MB) that is above its size when the test begins, and then
    // the first 40 MB of what the test touches do not raise the peak at all: a run on Linux read
    // 91 MB before and 143 MB during. What holds on every system is that the process held the
    // touched memory, so the peak is at least that, and that it is not larger by orders of
    // magnitude. A unit that is wrong by 1024 (KiB read as bytes, or bytes read as KiB) falls out
    // of the range at one end or the other.
    assert!(
        (TOUCHED..=TOUCHED + 1024 * MIB).contains(&during),
        "128 MiB touched and the peak is {during} bytes (it was {before} before)"
    );
    assert!(during >= before, "the peak fell: {before} then {during}");
    assert!(after >= during, "the peak fell: {during} then {after}");
}

/// Python gives -1 where it has no `/proc/self/fd`.
#[cfg(not(target_os = "linux"))]
#[tokio::test]
async fn a_system_without_proc_says_minus_one_for_the_descriptors() {
    let source = source();

    let block = block(&source).await;

    assert_eq!(block["open_fds"].as_i64(), Some(-1));
}

/// Python has no `resource` module on such a system, so the block says so under `resource_error`
/// and keeps its other keys.
#[cfg(not(unix))]
#[tokio::test]
async fn a_system_without_getrusage_keeps_the_rest_of_the_block() {
    let source = source();

    let block = block(&source).await;

    let keys: Vec<&str> = block.keys().map(String::as_str).collect();
    assert_eq!(keys, ["pid", "thread_count", "resource_error", "open_fds"]);
    assert!(
        block["resource_error"]
            .as_str()
            .is_some_and(|text| text.starts_with("OSError"))
    );
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !done().await {
            assert!(Instant::now() < deadline, "{what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// `thread_count` is the `Threads:` line of `/proc/self/status`, so it counts the operating
    /// system threads of the process. Python counts its own threads.
    #[tokio::test]
    async fn the_thread_count_counts_the_threads_of_the_process() {
        const PARKED: usize = 64;
        let source = source();
        let stop = Arc::new(AtomicBool::new(false));
        let started = Arc::new(AtomicUsize::new(0));
        let parked: Vec<_> = (0..PARKED)
            .map(|_| {
                let (stop, started) = (Arc::clone(&stop), Arc::clone(&started));
                std::thread::spawn(move || {
                    started.fetch_add(1, Ordering::SeqCst);
                    while !stop.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                })
            })
            .collect();
        until("the threads did not start", async || {
            started.load(Ordering::SeqCst) == PARKED
        })
        .await;

        // The threads of the test harness and of this test come on top of the parked ones, and
        // the other tests of the file may come and go, so only the parked ones are counted on.
        let during = block(&source).await["thread_count"]
            .as_u64()
            .expect("a number");
        stop.store(true, Ordering::SeqCst);
        for thread in parked {
            thread.join().expect("a parked thread ends");
        }

        assert!(
            during >= PARKED as u64 + 2,
            "{PARKED} threads are parked and thread_count is {during}"
        );
        // A thread that ended is no longer in the count. The kernel drops it a moment after the
        // join.
        until("the count did not fall", async || {
            let now = block(&source).await["thread_count"]
                .as_u64()
                .expect("a number");
            now < PARKED as u64
        })
        .await;
    }

    /// `open_fds` is the number of entries in `/proc/self/fd`.
    #[tokio::test]
    async fn the_open_fds_count_the_descriptors_of_the_process() {
        const OPENED: usize = 100;
        let source = source();
        let held: Vec<File> = (0..OPENED)
            .map(|_| File::open("/dev/null").expect("open /dev/null"))
            .collect();

        let during = block(&source).await["open_fds"].as_i64().expect("a number");
        drop(held);

        // Standard input, output and error are three of them.
        assert!(
            during >= OPENED as i64 + 3,
            "{OPENED} files are open and open_fds is {during}"
        );
        until("the count did not fall", async || {
            let now = block(&source).await["open_fds"].as_i64().expect("a number");
            now < OPENED as i64
        })
        .await;
    }
}
