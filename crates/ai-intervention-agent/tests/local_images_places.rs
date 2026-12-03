//! The places of this process, read for real: the temporary folders and what `auto` adds to the
//! allowed folders on this machine. The vectors give the places by hand, so that no case reads
//! the environment of the recorder. These tests read the environment of the test.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use ai_intervention_agent::mcp::local_images::paths::resolve_allowed_dirs;
use ai_intervention_agent::mcp::local_images::places::{Places, ProcessPlaces};
use serde_json::json;

#[test]
fn the_temporary_folders_are_the_one_of_the_process_and_slash_tmp() {
    let dirs = ProcessPlaces.temp_dirs().expect("a temporary folder");
    assert_eq!(dirs.len(), 2);
    assert!(dirs[0].is_dir(), "{:?}", dirs[0]);
    assert_eq!(dirs[1], Path::new("/tmp"));
}

#[test]
fn auto_always_includes_slash_tmp_and_the_temporary_folder() {
    // On macOS the temporary folder is under /var/folders, yet agents write to /tmp.
    if !Path::new("/tmp").is_dir() {
        return;
    }
    let roots = resolve_allowed_dirs(&json!(["auto"]), &[], &ProcessPlaces).expect("folders");
    let real = |path: &Path| fs::canonicalize(path).expect("real path");
    let temporary: PathBuf = ProcessPlaces.temp_dirs().expect("temp dirs").remove(0);
    assert!(roots.contains(&real(Path::new("/tmp"))), "{roots:?}");
    assert!(roots.contains(&real(&temporary)), "{roots:?}");
}

#[test]
fn the_client_roots_come_before_the_temporary_folders() {
    let client = tempfile::Builder::new()
        .prefix("li-")
        .tempdir_in("/tmp")
        .expect("temp dir in /tmp");
    let client_root = fs::canonicalize(client.path()).expect("real path");
    let roots = resolve_allowed_dirs(
        &json!(["auto"]),
        std::slice::from_ref(&client_root),
        &ProcessPlaces,
    )
    .expect("folders");
    assert_eq!(roots.first(), Some(&client_root));
}
