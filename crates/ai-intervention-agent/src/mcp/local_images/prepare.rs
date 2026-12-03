//! Turning a prompt into the prompt that goes to the Web UI and the images that go with it:
//! `prepare_prompt_images` of `local_images.py`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use aiia_types::PromptImage;

use super::encode::image_url;
use super::paths::{local_spellings, locate, normcase};
use super::read::{Disk, read_image};
use super::scan::{Ref, find_refs, markdown_image, placeholder};
use super::{Reason, SkippedImage};
use crate::images::{MAX_IMAGES, MAX_TOTAL_BYTES};

/// A prompt after its local images were resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub prompt: String,
    pub images: Vec<PromptImage>,
    pub skipped: Vec<SkippedImage>,
}

impl Prepared {
    fn unchanged(prompt: &str) -> Self {
        Self {
            prompt: prompt.to_owned(),
            images: Vec::new(),
            skipped: Vec::new(),
        }
    }
}

/// The images read so far for one prompt.
#[derive(Default)]
struct Collected {
    images: Vec<PromptImage>,
    /// Where each file went, so that two references to one file share one image.
    index_by_path: HashMap<String, usize>,
    total: u64,
}

impl Collected {
    /// The index of the image that a reference names, reading the file the first time.
    fn take(
        &mut self,
        spellings: &[String],
        roots: &[PathBuf],
        home: Option<&Path>,
        disk: &dyn Disk,
    ) -> Result<usize, Reason> {
        let real = locate(spellings, roots, home)?;
        let key = normcase(&real.to_string_lossy());
        if let Some(&index) = self.index_by_path.get(&key) {
            return Ok(index);
        }
        if self.images.len() >= MAX_IMAGES {
            return Err(Reason::TooMany);
        }
        let image = read_image(&real, MAX_TOTAL_BYTES - self.total, disk)?;
        let index = self.images.len();
        self.total += image.data.len() as u64;
        self.images.push(image);
        self.index_by_path.insert(key, index);
        Ok(index)
    }
}

/// What replaces a reference that was read: its destination, or the whole tag as a Markdown
/// image.
fn replacement(chars: &[char], found: &Ref, url: &str) -> (usize, usize, String) {
    if found.markdown {
        (found.dest_start, found.dest_end, url.to_owned())
    } else {
        let tag = &chars[found.full_start..found.full_end];
        (found.full_start, found.full_end, markdown_image(tag, url))
    }
}

/// `prepare_prompt_images(prompt, task_id, roots)`: resolve the local images of `prompt`.
///
/// Every readable image becomes an entry of `images`. A Markdown image keeps its text and only
/// its destination is rewritten, and an `<img>` tag is replaced as a whole by a Markdown image.
/// Every other local reference that is looked at becomes a text placeholder. A reference past
/// the scan limit is not looked at and stays as it is. `roots` are the allowed folders as
/// `resolve_allowed_dirs` made them. `home` is what `~` means.
pub fn prepare_prompt_images(
    prompt: &str,
    task_id: &str,
    roots: &[PathBuf],
    home: Option<&Path>,
    disk: &dyn Disk,
) -> Prepared {
    let refs = find_refs(prompt);
    if refs.is_empty() {
        return Prepared::unchanged(prompt);
    }
    let chars: Vec<char> = prompt.chars().collect();
    let mut collected = Collected::default();
    let mut skipped: Vec<SkippedImage> = Vec::new();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for found in &refs {
        let Some(spellings) = local_spellings(&found.dest) else {
            continue;
        };
        match collected.take(&spellings, roots, home, disk) {
            Ok(index) => edits.push(replacement(&chars, found, &image_url(task_id, index))),
            Err(reason) => {
                skipped.push(SkippedImage {
                    reference: found.dest.clone(),
                    reason,
                });
                edits.push((found.full_start, found.full_end, placeholder(found, reason)));
            }
        }
    }
    if edits.is_empty() {
        return Prepared::unchanged(prompt);
    }
    let mut out = String::with_capacity(prompt.len());
    let mut cursor = 0;
    for (start, end, text) in edits {
        out.extend(&chars[cursor..start]);
        out.push_str(&text);
        cursor = end;
    }
    out.extend(&chars[cursor..]);
    Prepared {
        prompt: out,
        images: collected.images,
        skipped,
    }
}
