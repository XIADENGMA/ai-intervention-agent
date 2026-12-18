//! What a restart keeps, and what an edit of the config file does in the whole stack.
//!
//! * A restart: the tasks that the Web UI saved come back, and the answered ones do not.
//! * A kill: a SIGKILL while tasks are added leaves a snapshot that the next start reads.
//! * An edit: a hand edit of `config.toml` reaches an SSE client, the next page, the tasks and the
//!   MCP process. A write by the product keeps the comments and the order of the file.

#![cfg(unix)]

mod e2e_support;

use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::sync::{Mutex, PoisonError};

use ai_intervention_agent::assets::wasm::Build;
use ai_intervention_agent::config::model::PROMPT_SUFFIX_DEFAULT;
use e2e_support::events::EventStream;
use e2e_support::{
    ANSWER, Answer, INFO, LONG, Mcp, Room, STOP_LIMIT, WebProc, port_open, send_signal, until,
};
use rustix::process::Signal;
use serde_json::{Value, json};

/// What each process writes when it sees that the config file changed.
const RELOADED: &str = "config file change detected, reloading";

/// Whether the binary holds a build of the page, as it does after `cargo xtask build-ui`. Without
/// one, `GET /` answers a plain page that says what to run, and a test checks that page instead.
fn has_a_build() -> bool {
    Build::embedded().is_ok()
}

fn ids_of(tasks: &[Value]) -> Vec<String> {
    let mut ids: Vec<String> = tasks
        .iter()
        .map(|task| task["task_id"].as_str().expect("a task id").to_owned())
        .collect();
    ids.sort();
    ids
}

/// The names in the directory of the room that are left over from a damaged snapshot.
fn damaged_snapshots(room: &Room) -> Vec<String> {
    fs::read_dir(room.path())
        .expect("the room")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".corrupt-"))
        .collect()
}

#[test]
fn a_restart_brings_back_the_open_task_and_not_the_answered_one() {
    let room = Room::new(
        "persist-restart",
        "SIGTERM and a start on the same port and state directory: the open task is listed",
    );
    let mut first = WebProc::start(&room, "web-first", room.port, &[]);
    first.wait_serving(&room, LONG);

    // The Web UI writes the snapshot before it answers, so a task that the caller has heard of
    // is on disk.
    let (status, body) = room.create_task("answered-1", "Answered before the restart");
    assert_eq!(
        (status, &body["success"]),
        (200, &Value::Bool(true)),
        "{body}"
    );
    let (status, body) = room.answer("answered-1", &Answer::text("Done early."));
    assert_eq!(status, 200, "{body}");
    let (status, body) = room.create_task("open-1", "Still open at the restart");
    assert_eq!(
        (status, &body["success"]),
        (200, &Value::Bool(true)),
        "{body}"
    );

    let (_, detail) = room.get_json("/api/tasks/answered-1").expect("an answer");
    assert_eq!(detail["task"]["status"], "completed", "{detail}");
    assert_eq!(
        detail["task"]["result"]["user_input"], "Done early.",
        "{detail}"
    );
    let saved = room.snapshot(room.port).expect("a snapshot file");
    assert_eq!(
        ids_of(saved["tasks"].as_array().expect("a list")),
        ["open-1"],
        "the file holds the open task only: {saved}"
    );

    first.signal(Signal::TERM);
    let status = first.wait(STOP_LIMIT);
    assert_eq!(status.code(), Some(0), "SIGTERM is a normal end: {status}");
    assert!(!port_open(room.port), "the port is free after the end");

    let mut second = WebProc::start(&room, "web-second", room.port, &[]);
    second.wait_serving(&room, LONG);
    let listed = room.tasks().expect("a list of tasks");
    assert_eq!(ids_of(&listed), ["open-1"], "{listed:?}\n{}", room.logs());
    assert_eq!(listed[0]["prompt"], "Still open at the restart");
    assert_ne!(listed[0]["status"], "completed");
    let (status, gone) = room
        .get_json("/api/tasks/answered-1")
        .expect("the Web UI answers");
    assert_eq!(status, 404, "an answered task is not saved: {gone}");

    // The restored task takes an answer, and the answer stays on it until the cleanup comes.
    let (status, body) = room.answer("open-1", &Answer::text("Done late."));
    assert_eq!(status, 200, "{body}");
    let (_, detail) = room.get_json("/api/tasks/open-1").expect("a detail");
    assert_eq!(detail["task"]["status"], "completed", "{detail}");
    assert_eq!(
        detail["task"]["result"]["user_input"], "Done late.",
        "{detail}"
    );
    assert!(
        room.snapshot(room.port).is_none(),
        "with nothing open the file is deleted"
    );

    second.signal(Signal::TERM);
    assert_eq!(second.wait(STOP_LIMIT).code(), Some(0));
    let mut third = WebProc::start(&room, "web-third", room.port, &[]);
    third.wait_serving(&room, LONG);
    assert_eq!(room.tasks().expect("a list"), Vec::<Value>::new());
    assert!(damaged_snapshots(&room).is_empty(), "{}", room.logs());
}

#[test]
fn a_kill_while_tasks_are_added_leaves_a_snapshot_that_the_next_start_reads() {
    let room = Room::new(
        "persist-kill",
        "SIGKILL while tasks are added: every task that was acknowledged comes back",
    );
    let mut first = WebProc::start(&room, "web-first", room.port, &[]);
    first.wait_serving(&room, LONG);

    // A write that a kill cut short leaves its temporary file behind. It is not the snapshot,
    // and the next start must not take it for one.
    let stray = room.path().join(".tasks_cut_short.tmp");
    fs::write(&stray, b"{\"version\": 1, \"tasks\": [{\"task_id\": \"torn").expect("a stray file");

    // Eight callers add a task at once. The one whose task is the third to be acknowledged
    // kills the Web UI at once, while the other tasks are still on their way.
    let attempted: Vec<String> = (0..8).map(|n| format!("burst-{n}")).collect();
    let acknowledged: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let victim = first.pid();
    std::thread::scope(|scope| {
        for id in &attempted {
            let acknowledged = &acknowledged;
            let room = &room;
            scope.spawn(move || {
                let body = json!({"task_id": id, "prompt": format!("Prompt of {id}"),
                                  "auto_resubmit_timeout": 0});
                // A call that the kill cuts off has no answer, and its task is not acknowledged.
                let Some((200, reply)) = room.post_json("/api/tasks", &body) else {
                    return;
                };
                if reply["success"] != true {
                    return;
                }
                let mut list = acknowledged.lock().unwrap_or_else(PoisonError::into_inner);
                list.push(id.clone());
                if list.len() == 3 {
                    send_signal(victim, Signal::KILL);
                }
            });
        }
    });
    let status = first.wait(STOP_LIMIT);
    assert_eq!(status.signal(), Some(9), "{status}\n{}", room.logs());
    let mut acknowledged = acknowledged
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    assert!(acknowledged.len() >= 3, "{acknowledged:?}\n{}", room.logs());
    acknowledged.sort();

    // A write goes to a temporary file and replaces the snapshot by a rename, so the snapshot is
    // the whole old file or the whole new one, whenever the kill came.
    let saved = room
        .snapshot(room.port)
        .unwrap_or_else(|| panic!("the snapshot is not a whole JSON file\n{}", room.logs()));
    assert_eq!(saved["version"], 1, "{saved}");

    let mut second = WebProc::start(&room, "web-second", room.port, &[]);
    second.wait_serving(&room, LONG);
    let restored = ids_of(&room.tasks().expect("a list of tasks"));
    for id in &acknowledged {
        assert!(
            restored.contains(id),
            "{id} was acknowledged and is lost: {restored:?}\n{}",
            room.logs()
        );
    }
    for id in &restored {
        assert!(attempted.contains(id), "{id} was never created");
    }
    assert!(damaged_snapshots(&room).is_empty(), "{}", room.logs());
    assert!(stray.exists(), "the start does not touch a temporary file");
}

#[test]
fn an_edit_of_the_config_reaches_the_page_the_tasks_and_the_mcp_process() {
    let room = Room::new(
        "config-edit",
        "an edit of config.toml reaches an SSE client, the next page, the tasks and the MCP process",
    );
    let mut mcp = Mcp::start(&room, "mcp", INFO);
    mcp.open_and_ask("Edit the config");
    let task = room.wait_for_task("Edit the config", LONG);
    assert_eq!(
        task["auto_resubmit_timeout"], 240,
        "the countdown of the template: {task}"
    );
    let mut events = EventStream::open(room.port);
    let (status, page) = room.get_text("/").expect("the page");
    if has_a_build() {
        assert_eq!(status, 200, "{page}");
        assert!(
            page.contains("window.AIIA_CONFIG_LANG = \"auto\";"),
            "{page}"
        );
    } else {
        assert_eq!(status, 503, "{page}");
        assert!(page.contains("cargo xtask build-ui"), "{page}");
    }
    // The page asks for the config when it loads. As in Python, the Web UI ties the countdown of
    // the tasks to the config at the first such request, and not before.
    let (status, config) = room
        .get_json("/api/config")
        .expect("the config route answers");
    assert_eq!(status, 200, "{config}");
    let reloads = mcp.count(RELOADED);
    assert_eq!(
        events.drain("config_changed"),
        0,
        "no edit yet, so no event"
    );

    // The template writes the default suffix as one TOML string. A JSON string is the same text.
    let default_suffix = format!(
        "prompt_suffix = {}",
        serde_json::to_string(PROMPT_SUFFIX_DEFAULT).expect("a string is JSON")
    );
    let edited = room.edit_config(&[
        (
            "language = \"auto\"",
            "# written by hand while the product runs\nlanguage = \"zh-TW\"",
        ),
        ("frontend_countdown = 240", "frontend_countdown = 180"),
        (
            default_suffix.as_str(),
            r#"prompt_suffix = " [suffix from the edit]""#,
        ),
    ]);

    events.wait_for("config_changed", LONG, || room.logs());
    let (_, page) = room.get_text("/").expect("the next page");
    if has_a_build() {
        assert!(
            page.starts_with("<!doctype html>\n<html lang=\"zh-TW\" dir=\"ltr\">"),
            "{}",
            &page[..page.len().min(300)]
        );
        assert!(page.contains("window.AIIA_CONFIG_LANG = \"zh-TW\";"));
    }
    until(
        LONG,
        || format!("the open task kept its countdown\n{}", room.logs()),
        || {
            let open = room.open_task("Edit the config")?;
            (open["auto_resubmit_timeout"] == 180).then_some(())
        },
    );
    until(
        LONG,
        || format!("the MCP process did not read the edit\n{}", room.logs()),
        || (mcp.count(RELOADED) > reloads).then_some(()),
    );

    let answers =
        room.answer_in_background(vec![("Edit the config".to_owned(), Answer::text(ANSWER))]);
    let text = mcp.answer_text(LONG);
    answers.finish();
    assert_eq!(
        text,
        format!("用户输入: {ANSWER} [suffix from the edit]"),
        "{}",
        room.logs()
    );

    // The language box of the page writes the file from the Web UI. The comment that the hand
    // added, and everything else in the file, stays where it was. The write waits a few seconds
    // to join the changes that follow it.
    let (status, body) = room
        .post_json("/api/update-language", &json!({"language": "en"}))
        .expect("the Web UI answers");
    assert_eq!(
        (status, &body["status"]),
        (200, &json!("success")),
        "{body}"
    );
    let written = until(
        LONG,
        || format!("the language never reached the file\n{}", room.logs()),
        || {
            let text = fs::read_to_string(&room.config).ok()?;
            text.contains("language = \"en\"").then_some(text)
        },
    );
    assert_eq!(
        written,
        edited.replacen("language = \"zh-TW\"", "language = \"en\"", 1),
        "only the value of the key changed"
    );

    mcp.end_input();
    let status = mcp.wait(LONG);
    assert_eq!(status.code(), Some(0), "{status}\n{}", room.logs());
    room.wait_for_silence(STOP_LIMIT);
}
