//! The directories to scan: the `skill_dirs` setting turned into existing directories, each with
//! the role its name implies and a short label for the picker.

use std::collections::HashSet;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use serde_json::Value;

use super::{COMMAND_DIR_NAMES, Kind, normalize_skill_dirs};
use crate::config::dirs::{AUTO_TOKEN, expand_user};
use crate::config::paths::{join_path, normalize_path, path_is_dir};

/// A directory to scan, with the role its name implies (`SkillRoot`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRoot {
    pub path: PathBuf,
    pub kind: Kind,
    /// Where the directory is, for a row of the picker: `~/.cursor/skills`, `./docs/skills`.
    pub label: String,
}

#[derive(Clone, Copy)]
enum Scope {
    Project,
    User,
}

/// What `auto` stands for. The project directories come first, then those of the user.
const AUTO_LOCATIONS: [(Scope, &str); 14] = [
    (Scope::Project, ".cursor/skills"),
    (Scope::Project, ".agents/skills"),
    (Scope::Project, ".claude/skills"),
    (Scope::Project, ".codex/skills"),
    (Scope::Project, ".cursor/commands"),
    (Scope::Project, ".claude/commands"),
    (Scope::User, ".cursor/skills"),
    (Scope::User, ".cursor/skills-cursor"),
    (Scope::User, ".agents/skills"),
    (Scope::User, ".claude/skills"),
    (Scope::User, ".codex/skills"),
    (Scope::User, ".cursor/commands"),
    (Scope::User, ".claude/commands"),
    (Scope::User, ".codex/prompts"),
];

/// A directory called `commands` or `prompts` holds commands. Any other holds skills.
fn role_of(path: &Path) -> Kind {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if COMMAND_DIR_NAMES.contains(&name.as_str()) {
        Kind::Command
    } else {
        Kind::Skill
    }
}

/// `_identity`: the real path, so that two spellings of one directory count once.
fn identity_of(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// What `PurePath.parts` splits off: the root (`/` or `//`, else empty) and the names.
fn split_parts(path: &Path) -> (&'static str, Vec<String>) {
    let normalized = normalize_path(path)
        .to_string_lossy()
        .replace(MAIN_SEPARATOR, "/");
    let root = if normalized.starts_with("//") && !normalized.starts_with("///") {
        "//"
    } else if normalized.starts_with('/') {
        "/"
    } else {
        ""
    };
    let names = normalized
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_owned)
        .collect();
    (root, names)
}

/// `_describe`: `~/x` under the home directory, `./x` under the working directory, else the last
/// two parts of the path. The base with more parts is tried first. Nothing is resolved: the
/// comparison reads the text, as `PurePath.relative_to` does.
fn describe(path: &Path, home: Option<&Path>, cwd: Option<&Path>) -> String {
    let (root, names) = split_parts(path);
    let mut bases: Vec<(&str, (&str, Vec<String>))> = [(home, "~"), (cwd, ".")]
        .into_iter()
        .filter_map(|(base, prefix)| base.map(|base| (prefix, split_parts(base))))
        .collect();
    // A stable sort, as `list.sort(reverse=True)` is: on a tie the home comes first.
    bases.sort_by_key(|(_, (base_root, base_names))| {
        std::cmp::Reverse(usize::from(!base_root.is_empty()) + base_names.len())
    });
    for (prefix, (base_root, base_names)) in &bases {
        if *base_root == root && names.starts_with(base_names) {
            let relative = &names[base_names.len()..];
            return if relative.is_empty() {
                (*prefix).to_owned()
            } else {
                format!("{prefix}/{}", relative.join("/"))
            };
        }
    }
    let mut parts: Vec<&str> = Vec::new();
    if !root.is_empty() {
        parts.push(root);
    }
    parts.extend(names.iter().map(String::as_str));
    if parts.is_empty() {
        return path.to_string_lossy().into_owned();
    }
    // `"/".join(("/", "x"))` is `//x`. The root counts as a part, so a path one level below the
    // root has this odd label.
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// Turn a `skill_dirs` setting into existing directories, in priority order
/// (`resolve_skill_roots`).
///
/// `home` and `cwd` are what Python reads from `safe_home()` and `safe_cwd()` when the caller
/// gives none: the caller of this function has done that. `auto` expands once, where it first
/// stands, to the well-known places. Another entry has `~` expanded and a relative path joined
/// to `cwd`. An entry that is no directory is dropped. A directory that an earlier entry
/// reached by another name is dropped, too.
pub fn resolve_skill_roots(
    configured: &Value,
    home: Option<&Path>,
    cwd: Option<&Path>,
) -> Vec<SkillRoot> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut auto_expanded = false;
    for entry in normalize_skill_dirs(configured) {
        if entry.to_lowercase() == AUTO_TOKEN {
            if auto_expanded {
                continue;
            }
            auto_expanded = true;
            for (scope, relative) in AUTO_LOCATIONS {
                let base = match scope {
                    Scope::Project => cwd,
                    Scope::User => home,
                };
                if let Some(base) = base {
                    candidates.push(join_path(base, relative));
                }
            }
            continue;
        }
        let Some(path) = expand_user(&entry, home) else {
            continue;
        };
        if path.is_absolute() {
            candidates.push(path);
        } else if let Some(cwd) = cwd {
            candidates.push(join_path(cwd, &path.to_string_lossy()));
        }
    }

    let mut roots = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for path in candidates {
        if !matches!(path_is_dir(&path), Ok(true)) {
            continue;
        }
        if !seen.insert(identity_of(&path)) {
            continue;
        }
        roots.push(SkillRoot {
            kind: role_of(&path),
            label: describe(&path, home, cwd),
            path,
        });
    }
    roots
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn describe_table() {
        let home = Path::new("/home/u");
        let cwd = Path::new("/work/proj");
        let cases = [
            ("/home/u/.cursor/skills", "~/.cursor/skills"),
            ("/home/u", "~"),
            ("/work/proj/docs", "./docs"),
            ("/work/proj", "."),
            ("/opt/shared/skills", "shared/skills"),
            ("/skills", "//skills"),
            ("/", "/"),
            ("/home/user2/x", "user2/x"),
        ];
        for (path, expected) in cases {
            assert_eq!(
                describe(Path::new(path), Some(home), Some(cwd)),
                expected,
                "{path}"
            );
        }
    }

    #[test]
    fn the_base_with_more_parts_wins_when_one_holds_the_other() {
        let home = Path::new("/home/u");
        let cwd = Path::new("/home/u/code");
        assert_eq!(
            describe(Path::new("/home/u/code/x"), Some(home), Some(cwd)),
            "./x"
        );
        assert_eq!(
            describe(Path::new("/home/u/y"), Some(home), Some(cwd)),
            "~/y"
        );
    }

    #[test]
    fn a_directory_called_commands_or_prompts_holds_commands() {
        for (path, kind) in [
            ("/a/commands", Kind::Command),
            ("/a/PROMPTS", Kind::Command),
            ("/a/Commands", Kind::Command),
            ("/a/skills", Kind::Skill),
            ("/a/commands2", Kind::Skill),
        ] {
            assert_eq!(role_of(Path::new(path)), kind, "{path}");
        }
    }

    #[test]
    fn relative_entries_join_the_working_directory_and_missing_ones_drop() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        std::fs::create_dir_all(base.join("a/commands")).expect("mkdir");
        std::fs::create_dir_all(base.join("b")).expect("mkdir");
        std::fs::write(base.join("file"), "x").expect("write");
        let configured = json!([
            "a/commands",
            "./b",
            "missing",
            "file",
            "AUTO",
            "auto",
            "a/commands/"
        ]);
        let roots = resolve_skill_roots(&configured, None, Some(base));
        let got: Vec<(String, Kind)> = roots
            .iter()
            .map(|root| (root.label.clone(), root.kind))
            .collect();
        assert_eq!(
            got,
            vec![
                ("./a/commands".to_owned(), Kind::Command),
                ("./b".to_owned(), Kind::Skill),
            ]
        );
    }
}
