//! Replays `contract/vectors/system_host_pathlib.json`: `Path(...).resolve()`,
//! `Path(...).expanduser().resolve()`, `PurePath(...).name` and `PurePath(a) == PurePath(b)` of
//! CPython 3.13, on a tree with links, loops, dangling links and missing parts.

#![cfg(unix)]

mod system_host_support;

use std::path::PathBuf;

use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::Platform;
use ai_intervention_agent::web::system_host::pathlib::{
    PathError, expand_and_resolve, name, resolve, same_path,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use system_host_support::{Tree, list, text};

/// The answer in the form of the recorder: the path with `<root>` for the tree, or an error.
fn answer(tree: &Tree, result: Result<String, PathError>) -> Value {
    match result {
        Ok(path) => json!({ "path": tree.blur(&path) }),
        Err(_) => json!({ "error": true }),
    }
}

#[test]
fn resolving_matches_python() {
    let data = vectors::load("system_host_pathlib").expect("load vectors");
    let tree = Tree::build(&data["tree"]);
    let mut replay = Replay::new();
    for case in list(&data["resolve"], "resolve") {
        let input = &case["in"];
        // `null` is a working directory that no longer exists.
        let cwd: Option<PathBuf> = input["cwd"].as_str().map(|rel| tree.path(rel));
        let got = resolve(
            &tree.fill(text(&input["text"], "text")),
            cwd.as_deref(),
            Platform::Linux,
        );
        replay.check("resolve", input, &answer(&tree, got), &case["out"]);
    }
    replay.finish("system_host_pathlib resolve");
}

#[test]
fn expanding_the_home_and_resolving_matches_python() {
    let data = vectors::load("system_host_pathlib").expect("load vectors");
    let tree = Tree::build(&data["tree"]);
    let mut replay = Replay::new();
    for case in list(&data["expand"], "expand") {
        let input = &case["in"];
        let home = tree.fill(text(&input["home"], "home"));
        let env = MapEnv::new([("HOME", home.as_str())]);
        let cwd = tree.path(text(&input["cwd"], "cwd"));
        let got = expand_and_resolve(
            &tree.fill(text(&input["text"], "text")),
            &env,
            Platform::Linux,
            Some(&cwd),
        );
        replay.check(
            "expanduser().resolve()",
            input,
            &answer(&tree, got),
            &case["out"],
        );
    }
    replay.finish("system_host_pathlib expand");
}

#[test]
fn names_match_python() {
    let data = vectors::load("system_host_pathlib").expect("load vectors");
    let mut replay = Replay::new();
    for (flavor, platform) in [("posix", Platform::Linux), ("windows", Platform::Windows)] {
        for pair in list(&data["name"][flavor], flavor) {
            let got = name(text(&pair[0], "text"), platform);
            replay.check(&format!("name ({flavor})"), &pair[0], &json!(got), &pair[1]);
        }
    }
    replay.finish("system_host_pathlib name");
}

#[test]
fn two_resolved_paths_compare_as_python_compares_them() {
    let data = vectors::load("system_host_pathlib").expect("load vectors");
    let mut replay = Replay::new();
    for (flavor, platform) in [("posix", Platform::Linux), ("windows", Platform::Windows)] {
        for triple in list(&data["same"][flavor], flavor) {
            let left = text(&triple[0], "left");
            let right = text(&triple[1], "right");
            let got = same_path(left, right, platform);
            replay.check(
                &format!("same ({flavor})"),
                &json!([left, right]),
                &json!(got),
                &triple[2],
            );
        }
    }
    replay.finish("system_host_pathlib same");
}
