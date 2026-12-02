//! The images that a task prompt links to. Port of `PromptImage` in `local_images.py`.

use std::fmt;

/// An image attached to a task: the sniffed MIME type and the raw bytes.
///
/// The prompt links to it as `/api/tasks/<task_id>/images/<n>`. It lives in memory only. The
/// task queue never writes it to its snapshot file, so it has no serde impls.
#[derive(Clone, PartialEq, Eq)]
pub struct PromptImage {
    pub mime_type: String,
    pub data: Vec<u8>,
}

/// Prints the size, not the bytes, so that a log line stays short.
impl fmt::Debug for PromptImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PromptImage")
            .field("mime_type", &self.mime_type)
            .field("bytes", &self.data.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_names_the_size_and_not_the_bytes() {
        let image = PromptImage {
            mime_type: "image/png".into(),
            data: vec![0x89; 4096],
        };
        let shown = format!("{image:?}");
        assert!(shown.contains("image/png"));
        assert!(shown.contains("4096"));
        assert!(shown.len() < 100);
    }
}
