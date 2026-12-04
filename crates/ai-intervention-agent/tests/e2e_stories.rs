//! The stories of criterion 8 with the real binary, as MCP process and as Web UI.
//!
//! Each story starts the processes that it needs, does what a user or a crash does to them, and
//! waits for what the product does about it. Every process runs inside the rig of `e2e_support`.
//!
//! * 8a: two MCP processes start at once and one Web UI starts.
//! * 8b: the process that holds the start lock dies with SIGKILL and the next one goes on.
//! * 8c: two leases; the first process ends and the Web UI stays; the second ends and it follows.
//! * 8d: an older Web UI without a task is replaced; one with a task is kept and used.
//! * 8e: an MCP process dies with SIGKILL, its lease runs out, and the Web UI ends by itself.
//! * 8f: the Web UI dies while a call waits, and the manager starts it again.

#![cfg(unix)]

mod e2e_support;

use std::fs::{self, OpenOptions, TryLockError};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use ai_intervention_agent::service::version::{REPLACE_BUSY, own_version};
use e2e_support::older::OlderFace;
use e2e_support::{
    ANSWER, Answer, Answerer, GENTLE_POLL, INFO, LONG, MANAGER_DEBUG, Mcp, Room, START_LINE,
    STOP_LIMIT, WebProc, free_port, is_alive, port_open, seconds_since, send_signal,
    stays_true_for, until, until_every,
};
use rustix::process::Signal;

/// A holder name that no MCP process makes up. It takes a lease and gives it back to count the
/// others.
const PROBE: &str = "probe-holder-0001";

/// What the Web UI writes when no lease is alive any more.
const NO_LEASE_LEFT: &str = "没有 MCP 进程在用 Web UI，正在退出";

/// The most that a Web UI needs after the last renewal of a lease: 30 s of lease, 10 s of grace
/// and a check every 2 s, with room for a slow computer.
const LEASE_EXPIRY_LIMIT: Duration = Duration::from_secs(60);

fn answer_prompts(room: &Room, prompts: &[&str]) -> Answerer {
    room.answer_in_background(
        prompts
            .iter()
            .map(|prompt| ((*prompt).to_owned(), Answer::text(ANSWER)))
            .collect(),
    )
}

fn assert_answered(text: &str, room: &Room) {
    assert!(text.contains(ANSWER), "{text}\n{}", room.logs());
}

/// The log of the Web UI that an MCP process started.
fn web_ui_log(room: &Room) -> String {
    fs::read_to_string(room.path().join("logs").join("web_ui.log")).unwrap_or_default()
}

/// How many leases the Web UI holds besides the probe. The probe takes one and gives it back.
/// With no other lease the Web UI would end, so a count of zero fails the story.
fn leases_alive(room: &Room) -> u64 {
    let taken = room.lease_call("lease", PROBE);
    let given = room.lease_call("lease/release", PROBE);
    assert_eq!(
        given["exiting"], false,
        "the probe was the last lease: {given}"
    );
    let left = given["leases"].as_u64().expect("a count of leases");
    assert_eq!(taken["leases"], left + 1, "{taken} then {given}");
    left
}

/// Wait until a lease besides the probe is alive, and give the probe back. The probe holds a lease
/// of its own while the wait goes on, so the Web UI cannot end because of the wait.
fn wait_for_another_lease(room: &Room) {
    until_every(
        GENTLE_POLL,
        LONG,
        || format!("no process renewed its lease\n{}", room.logs()),
        || (room.lease_call("lease", PROBE)["leases"].as_u64()? >= 2).then_some(()),
    );
    let given = room.lease_call("lease/release", PROBE);
    assert_eq!(given["exiting"], false, "{given}");
}

fn assert_ended_cleanly(mcp: &mut Mcp, room: &Room) {
    let status = mcp.wait(LONG);
    assert_eq!(status.code(), Some(0), "{status}\n{}", room.logs());
}

#[test]
fn two_mcp_processes_that_start_at_once_start_one_web_ui() {
    let room = Room::new(
        "8a",
        "two MCP processes start at once: the start lock lets one Web UI start",
    );
    let mut one = Mcp::start(&room, "one", MANAGER_DEBUG);
    let mut two = Mcp::start(&room, "two", MANAGER_DEBUG);
    one.handshake();
    two.handshake();
    let answers = answer_prompts(&room, &["Window one", "Window two"]);

    // Both calls go out in the same moment, and no Web UI runs yet.
    one.ask("Window one");
    two.ask("Window two");
    assert_answered(&one.answer_text(LONG), &room);
    assert_answered(&two.answer_text(LONG), &room);
    assert_eq!(answers.finish().len(), 2, "one task for each window");

    let starts = one.count(START_LINE) + two.count(START_LINE);
    assert_eq!(starts, 1, "one process starts the Web UI\n{}", room.logs());
    let started = one.started_web_ui_pids().len() + two.started_web_ui_pids().len();
    assert_eq!(started, 1, "one Web UI process\n{}", room.logs());
    let other = if one.count(START_LINE) == 0 {
        &one
    } else {
        &two
    };
    let log = other.log_text();
    assert!(
        log.contains("Web 服务已在运行") || log.contains("Web UI 已经在运行"),
        "the other process uses the Web UI of the first:\n{log}"
    );

    one.end_input();
    two.end_input();
    assert_ended_cleanly(&mut one, &room);
    assert_ended_cleanly(&mut two, &room);
    room.wait_for_silence(STOP_LIMIT);
}

/// Is some process holding the lock file? A shared lock that is taken is let go at once.
fn lock_is_held(path: &Path) -> bool {
    let Ok(file) = OpenOptions::new().read(true).open(path) else {
        return false;
    };
    match file.try_lock_shared() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    }
}

#[test]
fn a_start_lock_holder_that_dies_does_not_make_the_next_process_wait_the_whole_timeout() {
    let room = Room::new(
        "8b",
        "the start lock holder dies with SIGKILL: the next process goes on, not after 20 s",
    );
    // A start that hangs while it holds the lock: the log file of the Web UI is a pipe that
    // nobody reads, and opening it for writing blocks.
    let logs = room.path().join("logs");
    fs::create_dir(&logs).expect("the log directory");
    let web_log = logs.join("web_ui.log");
    let made = Command::new("/usr/bin/mkfifo")
        .arg(&web_log)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");

    let mut holder = Mcp::start(&room, "holder", INFO);
    holder.open_and_ask("Hold the lock");
    let lock = room.start_lock_path();
    until(
        LONG,
        || format!("the holder never took the start lock\n{}", room.logs()),
        || lock_is_held(&lock).then_some(()),
    );
    assert_eq!(
        holder.count(START_LINE),
        0,
        "the holder hangs before the start"
    );

    let mut waiter = Mcp::start(&room, "waiter", INFO);
    waiter.open_and_ask("Wait for the lock");
    until(
        LONG,
        || format!("the waiter did not try to start\n{}", room.logs()),
        || (waiter.count("Web UI 未运行，正在启动") == 1).then_some(()),
    );
    let waiting_since = Instant::now();
    stays_true_for(
        Duration::from_secs(2),
        || format!("the waiter did not wait for the lock\n{}", room.logs()),
        || waiter.count(START_LINE) == 0 && lock_is_held(&lock) && !port_open(room.port),
    );

    // The holder goes. The pipe is replaced first, or the waiter would hang on it as well.
    fs::remove_file(&web_log).expect("remove the pipe");
    fs::write(&web_log, "").expect("a plain log file");
    holder.kill_hard();
    until(
        LONG,
        || format!("the waiter did not go on\n{}", room.logs()),
        || (waiter.count(START_LINE) == 1).then_some(()),
    );
    let waited = waiting_since.elapsed();
    assert!(
        waited < Duration::from_secs(19),
        "the waiter went on after {waited:?}, as if it had waited for the timeout\n{}",
        room.logs()
    );
    assert_eq!(
        waiter.count("另一个 MCP 进程启动 Web UI 超过"),
        0,
        "{}",
        room.logs()
    );

    let answers = answer_prompts(&room, &["Wait for the lock"]);
    assert_answered(&waiter.answer_text(LONG), &room);
    answers.finish();
    let started = holder.started_web_ui_pids().len() + waiter.started_web_ui_pids().len();
    assert_eq!(
        started,
        1,
        "one Web UI, started by the waiter\n{}",
        room.logs()
    );

    waiter.end_input();
    assert_ended_cleanly(&mut waiter, &room);
    room.wait_for_silence(STOP_LIMIT);
}

#[test]
fn the_web_ui_stays_for_the_last_lease_and_ends_after_it() {
    let room = Room::new(
        "8c",
        "two leases: the first process ends and the Web UI stays, the second ends and it follows",
    );
    let mut one = Mcp::start(&room, "one", MANAGER_DEBUG);
    one.open_and_ask("Starter");
    let answers = answer_prompts(&room, &["Starter"]);
    assert_answered(&one.answer_text(LONG), &room);
    answers.finish();

    let mut two = Mcp::start(&room, "two", MANAGER_DEBUG);
    two.open_and_ask("Guest");
    let answers = answer_prompts(&room, &["Guest"]);
    assert_answered(&two.answer_text(LONG), &room);
    answers.finish();
    assert_eq!(
        two.count(START_LINE),
        0,
        "the guest uses the Web UI of the starter"
    );
    assert_eq!(leases_alive(&room), 2, "{}", room.logs());

    // The starter ends. The Web UI is its child, but another process uses it.
    one.end_input();
    assert_ended_cleanly(&mut one, &room);
    assert!(
        one.log_text().contains("个 MCP 进程在用 Web UI，保留它"),
        "the starter says that it leaves the Web UI to the other process\n{}",
        room.logs()
    );
    stays_true_for(
        Duration::from_secs(3),
        || format!("the Web UI ended while a lease was alive\n{}", room.logs()),
        || port_open(room.port),
    );
    assert_eq!(leases_alive(&room), 1, "{}", room.logs());

    // The guest ends last. Its release makes the Web UI leave.
    two.end_input();
    assert_ended_cleanly(&mut two, &room);
    let released = Instant::now();
    room.wait_for_silence(STOP_LIMIT);
    let delay = released.elapsed();
    assert!(
        delay < Duration::from_secs(10),
        "the Web UI took {delay:?} to follow the last lease\n{}",
        room.logs()
    );
    let log = web_ui_log(&room);
    assert_eq!(log.matches(NO_LEASE_LEFT).count(), 1, "{log}");
}

/// A real Web UI process with an older face: the port of the room answers as version 0.0.1.
struct OlderWebUi {
    real: WebProc,
    face: OlderFace,
}

impl OlderWebUi {
    fn start(room: &Room) -> Self {
        let behind = free_port();
        let mut real = WebProc::start(room, "older-web-ui", behind, &[]);
        real.wait_serving(room, LONG);
        let face = OlderFace::start(room.port, behind, "0.0.1");
        let health = room.wait_for_web_ui(LONG);
        assert_eq!(health["version"], "0.0.1", "{health}");
        Self { real, face }
    }
}

#[test]
fn an_older_web_ui_without_a_task_is_replaced() {
    let room = Room::new(
        "8d-replace",
        "an older Web UI that no task uses is replaced",
    );
    let mut older = OlderWebUi::start(&room);

    let mut mcp = Mcp::start(&room, "newer", MANAGER_DEBUG);
    mcp.open_and_ask("Replace the old one");
    let answers = answer_prompts(&room, &["Replace the old one"]);
    assert_answered(&mcp.answer_text(LONG), &room);
    answers.finish();

    assert_eq!(
        older.face.count("POST /api/close"),
        1,
        "{:?}",
        older.face.requests()
    );
    let status = older.real.wait(STOP_LIMIT);
    assert!(status.success(), "the old Web UI ended badly: {status}");
    let health = room.wait_for_web_ui(LONG);
    assert_eq!(health["version"], own_version(), "{health}");
    assert_eq!(mcp.count(START_LINE), 1, "{}", room.logs());
    assert_eq!(mcp.count("停掉它，换成当前版本"), 1, "{}", room.logs());

    mcp.end_input();
    assert_ended_cleanly(&mut mcp, &room);
    room.wait_for_silence(STOP_LIMIT);
}

#[test]
fn an_older_web_ui_with_an_open_task_is_kept_and_used() {
    let room = Room::new(
        "8d-keep",
        "an older Web UI with an open task is kept and the new process attaches to it",
    );
    let older = OlderWebUi::start(&room);
    let (status, body) = room.create_task("keep-me-1", "A task of the older window");
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["success"], true, "{body}");

    let mut mcp = Mcp::start(&room, "newer", MANAGER_DEBUG);
    mcp.open_and_ask("Join the old one");
    let answers = answer_prompts(&room, &["Join the old one"]);
    assert_answered(&mcp.answer_text(LONG), &room);
    answers.finish();

    assert_eq!(
        older.face.count("POST /api/close"),
        0,
        "{:?}",
        older.face.requests()
    );
    assert_eq!(mcp.count(START_LINE), 0, "{}", room.logs());
    assert!(
        mcp.log_text().contains(REPLACE_BUSY),
        "the process says why it keeps the old one\n{}",
        room.logs()
    );
    assert!(
        older.face.count("POST /api/lease") >= 1,
        "{:?}",
        older.face.requests()
    );
    let kept = room.open_task("A task of the older window");
    assert!(
        kept.is_some(),
        "the task of the old window is still open\n{}",
        room.logs()
    );

    mcp.end_input();
    assert_ended_cleanly(&mut mcp, &room);
    assert_eq!(
        older.face.count("POST /api/lease/release"),
        1,
        "{:?}",
        older.face.requests()
    );
    // It was started by hand, so no lease ends it.
    assert!(
        port_open(room.port),
        "the old Web UI must outlive the process"
    );
    assert!(is_alive(older.real.pid()));
}

#[test]
fn a_killed_mcp_process_loses_its_lease_and_the_web_ui_ends_by_itself() {
    let room = Room::new(
        "8e",
        "an MCP process dies with SIGKILL: its lease runs out and the Web UI ends by itself",
    );
    let mut doomed = Mcp::start(&room, "doomed", INFO);
    doomed.open_and_ask("Be killed");
    let answers = answer_prompts(&room, &["Be killed"]);
    assert_answered(&doomed.answer_text(LONG), &room);
    answers.finish();
    let pids = doomed.started_web_ui_pids();
    assert_eq!(pids.len(), 1, "{}", room.logs());
    let web_ui = pids[0];
    assert_eq!(leases_alive(&room), 1, "{}", room.logs());

    doomed.kill_hard();
    let killed = Instant::now();
    // The lease runs 30 seconds after its last renewal, and the Web UI waits 10 more. It does not
    // end when the process does.
    stays_true_for(
        Duration::from_secs(5),
        || format!("the Web UI ended at once\n{}", room.logs()),
        || is_alive(web_ui) && port_open(room.port),
    );
    until(
        LEASE_EXPIRY_LIMIT,
        || format!("the Web UI never ended by itself\n{}", room.logs()),
        || (!is_alive(web_ui)).then_some(()),
    );
    let lived = killed.elapsed();
    assert!(
        lived >= Duration::from_secs(25),
        "the Web UI ended after {lived:?}, before the lease could run out\n{}",
        room.logs()
    );
    assert!(!port_open(room.port), "the port is free again");
    let log = web_ui_log(&room);
    assert!(log.contains(NO_LEASE_LEFT), "it says why it ends:\n{log}");
    eprintln!(
        "8e: the Web UI ended {:.1} s after the kill",
        seconds_since(killed)
    );
}

#[test]
fn a_web_ui_that_dies_while_a_call_waits_is_started_again_with_the_task() {
    let room = Room::new(
        "8f",
        "the Web UI dies while a call waits: the manager starts it again and the task is back",
    );
    let mut mcp = Mcp::start(&room, "waiting", INFO);
    mcp.open_and_ask("Survive a crash");
    let task = room.wait_for_task("Survive a crash", LONG);
    let task_id = task["task_id"].as_str().expect("an id").to_owned();
    let first = mcp.started_web_ui_pids();
    assert_eq!(first.len(), 1, "{}", room.logs());
    // The queue lists a task a moment before it writes the snapshot, in the Python queue as well.
    // The kill must come after the file, so the story waits for it.
    until(
        LONG,
        || {
            format!(
                "the Web UI never kept the task in its snapshot\n{}",
                room.logs()
            )
        },
        || {
            room.snapshot(room.port)
                .is_some_and(|saved| saved["tasks"].to_string().contains(&task_id))
                .then_some(())
        },
    );
    // The queue also lists the task a moment before the reply to its POST reaches the caller. A
    // kill in that moment cuts the reply. The call then fails at once and nothing waits any more,
    // so the process has no reason to start a Web UI again. The story wants a call that waits,
    // so it waits until the call says that the Web UI has the task.
    let notified = format!("event=task.notified task_id={task_id}");
    until(
        LONG,
        || {
            format!(
                "the call never said that the Web UI has its task\n{}",
                room.logs()
            )
        },
        || mcp.log_text().contains(&notified).then_some(()),
    );

    send_signal(first[0], Signal::KILL);
    // After three refused connections in a row the process starts a Web UI again.
    until(
        LONG,
        || {
            format!(
                "the manager did not start the Web UI again\n{}",
                room.logs()
            )
        },
        || (mcp.started_web_ui_pids().len() == 2).then_some(()),
    );
    room.wait_for_web_ui(LONG);
    let again = room.wait_for_task("Survive a crash", LONG);
    assert_eq!(
        again["task_id"],
        task_id.as_str(),
        "the same task came back"
    );
    let log = web_ui_log(&room);
    assert!(
        log.contains("restored 1 unfinished tasks"),
        "the new Web UI read the task from the snapshot:\n{log}"
    );
    // The lease of the process was in the book of the dead Web UI. The next renewal puts it in
    // the book of the new one, or the new one would end after its grace time.
    wait_for_another_lease(&room);

    let answers = answer_prompts(&room, &["Survive a crash"]);
    assert_answered(&mcp.answer_text(LONG), &room);
    answers.finish();
    assert!(
        mcp.log_text().contains("正在重新启动（第 1/3 次）"),
        "the process says that it started the Web UI again\n{}",
        room.logs()
    );

    mcp.end_input();
    assert_ended_cleanly(&mut mcp, &room);
    room.wait_for_silence(STOP_LIMIT);
}
