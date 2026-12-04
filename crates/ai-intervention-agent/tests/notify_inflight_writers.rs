//! Two writers of `notification_inflight.json` at the same time (review round 3, finding B1).
//!
//! The Python version wrote through one fixed temporary name and renamed it. Two processes that
//! share the config folder (the MCP process and a Web UI) could write into that one temporary
//! file, and one of them could rename a half written copy into place. The next start then read
//! a damaged record and showed nothing. Each write has a temporary file of its own now.
//!
//! The first test is exact: it takes the fixed name away from the writer, which is what another
//! writer does while it holds the name. The second test runs two writers and a reader against
//! each other. It cannot fail with the fix, and with the fixed name it fails on some runs.

#![cfg(unix)]

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use ai_intervention_agent::notify::inflight::{FILE_NAME, InflightStore};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationTrigger};
use serde_json::Value;

const NOW: f64 = 1_800_000_000.0;

fn event(id: &str, body_len: usize) -> NotificationEvent {
    NotificationEvent::new(
        id,
        "in flight",
        "x".repeat(body_len),
        NotificationTrigger::Immediate,
        NOW,
    )
}

/// A writer that finds the fixed name taken by something else still writes the record. The name
/// is a folder here, so that nothing can remove or replace it. With the fixed name the write fails
/// and the file is never made.
#[test]
fn a_write_does_not_depend_on_a_fixed_temporary_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let taken = dir.path().join(format!("{FILE_NAME}.tmp"));
    fs::create_dir(&taken).expect("take the name");
    fs::write(taken.join("held"), "another writer").expect("fill it");

    InflightStore::new(Some(dir.path())).save(&[event("n-1", 10)], NOW);

    let text = fs::read_to_string(dir.path().join(FILE_NAME)).expect("the record is written");
    let data: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(data["events"][0]["id"], "n-1");
    assert!(
        taken.join("held").exists(),
        "the other writer's file is not touched"
    );
}

/// Two writers and a reader on one folder. Every read of the record is a whole record, and no
/// temporary file stays behind. The records are large (about 200 KB), so that a write takes a
/// while and the reader and the other writer meet it in the middle.
#[test]
fn two_writers_and_a_reader_never_meet_a_half_written_record() {
    const SAVES: usize = 60;
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join(FILE_NAME);
    InflightStore::new(Some(dir.path())).save(&[event("first", 10)], NOW);

    let done = AtomicBool::new(false);
    let (reads, torn) = thread::scope(|scope| {
        let writers: Vec<_> = (0..2)
            .map(|writer| {
                let folder = dir.path();
                scope.spawn(move || {
                    let store = InflightStore::new(Some(folder));
                    for round in 0..SAVES {
                        let events: Vec<_> = (0..4)
                            .map(|i| event(&format!("w{writer}-{round}-{i}"), 50_000))
                            .collect();
                        store.save(&events, NOW + round as f64);
                    }
                })
            })
            .collect();
        let reader = scope.spawn(|| {
            let mut reads = 0_usize;
            let mut torn = Vec::new();
            while !done.load(Ordering::Acquire) {
                if let Ok(text) = fs::read_to_string(&path) {
                    reads += 1;
                    if serde_json::from_str::<Value>(&text).is_err() {
                        torn.push(text.len());
                    }
                }
            }
            (reads, torn)
        });
        for writer in writers {
            writer.join().expect("a writer");
        }
        done.store(true, Ordering::Release);
        reader.join().expect("the reader")
    });

    assert!(reads > 0, "the reader saw the record at least once");
    assert!(
        torn.is_empty(),
        "{} of {reads} reads were not whole JSON, lengths {torn:?}",
        torn.len()
    );
    let left: Vec<String> = fs::read_dir(dir.path())
        .expect("read the folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(left, [FILE_NAME], "nothing is left beside the record");
}
