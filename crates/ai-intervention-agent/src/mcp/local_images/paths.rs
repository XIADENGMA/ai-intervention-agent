//! Paths: what a reference can mean, where it points, and whether that place is allowed.
//!
//! This is `file_uri_to_path`, `_spellings`, `_local_spellings`, `_realpath`, `_is_inside`,
//! `_candidate_paths`, `_locate` and `resolve_allowed_dirs` of `local_images.py`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Reason;
use super::places::{NoTempDir, Places};
use super::text::unquote;
use crate::config::dirs::{AUTO_TOKEN, expand_user, normalize_image_dirs};
use crate::config::paths::{Platform, is_absent, join_path, normalize_path, path_is_dir};
use crate::pycompat::strip;
use crate::web::urlsplit::urlsplit;

/// The longest spelling of a reference that is tried as a path.
pub const MAX_DEST_CHARS: usize = 2048;

/// `Path(text)` for the text of a path on `platform`, printed back: the spelling of `pathlib`.
///
/// Python gives a `PurePosixPath` or a `PureWindowsPath`. The first drops `.` parts and repeated
/// slashes, and keeps two leading slashes. The second also turns `/` into `\` and reads a drive
/// or a share name before the first separator.
pub fn path_text(text: &str, platform: Platform) -> String {
    if platform == Platform::Windows {
        return windows_text(text);
    }
    normalize_path(Path::new(text))
        .to_string_lossy()
        .into_owned()
}

/// `str(PureWindowsPath(text))`, written after `ntpath.splitroot` and `PurePath._parse_path`.
fn windows_text(text: &str) -> String {
    if text.is_empty() {
        return ".".to_owned();
    }
    let path = text.replace('/', "\\");
    let chars: Vec<char> = path.chars().collect();
    let separator = |index: usize| chars.get(index) == Some(&'\\');
    let (mut drive, mut root, rest): (String, String, String) = if separator(0) {
        if separator(1) {
            // A share, `\\server\share\...`, or a device, `\\.\name\...`.
            let upper: String = chars.iter().take(8).collect::<String>().to_uppercase();
            let start = if upper == "\\\\?\\UNC\\" { 8 } else { 2 };
            let first = (start..chars.len()).find(|&index| separator(index));
            let second = first.and_then(|first| (first + 1..chars.len()).find(|&i| separator(i)));
            match second {
                Some(second) => (
                    chars[..second].iter().collect(),
                    "\\".to_owned(),
                    chars[second + 1..].iter().collect(),
                ),
                None => (path.clone(), String::new(), String::new()),
            }
        } else {
            (String::new(), "\\".to_owned(), chars[1..].iter().collect())
        }
    } else if chars.get(1) == Some(&':') {
        if separator(2) {
            (
                chars[..2].iter().collect(),
                "\\".to_owned(),
                chars[3..].iter().collect(),
            )
        } else {
            (
                chars[..2].iter().collect(),
                String::new(),
                chars[2..].iter().collect(),
            )
        }
    } else {
        (String::new(), String::new(), path.clone())
    };
    if root.is_empty() && drive.starts_with('\\') && !drive.ends_with('\\') {
        let parts: Vec<&str> = drive.split('\\').collect();
        if (parts.len() == 4 && !"?.".contains(parts[2])) || parts.len() == 6 {
            root = "\\".to_owned();
        }
    }
    let mut tail: Vec<&str> = rest
        .split('\\')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if drive.is_empty() && root.is_empty() {
        let first_has_drive = tail
            .first()
            .is_some_and(|first| first.chars().nth(1) == Some(':'));
        if first_has_drive {
            tail.insert(0, ".");
        }
    }
    drive.push_str(&root);
    drive.push_str(&tail.join("\\"));
    if drive.is_empty() {
        ".".to_owned()
    } else {
        drive
    }
}

/// `file_uri_to_path` as the text of the path on `platform`, or `None` when the URI is not a local
/// file. Only the host name `localhost` or none is local. On Windows `/C:/x` is `C:\x`.
pub fn file_uri_text(uri: &str, platform: Platform) -> Option<String> {
    let parts = urlsplit(uri).ok()?;
    if parts.scheme.to_lowercase() != "file" || !matches!(parts.netloc.as_str(), "" | "localhost") {
        return None;
    }
    let mut path = unquote(&parts.path);
    if platform == Platform::Windows {
        let mut chars = path.chars();
        let drive_after_slash = chars.next() == Some('/')
            && chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.next() == Some(':');
        if drive_after_slash {
            path.remove(0);
        }
    }
    if path.is_empty() || path.contains('\0') {
        return None;
    }
    Some(path_text(&path, platform))
}

/// `file_uri_to_path(uri)`: the path of a `file:` URI as MCP clients send it in their roots.
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    file_uri_text(uri, Platform::current()).map(PathBuf::from)
}

/// `_spellings(text)`: the text, the text without its query and fragment, and each of them with
/// its percent escapes decoded. In that order, without repeats.
pub fn spellings(text: &str) -> Vec<String> {
    let mut found = vec![text.to_owned()];
    let before_fragment = text.split('#').next().unwrap_or(text);
    let trimmed = before_fragment.split('?').next().unwrap_or(before_fragment);
    if !trimmed.is_empty() && trimmed != text {
        found.push(trimmed.to_owned());
    }
    for spelling in found.clone() {
        let decoded = unquote(&spelling);
        if !found.contains(&decoded) {
            found.push(decoded);
        }
    }
    found
}

fn has_scheme(text: &str) -> Option<&str> {
    let mut chars = text.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    for (index, c) in chars {
        if c == ':' {
            return Some(&text[..index]);
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return None;
        }
    }
    None
}

fn has_drive(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.next() == Some(':')
        && matches!(chars.next(), Some('\\' | '/'))
}

/// `_local_spellings(dest)`: the paths that a destination can mean, or `None` when it is not a
/// local file: an empty text, an anchor, a URL with a host, any scheme but `file`.
pub fn local_spellings(dest: &str) -> Option<Vec<String>> {
    let text = strip(dest);
    if text.is_empty() || text.starts_with('#') || text.starts_with("//") {
        return None;
    }
    if has_drive(text) {
        return Some(spellings(text));
    }
    let Some(scheme) = has_scheme(text) else {
        return Some(spellings(text));
    };
    if scheme.to_lowercase() != "file" {
        return None;
    }
    Some(
        file_uri_to_path(text)
            .map_or_else(Vec::new, |path| vec![path.to_string_lossy().into_owned()]),
    )
}

/// `os.path.realpath(path)` of a path, or `None` where Python raises `OSError` or `ValueError`.
///
/// Every part is looked at with `lstat`. A link is followed by `readlink`, a part that cannot be
/// examined stays as it is, and a loop of links stays where it closed. That is the algorithm of
/// `posixpath.realpath` with `strict` off, which never fails on a missing file.
#[cfg(unix)]
pub fn real_path(path: &Path) -> Option<PathBuf> {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    /// An entry of the stack of parts that are left, or the mark for a link that is done.
    enum Item {
        Part(Vec<u8>),
        Done,
    }

    let filename = path.as_os_str().as_bytes();
    if filename.contains(&0) {
        return None;
    }
    let mut rest: Vec<Item> = filename
        .split(|&byte| byte == b'/')
        .rev()
        .map(|part| Item::Part(part.to_vec()))
        .collect();
    let mut part_count = rest.len();
    let mut resolved: Vec<u8> = if filename.first() == Some(&b'/') {
        b"/".to_vec()
    } else {
        std::env::current_dir().ok()?.into_os_string().into_vec()
    };
    let mut seen: HashMap<Vec<u8>, Option<Vec<u8>>> = HashMap::new();

    while part_count > 0 {
        let Some(item) = rest.pop() else { break };
        let name = match item {
            Item::Done => {
                if let Some(Item::Part(link)) = rest.pop() {
                    seen.insert(link, Some(resolved.clone()));
                }
                continue;
            }
            Item::Part(name) => name,
        };
        part_count -= 1;
        if name.is_empty() || name == b"." {
            continue;
        }
        if name == b".." {
            let cut = resolved.iter().rposition(|&byte| byte == b'/').unwrap_or(0);
            resolved.truncate(cut);
            if resolved.is_empty() {
                resolved.push(b'/');
            }
            continue;
        }
        let mut next = resolved.clone();
        if resolved != b"/" {
            next.push(b'/');
        }
        next.extend_from_slice(&name);
        let location = PathBuf::from(OsString::from_vec(next.clone()));
        let Ok(meta) = fs::symlink_metadata(&location) else {
            resolved = next;
            continue;
        };
        if !meta.file_type().is_symlink() {
            resolved = next;
            continue;
        }
        if let Some(known) = seen.get(&next) {
            resolved = known.clone().unwrap_or(next);
            continue;
        }
        let Ok(target) = fs::read_link(&location) else {
            resolved = next;
            continue;
        };
        let target = target.into_os_string().into_vec();
        if target.first() == Some(&b'/') {
            resolved = b"/".to_vec();
        }
        seen.insert(next.clone(), None);
        rest.push(Item::Part(next));
        rest.push(Item::Done);
        let parts: Vec<&[u8]> = target.split(|&byte| byte == b'/').collect();
        part_count += parts.len();
        rest.extend(
            parts
                .into_iter()
                .rev()
                .map(|part| Item::Part(part.to_vec())),
        );
    }
    Some(PathBuf::from(OsString::from_vec(resolved)))
}

/// `os.path.realpath(path)` on Windows, approximated: the longest part that exists is resolved by
/// the system and the missing rest is appended as it is. The result has no `\\?\` prefix. This is
/// not tested on Windows.
#[cfg(not(unix))]
pub fn real_path(path: &Path) -> Option<PathBuf> {
    if path.to_string_lossy().contains('\0') {
        return None;
    }
    let absolute = std::path::absolute(path).ok()?;
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut existing = absolute.as_path();
    loop {
        if let Ok(real) = fs::canonicalize(existing) {
            let text = real.to_string_lossy().into_owned();
            let plain = text
                .strip_prefix("\\\\?\\UNC\\")
                .map(|rest| format!("\\\\{rest}"))
                .or_else(|| text.strip_prefix("\\\\?\\").map(str::to_owned))
                .unwrap_or(text);
            let mut result = PathBuf::from(plain);
            for part in missing.iter().rev() {
                result.push(part);
            }
            return Some(normalize_path(&result));
        }
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            return Some(absolute);
        };
        missing.push(name.to_owned());
        existing = parent;
    }
}

/// `os.path.normcase(text)`: the key under which two spellings of a file name are the same.
pub fn normcase(text: &str) -> String {
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.to_owned()
    }
}

fn same_file(first: &Path, second: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (fs::metadata(first), fs::metadata(second)) {
            (Ok(one), Ok(two)) => one.dev() == two.dev() && one.ino() == two.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        match (fs::canonicalize(first), fs::canonicalize(second)) {
            (Ok(one), Ok(two)) => one == two,
            _ => false,
        }
    }
}

/// `_is_inside(path, root)`: `root` is the path or one of its parents, by name or by identity.
/// The identity check lets a link that leads to the root count, and it ignores a parent that
/// cannot be examined.
pub fn is_inside(path: &Path, root: &Path) -> bool {
    path.ancestors()
        .any(|candidate| candidate == root || same_file(candidate, root))
}

/// `Path.is_file()`. An error that only says there is no file gives `false`, and any other error
/// is returned, which is the rule of `pathlib`.
fn is_file(path: &Path) -> std::io::Result<bool> {
    match fs::metadata(path) {
        Ok(meta) => Ok(meta.is_file()),
        Err(error) if is_absent(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// `Path.is_dir()` with the same rule for errors.
fn is_dir(path: &Path) -> std::io::Result<bool> {
    path_is_dir(path)
}

/// `_candidate_paths(spelling, roots)`: the paths to try for one spelling. `~` is the home.
fn candidate_paths(spelling: &str, roots: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf> {
    if spelling == "~" || spelling.starts_with("~/") || spelling.starts_with("~\\") {
        return home.map_or_else(Vec::new, |home| {
            vec![join_path(home, spelling.get(2..).unwrap_or(""))]
        });
    }
    if spelling.starts_with('~') {
        return Vec::new();
    }
    let path = normalize_path(Path::new(spelling));
    if path.is_absolute() {
        return vec![path];
    }
    roots
        .iter()
        .map(|root| join_path(root, &path.to_string_lossy()))
        .collect()
}

/// `_locate(spellings, roots)`: the first spelling that names a file inside an allowed folder.
///
/// The reason for the refusal is `Outside` only when every path that exists leads out of the
/// allowed folders and none leads to a missing file inside them.
pub fn locate(
    spellings: &[String],
    roots: &[PathBuf],
    home: Option<&Path>,
) -> Result<PathBuf, Reason> {
    if spellings.is_empty() {
        return Err(Reason::Outside);
    }
    let mut inside_missing = false;
    let mut outside = false;
    for spelling in spellings {
        if spelling.starts_with("\\\\") || spelling.starts_with("//") {
            outside = true;
            continue;
        }
        if spelling.is_empty()
            || spelling.contains('\0')
            || spelling.chars().count() > MAX_DEST_CHARS
        {
            continue;
        }
        for path in candidate_paths(spelling, roots, home) {
            let Some(real) = real_path(&path) else {
                continue;
            };
            if !roots.iter().any(|root| is_inside(&real, root)) {
                outside = true;
                continue;
            }
            match is_file(&real) {
                Ok(true) => return Ok(real),
                Ok(false) => {}
                Err(_) => continue,
            }
            inside_missing = true;
        }
    }
    Err(if outside && !inside_missing {
        Reason::Outside
    } else {
        Reason::NotFound
    })
}

/// `resolve_allowed_dirs(setting, client_roots)`: the folders a prompt may read from.
///
/// `"auto"` stands for the workspace folders of the client (the working directory when it has
/// none and that is neither a filesystem root nor the home) and the temporary folders. Any other
/// entry is a folder with `~` expanded, read from the working directory when it is relative.
/// Folders that do not exist and filesystem roots are left out, and so are repeats.
pub fn resolve_allowed_dirs(
    setting: &Value,
    client_roots: &[PathBuf],
    places: &dyn Places,
) -> Result<Vec<PathBuf>, NoTempDir> {
    let home = places.home();
    let cwd = places.cwd();

    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut auto_expanded = false;
    for entry in normalize_image_dirs(setting) {
        if entry.to_lowercase() == AUTO_TOKEN {
            if auto_expanded {
                continue;
            }
            auto_expanded = true;
            candidates.extend(client_roots.iter().cloned());
            if let Some(cwd) = &cwd
                && client_roots.is_empty()
                && cwd.parent().is_some()
                && Some(cwd) != home.as_ref()
            {
                candidates.push(cwd.clone());
            }
            candidates.extend(places.temp_dirs()?);
            continue;
        }
        let Some(path) = expand_user(&entry, home.as_deref()) else {
            continue;
        };
        if path.is_absolute() {
            candidates.push(path);
        } else if let Some(cwd) = &cwd {
            candidates.push(join_path(cwd, &path.to_string_lossy()));
        }
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for candidate in candidates {
        let Some(real) = real_path(&candidate) else {
            continue;
        };
        if real.parent().is_none() {
            continue;
        }
        if !is_dir(&real).unwrap_or(false) {
            continue;
        }
        if !seen.insert(normcase(&real.to_string_lossy())) {
            continue;
        }
        roots.push(real);
    }
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_path_is_read_as_python_reads_it() {
        let table = [
            ("C:/Users/me/proj", "C:\\Users\\me\\proj"),
            ("c:\\a\\\\b\\.\\c\\", "c:\\a\\b\\c"),
            ("C:rel/x", "C:rel\\x"),
            ("/home/me", "\\home\\me"),
            ("//server/share/dir/", "\\\\server\\share\\dir"),
            ("//server/share", "\\\\server\\share\\"),
            ("//server", "\\\\server"),
            ("", "."),
            ("./a/../b", "a\\..\\b"),
            ("./C:x", ".\\C:x"),
        ];
        for (input, want) in table {
            assert_eq!(windows_text(input), want, "input {input:?}");
        }
    }

    #[test]
    fn a_uri_is_local_with_no_host_or_with_localhost() {
        let posix = |uri| file_uri_text(uri, Platform::Linux);
        assert_eq!(posix("file:///a/b%20c"), Some("/a/b c".to_owned()));
        assert_eq!(posix("file://localhost/a"), Some("/a".to_owned()));
        assert_eq!(posix("file://LOCALHOST/a"), None);
        assert_eq!(posix("file://host/a"), None);
        assert_eq!(posix("FILE:///a//b/./c/"), Some("/a/b/c".to_owned()));
        assert_eq!(posix("file:///"), Some("/".to_owned()));
        assert_eq!(posix("file:"), None);
        assert_eq!(posix("file:///a%00b"), None);
        assert_eq!(posix("http:///a"), None);
        let windows = |uri| file_uri_text(uri, Platform::Windows);
        assert_eq!(
            windows("file:///C:/Users/me"),
            Some("C:\\Users\\me".to_owned())
        );
        assert_eq!(windows("file:///home/me"), Some("\\home\\me".to_owned()));
    }

    #[test]
    fn the_spellings_of_a_destination_come_in_the_order_of_the_original() {
        assert_eq!(spellings("a.png"), ["a.png"]);
        assert_eq!(
            spellings("a%20b.png?x=1#f"),
            ["a%20b.png?x=1#f", "a%20b.png", "a b.png?x=1#f", "a b.png"]
        );
        assert_eq!(local_spellings("  #frag"), None);
        assert_eq!(local_spellings("//host/x.png"), None);
        assert_eq!(local_spellings("https://x/y.png"), None);
        assert_eq!(local_spellings("data:image/png;base64,AAAA"), None);
        assert_eq!(
            local_spellings("C:\\x.png"),
            Some(vec!["C:\\x.png".to_owned()])
        );
        assert_eq!(local_spellings("C:x.png"), None);
        assert_eq!(
            local_spellings("img/a.png"),
            Some(vec!["img/a.png".to_owned()])
        );
    }
}
