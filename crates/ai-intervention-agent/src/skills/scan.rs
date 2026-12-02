//! The walk over the roots: which files are read, in which order, and where the scan stops.
//!
//! The Python code is built from generators, so a stop in the middle leaves the rest of the tree
//! unread, and the clock is read once per directory (skills) or once per name (commands). The
//! walk here is lazy in the same way. It hands each row to a callback and stops when the
//! callback says so. A test that counts the clock reads sees the same numbers.

use std::collections::HashSet;
use std::fs::{self, DirEntry, File};
use std::io::Read;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::entry::build_entry;
use super::roots::SkillRoot;
use super::{
    Catalog, Kind, MAX_DIR_ENTRIES, MAX_FRONTMATTER_BYTES, MAX_SCAN_DEPTH, SKILL_FILE_NAME,
    SkillEntry,
};
use crate::config::casefold::casefold;

/// Directories that never hold skills and can be huge.
const SKIPPED_DIR_NAMES: [&str; 9] = [
    ".git",
    ".hg",
    ".svn",
    ".idea",
    ".vscode",
    ".venv",
    "venv",
    "node_modules",
    "__pycache__",
];

type Clock<'a> = &'a dyn Fn() -> f64;
type Sink<'a> = &'a mut dyn FnMut(SkillEntry) -> ControlFlow<()>;

/// `bytes.decode("utf-8", errors="replace")`: each bad sequence becomes one U+FFFD.
pub fn decode_head(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `_read_head`: the first 16 KiB of a file as text, or `None` when it cannot be read. A file
/// cut inside a character gives U+FFFD at the end, which no key or value depends on.
fn read_head(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_FRONTMATTER_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(decode_head(&bytes))
}

/// `_list_dir`: up to 4000 entries in the order the system gives them, then sorted by name. An
/// error at any point gives an empty list, not the part that was read.
fn list_dir(directory: &Path) -> Vec<DirEntry> {
    let Ok(listing) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in listing {
        let Ok(entry) = item else {
            return Vec::new();
        };
        entries.push(entry);
        if entries.len() >= MAX_DIR_ENTRIES {
            break;
        }
    }
    entries.sort_by_cached_key(|entry| entry.file_name().to_string_lossy().into_owned());
    entries
}

fn name_of(entry: &DirEntry) -> String {
    entry.file_name().to_string_lossy().into_owned()
}

/// `DirEntry.is_dir()` and `is_file()`: the type of the entry, or of the target of a link.
/// Anything that cannot be read is false.
fn entry_is(entry: &DirEntry, wanted: fn(&fs::FileType) -> bool) -> bool {
    match entry.file_type() {
        Ok(kind) if kind.is_symlink() => {
            fs::metadata(entry.path()).is_ok_and(|meta| wanted(&meta.file_type()))
        }
        Ok(kind) => wanted(&kind),
        Err(_) => false,
    }
}

fn is_dir(entry: &DirEntry) -> bool {
    entry_is(entry, fs::FileType::is_dir)
}

fn is_file(entry: &DirEntry) -> bool {
    entry_is(entry, fs::FileType::is_file)
}

/// The key that says two paths are one directory: device and inode where the system has them,
/// else the real path.
fn identity_of(path: &Path, meta: &fs::Metadata) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        format!("{}:{}", meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned()
    }
}

/// `_walk_skill_files`: depth first, in name order, to depth 4. The clock is read before each
/// directory. A directory that was seen before, for example through a link, is skipped. The
/// callback gets the `SKILL.md` of a directory before the walk goes into its subdirectories.
fn walk_skill_files(
    root: &Path,
    deadline: f64,
    clock: Clock,
    visit: &mut dyn FnMut(&Path) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while !stack.is_empty() {
        if clock() > deadline {
            return ControlFlow::Continue(());
        }
        let Some((directory, depth)) = stack.pop() else {
            break;
        };
        let Ok(meta) = fs::metadata(&directory) else {
            continue;
        };
        if !visited.insert(identity_of(&directory, &meta)) {
            continue;
        }

        let mut subdirectories = Vec::new();
        let mut skill_file = None;
        for entry in list_dir(&directory) {
            let name = name_of(&entry);
            if name == SKILL_FILE_NAME {
                // A directory with this name is neither a skill nor walked into.
                if is_file(&entry) {
                    skill_file = Some(entry.path());
                }
            } else if depth < MAX_SCAN_DEPTH
                && !SKIPPED_DIR_NAMES.contains(&name.as_str())
                && is_dir(&entry)
            {
                subdirectories.push(entry.path());
            }
        }
        if let Some(file) = skill_file {
            visit(&file)?;
        }
        // The stack pops from the end, so the first name is pushed last.
        stack.extend(
            subdirectories
                .into_iter()
                .rev()
                .map(|path| (path, depth + 1)),
        );
    }
    ControlFlow::Continue(())
}

fn scan_skill_root(root: &SkillRoot, deadline: f64, clock: Clock, sink: Sink) -> ControlFlow<()> {
    walk_skill_files(&root.path, deadline, clock, &mut |skill_file| {
        let Some(text) = read_head(skill_file) else {
            return ControlFlow::Continue(());
        };
        let folder = skill_file
            .parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        match build_entry(&text, &folder, Kind::Skill, &root.label) {
            Some(entry) => sink(entry),
            None => ControlFlow::Continue(()),
        }
    })
}

/// `name[:-3]`: the name without its last three characters (`.md`).
fn without_extension(name: &str) -> &str {
    name.char_indices()
        .rev()
        .nth(2)
        .map_or("", |(index, _)| &name[..index])
}

/// `_scan_command_root`: the `.md` files that sit directly in the directory. The clock is read
/// once per name, before the checks on it. A file whose name starts with a dot is skipped.
fn scan_command_root(root: &SkillRoot, deadline: f64, clock: Clock, sink: Sink) -> ControlFlow<()> {
    for item in list_dir(&root.path) {
        if clock() > deadline {
            return ControlFlow::Continue(());
        }
        let name = name_of(&item);
        if name.starts_with('.') || !name.to_lowercase().ends_with(".md") || !is_file(&item) {
            continue;
        }
        let Some(text) = read_head(&item.path()) else {
            continue;
        };
        if let Some(entry) =
            build_entry(&text, without_extension(&name), Kind::Command, &root.label)
        {
            sink(entry)?;
        }
    }
    ControlFlow::Continue(())
}

/// Scan `roots` in order. The first root that defines a token wins, and two tokens that differ
/// only in case count as one (`scan_roots`).
///
/// The scan stops at `limit` rows, or when the clock passes the deadline, `budget` seconds after
/// the start. The deadline is checked inside the walks and after each root. `truncated` says
/// that one of the two stopped it. The rows come sorted by the folded token, then by kind.
pub fn scan_roots(roots: &[SkillRoot], limit: usize, budget: f64, clock: Clock) -> Catalog {
    let deadline = clock() + budget;
    let mut entries: Vec<SkillEntry> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut truncated = false;
    for root in roots {
        let mut sink = |entry: SkillEntry| {
            let key = casefold(&entry.insert);
            if seen.contains(&key) {
                return ControlFlow::Continue(());
            }
            if entries.len() >= limit {
                truncated = true;
                return ControlFlow::Break(());
            }
            seen.insert(key);
            entries.push(entry);
            ControlFlow::Continue(())
        };
        let _stopped = match root.kind {
            Kind::Command => scan_command_root(root, deadline, clock, &mut sink),
            Kind::Skill => scan_skill_root(root, deadline, clock, &mut sink),
        };
        if truncated {
            break;
        }
        if clock() > deadline {
            truncated = true;
            break;
        }
    }
    entries.sort_by_cached_key(|entry| (casefold(&entry.insert), entry.kind));
    Catalog {
        skills: entries,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;

    use super::*;
    use crate::skills::{MAX_ENTRIES, SCAN_BUDGET_SECONDS};

    fn root_of(path: &Path, kind: Kind) -> SkillRoot {
        SkillRoot {
            path: path.to_path_buf(),
            kind,
            label: "label".to_owned(),
        }
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }

    fn skill(name: &str, description: &str) -> String {
        format!("---\nname: {name}\ndescription: {description}\n---\nbody\n")
    }

    fn tokens(catalog: &Catalog) -> Vec<String> {
        catalog
            .skills
            .iter()
            .map(|entry| entry.insert.clone())
            .collect()
    }

    #[test]
    fn skills_are_found_at_depth_four_and_not_deeper() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        write(&base.join("SKILL.md"), &skill("top", "t"));
        write(&base.join("a/SKILL.md"), &skill("one", "t"));
        write(&base.join("a/b/c/d/SKILL.md"), &skill("four", "t"));
        write(&base.join("a/b/c/d/e/SKILL.md"), &skill("five", "t"));
        write(&base.join("a/.git/SKILL.md"), &skill("git", "t"));
        write(
            &base.join("a/node_modules/SKILL.md"),
            &skill("modules", "t"),
        );
        write(&base.join("a/nofront/SKILL.md"), "no front matter");
        let catalog = scan_roots(
            &[root_of(base, Kind::Skill)],
            MAX_ENTRIES,
            SCAN_BUDGET_SECONDS,
            &|| 0.0,
        );
        assert_eq!(tokens(&catalog), ["four", "one", "top"]);
        assert!(!catalog.truncated);
    }

    #[test]
    fn the_first_root_that_defines_a_token_wins_and_case_does_not_count() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        write(&base.join("one/x/SKILL.md"), &skill("Same", "from one"));
        write(&base.join("two/y/SKILL.md"), &skill("SAME", "from two"));
        write(&base.join("two/z/SKILL.md"), &skill("other", "from two"));
        let roots = [
            root_of(&base.join("one"), Kind::Skill),
            root_of(&base.join("two"), Kind::Skill),
        ];
        let catalog = scan_roots(&roots, MAX_ENTRIES, SCAN_BUDGET_SECONDS, &|| 0.0);
        let rows: Vec<(String, String)> = catalog
            .skills
            .iter()
            .map(|entry| (entry.insert.clone(), entry.description.clone()))
            .collect();
        assert_eq!(
            rows,
            [
                ("other".to_owned(), "from two".to_owned()),
                ("Same".to_owned(), "from one".to_owned())
            ]
        );
    }

    #[test]
    fn the_limit_truncates_only_when_a_new_token_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        for name in ["a", "b", "c"] {
            write(&base.join(format!("{name}/SKILL.md")), &skill(name, "t"));
        }
        let roots = [root_of(base, Kind::Skill)];
        let exact = scan_roots(&roots, 3, SCAN_BUDGET_SECONDS, &|| 0.0);
        assert_eq!((exact.skills.len(), exact.truncated), (3, false));
        let cut = scan_roots(&roots, 2, SCAN_BUDGET_SECONDS, &|| 0.0);
        assert_eq!(
            (tokens(&cut), cut.truncated),
            (vec!["a".to_owned(), "b".to_owned()], true)
        );
    }

    #[test]
    fn commands_are_the_md_files_in_the_directory_itself() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        write(&base.join("Run.MD"), "# Run it\n");
        write(&base.join("deep/inner.md"), "# no\n");
        write(&base.join(".hidden.md"), "# no\n");
        write(&base.join("notes.txt"), "# no\n");
        write(&base.join("with space.md"), "---\ndescription: d\n---\n");
        let catalog = scan_roots(
            &[root_of(base, Kind::Command)],
            MAX_ENTRIES,
            SCAN_BUDGET_SECONDS,
            &|| 0.0,
        );
        assert_eq!(tokens(&catalog), ["Run", "with-space"]);
        assert_eq!(catalog.skills[0].description, "Run it");
    }

    #[test]
    fn the_deadline_stops_the_walk_and_marks_the_catalog() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        for name in ["a", "b", "c", "d"] {
            write(&base.join(format!("{name}/SKILL.md")), &skill(name, "t"));
        }
        let reads = Cell::new(0.0_f64);
        let clock = || {
            reads.set(reads.get() + 1.0);
            reads.get()
        };
        // Reads: the start (1), the root directory (2), then one per subdirectory.
        let catalog = scan_roots(&[root_of(base, Kind::Skill)], MAX_ENTRIES, 3.0, &clock);
        assert_eq!(tokens(&catalog), ["a", "b"]);
        assert!(catalog.truncated);
    }

    #[test]
    fn a_missing_root_is_empty() {
        let dir = tempfile::tempdir().expect("temp dir");
        let missing = dir.path().join("none");
        for kind in [Kind::Skill, Kind::Command] {
            let catalog = scan_roots(&[root_of(&missing, kind)], 10, 3.0, &|| 0.0);
            assert_eq!(catalog, Catalog::default());
        }
    }
}
