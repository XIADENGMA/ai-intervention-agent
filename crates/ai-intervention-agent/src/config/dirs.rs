//! Settings that list directories, such as `[feedback] skill_dirs` and `local_image_dirs`.
//!
//! The token `"auto"` stands for a built-in set of places. Every other entry is a directory in
//! which `~` is expanded and a relative path is read from the working directory. An explicit
//! empty list turns the feature off.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::env::ProcessEnv;
use super::paths::{Platform, home_dir, join_path, normalize_path, user_home_of};
use crate::pycompat::strip;

pub const AUTO_TOKEN: &str = "auto";
pub const MAX_CONFIGURED_DIRS: usize = 32;
pub const MAX_PATH_LENGTH: usize = 1024;
pub const DEFAULT_IMAGE_DIRS: [&str; 1] = [AUTO_TOKEN];
pub const DEFAULT_SKILL_DIRS: [&str; 1] = [AUTO_TOKEN];

/// A directory-list setting as a bounded list of non-empty strings.
///
/// A string is a list of one. An entry is dropped when it is not a string, is blank, is longer
/// than [`MAX_PATH_LENGTH`] characters or holds a NUL. Only the first [`MAX_CONFIGURED_DIRS`]
/// entries that remain are kept. `null`, a value of another type, or a list that has entries
/// and none usable gives `default`. An explicit empty list stays empty.
pub fn normalize_dir_list(value: &Value, default: &[&str]) -> Vec<String> {
    let single;
    let items: &[Value] = match value {
        Value::Null => return defaults(default),
        Value::String(_) => {
            single = [value.clone()];
            &single
        }
        Value::Array(items) => items,
        _ => return defaults(default),
    };
    let mut cleaned: Vec<String> = Vec::new();
    for item in items {
        let Value::String(raw) = item else { continue };
        let text = strip(raw);
        if text.is_empty() || text.chars().count() > MAX_PATH_LENGTH || text.contains('\0') {
            continue;
        }
        cleaned.push(text.to_owned());
        if cleaned.len() >= MAX_CONFIGURED_DIRS {
            break;
        }
    }
    if cleaned.is_empty() && !items.is_empty() {
        return defaults(default);
    }
    cleaned
}

fn defaults(default: &[&str]) -> Vec<String> {
    default.iter().map(|entry| (*entry).to_owned()).collect()
}

/// A `skill_dirs` setting.
pub fn normalize_skill_dirs(value: &Value) -> Vec<String> {
    normalize_dir_list(value, &DEFAULT_SKILL_DIRS)
}

/// A `local_image_dirs` setting.
pub fn normalize_image_dirs(value: &Value) -> Vec<String> {
    normalize_dir_list(value, &DEFAULT_IMAGE_DIRS)
}

/// The home directory of the user, or `None` when it cannot be found.
pub fn safe_home() -> Option<PathBuf> {
    home_dir(&ProcessEnv, Platform::current())
}

/// The working directory, or `None` when it no longer exists.
pub fn safe_cwd() -> Option<PathBuf> {
    std::env::current_dir().ok().map(|dir| normalize_path(&dir))
}

/// Expand a leading `~` of `entry`. `~`, `~/x` and `~\x` use `home`. `~name` is the home of
/// another user. The result is `None` when the home is not known.
pub fn expand_user(entry: &str, home: Option<&Path>) -> Option<PathBuf> {
    if entry == "~" || entry.starts_with("~/") || entry.starts_with("~\\") {
        return home.map(|home| join_path(home, entry.get(2..).unwrap_or("")));
    }
    // The rest is `Path(entry).expanduser()`: `~name/x` is `x` in the home of user `name`.
    let Some(named) = entry.strip_prefix('~') else {
        return Some(normalize_path(Path::new(entry)));
    };
    let (name, rest) = match named.find('/') {
        Some(split) => (&named[..split], &named[split + 1..]),
        None => (named, ""),
    };
    let home = user_home_of(name)?;
    Some(join_path(&home, rest))
}
