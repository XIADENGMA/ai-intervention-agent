//! Replays `contract/vectors/system_host_editor.json`: `_detect_default_editor` and
//! `_system_open_command` of `web_ui_routes/system.py`, over a tree of fake programs.

#![cfg(unix)]

mod system_host_support;

use std::path::Path;

use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::Platform;
use ai_intervention_agent::web::system_host::Machine;
use ai_intervention_agent::web::system_host::editor::{
    OPEN_WITH_VARIABLE, detect_default_editor, system_open_command,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;
use system_host_support::{Tree, list, text};

/// The machine of a case: the `work` directory of the tree is the working directory.
fn machine<'a>(env: &'a MapEnv, sys_platform: &'a str, cwd: &'a Path) -> Machine<'a> {
    Machine {
        env,
        platform: Platform::Linux,
        sys_platform,
        cwd: Some(cwd),
    }
}

#[test]
fn the_editor_search_matches_python() {
    let data = vectors::load("system_host_editor").expect("load vectors");
    let tree = Tree::build(&data["tree"]);
    let work = tree.path("work");
    let mut replay = Replay::new();
    for case in list(&data["editors"], "editors") {
        let input = &case["in"];
        let mut env = MapEnv::default();
        env.0
            .insert("PATH".to_owned(), tree.fill(text(&input["path"], "path")));
        if let Some(chosen) = input["open_with"].as_str() {
            env.0
                .insert(OPEN_WITH_VARIABLE.to_owned(), tree.fill(chosen));
        }
        let machine = machine(&env, "linux", &work);
        let (found, extra) = detect_default_editor(&machine);
        let got = json!([found.map(|path| tree.blur(&path)), extra]);
        replay.check("detect_default_editor", input, &got, &case["out"]);
    }
    replay.finish("system_host_editor editors");
}

#[test]
fn the_system_opener_matches_python() {
    let data = vectors::load("system_host_editor").expect("load vectors");
    let tree = Tree::build(&data["tree"]);
    let work = tree.path("work");
    let mut replay = Replay::new();
    for case in list(&data["openers"], "openers") {
        let input = &case["in"];
        let mut env = MapEnv::default();
        env.0
            .insert("PATH".to_owned(), tree.fill(text(&input["path"], "path")));
        if let Some(comspec) = input["comspec"].as_str() {
            env.0.insert("COMSPEC".to_owned(), tree.fill(comspec));
        }
        let platform = text(&input["platform"], "platform");
        let machine = machine(&env, platform, &work);
        let command = system_open_command(&machine, text(&input["target"], "target"));
        let got = json!(command.map(|words| {
            words
                .iter()
                .map(|word| tree.blur(word))
                .collect::<Vec<String>>()
        }));
        replay.check("system_open_command", input, &got, &case["out"]);
    }
    replay.finish("system_host_editor openers");
}
