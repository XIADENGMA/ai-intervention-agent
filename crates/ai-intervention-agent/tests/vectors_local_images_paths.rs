//! Replays `contract/vectors/local_images_paths.json`: `_realpath`, `_is_inside` and
//! `resolve_allowed_dirs` of `local_images.py` in trees of links, loops and missing parts.
//!
//! The recorder builds each tree under a root and runs every case under two roots of different
//! lengths. `<root>` stands for the root in a case and in a result, and this test builds the same
//! tree under a root of its own.

#![cfg(unix)]

mod local_images_support;

use std::path::{Path, PathBuf};

use ai_intervention_agent::mcp::local_images::paths::{is_inside, real_path, resolve_allowed_dirs};
use ai_intervention_agent::mcp::local_images::places::{NoTempDir, Places};
use aiia_contract::vectors::{self, Replay};
use local_images_support::{ROOT, blur, build_tree, fill, fill_json, fresh_root, set, text};
use serde_json::{Value, json};

#[test]
fn real_paths_match_python() {
    let data = vectors::load("local_images_paths").expect("load vectors");
    let (_folder, root) = fresh_root();
    build_tree(&root, &data["trees"]["links"]);
    let mut replay = Replay::new();
    for case in set(&data, "real_path") {
        let path = fill(text(case, "path"), &root);
        let got = real_path(Path::new(&path)).map(|real| blur(&real.to_string_lossy(), &root));
        replay.check("realpath", &case["path"], &json!(got), &case["out"]);
    }
    replay.finish("local_images_paths real_path");
}

/// A path of a case: `<root>`, or a path below it.
fn in_tree(rel: &str, root: &Path) -> PathBuf {
    let text = if rel.is_empty() {
        ROOT.to_owned()
    } else {
        format!("{ROOT}/{rel}")
    };
    PathBuf::from(fill(&text, root))
}

#[test]
fn containment_matches_python() {
    let data = vectors::load("local_images_paths").expect("load vectors");
    let (_folder, root) = fresh_root();
    build_tree(&root, &data["trees"]["links"]);
    let mut replay = Replay::new();
    for case in set(&data, "is_inside") {
        let got = is_inside(
            &in_tree(text(case, "path"), &root),
            &in_tree(text(case, "root"), &root),
        );
        replay.check("is_inside", case, &json!(got), &case["out"]);
    }
    replay.finish("local_images_paths is_inside");
}

/// The places of one case.
struct Fixed {
    cwd: Option<PathBuf>,
    home: Option<PathBuf>,
    temp: Option<Vec<PathBuf>>,
}

impl Places for Fixed {
    fn cwd(&self) -> Option<PathBuf> {
        self.cwd.clone()
    }

    fn home(&self) -> Option<PathBuf> {
        self.home.clone()
    }

    fn temp_dirs(&self) -> Result<Vec<PathBuf>, NoTempDir> {
        self.temp.clone().ok_or_else(|| NoTempDir {
            searched: "[]".to_owned(),
        })
    }
}

fn places_of(spec: &Value, root: &Path) -> Fixed {
    let optional = |key: &str| {
        spec[key]
            .as_str()
            .map(|text| PathBuf::from(fill(text, root)))
    };
    let temp = match &spec["temp"] {
        Value::String(word) if word == "raise" => None,
        Value::Array(items) => Some(
            items
                .iter()
                .map(|item| PathBuf::from(fill(item.as_str().expect("a folder"), root)))
                .collect(),
        ),
        other => panic!("unknown temporary folders {other}"),
    };
    Fixed {
        cwd: optional("cwd"),
        home: optional("home"),
        temp,
    }
}

#[test]
fn allowed_folders_match_python() {
    let data = vectors::load("local_images_paths").expect("load vectors");
    let (_folder, root) = fresh_root();
    build_tree(&root, &data["trees"]["dirs"]);
    let mut replay = Replay::new();
    for case in set(&data, "resolve_allowed_dirs") {
        let client_roots: Vec<PathBuf> = case["roots"]
            .as_array()
            .expect("roots")
            .iter()
            .map(|item| PathBuf::from(fill(item.as_str().expect("a root"), &root)))
            .collect();
        let places = places_of(&case["places"], &root);
        let got = match resolve_allowed_dirs(
            &fill_json(&case["setting"], &root),
            &client_roots,
            &places,
        ) {
            Ok(dirs) => {
                json!({"dirs": dirs.iter().map(|dir| blur(&dir.to_string_lossy(), &root)).collect::<Vec<_>>()})
            }
            Err(_) => json!({"error": true}),
        };
        replay.check("resolve_allowed_dirs", case, &got, &case["out"]);
    }
    replay.finish("local_images_paths resolve_allowed_dirs");
}
