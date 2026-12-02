//! What the system-host tests share: a tree of files built from the JSON of a recorder.
//!
//! A recorder describes a tree as `{"dirs": [...], "files": {path: [content, octal mode]},
//! "links": {path: target}, "locked": [...]}`. `<root>` stands for the directory of the tree in
//! the text of a scenario and in its answers.

#![cfg(unix)]
// Every test target includes this module and uses a part of it, so each target sees the rest as
// unused. The items are all used by some target.
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use serde_json::Value;

pub const ROOT: &str = "<root>";

/// A temporary directory with a tree in it. Locked directories are opened again on drop, so that
/// the directory can be removed.
pub struct Tree {
    dir: Option<tempfile::TempDir>,
    pub root: PathBuf,
    locked: Vec<PathBuf>,
}

impl Tree {
    pub fn build(spec: &Value) -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        // The path of a link in the root would show in `resolve` answers.
        let root = fs::canonicalize(dir.path()).expect("the real path of the root");
        let text = root.to_string_lossy().into_owned();
        for rel in strings(&spec["dirs"]) {
            fs::create_dir_all(root.join(rel)).expect("create a directory");
        }
        if let Some(files) = spec["files"].as_object() {
            for (rel, entry) in files {
                let path = root.join(rel);
                fs::create_dir_all(path.parent().expect("a parent")).expect("create a parent");
                fs::write(&path, entry[0].as_str().expect("content")).expect("write a file");
                let mode = u32::from_str_radix(entry[1].as_str().expect("a mode"), 8)
                    .expect("an octal mode");
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("set the mode");
            }
        }
        if let Some(links) = spec["links"].as_object() {
            for (rel, target) in links {
                let path = root.join(rel);
                fs::create_dir_all(path.parent().expect("a parent")).expect("create a parent");
                let target = target.as_str().expect("a target").replace(ROOT, &text);
                symlink(target, &path).expect("create a link");
            }
        }
        let locked: Vec<PathBuf> = strings(&spec["locked"]).map(|rel| root.join(rel)).collect();
        for path in &locked {
            fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("lock a directory");
        }
        Self {
            dir: Some(dir),
            root,
            locked,
        }
    }

    /// An empty tree.
    pub fn empty() -> Self {
        Self::build(&serde_json::json!({}))
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// `text` with `<root>` replaced by the directory of the tree.
    pub fn fill(&self, text: &str) -> String {
        text.replace(ROOT, &self.root.to_string_lossy())
    }

    /// `text` with the directory of the tree written as `<root>`.
    pub fn blur(&self, text: &str) -> String {
        text.replace(&*self.root.to_string_lossy(), ROOT)
    }

    /// Does a locked directory still open? It does for the superuser, and then the scenario
    /// cannot happen here.
    pub fn locks_hold(&self) -> bool {
        self.locked.iter().all(|path| fs::read_dir(path).is_err())
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        for path in &self.locked {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
        }
        drop(self.dir.take());
    }
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| item.as_str().expect("a string"))
}

/// A list of vector cases, or a panic that names the missing set.
pub fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

pub fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is not a string: {value}"))
}
