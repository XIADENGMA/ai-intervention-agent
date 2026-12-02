//! The `pathlib` calls that the config-file routes make on a path from the client:
//! `Path(text).expanduser().resolve()` and `Path(text).name`.
//!
//! `resolve()` is `os.path.realpath` of CPython 3.13, and it is not `fs::canonicalize`. A part
//! that does not exist does not stop it: the rest of the path is kept, and a `..` after such a
//! part removes it. That matters here because the answer is compared with the allow-list as
//! text.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::config::env::Env;
use crate::config::paths::{Platform, home_dir, user_home_of};

/// Why a path could not be resolved. The route answers all of them with the same text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// `ValueError: embedded null byte`.
    #[error("embedded null byte")]
    EmbeddedNul,
    /// `RuntimeError: Could not determine home directory.`
    #[error("Could not determine home directory.")]
    NoHomeDirectory,
    /// `os.getcwd()` failed: the working directory was removed.
    #[error("the working directory does not exist")]
    NoWorkingDirectory,
}

fn has_drive(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic()
}

/// `Path(text).expanduser()` as text. Only a leading `~` or `~user` in a relative path is
/// replaced, and only in its first part. A name that has no home directory is an error, where
/// `os.path.expanduser` would leave the text alone.
pub fn expanduser(text: &str, env: &dyn Env, platform: Platform) -> Result<String, PathError> {
    let windows = platform == Platform::Windows;
    let separator = |c: char| c == '/' || (windows && c == '\\');
    if text.starts_with(separator) || (windows && has_drive(text)) {
        return Ok(text.to_owned());
    }
    // `pathlib` drops empty parts and `.` before it looks at the first one.
    let mut parts = text
        .split(separator)
        .filter(|part| !part.is_empty() && *part != ".");
    let Some(first) = parts.next().filter(|part| part.starts_with('~')) else {
        return Ok(text.to_owned());
    };
    let name = &first[1..];
    let home = if name.is_empty() {
        home_dir(env, platform)
    } else {
        user_home_of(name)
    };
    let home = home
        .map(|path| path.to_string_lossy().into_owned())
        .filter(|home| !home.starts_with('~'))
        .ok_or(PathError::NoHomeDirectory)?;
    let rest: Vec<&str> = parts.collect();
    if rest.is_empty() {
        Ok(home)
    } else {
        Ok(format!("{home}/{}", rest.join("/")))
    }
}

/// An entry of the stack that `realpath` works through.
enum Frame {
    /// A part of the path that was not looked at yet.
    Part(String),
    /// The target of the symbolic link below it is resolved.
    Resolved,
}

/// `os.path.realpath(filename)` on a POSIX system, in the shape of the CPython 3.13 code.
fn realpath_posix(filename: &str, cwd: Option<&Path>) -> Result<String, PathError> {
    let mut rest: Vec<Frame> = filename
        .split('/')
        .rev()
        .map(|part| Frame::Part(part.to_owned()))
        .collect();
    // The parts that are left, without the markers.
    let mut part_count = rest.len();
    let mut path = if filename.starts_with('/') {
        "/".to_owned()
    } else {
        cwd.ok_or(PathError::NoWorkingDirectory)?
            .to_string_lossy()
            .into_owned()
    };
    // A link that is being resolved holds `None`, so that a loop is seen when it comes back.
    let mut seen: HashMap<String, Option<String>> = HashMap::new();

    while part_count > 0 {
        let Some(frame) = rest.pop() else { break };
        let name = match frame {
            Frame::Resolved => {
                if let Some(Frame::Part(link)) = rest.pop() {
                    seen.insert(link, Some(path.clone()));
                }
                continue;
            }
            Frame::Part(name) => name,
        };
        part_count -= 1;
        if name.is_empty() || name == "." {
            continue;
        }
        if name == ".." {
            path = match path.rfind('/') {
                Some(at) if at > 0 => path[..at].to_owned(),
                _ => "/".to_owned(),
            };
            continue;
        }
        // `os.lstat` raises `ValueError` for a NUL, and `realpath` does not catch it.
        if name.contains('\0') {
            return Err(PathError::EmbeddedNul);
        }
        let next = if path == "/" {
            format!("/{name}")
        } else {
            format!("{path}/{name}")
        };
        // An error from the file system only says that the part cannot be followed. The part
        // stays in the path as it is.
        let is_link = fs::symlink_metadata(&next).is_ok_and(|meta| meta.file_type().is_symlink());
        if !is_link {
            path = next;
            continue;
        }
        if let Some(known) = seen.get(&next) {
            path = known.clone().unwrap_or(next);
            continue;
        }
        let Ok(target) = fs::read_link(&next) else {
            path = next;
            continue;
        };
        let target = target.to_string_lossy().into_owned();
        if target.starts_with('/') {
            path = "/".to_owned();
        }
        seen.insert(next.clone(), None);
        rest.push(Frame::Part(next));
        rest.push(Frame::Resolved);
        let parts: Vec<&str> = target.split('/').collect();
        part_count += parts.len();
        rest.extend(parts.into_iter().rev().map(|p| Frame::Part(p.to_owned())));
    }
    Ok(path)
}

/// A stand-in for `ntpath.realpath`: the existing part of the path is made canonical by the
/// system and the missing tail is kept. It is not the Windows algorithm of Python, which is not
/// ported.
fn realpath_windows(filename: &str, cwd: Option<&Path>) -> Result<String, PathError> {
    if filename.contains('\0') {
        return Err(PathError::EmbeddedNul);
    }
    let given = Path::new(filename);
    let absolute = if given.is_absolute() {
        given.to_path_buf()
    } else {
        cwd.ok_or(PathError::NoWorkingDirectory)?.join(given)
    };
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut head = absolute.as_path();
    let base = loop {
        if let Ok(real) = fs::canonicalize(head) {
            break real;
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name.to_owned());
                head = parent;
            }
            _ => break head.to_path_buf(),
        }
    };
    let joined = missing.iter().rev().fold(base, |acc, part| acc.join(part));
    let text = joined.to_string_lossy();
    // The system spells a path with the `\\?\` prefix. Python does not.
    Ok(text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned())
}

/// `Path(text).resolve()`: the absolute path with the links followed as far as they exist.
/// `cwd` is the working directory, and `None` when it no longer exists.
pub fn resolve(text: &str, cwd: Option<&Path>, platform: Platform) -> Result<String, PathError> {
    if platform == Platform::Windows {
        realpath_windows(text, cwd)
    } else {
        realpath_posix(text, cwd)
    }
}

/// `Path(text).expanduser().resolve()`, the two calls that the route makes on the client's
/// path.
pub fn expand_and_resolve(
    text: &str,
    env: &dyn Env,
    platform: Platform,
    cwd: Option<&Path>,
) -> Result<String, PathError> {
    resolve(&expanduser(text, env, platform)?, cwd, platform)
}

/// `ntpath.splitroot`, as the byte offset where the drive and the root end together. A drive is
/// `X:` for any character `X`, or a UNC share `\\server\share`, or a device `\\.\name`. The root
/// is the one separator after it.
pub(crate) fn windows_root_end(text: &str) -> usize {
    // Python counts characters, so the offsets are found by character and turned into bytes.
    let chars: Vec<(usize, char)> = text
        .char_indices()
        .map(|(at, c)| (at, if c == '/' { '\\' } else { c }))
        .collect();
    let char_at = |n: usize| chars.get(n).map(|(_, c)| *c);
    let byte_at = |n: usize| chars.get(n).map_or(text.len(), |(at, _)| *at);
    let find_from = |from: usize| (from..chars.len()).find(|n| chars[*n].1 == '\\');

    if char_at(0) == Some('\\') {
        if char_at(1) != Some('\\') {
            // A root without a drive: `\Windows`.
            return byte_at(1);
        }
        let unc_prefix: String = chars.iter().take(8).map(|(_, c)| *c).collect();
        let start = if unc_prefix.to_uppercase() == "\\\\?\\UNC\\" {
            8
        } else {
            2
        };
        let Some(server_end) = find_from(start) else {
            return text.len();
        };
        let Some(share_end) = find_from(server_end + 1) else {
            return text.len();
        };
        return byte_at(share_end + 1);
    }
    if char_at(1) == Some(':') {
        // `X:\Windows` has a root. `X:Windows` has none.
        return byte_at(if char_at(2) == Some('\\') { 3 } else { 2 });
    }
    0
}

/// `Path(text).name`: the last part of the path, with no drive and no root. Empty and `.` parts
/// do not count.
pub fn name(text: &str, platform: Platform) -> &str {
    let windows = platform == Platform::Windows;
    let rest = if windows {
        &text[windows_root_end(text)..]
    } else {
        text
    };
    rest.split(|c: char| c == '/' || (windows && c == '\\'))
        .rfind(|part| !part.is_empty() && *part != ".")
        .unwrap_or("")
}

/// `left == right` for two `Path` values that `resolve()` made. A POSIX path compares as text.
/// A Windows path ignores case, because `PureWindowsPath` compares the lower-cased text.
pub fn same_path(left: &str, right: &str, platform: Platform) -> bool {
    if platform == Platform::Windows {
        left.to_lowercase() == right.to_lowercase()
    } else {
        left == right
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::*;
    use crate::config::env::MapEnv;

    fn root() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("temp dir");
        let real = fs::canonicalize(dir.path()).expect("canonical root");
        (dir, real)
    }

    fn resolved(text: &str, cwd: &Path) -> Result<String, PathError> {
        resolve(text, Some(cwd), Platform::Linux)
    }

    #[test]
    fn a_missing_part_is_kept_and_a_dot_dot_removes_it() {
        let (_dir, root) = root();
        let base = root.to_string_lossy();
        assert_eq!(
            resolved(&format!("{base}/nothing/../config.toml"), &root),
            Ok(format!("{base}/config.toml"))
        );
        assert_eq!(resolved("a/./b//c/..", &root), Ok(format!("{base}/a/b")));
        assert_eq!(resolved("/..", &root), Ok("/".to_owned()));
    }

    #[test]
    fn a_dot_dot_after_a_file_removes_the_file() {
        let (_dir, root) = root();
        fs::write(root.join("config.toml"), "").expect("write");
        let base = root.to_string_lossy();
        // A file is no directory, yet Python keeps going lexically. `canonicalize` fails here.
        assert_eq!(
            resolved(&format!("{base}/config.toml/../config.toml"), &root),
            Ok(format!("{base}/config.toml"))
        );
    }

    #[test]
    fn links_are_followed_and_a_loop_is_kept_as_it_is() {
        let (_dir, root) = root();
        fs::create_dir(root.join("real")).expect("dir");
        symlink(root.join("real"), root.join("link")).expect("link");
        symlink("link/nothing", root.join("dangling")).expect("link");
        symlink("loop", root.join("loop")).expect("link");
        let base = root.to_string_lossy();
        assert_eq!(
            resolved(&format!("{base}/link/x"), &root),
            Ok(format!("{base}/real/x"))
        );
        assert_eq!(
            resolved(&format!("{base}/dangling"), &root),
            Ok(format!("{base}/real/nothing"))
        );
        assert_eq!(
            resolved(&format!("{base}/loop/x"), &root),
            Ok(format!("{base}/loop/x"))
        );
    }

    #[test]
    fn a_nul_is_an_error_and_a_missing_working_directory_too() {
        let (_dir, root) = root();
        assert_eq!(
            resolved("/tmp/with\0null", &root),
            Err(PathError::EmbeddedNul)
        );
        assert_eq!(
            resolve("relative", None, Platform::Linux),
            Err(PathError::NoWorkingDirectory)
        );
        // An absolute path does not need the working directory.
        assert_eq!(resolve("/a", None, Platform::Linux), Ok("/a".to_owned()));
    }

    #[test]
    fn a_tilde_in_the_first_part_is_the_home_directory() {
        let env = MapEnv::new([("HOME", "/home/me/")]);
        let expand = |text| expanduser(text, &env, Platform::Linux);
        assert_eq!(expand("~"), Ok("/home/me".to_owned()));
        assert_eq!(expand("~/a/b"), Ok("/home/me/a/b".to_owned()));
        assert_eq!(expand("./~/a"), Ok("/home/me/a".to_owned()));
        assert_eq!(expand("/~/a"), Ok("/~/a".to_owned()));
        assert_eq!(expand("a/~"), Ok("a/~".to_owned()));
        assert_eq!(
            expand("~no-such-user-here/a"),
            Err(PathError::NoHomeDirectory)
        );
        let broken = MapEnv::new([("HOME", "~elsewhere")]);
        assert_eq!(
            expanduser("~", &broken, Platform::Linux),
            Err(PathError::NoHomeDirectory)
        );
    }

    #[test]
    fn the_name_is_the_last_part() {
        assert_eq!(name("/usr/bin/true", Platform::Linux), "true");
        assert_eq!(name("/usr/bin/", Platform::Linux), "bin");
        assert_eq!(name("/", Platform::Linux), "");
        assert_eq!(name("", Platform::Linux), "");
        assert_eq!(name("C:\\tools\\Code.CMD", Platform::Windows), "Code.CMD");
    }

    #[test]
    fn the_windows_stand_in_keeps_the_missing_tail() {
        let (_dir, root) = root();
        let base = root.to_string_lossy();
        assert_eq!(
            realpath_windows(&format!("{base}/missing/file"), Some(&root)),
            Ok(format!("{base}/missing/file"))
        );
    }
}
