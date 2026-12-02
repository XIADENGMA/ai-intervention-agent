//! The hook for images that a prompt links by file path.
//!
//! A prompt can embed `![chart](/abs/path/chart.png)`. The Python server reads such a file when
//! its folder is allowed and sends the bytes to the Web UI with the task. The code that decides
//! what is allowed and reads the files has no owner in this port yet. [`PassThrough`] leaves the
//! prompt as written, which is what the server did before the feature existed.

use std::path::PathBuf;

use serde_json::Value;

/// The prompt as it goes to the Web UI, with the images that came with it.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedPrompt {
    pub prompt: String,
    /// The `prompt_images` field of the task, already encoded. Empty when there is none.
    pub images: Vec<Value>,
}

impl PreparedPrompt {
    pub fn unchanged(message: &str) -> Self {
        Self {
            prompt: message.to_owned(),
            images: Vec::new(),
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
    fn prepare(
        &self,
        setting: &Value,
        client_roots: &[PathBuf],
        message: &str,
        task_id: &str,
    ) -> PreparedPrompt;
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
    ) -> PreparedPrompt {
        PreparedPrompt::unchanged(message)
    }
}
