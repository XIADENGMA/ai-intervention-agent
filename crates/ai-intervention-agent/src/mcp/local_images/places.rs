//! The places that the allowed folders depend on: the working directory, the home and the
//! temporary folders. A test gives its own places, so that no test reads the environment.

use std::fs::OpenOptions;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::config::dirs::{safe_cwd, safe_home};
use crate::config::pyrepr::repr_text;

/// `tempfile.gettempdir()` found no folder that it may write to. Python raises
/// `FileNotFoundError` with this text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("FileNotFoundError: [Errno 2] No usable temporary directory found in {searched}")]
pub struct NoTempDir {
    /// The folders that were tried, printed as Python prints a list of strings.
    pub searched: String,
}

/// What `resolve_allowed_dirs` asks the system.
pub trait Places {
    /// The working directory, or `None` when it does not exist any more.
    fn cwd(&self) -> Option<PathBuf>;
    /// The home directory, or `None` when it is not known.
    fn home(&self) -> Option<PathBuf>;
    /// `_temp_dirs()`: the temporary folder of the process, then `/tmp` where there is one.
    fn temp_dirs(&self) -> Result<Vec<PathBuf>, NoTempDir>;
}

/// The places of this process.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessPlaces;

impl Places for ProcessPlaces {
    fn cwd(&self) -> Option<PathBuf> {
        safe_cwd()
    }

    fn home(&self) -> Option<PathBuf> {
        safe_home()
    }

    fn temp_dirs(&self) -> Result<Vec<PathBuf>, NoTempDir> {
        let mut dirs = vec![gettempdir()?];
        if !cfg!(windows) {
            dirs.push(PathBuf::from("/tmp"));
        }
        Ok(dirs)
    }
}

/// The folders that `tempfile` tries, in its order: the variables `TMPDIR`, `TEMP` and `TMP`,
/// the usual places of the system, and the working directory as the last resort.
fn candidates(var: &dyn Fn(&str) -> Option<String>, cwd: Option<PathBuf>) -> Vec<String> {
    let mut list: Vec<String> = ["TMPDIR", "TEMP", "TMP"]
        .iter()
        .filter_map(|name| var(name))
        .filter(|value| !value.is_empty())
        .collect();
    if cfg!(windows) {
        list.extend(["c:\\temp", "c:\\tmp", "\\temp", "\\tmp"].map(str::to_owned));
    } else {
        list.extend(["/tmp", "/var/tmp", "/usr/tmp"].map(str::to_owned));
    }
    list.push(cwd.map_or_else(|| ".".to_owned(), |dir| dir.to_string_lossy().into_owned()));
    list
}

/// `os.path.abspath(text)`: the text read from the working directory, without `.`, `..` and
/// repeated separators. The text `.` is kept as it is, as `tempfile` does.
fn absolute(text: &str, cwd: Option<&Path>) -> String {
    if text == "." {
        return text.to_owned();
    }
    let joined = if text.starts_with('/') {
        text.to_owned()
    } else {
        format!(
            "{}/{text}",
            cwd.map_or(String::new(), |dir| dir.to_string_lossy().into_owned())
        )
    };
    let leading = if joined.starts_with("//") && !joined.starts_with("///") {
        "//"
    } else if joined.starts_with('/') {
        "/"
    } else {
        ""
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if parts.last().is_some_and(|last| *last != "..") {
                parts.pop();
            } else if leading.is_empty() {
                parts.push(part);
            }
            continue;
        }
        parts.push(part);
    }
    let body = parts.join("/");
    let result = format!("{leading}{body}");
    if result.is_empty() {
        ".".to_owned()
    } else {
        result
    }
}

/// A name of eight characters out of `a-z`, `0-9` and `_`, which the probe file gets.
fn random_name() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u8(0);
    let mut bits = hasher.finish();
    let mut name = String::with_capacity(8);
    for _ in 0..8 {
        let index = usize::try_from(bits % ALPHABET.len() as u64).unwrap_or(0);
        name.push(char::from(ALPHABET[index]));
        bits /= ALPHABET.len() as u64;
    }
    name
}

/// Whether a file can be made, written and removed in `dir`. `tempfile` tries 100 names, and
/// moves on to the next folder at the first error that is not "the name is taken".
fn writable(dir: &str) -> bool {
    for _ in 0..100 {
        let file = Path::new(dir).join(random_name());
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        match options.open(&file) {
            Ok(mut handle) => {
                let written = handle.write_all(b"blat").is_ok();
                drop(handle);
                let removed = std::fs::remove_file(&file).is_ok();
                return written && removed;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return false,
        }
    }
    false
}

/// `tempfile._get_default_tempdir()` for a list of candidates.
fn first_writable(list: &[String], cwd: Option<&Path>) -> Result<String, NoTempDir> {
    for dir in list {
        let dir = absolute(dir, cwd);
        if writable(&dir) {
            return Ok(dir);
        }
    }
    let shown: Vec<String> = list.iter().map(|dir| repr_text(dir)).collect();
    Err(NoTempDir {
        searched: format!("[{}]", shown.join(", ")),
    })
}

static CACHE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// `tempfile.gettempdir()`. The first folder that works is remembered for the life of the process.
fn gettempdir() -> Result<PathBuf, NoTempDir> {
    let mut cached = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(dir) = cached.as_ref() {
        return Ok(dir.clone());
    }
    let cwd = std::env::current_dir().ok();
    let list = candidates(&|name| std::env::var(name).ok(), cwd.clone());
    let dir = PathBuf::from(first_writable(&list, cwd.as_deref())?);
    *cached = Some(dir.clone());
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_read_from_the_working_directory_and_cleaned() {
        let cwd = Path::new("/work/dir");
        assert_eq!(absolute("/tmp", Some(cwd)), "/tmp");
        assert_eq!(absolute("/a//b/./c/../d/", Some(cwd)), "/a/b/d");
        assert_eq!(absolute("x/y", Some(cwd)), "/work/dir/x/y");
        assert_eq!(absolute("../up", Some(cwd)), "/work/up");
        assert_eq!(absolute("//a", Some(cwd)), "//a");
        assert_eq!(absolute("/..", Some(cwd)), "/");
        assert_eq!(absolute(".", Some(cwd)), ".");
    }

    #[test]
    fn the_list_of_candidates_starts_with_the_variables_that_are_set() {
        let vars = |name: &str| match name {
            "TMPDIR" => Some("/custom".to_owned()),
            "TEMP" => Some(String::new()),
            "TMP" => Some("/other".to_owned()),
            _ => None,
        };
        let list = candidates(&vars, Some(PathBuf::from("/here")));
        if cfg!(windows) {
            return;
        }
        assert_eq!(
            list,
            ["/custom", "/other", "/tmp", "/var/tmp", "/usr/tmp", "/here"]
        );
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_skipped_and_the_failure_lists_them_all() {
        let missing = vec!["/definitely/not/here".to_owned()];
        let error = first_writable(&missing, None).expect_err("no folder");
        assert_eq!(
            error.to_string(),
            "FileNotFoundError: [Errno 2] No usable temporary directory found in ['/definitely/not/here']"
        );
        let mixed = vec![
            "/definitely/not/here".to_owned(),
            std::env::temp_dir().to_string_lossy().into_owned(),
        ];
        assert!(first_writable(&mixed, None).is_ok());
    }
}
