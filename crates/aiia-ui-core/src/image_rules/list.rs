//! The pictures of the composer: port of `selectedImages` and of what `image-upload.js` does to it
//! and to the copies that a task switch parks in `taskImages`.
//!
//! The old page keeps each picture as an object and tells two of them apart by identity. A
//! compression that finishes asks "is the item that I started with still in the list?", and the
//! answer is no after a task switch, because the switch parks copies and the way back lists copies
//! of those. That answer decides who takes the shrunk file. This module keeps the same model: an
//! [`Entry`] is a shared handle, the list holds handles, and `Rc::ptr_eq` is the identity. A parked
//! copy is a plain [`Item`], as the page state keeps it.
//!
//! The module never touches the page. Everything the list does to the screen goes through
//! [`ListHost`], in the order in which the old code did it, and the replay of the recorded
//! scripts compares that order.

use std::cell::{Ref, RefCell};
use std::rc::Rc;

use super::{ListedImage, PickedFile, Refusal, admit};

/// The reason that a failed `createObjectURL` gives. The old code throws an error with this text.
pub const CREATE_URL_FAILED: &str = "createObjectURL failed for preview";

/// One picture of a list. `F` is the file that the browser holds: the one that was picked, then the
/// shrunk one.
#[derive(Debug, Clone, PartialEq)]
pub struct Item<F> {
    /// `Date.now() + Math.random()` as text. It names the preview element: `preview-<id>`.
    pub id: String,
    /// A copy that the state restored without its file has none.
    pub file: Option<F>,
    pub name: String,
    /// The size of `file` now. The size of the shrunk picture once it is ready.
    pub size: f64,
    /// The size of the file that was picked.
    pub original_size: f64,
    /// Never set by the page. The tile falls back on it when there is no preview URL.
    pub base64: Option<String>,
    pub timestamp: f64,
    pub last_modified: Option<f64>,
    pub preview_url: Option<String>,
    /// The shrinking has not finished. A copy keeps the flag it had when it was made.
    pub processing: bool,
}

impl<F> Default for Item<F> {
    fn default() -> Self {
        Self {
            id: String::new(),
            file: None,
            name: String::new(),
            size: 0.0,
            original_size: 0.0,
            base64: None,
            timestamp: 0.0,
            last_modified: None,
            preview_url: None,
            processing: false,
        }
    }
}

impl<F> Item<F> {
    fn listed(&self) -> ListedImage {
        ListedImage {
            name: self.name.clone(),
            size: self.size,
            original_size: Some(self.original_size),
            last_modified: self.last_modified,
        }
    }
}

/// A picture of the list of the composer, as a handle. The compression that is under way holds one,
/// and so does an answer that waits for it. A change of the item through one handle shows through
/// all of them, as a change of the old object did.
#[derive(Debug)]
pub struct Entry<F>(Rc<RefCell<Item<F>>>);

impl<F> Clone for Entry<F> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<F> Entry<F> {
    /// A handle to an item that no list holds. An answer for a task that is not on screen waits on
    /// these.
    pub fn detached(item: Item<F>) -> Self {
        Self(Rc::new(RefCell::new(item)))
    }

    pub fn get(&self) -> Ref<'_, Item<F>> {
        self.0.borrow()
    }

    /// Whether both handles are the same object.
    pub fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<F: Clone> Entry<F> {
    /// The item as it is now.
    pub fn snapshot(&self) -> Item<F> {
        self.0.borrow().clone()
    }
}

/// What a shrink gave: the file to send, and its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Processed<F> {
    pub file: F,
    pub size: f64,
}

/// What the list asks of the page. The methods are called in the order of the old code.
pub trait ListHost<F> {
    /// `renderImagePreview(item, loading)`. The page draws on the next frame, and only if the entry
    /// is still in the list then.
    fn render(&mut self, entry: &Entry<F>, loading: bool);
    /// Remove the element `preview-<id>`, if there is one.
    fn remove_preview(&mut self, id: &str);
    /// Empty `#image-previews`.
    fn clear_previews(&mut self);
    /// `updateImageCounter`: write the length of the list.
    fn counter(&mut self, count: usize);
    /// `updateImagePreviewVisibility`: `true` when the list holds a picture.
    fn visibility(&mut self, visible: bool);
    /// `createObjectURL(file)`. `None` is a URL that the browser could not make.
    fn create_object_url(&mut self, file: &F) -> Option<String>;
    /// `revokeObjectURL(url)`.
    fn revoke_object_url(&mut self, url: &str);
    /// `_reportImageFailure(file, t("status.imageError", { reason }), reason)`: the line of the
    /// status bar, and the reason that the summary of the upload repeats.
    fn report_failure(&mut self, reason: &str);
}

/// The lists that a task switch parked, one for each task: `taskImages`.
pub type Parked<'a, F> = [&'a mut Vec<Item<F>>];

/// `selectedImages`.
#[derive(Debug)]
pub struct Composer<F> {
    entries: Vec<Entry<F>>,
}

impl<F> Default for Composer<F> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<F: Clone> Composer<F> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The handles of the list. An answer keeps these while it waits.
    pub fn entries(&self) -> Vec<Entry<F>> {
        self.entries.clone()
    }

    /// Copies of the items, as `cloneTaskImagesForState` makes them.
    pub fn items(&self) -> Vec<Item<F>> {
        self.entries.iter().map(Entry::snapshot).collect()
    }

    /// `isImageItemActive`.
    pub fn is_active(&self, entry: &Entry<F>) -> bool {
        self.entries.iter().any(|have| have.is(entry))
    }

    /// The preview URLs of the pictures that the list holds, for `_previewUrlsInUse`.
    pub fn preview_urls(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|entry| entry.get().preview_url.clone())
            .collect()
    }

    fn listed(&self) -> Vec<ListedImage> {
        self.entries.iter().map(|e| e.get().listed()).collect()
    }

    /// The first part of `addImageToList`: the checks, and then the item with its placeholder.
    ///
    /// A refusal changes nothing, and the caller reports it. An item that is taken in has the
    /// shrink under way: the caller starts it and calls [`Composer::finish`] with the answer.
    pub fn begin(
        &mut self,
        file: &PickedFile,
        handle: F,
        id: String,
        now: f64,
        host: &mut dyn ListHost<F>,
    ) -> Result<Entry<F>, Refusal> {
        admit(&self.listed(), Some(file))?;
        let entry = Entry::detached(Item {
            id,
            file: Some(handle),
            name: file.meta.name.clone(),
            size: file.meta.size,
            original_size: file.meta.size,
            base64: None,
            timestamp: now,
            last_modified: file.last_modified,
            preview_url: None,
            processing: true,
        });
        self.entries.push(entry.clone());
        host.render(&entry, true);
        host.counter(self.entries.len());
        // The strip shows now, not when the batch is done: shrinking a large picture takes a while.
        host.visibility(true);
        Ok(entry)
    }

    /// The rest of `addImageToList`, once the shrink has an answer. Gives what the function gives:
    /// `true` when the picture is in the list with its preview.
    ///
    /// A task switch in between parks copies of the item and lists copies of those, so `entry` may
    /// no longer be in the list. Then the copies with its id take the file and the item itself
    /// does not matter.
    pub fn finish(
        &mut self,
        entry: &Entry<F>,
        outcome: Result<Processed<F>, String>,
        parked: &mut Parked<'_, F>,
        host: &mut dyn ListHost<F>,
    ) -> bool {
        let id = entry.get().id.clone();
        let reason = match outcome {
            Ok(processed) => {
                if !self.is_active(entry) {
                    self.adopt(&id, &processed, parked, host);
                    return false;
                }
                {
                    let mut item = entry.0.borrow_mut();
                    item.file = Some(processed.file.clone());
                    item.size = processed.size;
                    item.processing = false;
                }
                match host.create_object_url(&processed.file) {
                    Some(url) => {
                        entry.0.borrow_mut().preview_url = Some(url);
                        host.render(entry, false);
                        return true;
                    }
                    None => CREATE_URL_FAILED.to_owned(),
                }
            }
            Err(message) => message,
        };
        if !self.is_active(entry) {
            if self.drop_copies(&id, parked, host) {
                host.report_failure(&reason);
            }
            return false;
        }
        host.report_failure(&reason);
        self.take_by_id(&id, host);
        host.remove_preview(&id);
        host.counter(self.entries.len());
        host.visibility(!self.entries.is_empty());
        false
    }

    /// `removeImage(id)`: the picture goes, its URL is revoked, and the strip is drawn again. An id
    /// that no picture has still removes an element of that name and updates the counter.
    pub fn remove(&mut self, id: &str, host: &mut dyn ListHost<F>) {
        self.take_by_id(id, host);
        host.remove_preview(id);
        host.counter(self.entries.len());
        host.visibility(!self.entries.is_empty());
    }

    /// `clearAllImages`: every URL is revoked, then the list and the strip are emptied.
    pub fn clear_all(&mut self, host: &mut dyn ListHost<F>) {
        for entry in &self.entries {
            Self::revoke_blob(&entry.get(), host);
        }
        self.entries.clear();
        host.clear_previews();
        host.counter(0);
        host.visibility(false);
    }

    /// What `restoreComposerInputs` does with a parked list, and what `clearComposerInputs` does
    /// with an empty one: the list becomes copies of `items`, and the strip is drawn from them.
    /// No URL is revoked, because the parked list shares them.
    pub fn replace(&mut self, items: &[Item<F>], host: &mut dyn ListHost<F>) {
        self.entries = items.iter().cloned().map(Entry::detached).collect();
        host.clear_previews();
        for entry in &self.entries {
            host.render(entry, false);
        }
        host.counter(self.entries.len());
        host.visibility(!self.entries.is_empty());
    }

    fn revoke_blob(item: &Item<F>, host: &mut dyn ListHost<F>) {
        if let Some(url) = item.preview_url.as_deref()
            && url.starts_with("blob:")
        {
            host.revoke_object_url(url);
        }
    }

    /// `prepareImageRemoval` and what follows it: every item with the id leaves the list, and the
    /// URL of the first one is revoked.
    fn take_by_id(&mut self, id: &str, host: &mut dyn ListHost<F>) {
        let Some(first) = self.entries.iter().position(|entry| entry.get().id == id) else {
            return;
        };
        Self::revoke_blob(&self.entries[first].get(), host);
        self.entries.retain(|entry| entry.get().id != id);
    }

    /// `_imageCopiesWithId(id).length > 0`: the list or a parked list holds an item with the id.
    fn has_copies(&self, id: &str, parked: &Parked<'_, F>) -> bool {
        self.entries.iter().any(|entry| entry.get().id == id)
            || parked
                .iter()
                .any(|list| list.iter().any(|item| item.id == id))
    }

    /// `adoptCompressedImageCopies`: the copies take the shrunk file and one new URL.
    fn adopt(
        &mut self,
        id: &str,
        processed: &Processed<F>,
        parked: &mut Parked<'_, F>,
        host: &mut dyn ListHost<F>,
    ) {
        if !self.has_copies(id, parked) {
            return;
        }
        let url = host.create_object_url(&processed.file);
        let apply = |item: &mut Item<F>| {
            item.file = Some(processed.file.clone());
            item.size = processed.size;
            item.processing = false;
            if let Some(url) = &url {
                item.preview_url = Some(url.clone());
            }
        };
        let listed: Vec<Entry<F>> = self
            .entries
            .iter()
            .filter(|entry| entry.get().id == id)
            .cloned()
            .collect();
        for entry in &listed {
            apply(&mut entry.0.borrow_mut());
            host.render(entry, false);
        }
        for list in parked.iter_mut() {
            for item in list.iter_mut().filter(|item| item.id == id) {
                apply(item);
            }
        }
        host.counter(self.entries.len());
    }

    /// `dropImageCopies`: a picture that could not be shrunk leaves every parked list and the
    /// strip. Says whether there was a copy.
    fn drop_copies(
        &mut self,
        id: &str,
        parked: &mut Parked<'_, F>,
        host: &mut dyn ListHost<F>,
    ) -> bool {
        if !self.has_copies(id, parked) {
            return false;
        }
        for list in parked.iter_mut() {
            list.retain(|item| item.id != id);
        }
        if self.entries.iter().any(|entry| entry.get().id == id) {
            self.entries.retain(|entry| entry.get().id != id);
            host.remove_preview(id);
            host.counter(self.entries.len());
            host.visibility(!self.entries.is_empty());
        }
        true
    }

    /// The copy that an answer sends in place of an item that is still being shrunk: the first one
    /// with the same id, from the list and then from the parked lists.
    fn first_copy(&self, id: &str, parked: &[&Vec<Item<F>>]) -> Option<Item<F>> {
        self.entries
            .iter()
            .find(|entry| entry.get().id == id)
            .map(Entry::snapshot)
            .or_else(|| {
                parked
                    .iter()
                    .flat_map(|list| list.iter())
                    .find(|item| item.id == id)
                    .cloned()
            })
    }
}

/// An answer that waits for the pictures that are still being shrunk: `waitForImageProcessing`.
///
/// The page makes one when the answer is sent, waits until [`Wait::is_over`] or until ten seconds
/// have passed, and then asks [`Wait::settle`] for the images to send. [`Wait::completed`] is called
/// for each shrink that ends, with the id of its picture.
#[derive(Debug)]
pub struct Wait<F> {
    images: Vec<Entry<F>>,
    pending: Vec<String>,
}

impl<F: Clone> Wait<F> {
    /// `images` are the handles of the pictures that the answer carries, in order. `is_open` says
    /// whether the shrink of a picture has not ended yet.
    ///
    /// The old code waits on the promise that an item holds, and a promise that has settled
    /// does not hold the answer back. A copy that a switch parked before its shrink ended keeps
    /// the promise, and with it the flag, for good. So the flag alone does not tell that a picture
    /// is still being shrunk.
    pub fn new(images: Vec<Entry<F>>, is_open: impl Fn(&str) -> bool) -> Self {
        let pending = images
            .iter()
            .filter(|entry| entry.get().processing && is_open(&entry.get().id))
            .map(|entry| entry.get().id.clone())
            .collect();
        Self { images, pending }
    }

    /// No picture is being shrunk, so the answer does not wait.
    pub fn is_over(&self) -> bool {
        self.pending.is_empty()
    }

    /// The shrink of the picture with this id ended, with a file or with an error.
    pub fn completed(&mut self, id: &str) {
        self.pending.retain(|pending| pending != id);
    }

    /// The images to send, at the places of the images that the answer asked about.
    ///
    /// A picture that is done goes as it is, even if it left the list while the answer waited. One
    /// that is still being shrunk (the wait timed out, or a task switch left its item behind)
    /// goes as the first copy with its id, and there is nothing for it when no copy is left.
    pub fn settle(&self, composer: &Composer<F>, parked: &[&Vec<Item<F>>]) -> Vec<Option<Item<F>>> {
        self.images
            .iter()
            .map(|entry| {
                let item = entry.get();
                if !item.processing {
                    return Some(item.clone());
                }
                composer.first_copy(&item.id, parked)
            })
            .collect()
    }
}

/// `collectImagesForTask` keeps the items that have a file.
pub fn with_file<F: Clone>(items: &[Item<F>]) -> Vec<Item<F>> {
    items
        .iter()
        .filter(|item| item.file.is_some())
        .cloned()
        .collect()
}
