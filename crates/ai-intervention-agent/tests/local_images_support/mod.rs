//! What the replays of the local images slice share: reading a recorded case, and the reference
//! as the recorders write it.

// Every test crate compiles this file on its own and uses a part of it.
#![allow(dead_code)]

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

use ai_intervention_agent::mcp::local_images::Reason;
use ai_intervention_agent::mcp::local_images::prepare::Prepared;
use ai_intervention_agent::mcp::local_images::scan::Ref;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// What stands for the folder of a tree in a recorded case and in a recorded result.
pub const ROOT: &str = "<root>";

/// The cases of one set in a vector file.
pub fn set<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// A text field of a case.
pub fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string"))
}

/// The code points of a text. Python counts these, and so do the positions of the vectors.
pub fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// The name that the recorders give to why an image was skipped: the member of `Reason` in Python.
pub fn reason_name(reason: Reason) -> &'static str {
    match reason {
        Reason::Outside => "OUTSIDE",
        Reason::NotFound => "NOT_FOUND",
        Reason::NotImage => "NOT_IMAGE",
        Reason::TooLarge => "TOO_LARGE",
        Reason::TooMany => "TOO_MANY",
        Reason::Unreadable => "UNREADABLE",
    }
}

/// Lower-case hexadecimal, as `hexdigest()` writes it.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What the recorders write about the result of `prepare_prompt_images`: the prompt, the images
/// as `[mime_type, size, sha256]`, and the references that were skipped with the name of the
/// reason. The folder of the tree is `<root>` in the prompt and in a reference.
pub fn result_of(prepared: &Prepared, root: &Path) -> Value {
    json!({
        "prompt": blur(&prepared.prompt, root),
        "images": prepared.images.iter().map(|image| {
            json!([image.mime_type, image.data.len(), hex(&Sha256::digest(&image.data))])
        }).collect::<Vec<_>>(),
        "skipped": prepared.skipped.iter().map(|skipped| {
            json!([blur(&skipped.reference, root), reason_name(skipped.reason)])
        }).collect::<Vec<_>>(),
    })
}

/// A reference as the recorders write it:
/// `[full_start, full_end, dest_start, dest_end, dest, markdown]`.
pub fn row(found: &Ref) -> Value {
    json!([
        found.full_start,
        found.full_end,
        found.dest_start,
        found.dest_end,
        found.dest,
        found.markdown
    ])
}

/// The bytes that a list of parts stands for. A string part is base64. `["fill", byte, count]`
/// repeats one byte, so that a file of several megabytes costs a few bytes in a vector file.
pub fn bytes_of(parts: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts.as_array().expect("a list of parts") {
        match part {
            Value::String(text) => out.extend(STANDARD.decode(text).expect("base64 part")),
            Value::Array(fill) => {
                assert_eq!(fill[0], "fill", "unknown part {part}");
                let byte = u8::try_from(fill[1].as_u64().expect("fill byte")).expect("a byte");
                let count = usize::try_from(fill[2].as_u64().expect("fill count")).expect("count");
                out.resize(out.len() + count, byte);
            }
            other => panic!("unknown part {other}"),
        }
    }
    out
}

/// The text of a case with `<root>` replaced by the folder of the tree.
pub fn fill(text: &str, root: &Path) -> String {
    text.replace(ROOT, &root.to_string_lossy())
}

/// The text of a result with the folder of the tree replaced by `<root>`.
pub fn blur(text: &str, root: &Path) -> String {
    text.replace(&*root.to_string_lossy(), ROOT)
}

/// A JSON value with `<root>` filled in every string of it.
pub fn fill_json(value: &Value, root: &Path) -> Value {
    match value {
        Value::String(text) => Value::String(fill(text, root)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| fill_json(item, root)).collect())
        }
        other => other.clone(),
    }
}

/// A fresh folder in `/tmp` and its real path. The recorder used a folder like it, because a
/// placeholder shows at most 120 characters of a path and a long root would change what it
/// shows. The real path is what a recorded result calls `<root>`.
#[cfg(unix)]
pub fn fresh_root() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::Builder::new()
        .prefix("li-")
        .tempdir_in("/tmp")
        .expect("temp dir in /tmp");
    let root = std::fs::canonicalize(folder.path()).expect("real path of the temp dir");
    (folder, root)
}

/// Build the folders, files, links, pipes and locked files of a recorded tree under `root`.
/// The spec is the one that `_local_images_tree.py` builds in Python.
#[cfg(unix)]
pub fn build_tree(root: &Path, spec: &Value) {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process::Command;

    let listed = |key: &str| -> Vec<&Value> {
        spec.get(key)
            .and_then(Value::as_array)
            .map(|items| items.iter().collect())
            .unwrap_or_default()
    };
    let parent_of =
        |path: &Path| fs::create_dir_all(path.parent().expect("a parent")).expect("parent");
    for rel in listed("dirs") {
        fs::create_dir_all(root.join(rel.as_str().expect("dir"))).expect("create dir");
    }
    if let Some(files) = spec.get("files").and_then(Value::as_object) {
        for (rel, parts) in files {
            let path = root.join(rel);
            parent_of(&path);
            fs::write(&path, bytes_of(parts)).expect("write file");
        }
    }
    if let Some(links) = spec.get("links").and_then(Value::as_object) {
        for (rel, target) in links {
            let path = root.join(rel);
            parent_of(&path);
            let target = fill(target.as_str().expect("link target"), root);
            symlink(target, &path).expect("link");
        }
    }
    for rel in listed("fifos") {
        let path = root.join(rel.as_str().expect("fifo"));
        parent_of(&path);
        let made = Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("run mkfifo");
        assert!(made.success(), "mkfifo failed for {}", path.display());
    }
    for rel in listed("locked") {
        let path = root.join(rel.as_str().expect("locked file"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("lock");
    }
}
