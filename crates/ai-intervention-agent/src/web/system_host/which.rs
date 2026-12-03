//! `shutil.which`: the file that a command name stands for.
//!
//! The editor and the system opener are found with it. The port follows `shutil.which` of
//! CPython 3.13 with the default mode, which asks for an existing file that the user may execute
//! and that is not a directory.
//!
//! `platform` picks the rules: the search path separator, the default search path, and the
//! extensions of Windows. Paths are always built with the separator of the host, so the rules of
//! one system can be tried on the files of another.

use std::fs;
use std::path::{MAIN_SEPARATOR, Path};

use super::pathlib::windows_root_end;
use crate::config::env::Env;
use crate::config::paths::Platform;

/// `shutil._WIN_DEFAULT_PATHEXT`.
const WIN_DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC";

/// `os.pathsep`.
fn path_separator(platform: Platform) -> char {
    if platform == Platform::Windows {
        ';'
    } else {
        ':'
    }
}

/// What `which` searches when `PATH` is not set: `os.confstr("CS_PATH")`, or `os.defpath` where
/// there is no `confstr`.
fn default_path(platform: Platform) -> &'static str {
    match platform {
        Platform::MacOs => "/usr/bin:/bin:/usr/sbin:/sbin",
        Platform::Linux => "/bin:/usr/bin",
        Platform::Windows => ".;C:\\bin",
    }
}

/// `os.path.split`: the directory part and the name. On POSIX a directory part that is only
/// separators is a root and stays whole, and any other loses the separators in front of the
/// name. On Windows the drive and the root are cut off first and always stay whole, the
/// separators after them are removed, and `/` is a separator too.
pub fn split(cmd: &str, platform: Platform) -> (&str, &str) {
    let windows = platform == Platform::Windows;
    let separator = |c: char| c == '/' || (windows && c == '\\');
    let root_end = if windows { windows_root_end(cmd) } else { 0 };
    let rest = &cmd[root_end..];
    let cut = rest.rfind(separator).map_or(0, |at| at + 1);
    let directory = &rest[..cut];
    let trimmed = directory.trim_end_matches(separator);
    let kept = if windows || !trimmed.is_empty() {
        trimmed.len()
    } else {
        directory.len()
    };
    (&cmd[..root_end + kept], &rest[cut..])
}

/// `os.path.join(dir, name)` for a name without a directory part.
fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        return name.to_owned();
    }
    let rooted = dir.ends_with(['/', MAIN_SEPARATOR]) || (cfg!(windows) && dir.ends_with(':'));
    if rooted {
        format!("{dir}{name}")
    } else {
        format!("{dir}{MAIN_SEPARATOR}{name}")
    }
}

/// May the user execute the file? `os.access(path, os.X_OK)`: the real user, the mode bits and
/// the ACLs, as the system decides. Windows has no execute bit.
fn may_execute(path: &Path) -> bool {
    #[cfg(unix)]
    {
        rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

/// `shutil._access_check(path, F_OK | X_OK)`: it exists, the user may execute it, and it is not
/// a directory. Every error is a no, including a name that holds a NUL.
///
/// A relative `candidate` is looked up in `cwd`. Python looks it up in the working directory of
/// the process, and the caller passes that directory unless a test chose another.
fn usable(candidate: &str, cwd: Option<&Path>) -> bool {
    let given = Path::new(candidate);
    let path = match cwd {
        Some(cwd) if given.is_relative() => cwd.join(given),
        _ => given.to_path_buf(),
    };
    match fs::metadata(&path) {
        Ok(meta) => !meta.is_dir() && may_execute(&path),
        Err(_) => false,
    }
}

/// The file names to try in each directory: the name, or on Windows the name with each
/// extension of `PATHEXT`, and the bare name first when it ends with one of them.
fn candidates(name: &str, env: &dyn Env, platform: Platform) -> Vec<String> {
    if platform != Platform::Windows {
        return vec![name.to_owned()];
    }
    let source = env
        .var("PATHEXT")
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| WIN_DEFAULT_PATHEXT.to_owned());
    let extensions: Vec<&str> = source
        .split(';')
        .filter(|ext| !ext.is_empty())
        .map(|ext| ext.trim_end_matches('.'))
        .collect();
    let mut files: Vec<String> = extensions
        .iter()
        .map(|ext| format!("{name}{ext}"))
        .collect();
    let upper = name.to_uppercase();
    if extensions
        .iter()
        .any(|ext| upper.ends_with(&ext.to_uppercase()))
    {
        files.insert(0, name.to_owned());
    }
    files
}

/// `shutil.which(cmd, path=path)`. With no `path` the `PATH` of `env` is searched. A command
/// with a directory part is looked up where it says, and `PATH` is not read.
///
/// The answer is the string that Python builds, `dir/name`. A relative one is relative to `cwd`.
pub fn which(
    cmd: &str,
    path: Option<&str>,
    env: &dyn Env,
    platform: Platform,
    cwd: Option<&Path>,
) -> Option<String> {
    let (dirname, name) = split(cmd, platform);
    let directories: Vec<String> = if dirname.is_empty() {
        let searched = match path {
            Some(given) => given.to_owned(),
            None => env
                .var("PATH")
                .unwrap_or_else(|| default_path(platform).to_owned()),
        };
        // `PATH=''` matches nothing, while `PATH=':'` looks in the current directory.
        if searched.is_empty() {
            return None;
        }
        let mut listed: Vec<String> = searched
            .split(path_separator(platform))
            .map(str::to_owned)
            .collect();
        // `NeedCurrentDirectoryForExePath`: Windows looks in the current directory first, unless
        // this variable is set.
        if platform == Platform::Windows && env.var("NoDefaultCurrentDirectoryInExePath").is_none()
        {
            listed.insert(0, ".".to_owned());
        }
        listed
    } else {
        vec![dirname.to_owned()]
    };
    let files = candidates(name, env, platform);

    // Python skips a directory it has searched already. The first hit wins either way, so the
    // answer is the same without the bookkeeping.
    directories
        .iter()
        .flat_map(|dir| files.iter().map(move |file| join(dir, file)))
        .find(|candidate| usable(candidate, cwd))
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::*;
    use crate::config::env::MapEnv;

    fn script(dir: &Path, name: &str, mode: u32) -> String {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").expect("write the file");
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("set the mode");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn the_first_executable_file_on_the_path_wins() {
        let first = tempfile::tempdir().expect("temp dir");
        let second = tempfile::tempdir().expect("temp dir");
        script(first.path(), "tool", 0o644);
        let found = script(second.path(), "tool", 0o755);
        let search = format!("{}:{}", first.path().display(), second.path().display());
        let env = MapEnv::default();
        assert_eq!(
            which("tool", Some(&search), &env, Platform::Linux, None),
            Some(found)
        );
    }

    #[test]
    fn a_directory_is_not_a_command() {
        let root = tempfile::tempdir().expect("temp dir");
        fs::create_dir(root.path().join("tool")).expect("make the directory");
        let search = root.path().to_string_lossy().into_owned();
        let env = MapEnv::default();
        assert_eq!(
            which("tool", Some(&search), &env, Platform::Linux, None),
            None
        );
    }

    #[test]
    fn an_empty_path_matches_nothing() {
        let env = MapEnv::new([("PATH", "")]);
        assert_eq!(which("sh", None, &env, Platform::Linux, None), None);
    }

    #[test]
    fn a_command_with_a_directory_part_ignores_the_path() {
        let root = tempfile::tempdir().expect("temp dir");
        let tool = script(root.path(), "tool", 0o755);
        let env = MapEnv::new([("PATH", "/nonexistent")]);
        assert_eq!(which(&tool, None, &env, Platform::Linux, None), Some(tool));
    }

    #[test]
    fn a_relative_directory_is_looked_up_in_the_working_directory() {
        let root = tempfile::tempdir().expect("temp dir");
        fs::create_dir(root.path().join("bin")).expect("make the directory");
        script(&root.path().join("bin"), "tool", 0o755);
        let env = MapEnv::default();
        let from = |dir: &Path, cmd: &str, path: Option<&str>| {
            which(cmd, path, &env, Platform::Linux, Some(dir))
        };
        // The answer stays relative, as Python builds it.
        assert_eq!(
            from(root.path(), "tool", Some("bin")),
            Some("bin/tool".to_owned())
        );
        assert_eq!(
            from(root.path(), "bin/tool", None),
            Some("bin/tool".to_owned())
        );
        // Another working directory has no such file.
        let elsewhere = root.path().join("bin");
        assert_eq!(from(&elsewhere, "tool", Some("bin")), None);
    }

    #[test]
    fn splitting_follows_os_path_split() {
        let linux = |text| split(text, Platform::Linux);
        assert_eq!(linux("/usr/bin/true"), ("/usr/bin", "true"));
        assert_eq!(linux("true"), ("", "true"));
        assert_eq!(linux("/true"), ("/", "true"));
        assert_eq!(linux("//true"), ("//", "true"));
        assert_eq!(linux("a//b"), ("a", "b"));
        assert_eq!(linux("dir/"), ("dir", ""));
        assert_eq!(linux(""), ("", ""));
        let windows = |text| split(text, Platform::Windows);
        assert_eq!(windows("C:name"), ("C:", "name"));
        assert_eq!(windows("C:\\name"), ("C:\\", "name"));
        assert_eq!(windows("a\\b"), ("a", "b"));
    }

    #[test]
    fn windows_rules_try_the_extensions_of_pathext() {
        let root = tempfile::tempdir().expect("temp dir");
        let with_extension = script(root.path(), "cmd.EXE", 0o755);
        script(root.path(), "bare", 0o755);
        let search = root.path().to_string_lossy().into_owned();
        let env = MapEnv::new([
            ("PATHEXT", ".EXE;.BAT"),
            ("NoDefaultCurrentDirectoryInExePath", "1"),
        ]);
        let windows = |cmd| which(cmd, Some(&search), &env, Platform::Windows, None);
        assert_eq!(windows("cmd"), Some(with_extension));
        // A name with no extension from `PATHEXT` is no program on Windows.
        assert_eq!(windows("bare"), None);
    }
}
