//! Reading and writing config files. A port of the file helpers in `config_utils.py`.
//!
//! A config file can hold secrets: the Bark device key and the API token. A new file is made
//! readable by its owner only. A file that exists keeps the mode it has, because the user may
//! have widened it on purpose. A save goes to a temporary file in the same directory and is
//! renamed over the target, so a reader sees the old text or the new text and never half of it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

/// The mode of a file that may hold a secret.
pub const OWNER_ONLY_FILE_MODE: u32 = 0o600;

/// The pauses before a rename is tried again when Windows says that another program has the
/// target open. Antivirus tools and file indexers do that for a few milliseconds after a write.
const REPLACE_RETRY_DELAYS_SECONDS: [f64; 5] = [0.01, 0.02, 0.05, 0.1, 0.2];

/// The calls that a write makes, in the order that it makes them. A [`Probe`] hears each one
/// before it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The temporary file takes the mode of the file that it replaces.
    CopyMode,
    /// The open file is narrowed to its owner.
    TightenOpenFile,
    /// The text goes into the file.
    Write,
    /// The text is flushed to the disk. A probe that is given hears this step and then makes
    /// the flush itself, through [`Probe::sync`], so that a test sees the flush and its place
    /// in the order.
    Sync,
    /// The temporary file is renamed over the target. Each try of a busy target is one step.
    Replace,
    /// The file is narrowed to its owner by its path, after the write.
    TightenPath,
}

/// A way for a test to look at the files between two steps of a write, to make a step fail, and
/// to wait without waiting. The program passes none.
pub trait Probe: std::fmt::Debug {
    /// Called before `step`, with the file that the step works on: the temporary file for the
    /// steps of [`atomic_write_text`], the file itself for [`write_text_owner_only`]. An error
    /// stops the write at that step, as if the call itself had failed.
    ///
    /// # Errors
    ///
    /// The error that the step is to fail with.
    fn before(&self, step: Step, file: &Path) -> io::Result<()> {
        let _ = (step, file);
        Ok(())
    }

    /// Flush `file` to the disk. [`atomic_write_text`] calls this once, after the text is in the
    /// file and before the rename. A probe that overrides it can count the call, see the files
    /// at that moment or make it fail. It has to flush as well, or the guarantee of the write is
    /// gone.
    ///
    /// # Errors
    ///
    /// The error of the flush.
    fn sync(&self, file: &File) -> io::Result<()> {
        file.sync_all()
    }

    /// Wait before the next try of a busy rename.
    fn pause(&self, delay: Duration) {
        std::thread::sleep(delay);
    }

    /// Whether the rename rules of Windows apply.
    fn windows(&self) -> bool {
        cfg!(windows)
    }
}

fn hear(probe: Option<&dyn Probe>, step: Step, file: &Path) -> io::Result<()> {
    probe.map_or(Ok(()), |probe| probe.before(step, file))
}

/// The [`Step::Sync`] step. The announcement and the flush are one call here. A probe hears the
/// step and then flushes through its own [`Probe::sync`]. Without a probe the file is flushed
/// directly. A test that sees the step announced therefore also sees the flush made, and a
/// change that drops the flush drops the step with it.
fn flush_to_disk(probe: Option<&dyn Probe>, path: &Path, file: &File) -> io::Result<()> {
    match probe {
        Some(probe) => {
            probe.before(Step::Sync, path)?;
            probe.sync(file)
        }
        None => file.sync_all(),
    }
}

/// What a text read can fail on.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// The file could not be opened or read.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// The bytes are not UTF-8. Python raises `UnicodeDecodeError`, a `ValueError`.
    #[error("the file is not valid UTF-8: {0}")]
    NotUtf8(String),
}

/// The text of a file read the way `open(path, encoding="utf-8-sig")` reads it: a leading byte
/// order mark is dropped, and `\r\n` and a lone `\r` become `\n`.
///
/// The translation matters. A file written with Windows line ends and the same file written
/// with Unix line ends then compare equal, which is what the check for an edit by another
/// program relies on.
pub fn read_text_utf8_sig(path: &Path) -> Result<String, ReadError> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    decode_utf8_sig(bytes)
}

/// The decoding half of [`read_text_utf8_sig`].
pub fn decode_utf8_sig(mut bytes: Vec<u8>) -> Result<String, ReadError> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        bytes.drain(..3);
    }
    let text = String::from_utf8(bytes).map_err(|error| ReadError::NotUtf8(error.to_string()))?;
    Ok(universal_newlines(&text))
}

/// Python's text mode on read: `\r\n` and `\r` are `\n`.
pub fn universal_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// Python's text mode on write: `\n` is the line separator of the system.
fn native_newlines(text: &str) -> String {
    if cfg!(windows) {
        text.replace('\n', "\r\n")
    } else {
        text.to_owned()
    }
}

/// `restrict_to_owner`: mode 0600 on `path`, best effort. A file system that has no modes
/// (FAT, some network disks) or a file that is gone only leaves a debug line. The first run and
/// a save must not fail because a file cannot be narrowed.
pub fn restrict_to_owner(path: &Path) {
    if let Err(error) = set_owner_only(path) {
        tracing::debug!("cannot restrict {} to its owner: {error}", path.display());
    }
}

#[cfg(unix)]
fn set_owner_only(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(OWNER_ONLY_FILE_MODE))
}

/// Without modes the only bit to set is the read-only attribute, and the file has to be writable.
/// The Clippy lint warns about Unix, where `set_readonly(false)` would make a file world
/// writable. This function is not built there.
#[cfg(not(unix))]
#[allow(clippy::permissions_set_readonly_false)]
fn set_owner_only(path: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions)
}

#[cfg(unix)]
fn restrict_descriptor_to_owner(file: &File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(OWNER_ONLY_FILE_MODE))
}

#[cfg(not(unix))]
fn restrict_descriptor_to_owner(_file: &File) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(unix)]
fn open_for_secret(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(OWNER_ONLY_FILE_MODE)
        .open(path)
}

#[cfg(not(unix))]
fn open_for_secret(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

/// `write_text_owner_only`: write a text file. A file that does not exist yet is created with
/// mode 0600 from the start, so it never shows up as 0644 first and gets narrowed later. The
/// mode only loses bits to the umask, it never gains any.
///
/// A file that exists keeps its mode, which the user may have widened for a group. A file the
/// program makes again on every write (a backup, a file that holds a pending notification)
/// takes `tighten_existing`. An older version may have left it at 0644. The mode then goes to
/// 0600 on the open descriptor before the first byte is written, and by path after the write
/// where the descriptor cannot do it.
pub fn write_text_owner_only(path: &Path, text: &str, tighten_existing: bool) -> io::Result<()> {
    write_text_owner_only_probed(path, text, tighten_existing, None)
}

/// [`write_text_owner_only`] with a [`Probe`] that hears each step.
///
/// # Errors
///
/// The error of the open, of a [`Probe`] that fails a step, or of the write.
pub fn write_text_owner_only_probed(
    path: &Path,
    text: &str,
    tighten_existing: bool,
    probe: Option<&dyn Probe>,
) -> io::Result<()> {
    let mut file = open_for_secret(path)?;
    let tightened = if tighten_existing {
        let narrowed = hear(probe, Step::TightenOpenFile, path)
            .and_then(|()| restrict_descriptor_to_owner(&file));
        if let Err(error) = &narrowed {
            tracing::debug!("cannot restrict the open file to its owner: {error}");
        }
        narrowed.is_ok()
    } else {
        true
    };
    hear(probe, Step::Write, path)?;
    file.write_all(native_newlines(text).as_bytes())?;
    drop(file);
    if !tightened {
        // The descriptor could not do it, so the path does, after the write.
        match hear(probe, Step::TightenPath, path) {
            Ok(()) => restrict_to_owner(path),
            Err(error) => {
                tracing::debug!("cannot restrict {} to its owner: {error}", path.display());
            }
        }
    }
    Ok(())
}

/// How [`atomic_write_text`] treats the file it replaces.
#[derive(Debug, Clone, Copy, Default)]
pub struct AtomicWrite<'a> {
    /// The new file gets the mode of the file it replaces. A new file is 0600 without it, and
    /// with it too when there is nothing to copy.
    pub keep_existing_mode: bool,
    /// The start of the name of the temporary file.
    pub temp_prefix: &'a str,
    /// A test that looks at the files between two steps or makes a step fail. The program
    /// leaves it empty.
    pub probe: Option<&'a dyn Probe>,
}

/// Windows says 5, 32 or 33 when another program holds the file for a moment.
fn windows_file_busy(error: &io::Error, windows: bool) -> bool {
    windows && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

#[cfg(unix)]
fn mode_of(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .ok()
        .map(|meta| meta.permissions().mode())
}

#[cfg(not(unix))]
fn mode_of(_path: &Path) -> Option<u32> {
    None
}

#[cfg(unix)]
fn copy_mode(file: &File, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(mode & 0o7777))
}

#[cfg(not(unix))]
fn copy_mode(_file: &File, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// `atomic_write_text`: replace the whole file with `text`. The text goes to a temporary file
/// beside the target, is flushed and synced, and only then renamed over the target. The sync
/// has to come before the rename. Otherwise the name can point at the new file while its data
/// still sits in the page cache, and a power cut leaves an empty file.
///
/// Whatever fails, the temporary file is removed before the error is returned. On Windows a
/// target that another program holds open is tried again up to five times, 0.38 seconds in
/// all. The directory is the caller's to create.
pub fn atomic_write_text(path: &Path, text: &str, options: AtomicWrite<'_>) -> io::Result<()> {
    let original_mode = if options.keep_existing_mode && cfg!(unix) {
        mode_of(path)
    } else {
        None
    };
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let probe = options.probe;
    let mut temp = tempfile::Builder::new()
        .prefix(options.temp_prefix)
        .suffix(".tmp")
        .tempfile_in(directory)?;
    if let Some(mode) = original_mode {
        hear(probe, Step::CopyMode, temp.path())?;
        copy_mode(temp.as_file(), mode)?;
    }
    hear(probe, Step::Write, temp.path())?;
    temp.write_all(native_newlines(text).as_bytes())?;
    temp.flush()?;
    flush_to_disk(probe, temp.path(), temp.as_file())?;
    let windows = probe.map_or(cfg!(windows), |probe| probe.windows());
    let mut delays = REPLACE_RETRY_DELAYS_SECONDS.iter();
    loop {
        // An error here is handled as a failed rename, so a test can make a busy target.
        let error = match hear(probe, Step::Replace, temp.path()) {
            Ok(()) => match temp.persist(path) {
                Ok(_) => return Ok(()),
                Err(failed) => {
                    temp = failed.file;
                    failed.error
                }
            },
            Err(error) => error,
        };
        match delays.next() {
            Some(delay) if windows_file_busy(&error, windows) => {
                let delay = Duration::from_secs_f64(*delay);
                match probe {
                    Some(probe) => probe.pause(delay),
                    None => std::thread::sleep(delay),
                }
            }
            // Dropping the temporary file removes it, on an error and on a panic alike.
            _ => return Err(error),
        }
    }
}
