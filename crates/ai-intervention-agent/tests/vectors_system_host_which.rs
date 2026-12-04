//! Replays `contract/vectors/system_host_which.json`: `shutil.which` of CPython 3.13 and the
//! `os.path.split` that it uses. The Windows rules run on a POSIX tree, as the recorder ran them.

#![cfg(unix)]

mod system_host_support;

use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::Platform;
use ai_intervention_agent::web::system_host::which::{split, which};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use system_host_support::{Tree, list, text};

/// Ask for each command of a case and compare the answers with the recorded ones.
fn replay_case(replay: &mut Replay, tree: &Tree, case: &Value, platform: Platform, what: &str) {
    let mut env = MapEnv::default();
    env.0
        .insert("PATH".to_owned(), tree.fill(text(&case["path"], "path")));
    if let Some(extensions) = case["pathext"].as_str() {
        env.0.insert("PATHEXT".to_owned(), extensions.to_owned());
    }
    if case["no_default_current_directory"] == json!(true) {
        env.0.insert(
            "NoDefaultCurrentDirectoryInExePath".to_owned(),
            "1".to_owned(),
        );
    }
    let cwd = tree.path(text(&case["cwd"], "cwd"));
    for pair in list(&case["answers"], "answers") {
        let command = text(&pair[0], "command");
        let found = which(&tree.fill(command), None, &env, platform, Some(&cwd))
            .map(|found| tree.blur(&found));
        let input = json!({
            "path": case["path"],
            "cwd": case["cwd"],
            "pathext": case["pathext"],
            "no_default_current_directory": case["no_default_current_directory"],
            "command": command,
        });
        replay.check(what, &input, &json!(found), &pair[1]);
    }
}

#[test]
fn posix_lookups_match_python() {
    let data = vectors::load("system_host_which").expect("load vectors");
    let tree = Tree::build(&data["posix_tree"]);
    let mut replay = Replay::new();
    for case in list(&data["posix"], "posix") {
        replay_case(&mut replay, &tree, case, Platform::Linux, "which");
    }
    replay.finish("system_host_which posix");
}

#[test]
fn windows_rules_match_python() {
    let data = vectors::load("system_host_which").expect("load vectors");
    let tree = Tree::build(&data["windows_tree"]);
    // Windows ignores case in a file name, and so did the file system that recorded the answers.
    // The answer names a file as the rules wrote it (`tool.COM`) and the tree holds `tool.com`.
    for case in list(&data["windows"], "windows") {
        let cwd = tree.path(text(&case["cwd"], "cwd"));
        for pair in list(&case["answers"], "answers") {
            if let Some(found) = pair[1].as_str() {
                vectors::alias_by_case(&cwd.join(tree.fill(found))).expect("name a file again");
            }
        }
    }
    let mut replay = Replay::new();
    for case in list(&data["windows"], "windows") {
        replay_case(
            &mut replay,
            &tree,
            case,
            Platform::Windows,
            "which on windows",
        );
    }
    replay.finish("system_host_which windows");
}

#[test]
fn splitting_matches_python() {
    let data = vectors::load("system_host_which").expect("load vectors");
    let mut replay = Replay::new();
    for (flavor, platform) in [("posix", Platform::Linux), ("windows", Platform::Windows)] {
        for pair in list(&data["split"][flavor], flavor) {
            let (head, tail) = split(text(&pair[0], "text"), platform);
            replay.check(
                &format!("split ({flavor})"),
                &pair[0],
                &json!([head, tail]),
                &pair[1],
            );
        }
    }
    replay.finish("system_host_which split");
}
