//! Reading one image file, with every check that Python makes on the way: `_read_image`.
//!
//! The file is opened without following a link and without waiting for a writer, so that a
//! named pipe cannot hold the call. What was opened is measured, and the path is resolved a
//! second time, so that a file swapped for another after the first look is not read. The calls
//! to the system go through [`Disk`], and a test replaces one of them to play the race.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use aiia_types::PromptImage;

use super::Reason;
use super::paths::real_path;
use crate::images::{MAX_IMAGE_BYTES, SNIFF_BYTES, sniff_image_mime};

/// The extensions that a file name may have, with the dot, in lower case.
const EXTENSIONS: [&str; 7] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".avif"];
/// The most that one `read` asks for.
const CHUNK: u64 = 1 << 20;

/// What `fstat` and `stat` say about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    /// A regular file, as opposed to a directory, a pipe or a device.
    pub regular: bool,
    pub size: u64,
    /// The device and the inode, where the system has them. Two paths are one file when these
    /// are equal.
    pub identity: Option<(u64, u64)>,
}

impl Stat {
    fn of(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            Some((meta.dev(), meta.ino()))
        };
        #[cfg(not(unix))]
        let identity = None;
        Self {
            regular: meta.is_file(),
            size: meta.len(),
            identity,
        }
    }
}

/// The calls that the reader makes to the system.
pub trait Disk {
    /// `os.open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)`.
    fn open(&self, path: &Path) -> io::Result<File>;
    /// `os.fstat(descriptor)`.
    fn fstat(&self, file: &File) -> io::Result<Stat>;
    /// `_realpath(path)`.
    fn real_path(&self, path: &Path) -> Option<PathBuf>;
    /// `os.stat(path)`, which follows links.
    fn stat(&self, path: &Path) -> io::Result<Stat>;
    /// `os.read(descriptor, count)`.
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> io::Result<usize>;
}

/// The system of this machine.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealDisk;

impl Disk for RealDisk {
    fn open(&self, path: &Path) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
        }
        options.open(path)
    }

    fn fstat(&self, file: &File) -> io::Result<Stat> {
        file.metadata().map(|meta| Stat::of(&meta))
    }

    fn real_path(&self, path: &Path) -> Option<PathBuf> {
        real_path(path)
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        fs::metadata(path).map(|meta| Stat::of(&meta))
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            match file.read(buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                other => return other,
            }
        }
    }
}

/// `PurePath.suffix`: the last dot of the file name and what follows it, unless the dot starts
/// the name or ends it.
pub fn suffix(path: &Path) -> String {
    let Some(name) = path.file_name() else {
        return String::new();
    };
    let name = name.to_string_lossy();
    match name.rfind('.') {
        Some(index) if index > 0 && index + 1 < name.len() => name[index..].to_owned(),
        _ => String::new(),
    }
}

/// `_read_image(real, remaining_total)`: the file as an image, or the reason it is refused.
///
/// `remaining_total` is what is left of the budget of the prompt. A file may be as large as the
/// smaller of that and the limit of one image.
pub fn read_image(
    real: &Path,
    remaining_total: u64,
    disk: &dyn Disk,
) -> Result<PromptImage, Reason> {
    if !EXTENSIONS.contains(&suffix(real).to_lowercase().as_str()) {
        return Err(Reason::NotImage);
    }
    let mut file = disk.open(real).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Reason::NotFound
        } else {
            Reason::Unreadable
        }
    })?;
    let info = disk.fstat(&file).map_err(|_| Reason::Unreadable)?;
    if !info.regular {
        return Err(Reason::NotImage);
    }
    let limit = MAX_IMAGE_BYTES.min(remaining_total);
    if info.size > limit {
        return Err(Reason::TooLarge);
    }
    match disk.real_path(real) {
        Some(again) if again == real => {}
        _ => return Err(Reason::Unreadable),
    }
    let current = disk.stat(real).map_err(|_| Reason::Unreadable)?;
    if current.identity != info.identity {
        return Err(Reason::Unreadable);
    }
    let mut data: Vec<u8> = Vec::with_capacity(usize::try_from(info.size).unwrap_or(0));
    let mut left = limit + 1;
    let mut buffer = vec![0u8; usize::try_from(CHUNK.min(left)).unwrap_or(0)];
    while left > 0 {
        let count = usize::try_from(CHUNK.min(left)).unwrap_or(0);
        let read = disk
            .read(&mut file, &mut buffer[..count])
            .map_err(|_| Reason::Unreadable)?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
        left -= read as u64;
    }
    drop(file);
    if data.len() as u64 > limit {
        return Err(Reason::TooLarge);
    }
    let head = &data[..data.len().min(SNIFF_BYTES)];
    let mime = sniff_image_mime(head).ok_or(Reason::NotImage)?;
    Ok(PromptImage {
        mime_type: mime.to_owned(),
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_suffix_is_the_last_dot_unless_it_starts_or_ends_the_name() {
        let table = [
            ("/a/b.png", ".png"),
            ("/a/b.tar.gz", ".gz"),
            ("/a/.png", ""),
            ("/a/b.", ""),
            ("/a/b", ""),
            ("/", ""),
            ("/a/.hidden.jpg", ".jpg"),
        ];
        for (path, want) in table {
            assert_eq!(suffix(Path::new(path)), want, "path {path:?}");
        }
    }

    /// Python binds the description to its table of extensions. An agent that reads the
    /// description must not be told of a format that the reader refuses, or the other way round.
    #[test]
    fn the_tool_description_names_every_format_that_is_read() {
        let entry = crate::mcp::protocol::tool_entry();
        let text = entry["inputSchema"]["properties"]["message"]["description"]
            .as_str()
            .expect("the tool entry describes the message");
        for extension in EXTENSIONS.iter().filter(|extension| **extension != ".jpeg") {
            let name = extension.trim_start_matches('.');
            assert!(text.contains(name), "the description does not name {name}");
        }
    }
}
