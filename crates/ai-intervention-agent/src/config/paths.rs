//! Where the config file lives.
//!
//! The rules are those of `find_config_file` in `config_manager.py` and of `platformdirs`,
//! written by hand for macOS, Linux and Windows. Every function takes the platform, the
//! environment, the working directory and the executable path from a [`PathContext`], so a test
//! can run the rules of one system on another.
//!
//! Python prints paths through `pathlib`, which drops `.` parts and repeated separators.
//! [`normalize_path`] does the same, so that a path read back from a log or a JSON body is the
//! text that Python gave.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::env::{ENV_CONFIG_FILE, Env, ProcessEnv};
use super::pyrepr::repr_text;
use crate::pycompat::strip;

pub const APP_NAME: &str = "ai-intervention-agent";
const COMPAT_NAMES: [&str; 3] = ["config.toml", "config.jsonc", "config.json"];

/// The default config file with all comments. It is the text of `config.toml.default`.
pub const DEFAULT_CONFIG_TEMPLATE: &str = include_str!("../../../../config.toml.default");

/// The operating system, as far as the config path rules tell them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

impl Platform {
    /// The system this program was built for. Other Unix systems follow the Linux rules.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// What the path rules read from the outside.
#[derive(Clone)]
pub struct PathContext<'a> {
    pub platform: Platform,
    pub env: &'a dyn Env,
    /// The working directory, or `None` when it no longer exists.
    pub cwd: Option<PathBuf>,
    /// The path of the running program.
    pub exe: Option<PathBuf>,
}

/// A path rule could not give an answer, for example when the home directory is unknown.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct PathError(pub String);

/// `pathlib` spelling: no `.` parts, no repeated or trailing separators. `..` stays. Two leading
/// slashes stay two, three or more become one, as POSIX has it.
pub fn normalize_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        let kept: PathBuf = path
            .components()
            .filter(|part| !matches!(part, std::path::Component::CurDir))
            .collect();
        return if kept.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            kept
        };
    }
    let root = if text.starts_with("//") && !text.starts_with("///") {
        "//"
    } else if text.starts_with('/') {
        "/"
    } else {
        ""
    };
    let parts: Vec<&str> = text
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let body = parts.join("/");
    if body.is_empty() {
        PathBuf::from(if root.is_empty() { "." } else { root })
    } else {
        PathBuf::from(format!("{root}{body}"))
    }
}

/// `Path(base) / rest`: an absolute `rest` replaces `base`.
pub fn join_path(base: &Path, rest: &str) -> PathBuf {
    normalize_path(&base.join(rest))
}

fn is_posix_absolute(text: &str) -> bool {
    text.starts_with('/')
}

fn is_absolute_text(text: &str) -> bool {
    is_posix_absolute(text) || Path::new(text).is_absolute()
}

/// `os.path.expanduser("~")`, which is `Path.home()`: `HOME` as it is, or the home of the
/// user from the system when `HOME` is not set. On Windows it is `USERPROFILE`, or
/// `HOMEDRIVE` and `HOMEPATH`.
pub fn home_dir(env: &dyn Env, platform: Platform) -> Option<PathBuf> {
    if platform == Platform::Windows {
        if let Some(profile) = env.var("USERPROFILE") {
            return Some(PathBuf::from(profile));
        }
        let path = env.var("HOMEPATH")?;
        let drive = env.var("HOMEDRIVE").unwrap_or_default();
        return Some(PathBuf::from(format!("{drive}{path}")));
    }
    let home = match env.var("HOME") {
        Some(home) => home,
        None => system_home()?.to_string_lossy().into_owned(),
    };
    let trimmed = home.trim_end_matches('/');
    Some(PathBuf::from(if trimmed.is_empty() {
        "/"
    } else {
        trimmed
    }))
}

fn system_home() -> Option<PathBuf> {
    std::env::home_dir()
}

/// The home directory of user `name` from the system user list. `None` when there is no such
/// user, or the list cannot be read on this system.
pub fn user_home_of(name: &str) -> Option<PathBuf> {
    if !cfg!(unix) || name.is_empty() {
        return None;
    }
    let users = fs::read_to_string("/etc/passwd").ok()?;
    users.lines().find_map(|line| {
        let mut fields = line.split(':');
        if fields.next()? != name {
            return None;
        }
        let home = fields.nth(4)?;
        let trimmed = home.trim_end_matches('/');
        Some(PathBuf::from(if trimmed.is_empty() {
            "/"
        } else {
            trimmed
        }))
    })
}

/// `platformdirs.expand_user`: `HOME` when it is an absolute path, otherwise the home of the
/// user from the system. The result must be absolute.
fn platformdirs_home(env: &dyn Env) -> Result<String, PathError> {
    let home = match env.var("HOME") {
        Some(home) if is_absolute_text(&home) => home,
        Some(_) | None => system_home()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    let trimmed = home.trim_end_matches('/');
    let expanded = if trimmed.is_empty() { "/" } else { trimmed };
    if is_absolute_text(expanded) {
        Ok(expanded.to_owned())
    } else {
        Err(PathError(
            "could not determine the home directory, set an absolute HOME or XDG variable".into(),
        ))
    }
}

/// `platformdirs.user_config_dir("ai-intervention-agent")`.
///
/// On macOS and Linux an absolute `XDG_CONFIG_HOME` wins. Otherwise macOS uses
/// `~/Library/Application Support` and Linux `~/.config`. On Windows it is the local app data
/// folder with the app name twice (author and name).
pub fn user_config_dir(ctx: &PathContext<'_>) -> Result<PathBuf, PathError> {
    if ctx.platform == Platform::Windows {
        let base = match ctx.env.var("LOCALAPPDATA").filter(|path| !path.is_empty()) {
            Some(base) => base,
            None => {
                let profile = ctx.env.var("USERPROFILE").filter(|path| !path.is_empty());
                let profile = profile
                    .ok_or_else(|| PathError("unset environment variable: LOCALAPPDATA".into()))?;
                format!("{profile}\\AppData\\Local")
            }
        };
        let joined = Path::new(&base).join(APP_NAME).join(APP_NAME);
        return Ok(joined);
    }
    if let Some(xdg) = ctx
        .env
        .var("XDG_CONFIG_HOME")
        .filter(|v| is_posix_absolute(v))
    {
        return Ok(Path::new(&xdg).join(APP_NAME));
    }
    let home = platformdirs_home(ctx.env)?;
    let base = match ctx.platform {
        Platform::MacOs => "Library/Application Support",
        _ => ".config",
    };
    Ok(Path::new(&home).join(base).join(APP_NAME))
}

/// `_get_user_config_dir_fallback`: the standard directory without `platformdirs`. It is the
/// Apple path on macOS even when `XDG_CONFIG_HOME` is set.
pub fn fallback_user_config_dir(ctx: &PathContext<'_>) -> Result<PathBuf, PathError> {
    let home = home_dir(ctx.env, ctx.platform)
        .ok_or_else(|| PathError("could not determine home directory".into()))?;
    let dir = match ctx.platform {
        Platform::Windows => match ctx.env.var("APPDATA").filter(|path| !path.is_empty()) {
            Some(appdata) => Path::new(&appdata).join(APP_NAME),
            None => home.join("AppData").join("Roaming").join(APP_NAME),
        },
        Platform::MacOs => home
            .join("Library")
            .join("Application Support")
            .join(APP_NAME),
        Platform::Linux => match ctx
            .env
            .var("XDG_CONFIG_HOME")
            .filter(|path| !path.is_empty())
        {
            Some(xdg) => Path::new(&xdg).join(APP_NAME),
            None => home.join(".config").join(APP_NAME),
        },
    };
    Ok(normalize_path(&dir))
}

/// The standard user config directory. On macOS an `XDG_CONFIG_HOME` that points
/// `platformdirs` away from the Apple location is ignored: the Apple location wins.
pub fn resolve_standard_user_config_dir(ctx: &PathContext<'_>) -> Result<PathBuf, PathError> {
    let resolved = normalize_path(&user_config_dir(ctx)?);
    if ctx.platform != Platform::MacOs {
        return Ok(resolved);
    }
    let xdg = ctx.env.var("XDG_CONFIG_HOME").unwrap_or_default();
    let xdg = strip(&xdg);
    if xdg.is_empty() {
        return Ok(resolved);
    }
    let hijacked =
        expand_home(xdg, ctx).is_some_and(|dir| normalize_path(&dir.join(APP_NAME)) == resolved);
    if !hijacked {
        return Ok(resolved);
    }
    let apple = fallback_user_config_dir(ctx)?;
    tracing::info!(
        "XDG_CONFIG_HOME moved the platform config directory to {}; the Apple location {} is used on macOS (set {ENV_CONFIG_FILE} for another place)",
        resolved.display(),
        apple.display()
    );
    Ok(normalize_path(&apple))
}

/// `Path(text).expanduser()` for `~` and `~/x`. `None` where Python raises `RuntimeError`.
fn expand_home(text: &str, ctx: &PathContext<'_>) -> Option<PathBuf> {
    if text == "~" || text.starts_with("~/") || text.starts_with("~\\") {
        let home = home_dir(ctx.env, ctx.platform)?;
        return Some(join_path(&home, text.get(2..).unwrap_or("")));
    }
    if let Some(named) = text.strip_prefix('~') {
        let (name, rest) = named.split_once('/').unwrap_or((named, ""));
        return Some(join_path(&user_home_of(name)?, rest));
    }
    Some(normalize_path(Path::new(text)))
}

/// The path to ask the file system about. A relative path is relative to the working directory
/// of the context, which is the working directory of the process unless a test says otherwise.
fn probe_path(ctx: &PathContext<'_>, path: &Path) -> PathBuf {
    match ctx.cwd.as_deref() {
        Some(cwd) if path.is_relative() => cwd.join(path),
        _ => path.to_path_buf(),
    }
}

/// The error numbers that `pathlib` ignores in `exists()`: ENOENT, ENOTDIR, EBADF and ELOOP.
/// EBADF is 9 everywhere. ELOOP is 40 on Linux and 62 on the BSDs and macOS. The Windows codes
/// are ERROR_NOT_READY, ERROR_INVALID_NAME and ERROR_CANT_RESOLVE_FILENAME, and they are the
/// only numbers that Windows has in this rule, because there an error number is the system's
/// own and not an errno.
///
/// The platform is an argument so that a test can speak for a system that it does not run on.
pub fn is_absent_on(error: &io::Error, platform: Platform) -> bool {
    match platform {
        Platform::Windows => absent_with(error, true, 0),
        Platform::Linux => absent_with(error, false, 40),
        Platform::MacOs => absent_with(error, false, 62),
    }
}

/// [`is_absent_on`] for the system that this program runs on. The number of ELOOP is the one of
/// the build target, which also covers the BSDs.
pub(crate) fn is_absent(error: &io::Error) -> bool {
    const ELOOP: i32 = if cfg!(target_os = "linux") { 40 } else { 62 };
    absent_with(error, cfg!(windows), ELOOP)
}

fn absent_with(error: &io::Error, windows: bool, eloop: i32) -> bool {
    if matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    ) {
        return true;
    }
    let code = error.raw_os_error();
    if windows {
        matches!(code, Some(21 | 123 | 1921))
    } else {
        code == Some(9) || code == Some(eloop)
    }
}

/// What `strerror` says for the error: the text of the system without the Rust suffix
/// ` (os error N)`. An error that did not come from the system keeps its own text.
pub fn system_message(error: &io::Error) -> String {
    let text = error.to_string();
    match (error.raw_os_error(), text.rfind(" (os error ")) {
        (Some(_), Some(at)) if text.ends_with(')') => text[..at].to_owned(),
        _ => text,
    }
}

/// `Path.exists()`: errors that only say there is nothing there give `false`. Other errors,
/// such as a directory that may not be searched, are returned.
pub fn path_exists(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if is_absent(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// `Path.is_dir()` with the same rule for errors.
pub fn path_is_dir(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(meta) => Ok(meta.is_dir()),
        Err(error) if is_absent(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Why a stat call failed, or `None` when the error only says that nothing is there: the
/// message of the system, as `strerror` gives it. This is the verdict of
/// `_why_path_cannot_be_examined` on one error.
pub fn examination_problem(error: &io::Error) -> Option<String> {
    (!is_absent(error)).then(|| system_message(error))
}

/// [`examination_problem`] under the rules of a named system.
pub fn examination_problem_on(error: &io::Error, platform: Platform) -> Option<String> {
    (!is_absent_on(error, platform)).then(|| system_message(error))
}

/// Why a path cannot be examined, or `None` when it exists or is only missing.
pub fn why_path_cannot_be_examined(path: &Path) -> Option<String> {
    // `os.stat` raises `ValueError` for a path with a NUL, and the reason is its text. A
    // variable cannot hold a NUL, but a path may come from elsewhere.
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Some("embedded null byte".to_owned());
    }
    match fs::metadata(path) {
        Ok(_) => None,
        Err(error) => examination_problem(&error),
    }
}

/// The path that `AI_INTERVENTION_AGENT_CONFIG_FILE` names, or `None` when it cannot be
/// examined. The variable then counts as not set and one warning says why. A directory, or a
/// text that ends with a separator, names `config_filename` in that directory. A path that is
/// only missing is used: the file is created later.
pub fn config_file_from_env_override(
    override_text: &str,
    config_filename: &str,
    ctx: &PathContext<'_>,
) -> Option<PathBuf> {
    config_file_from_env_override_with(
        override_text,
        config_filename,
        ctx,
        &why_path_cannot_be_examined,
    )
}

/// [`config_file_from_env_override`] with the check of the path as an argument. The check gets
/// the path as it is asked of the file system. A test passes a check that fails for some paths,
/// as Python patches `os.stat`.
pub fn config_file_from_env_override_with(
    override_text: &str,
    config_filename: &str,
    ctx: &PathContext<'_>,
    examine: &dyn Fn(&Path) -> Option<String>,
) -> Option<PathBuf> {
    let problem = match expand_home(override_text, ctx) {
        // The text of the `RuntimeError` of `Path.expanduser`.
        None => "Could not determine home directory.".to_owned(),
        Some(mut path) => {
            if probe_path(ctx, &path).is_dir() || override_text.ends_with(['/', '\\']) {
                path = join_path(&path, config_filename);
            }
            match examine(&probe_path(ctx, &path)) {
                None => return Some(path),
                Some(problem) => problem,
            }
        }
    };
    tracing::warn!(
        "环境变量 {ENV_CONFIG_FILE}={} 指向的路径无法检查（{problem}），已忽略这个环境变量，\
         改用标准配置位置；请修正这个路径，或者去掉这个环境变量",
        repr_text(override_text)
    );
    None
}

/// `shlex.quote`: the text as one word of a POSIX shell. A text of safe characters stays as it
/// is, any other text goes between single quotes, and a single quote in it is closed, written
/// as `"'"` and opened again.
fn shell_quote(text: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if text.is_empty() {
        "''".to_owned()
    } else if text.chars().all(safe) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\"'\"'"))
    }
}

fn bool_env(env: &dyn Env, name: &str) -> bool {
    let raw = env.var(name).unwrap_or_default();
    matches!(
        strip(&raw).to_lowercase().as_str(),
        "1" | "true" | "yes" | "on" | "enabled"
    )
}

/// `/{segment}/`, `/.{segment}/` or `/{segment}-` in the path with every separator as `/`.
fn path_contains_segment(path: &str, segment: &str) -> bool {
    let posix = path.replace('\\', "/");
    [
        format!("/{segment}/"),
        format!("/.{segment}/"),
        format!("/{segment}-"),
    ]
    .iter()
    .any(|needle| posix.contains(needle.as_str()))
}

/// `Path.resolve()` without `strict`: symbolic links are followed as far as the path exists, and
/// the missing tail is kept as it is.
fn resolved(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut head = path;
    loop {
        if let Ok(real) = fs::canonicalize(head) {
            return missing.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                head = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn path_under(child: &Path, parents: &[PathBuf]) -> bool {
    let child = resolved(child);
    parents
        .iter()
        .any(|parent| child.starts_with(resolved(parent)))
}

/// Whether the program runs from an isolated install: a Python environment, `uv tool` or
/// `pipx`. The checks are those of the Python code, applied to the path of the executable.
fn is_isolated_install_runtime(ctx: &PathContext<'_>) -> bool {
    let Some(exe) = ctx.exe.as_deref() else {
        return false;
    };
    let exe = resolved(exe);
    let text = exe.to_string_lossy();
    if path_contains_segment(&text, "site-packages")
        || path_contains_segment(&text, "dist-packages")
    {
        return true;
    }
    let env_dirs: Vec<PathBuf> = [
        "UV_TOOL_DIR",
        "UV_CACHE_DIR",
        "UV_PYTHON_INSTALL_DIR",
        "PIPX_HOME",
        "PIPX_LOCAL_VENVS",
    ]
    .iter()
    .filter_map(|name| ctx.env.var(name).filter(|value| !value.is_empty()))
    .filter_map(|value| expand_home(&value, ctx))
    .collect();
    if !env_dirs.is_empty() && path_under(&exe, &env_dirs) {
        return true;
    }
    let posix = text.replace('\\', "/");
    [
        "/uvx/",
        "/uv/tools/",
        "/.local/share/uv/tools/",
        "/pipx/venvs/",
        "/.local/share/pipx/venvs/",
        "/.cache/uv/builds-",
    ]
    .iter()
    .any(|segment| posix.contains(segment))
}

/// The root of a source checkout that holds the program: the nearest parent of the
/// executable with `Cargo.toml` and `config.toml.default`.
fn checkout_root(ctx: &PathContext<'_>) -> Option<PathBuf> {
    let exe = resolved(ctx.exe.as_deref()?);
    exe.ancestors().skip(1).find_map(|dir| {
        let marked = dir.join("Cargo.toml").exists() && dir.join("config.toml.default").exists();
        marked.then(|| dir.to_path_buf())
    })
}

/// Whether the user config directory is used, as `_is_uvx_mode` decides. The first rule that
/// matches wins: `AI_INTERVENTION_AGENT_DEV_MODE` true is development, `..._USER_MODE` true is
/// user mode, `UVX_PROJECT` set is user mode, an isolated install is user mode, a program
/// inside a source checkout with the working directory inside it too is development. All else
/// is user mode.
pub fn is_user_mode(ctx: &PathContext<'_>) -> bool {
    if bool_env(ctx.env, "AI_INTERVENTION_AGENT_DEV_MODE") {
        return false;
    }
    if bool_env(ctx.env, "AI_INTERVENTION_AGENT_USER_MODE") {
        return true;
    }
    if ctx
        .env
        .var("UVX_PROJECT")
        .is_some_and(|value| !value.is_empty())
    {
        return true;
    }
    if is_isolated_install_runtime(ctx) {
        return true;
    }
    if let (Some(root), Some(cwd)) = (checkout_root(ctx), ctx.cwd.as_deref()) {
        let cwd = resolved(cwd);
        if cwd.starts_with(&root) {
            return false;
        }
    }
    true
}

/// The default config file of the checkout or the install, when it is a file on disk. The
/// text itself is [`DEFAULT_CONFIG_TEMPLATE`].
pub fn find_default_config_template(ctx: &PathContext<'_>) -> Option<PathBuf> {
    let exe = resolved(ctx.exe.as_deref()?);
    let beside = exe.parent()?.join("config.toml.default");
    if beside.exists() {
        return Some(beside);
    }
    let candidate = checkout_root(ctx)?.join("config.toml.default");
    candidate.exists().then_some(candidate)
}

/// The directory in which the user may find a left-over config of older versions on macOS.
fn macos_legacy_config_dir(ctx: &PathContext<'_>) -> Result<Option<PathBuf>, PathError> {
    if ctx.platform != Platform::MacOs {
        return Ok(None);
    }
    let home = home_dir(ctx.env, ctx.platform)
        .ok_or_else(|| PathError("could not determine home directory".into()))?;
    let legacy = join_path(&home, &format!(".config/{APP_NAME}"));
    let is_dir = path_is_dir(&legacy).map_err(|error| PathError(error.to_string()))?;
    Ok(is_dir.then_some(legacy))
}

/// The first of `config.toml`, `config.jsonc` and `config.json` that exists in `directory`, or
/// in the working directory when `directory` is `None`. A hit in the working directory keeps
/// the plain name, as Python gives `Path(name)`.
fn pick_existing(ctx: &PathContext<'_>, directory: Option<&Path>) -> io::Result<Option<PathBuf>> {
    let mut found: Vec<(&str, PathBuf)> = Vec::new();
    for name in COMPAT_NAMES {
        let target = match directory {
            Some(dir) => join_path(dir, name),
            None => PathBuf::from(name),
        };
        if path_exists(&probe_path(ctx, &target))? {
            found.push((name, target));
        }
    }
    if found.len() > 1 {
        let all: Vec<&str> = found.iter().map(|(name, _)| *name).collect();
        let place = directory.map_or_else(
            || "the working directory".into(),
            |d| d.display().to_string(),
        );
        tracing::warn!(
            "{place} holds several config formats: {}; {} is used and the others are ignored",
            all.join(", "),
            all[0]
        );
    }
    Ok(found.into_iter().next().map(|(_, path)| path))
}

fn is_same_physical_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(first), Ok(second)) = (fs::metadata(a), fs::metadata(b)) {
            return first.dev() == second.dev() && first.ino() == second.ino();
        }
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(first), Ok(second)) => first == second,
        _ => false,
    }
}

fn files_have_same_content(a: &Path, b: &Path) -> bool {
    matches!((fs::read(a), fs::read(b)), (Ok(first), Ok(second)) if first == second)
}

/// Rename a left-over config file to `<name>.migrated-<time>`, where time is UTC as
/// `YYYYMMDDTHHMMSS`. Python used local time for the name. `false` when the rename failed.
fn retire_legacy_config_file(legacy: &Path, unix_seconds: f64) -> bool {
    let stamp = super::timefmt::compact_utc(unix_seconds);
    let name = legacy.file_name().map(|n| n.to_string_lossy().into_owned());
    let backup = legacy.with_file_name(format!("{}.migrated-{stamp}", name.unwrap_or_default()));
    match fs::rename(legacy, &backup) {
        Ok(()) => {
            tracing::info!("left-over config renamed to {}", backup.display());
            true
        }
        Err(error) => {
            tracing::warn!("renaming the left-over config failed, the file stays: {error}");
            false
        }
    }
}

/// Copy a left-over config into the standard directory and retire the original.
fn migrate_legacy_config_to_standard(
    legacy: &Path,
    standard_dir: &Path,
    unix_seconds: f64,
) -> Option<PathBuf> {
    let result = (|| -> io::Result<PathBuf> {
        fs::create_dir_all(standard_dir)?;
        let name = legacy.file_name().unwrap_or_default();
        let target = standard_dir.join(name);
        if target.exists() {
            tracing::info!(
                "{} exists in the standard directory, no copy",
                target.display()
            );
        } else {
            fs::copy(legacy, &target)?;
        }
        Ok(target)
    })();
    match result {
        Ok(target) => {
            retire_legacy_config_file(legacy, unix_seconds);
            tracing::info!(
                "macOS left-over config moved: {} -> {}",
                legacy.display(),
                target.display()
            );
            Some(target)
        }
        Err(error) => {
            tracing::warn!(
                "moving the left-over config failed, its place is used for now: {error}"
            );
            None
        }
    }
}

fn requested_path(config_filename: &str, ctx: &PathContext<'_>) -> PathBuf {
    expand_home(config_filename, ctx).unwrap_or_else(|| PathBuf::from(config_filename))
}

/// An absolute path, or one with a directory part. It names the file, no search is made.
fn is_explicit(requested: &Path) -> bool {
    let has_dir_part = requested
        .parent()
        .is_some_and(|parent| !parent.as_os_str().is_empty() && parent != Path::new("."));
    requested.is_absolute() || has_dir_part
}

/// Whether `config_filename` names the file itself, so that `find_config_file` returns it as
/// it is. The manager does not migrate an old format file that the caller named.
pub fn is_explicit_config_path(config_filename: &str, ctx: &PathContext<'_>) -> bool {
    is_explicit(&requested_path(config_filename, ctx))
}

/// `find_config_file`: the path of the config file.
///
/// 1. A name with a directory part or an absolute name is used as it is.
/// 2. `AI_INTERVENTION_AGENT_CONFIG_FILE`, if the path can be examined.
/// 3. In development mode, a config file in the working directory.
/// 4. The standard user config directory, where on macOS a left-over of
///    `~/.config/ai-intervention-agent` is moved over.
/// 5. If the user directory cannot be found, the plain name.
///
/// `unix_seconds` names a retired file. The file itself is created later, by the loader.
pub fn find_config_file(
    ctx: &PathContext<'_>,
    config_filename: &str,
    unix_seconds: f64,
) -> PathBuf {
    let requested = requested_path(config_filename, ctx);
    if is_explicit(&requested) {
        tracing::info!("config path given by the caller: {}", requested.display());
        return requested;
    }

    if let Some(override_text) = ctx.env.var(ENV_CONFIG_FILE).filter(|v| !v.is_empty())
        && let Some(path) = config_file_from_env_override(&override_text, config_filename, ctx)
    {
        tracing::info!("config file from {ENV_CONFIG_FILE}: {}", path.display());
        return path;
    }

    let user_mode = is_user_mode(ctx);
    if !user_mode && let Ok(Some(hit)) = pick_existing(ctx, None) {
        tracing::info!("config file in the working directory: {}", hit.display());
        return hit;
    }

    match find_in_user_dir(ctx, config_filename, unix_seconds) {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!(
                "the user config directory is not available ({error}); the plain name {config_filename} is used. Set {ENV_CONFIG_FILE} to fix the place"
            );
            PathBuf::from(config_filename)
        }
    }
}

fn find_in_user_dir(
    ctx: &PathContext<'_>,
    config_filename: &str,
    unix_seconds: f64,
) -> Result<PathBuf, PathError> {
    let io_error = |error: io::Error| PathError(error.to_string());
    let user_dir = resolve_standard_user_config_dir(ctx)?;
    let user_hit = pick_existing(ctx, Some(&user_dir)).map_err(io_error)?;
    let legacy_dir = macos_legacy_config_dir(ctx)?;
    let legacy_hit = match &legacy_dir {
        Some(dir) => pick_existing(ctx, Some(dir)).map_err(io_error)?,
        None => None,
    };

    if let Some(user_hit) = user_hit {
        if let Some(legacy_hit) = &legacy_hit {
            if is_same_physical_file(&user_hit, legacy_hit) {
                tracing::info!(
                    "the standard and the left-over config are one file; no rename, no move"
                );
            } else if files_have_same_content(&user_hit, legacy_hit) {
                if retire_legacy_config_file(legacy_hit, unix_seconds) {
                    tracing::info!("the left-over config equals the standard one and was renamed");
                }
            } else {
                // The advice is a command that a person pastes into a shell, so the path of the
                // directory is quoted for the shell (`test_legacy_config_advice_is_quoted_r1051`).
                let legacy_dir = legacy_dir.as_deref().unwrap_or(legacy_hit.as_path());
                tracing::warn!(
                    "macOS 上检测到非标准 XDG 配置路径残留且内容与标准路径不一致: {}。已使用标准路径 {}；\
                     请人工确认后删除非标准路径以避免歧义： `rm -rf {}`",
                    legacy_hit.display(),
                    user_hit.display(),
                    shell_quote(&legacy_dir.to_string_lossy())
                );
            }
        }
        tracing::info!("config file in the user directory: {}", user_hit.display());
        return Ok(user_hit);
    }

    if let Some(legacy_hit) = legacy_hit {
        if let Some(migrated) =
            migrate_legacy_config_to_standard(&legacy_hit, &user_dir, unix_seconds)
        {
            tracing::info!("config file in the user directory: {}", migrated.display());
            return Ok(migrated);
        }
        let legacy_dir = legacy_dir.as_deref().unwrap_or(legacy_hit.as_path());
        tracing::warn!(
            "macOS 上仅在非标准 XDG 路径找到配置且自动迁移失败: {}。已临时采用非标准路径；\
             建议手动迁移：\n  mkdir -p {}\n  mv {} {}\n  rmdir {}",
            legacy_hit.display(),
            shell_quote(&user_dir.to_string_lossy()),
            shell_quote(&legacy_hit.to_string_lossy()),
            shell_quote(&format!("{}/", user_dir.to_string_lossy())),
            shell_quote(&legacy_dir.to_string_lossy())
        );
        return Ok(legacy_hit);
    }

    let user_file = join_path(&user_dir, config_filename);
    tracing::info!(
        "no config file; it will be created at {}",
        user_file.display()
    );
    Ok(user_file)
}

impl PathContext<'static> {
    /// The context of this process.
    pub fn process() -> Self {
        PathContext {
            platform: Platform::current(),
            env: &ProcessEnv,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        }
    }
}
