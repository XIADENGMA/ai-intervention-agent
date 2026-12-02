//! Local images in a prompt: find them, check them, read them.
//!
//! An agent that wants to show a screenshot writes a Markdown image whose destination is a path
//! on its own machine, such as `![chart](/work/proj/out/chart.png)`. A browser cannot load that
//! path, and the Web UI must never read a file because a path arrived over HTTP. So this
//! process, which runs next to the files, reads the bytes and ships them with the task, and it
//! rewrites each reference that it could read to `/api/tasks/<task_id>/images/<n>`.
//!
//! This is `local_images.py` and the parts of `server_feedback.py` that call it. What may be
//! read is narrow: only inside the allowed folders (the workspace folders of the client, the
//! temporary folders, and what `[feedback] local_image_dirs` adds), only after the path is
//! resolved through its links, only files of seven image types whose first bytes agree with the
//! extension, and at most eight images of 8 MB and 16 MB together. A reference that cannot be
//! honored becomes a line of text that names the reason.
//!
//! | file | what is in it |
//! |------|---------------|
//! | `text.rs`, `html.rs` | the character rules and `html.unescape` of Python |
//! | `scan.rs` | finding the references, the placeholder, the Markdown image of a tag |
//! | `paths.rs`, `places.rs` | the paths: URIs, links, allowed folders, temporary folders |
//! | `read.rs` | reading one file safely |
//! | `prepare.rs`, `encode.rs` | the whole prompt, the address and the JSON of an image |
//! | `real.rs` | [`DiskImages`], the reader that the server uses |

mod html5_table;

pub mod encode;
pub mod html;
pub mod paths;
pub mod places;
pub mod prepare;
pub mod read;
mod real;
pub mod scan;
pub mod text;

use std::path::PathBuf;

use serde_json::Value;

pub use real::DiskImages;

/// Why a reference was not turned into an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Outside,
    NotFound,
    NotImage,
    TooLarge,
    TooMany,
    Unreadable,
}

impl Reason {
    /// The words of the placeholder, which are those of `Reason.value` in Python.
    pub const fn text(self) -> &'static str {
        match self {
            Self::Outside => "outside the allowed folders",
            Self::NotFound => "file not found",
            Self::NotImage => "not a png, jpg, gif, webp, bmp or avif image",
            Self::TooLarge => "too large (max 8 MB each, 16 MB per prompt)",
            Self::TooMany => "more than 8 images in one prompt",
            Self::Unreadable => "cannot be read",
        }
    }
}

/// A local reference that was replaced by a placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedImage {
    /// The destination as the prompt wrote it, with its escapes decoded.
    pub reference: String,
    pub reason: Reason,
}

/// The image work failed as a whole. The prompt then goes out as written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ImageFailure(pub String);

/// The prompt as it goes to the Web UI, with the images that came with it.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedPrompt {
    pub prompt: String,
    /// The `prompt_images` field of the task, already encoded. Empty when there is none.
    pub images: Vec<Value>,
    /// The references that became placeholders.
    pub skipped: Vec<SkippedImage>,
}

impl PreparedPrompt {
    pub fn unchanged(message: &str) -> Self {
        Self {
            prompt: message.to_owned(),
            images: Vec::new(),
            skipped: Vec::new(),
        }
    }
}

/// Reads the local images of a prompt.
pub trait LocalImages: Send + Sync {
    /// Whether the message holds anything that looks like a link to a local image.
    fn has_candidates(&self, message: &str) -> bool;

    /// Whether the `feedback.local_image_dirs` setting names any folder.
    fn has_directories(&self, setting: &Value) -> bool;

    /// Read the images. `client_roots` are the workspace folders the client declared. May block.
    /// An error means that the work failed as a whole and the prompt goes out as written.
    fn prepare(
        &self,
        setting: &Value,
        client_roots: &[PathBuf],
        message: &str,
        task_id: &str,
    ) -> Result<PreparedPrompt, ImageFailure>;
}

/// Reads no images.
#[derive(Debug, Default, Clone, Copy)]
pub struct PassThrough;

impl LocalImages for PassThrough {
    fn has_candidates(&self, _message: &str) -> bool {
        false
    }

    fn has_directories(&self, _setting: &Value) -> bool {
        false
    }

    fn prepare(
        &self,
        _setting: &Value,
        _client_roots: &[PathBuf],
        message: &str,
        _task_id: &str,
    ) -> Result<PreparedPrompt, ImageFailure> {
        Ok(PreparedPrompt::unchanged(message))
    }
}
