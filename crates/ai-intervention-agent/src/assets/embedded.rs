//! The files that the Python package ships, embedded into the binary.
//!
//! The Python server reads `static/`, `icons/` and `sounds/` from the package directory on every
//! request. The Rust server holds the same files in its executable. The folders stay where they
//! are, so the Python baseline and the Rust build serve one set of bytes.
//!
//! `fonts/` is a route in Python but has never been a directory, so every font URL is a 404. It has
//! no entry here.

use std::borrow::Cow;

use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../src/ai_intervention_agent/static/"]
struct StaticFiles;

#[derive(RustEmbed)]
#[folder = "../../src/ai_intervention_agent/icons/"]
struct IconFiles;

#[derive(RustEmbed)]
#[folder = "../../src/ai_intervention_agent/sounds/"]
struct SoundFiles;

#[derive(RustEmbed)]
#[folder = "../../src/ai_intervention_agent/templates/"]
struct TemplateFiles;

/// One of the directories that routes serve from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Root {
    /// `static/`: CSS, JavaScript, locales, Lottie animations and the MathJax files.
    Static,
    /// `icons/`: icons and the web app manifest.
    Icons,
    /// `sounds/`: notification sounds.
    Sounds,
    /// `templates/`: the HTML pages. No route serves these files as they are.
    Templates,
}

impl Root {
    /// The directory name inside the Python package.
    pub fn dir(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Icons => "icons",
            Self::Sounds => "sounds",
            Self::Templates => "templates",
        }
    }

    /// The file at `path`, relative to the directory and with `/` as separator.
    pub fn get(self, path: &str) -> Option<File> {
        let file = match self {
            Self::Static => StaticFiles::get(path),
            Self::Icons => IconFiles::get(path),
            Self::Sounds => SoundFiles::get(path),
            Self::Templates => TemplateFiles::get(path),
        }?;
        Some(File {
            root: self,
            path: path.to_owned(),
            data: file.data,
            modified: file.metadata.last_modified().unwrap_or(0),
        })
    }

    /// Whether a file (not a directory) exists at `path`.
    pub fn is_file(self, path: &str) -> bool {
        self.get(path).is_some()
    }

    /// Every file of the directory, as a path relative to it.
    pub fn paths(self) -> Vec<String> {
        let names: Vec<Cow<'static, str>> = match self {
            Self::Static => StaticFiles::iter().collect(),
            Self::Icons => IconFiles::iter().collect(),
            Self::Sounds => SoundFiles::iter().collect(),
            Self::Templates => TemplateFiles::iter().collect(),
        };
        let mut paths: Vec<String> = names.into_iter().map(Cow::into_owned).collect();
        paths.sort();
        paths
    }
}

/// An embedded file with the properties a response needs.
#[derive(Debug, Clone)]
pub struct File {
    pub root: Root,
    /// Relative to the root directory, with `/` as separator.
    pub path: String,
    pub data: Cow<'static, [u8]>,
    /// Modification time in whole seconds since the epoch, as the file had it when the binary was
    /// built. Python reads a float from the file system. The fraction does not reach any header
    /// that a client can compare.
    pub modified: u64,
}

impl File {
    /// The last path segment.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// The text of the file. The templates and locale files are UTF-8.
    pub fn text(&self) -> Option<&str> {
        std::str::from_utf8(&self.data).ok()
    }

    /// The bytes as a shared buffer. Nothing is copied while the data sits in the binary.
    pub fn bytes(&self) -> axum::body::Bytes {
        match &self.data {
            Cow::Borrowed(data) => axum::body::Bytes::from_static(data),
            Cow::Owned(data) => axum::body::Bytes::copy_from_slice(data),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_files_are_the_ones_on_disk() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src/ai_intervention_agent");
        for root in [Root::Static, Root::Icons, Root::Sounds, Root::Templates] {
            let mut on_disk = Vec::new();
            collect(&base.join(root.dir()), &base.join(root.dir()), &mut on_disk);
            on_disk.sort();
            assert_eq!(
                root.paths(),
                on_disk,
                "{root:?} lists the same files as the directory"
            );
            for path in &on_disk {
                let embedded = root.get(path).expect("embedded");
                let bytes = std::fs::read(base.join(root.dir()).join(path)).expect("read");
                assert_eq!(embedded.data.as_ref(), bytes.as_slice(), "{root:?}/{path}");
            }
        }
    }

    fn collect(base: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("read_dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect(base, &path, out);
            } else if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }

    #[test]
    fn a_directory_is_not_a_file() {
        assert!(Root::Static.is_file("css/main.css"));
        assert!(!Root::Static.is_file("css"));
        assert!(!Root::Static.is_file("css/"));
        assert!(!Root::Static.is_file(""));
    }
}
