//! Reading and writing config files. A port of the file helpers in `config_utils.py`.
//!
//! A config file can hold secrets: the Bark device key and the API token. A new file is made
//! readable by its owner only. A file that exists keeps the mode it has, because the user may
//! have widened it on purpose. A save goes to a temporary file in the same directory and is
//! renamed over the target, so a reader sees the old text or the new text and never half of it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

/// The mode of a file that may hold a secret.
pub const OWNER_ONLY_FILE_MODE: u32 = 0o600;

/// The pauses before a rename is tried again when Windows says that another program has the
/// target open. Antivirus tools and file indexers do that for a few milliseconds after a write.
const REPLACE_RETRY_DELAYS_SECONDS: [f64; 5] = [0.01, 0.02, 0.05, 0.1, 0.2];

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

#[cfg(not(unix))]
fn set_owner_only(path: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions)
}

#[cfg(unix)]
fn restrict_descriptor_to_owner(file: &File) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match file.set_permissions(fs::Permissions::from_mode(OWNER_ONLY_FILE_MODE)) {
        Ok(()) => true,
        Err(error) => {
            tracing::debug!("cannot restrict the open file to its owner: {error}");
            false
        }
    }
}

#[cfg(not(unix))]
fn restrict_descriptor_to_owner(_file: &File) -> bool {
    false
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
    let mut file = open_for_secret(path)?;
    let tightened = if tighten_existing {
        restrict_descriptor_to_owner(&file)
    } else {
        true
    };
    file.write_all(native_newlines(text).as_bytes())?;
    drop(file);
    if !tightened {
        restrict_to_owner(path);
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
}

/// Windows says 5, 32 or 33 when another program holds the file for a moment.
fn windows_file_busy(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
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
    let mut temp = tempfile::Builder::new()
        .prefix(options.temp_prefix)
        .suffix(".tmp")
        .tempfile_in(directory)?;
    if let Some(mode) = original_mode {
        copy_mode(temp.as_file(), mode)?;
    }
    temp.write_all(native_newlines(text).as_bytes())?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    let mut delays = REPLACE_RETRY_DELAYS_SECONDS.iter();
    loop {
        match temp.persist(path) {
            Ok(_) => return Ok(()),
            Err(failed) => {
                let busy = windows_file_busy(&failed.error);
                match delays.next() {
                    Some(delay) if busy => {
                        temp = failed.file;
                        std::thread::sleep(std::time::Duration::from_secs_f64(*delay));
                    }
                    _ => return Err(failed.error),
                }
            }
        }
    }
}
