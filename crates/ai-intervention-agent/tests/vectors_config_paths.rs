//! Replays `contract/vectors/config_paths.json.gz`: the config path rules of `config_manager.py`
//! and `platformdirs`. The scenarios run on POSIX hosts, with the platform pretended.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{
    PathContext, Platform, fallback_user_config_dir, find_config_file, is_user_mode,
    resolve_standard_user_config_dir, user_config_dir,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

const ROOT: &str = "<root>";

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is not a string"))
}

fn platform(name: &Value) -> Platform {
    match text(name, "platform") {
        "Darwin" => Platform::MacOs,
        "Linux" => Platform::Linux,
        "Windows" => Platform::Windows,
        other => panic!("unknown platform {other}"),
    }
}

fn env_of(vars: &Value, root: Option<&str>) -> MapEnv {
    let mut env = MapEnv::default();
    for (name, value) in vars.as_object().expect("env object") {
        let value = text(value, "env value");
        let value = root.map_or_else(|| value.to_owned(), |root| value.replace(ROOT, root));
        env.0.insert(name.clone(), value);
    }
    env
}

/// The answer of a rule as the recorder wrote it: the path with `/` as separator, or an error.
fn answer<E>(result: Result<PathBuf, E>) -> Value {
    match result {
        Ok(path) => json!({"path": path.to_string_lossy().replace('\\', "/")}),
        Err(_) => json!({"error": true}),
    }
}

fn slashes(value: &Value) -> Value {
    match value.get("path").and_then(Value::as_str) {
        Some(path) => json!({"path": path.replace('\\', "/")}),
        None => value.clone(),
    }
}

#[test]
fn directory_rules_match_python() {
    let data = vectors::load("config_paths").expect("load vectors");
    assert_eq!(data["APP_NAME"], json!("ai-intervention-agent"));
    let mut replay = Replay::new();
    for case in list(&data["directories"], "directories") {
        let input = &case["in"];
        let env = env_of(&input["env"], None);
        let ctx = PathContext {
            platform: platform(&input["platform"]),
            env: &env,
            cwd: None,
            exe: None,
        };
        let out = &case["out"];
        replay.check(
            "user_config_dir",
            input,
            &answer(user_config_dir(&ctx)),
            &slashes(&out["platformdirs"]),
        );
        replay.check(
            "fallback_user_config_dir",
            input,
            &answer(fallback_user_config_dir(&ctx)),
            &slashes(&out["fallback"]),
        );
        replay.check(
            "resolve_standard_user_config_dir",
            input,
            &answer(resolve_standard_user_config_dir(&ctx)),
            &slashes(&out["standard"]),
        );
    }
    replay.finish("config_paths directories");
}

/// Create the directories, files and links of a scenario under `root`.
fn build_tree(root: &Path, scenario: &Value) {
    let root_text = root.to_string_lossy().into_owned();
    for rel in list(&scenario["dirs"], "dirs") {
        fs::create_dir_all(root.join(text(rel, "dir"))).expect("create dir");
    }
    for (rel, content) in scenario["files"].as_object().expect("files") {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        fs::write(&path, text(content, "content")).expect("write file");
    }
    for (rel, target) in scenario["links"].as_object().expect("links") {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        symlink(text(target, "target").replace(ROOT, &root_text), &path).expect("link");
    }
}

#[test]
fn user_mode_matches_python() {
    let data = vectors::load("config_paths").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["modes"], "modes") {
        let tree = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(tree.path()).expect("root");
        let root_text = root.to_string_lossy().into_owned();
        let input = &case["in"];
        build_tree(&root, input);
        let env = env_of(&input["env"], Some(&root_text));
        let exe = text(&input["exe"], "exe").replace(ROOT, &root_text);
        let ctx = PathContext {
            platform: Platform::Linux,
            env: &env,
            cwd: Some(root.join(text(&input["cwd"], "cwd"))),
            exe: Some(PathBuf::from(exe)),
        };
        replay.check(
            "is_user_mode",
            input,
            &json!(is_user_mode(&ctx)),
            &case["out"],
        );
    }
    replay.finish("config_paths modes");
}

/// `YYYYMMDDTHHMMSS` in a file name becomes `<ts>`, the way the recorder wrote it.
fn blur_stamps(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = String::new();
    let mut at = 0;
    while at < bytes.len() {
        let stamp = bytes.get(at..at + 15).is_some_and(|window| {
            window[..8].iter().all(u8::is_ascii_digit)
                && window[8] == b'T'
                && window[9..].iter().all(u8::is_ascii_digit)
        });
        if stamp {
            out.push_str("<ts>");
            at += 15;
        } else {
            let width = name[at..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&name[at..at + width]);
            at += width;
        }
    }
    out
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
    let root_text = root.to_string_lossy();
    for entry in fs::read_dir(dir).expect("read dir") {
        let entry = entry.expect("entry");
        let path = entry.path();
        let rel = path.strip_prefix(root).expect("inside root");
        let rel = blur_stamps(&rel.to_string_lossy());
        let kind = entry.file_type().expect("file type");
        if kind.is_symlink() {
            let target = fs::read_link(&path).expect("link target");
            let target = target.to_string_lossy().replace(&*root_text, ROOT);
            out.insert(rel, format!("-> {target}"));
        } else if kind.is_dir() {
            out.insert(rel, "dir".to_owned());
            walk(root, &path, out);
        } else {
            out.insert(rel, fs::read_to_string(&path).expect("read file"));
        }
    }
}

/// Run one recorded scenario in a fresh tree. `None` when the scenario cannot happen here, as
/// when a locked directory still opens because the tests run as the superuser.
fn run_scenario(scenario: &Value) -> Option<Value> {
    let tree = tempfile::tempdir().expect("temp dir");
    let root = fs::canonicalize(tree.path()).expect("root");
    let root_text = root.to_string_lossy().into_owned();
    build_tree(&root, scenario);
    let locked: Vec<PathBuf> = list(&scenario["locked"], "locked")
        .iter()
        .map(|rel| root.join(text(rel, "locked")))
        .collect();
    for dir in &locked {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o000)).expect("lock");
    }
    let unlock = || {
        for dir in &locked {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).expect("unlock");
        }
    };
    if !locked.is_empty() && fs::metadata(locked[0].join("inner/keep")).is_ok() {
        unlock();
        return None;
    }
    let env = env_of(&scenario["env"], Some(&root_text));
    let ctx = PathContext {
        platform: platform(&scenario["platform"]),
        env: &env,
        cwd: Some(root.join(text(&scenario["cwd"], "cwd"))),
        exe: Some(root.join("bin/aiia")),
    };
    let name = text(&scenario["name"], "name").replace(ROOT, &root_text);
    let found = find_config_file(&ctx, &name, 1_700_000_000.0);
    unlock();
    let mut entries = BTreeMap::new();
    walk(&root, &root, &mut entries);
    let tree_map: Map<String, Value> = entries
        .into_iter()
        .map(|(rel, content)| (rel.replace('\\', "/"), Value::String(content)))
        .collect();
    Some(json!({
        "path": found.to_string_lossy().replace(&root_text, ROOT),
        "tree": tree_map,
    }))
}

#[test]
fn config_file_search_matches_python() {
    let data = vectors::load("config_paths").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["find"], "find") {
        if let Some(got) = run_scenario(&case["in"]) {
            replay.check("find_config_file", &case["in"], &got, &case["out"]);
        }
    }
    replay.finish("config_paths find");
}
