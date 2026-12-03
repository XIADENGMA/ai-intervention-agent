//! Taking pictures in: `addImageToList` and `handleFileUpload` of `image-upload.js`.
//!
//! The rules (`Composer::begin` and `Composer::finish`) decide what a picture becomes. This file
//! runs them in the order of the old script, around the shrink, and says what the old script says:
//! one line for a file, progress lines for a batch, and a summary at the end.

use std::cell::Cell;
use std::rc::Rc;

use aiia_ui_core::image_rules::{
    BATCH_PAUSE_MS, Processed, UNDECODABLE_KEY, batch_chunks, batch_start_status, progress_status,
    summary_status,
};
use futures_util::future::join_all;
use web_sys::File;

use super::ImagePage;
use super::pool::sleep;

impl ImagePage {
    /// `addImageToList(file)`: gives `true` when the picture is in the list with its preview.
    pub(super) async fn add_image(&self, file: File) -> bool {
        // The reason of an earlier try with this very object (a file picked again) is stale.
        self.forget_reason(&file);
        let picked = Self::picked(&file);
        let id = self.new_id();
        let begun = {
            let mut host = self.strip(Some(file.clone()));
            self.composer.borrow_mut().begin(
                &picked,
                file.clone(),
                id.clone(),
                self.now(),
                &mut host,
            )
        };
        let entry = match begun {
            Ok(entry) => entry,
            Err(refusal) => {
                let message = refusal.text(&mut self.translate_with());
                self.report(Some(&file), &message, None);
                return false;
            }
        };

        // An answer waits for this id until the shrink has ended (`waitForImageProcessing`).
        self.shrinking.borrow_mut().insert(id.clone());
        let shrunk = self.compress(&file).await;
        if !self.running() {
            return false;
        }
        let outcome = match shrunk {
            Ok(shrunk) => Ok(Processed {
                size: shrunk.size(),
                file: shrunk,
            }),
            Err(_) => Err(self.words().translate(UNDECODABLE_KEY, None)),
        };
        let added = self
            .with_parked(|parked| {
                let mut host = self.strip(Some(file.clone()));
                self.composer
                    .borrow_mut()
                    .finish(&entry, outcome, parked, &mut host)
            })
            .unwrap_or(false);
        // The old code resolves the promise first, and an answer that waits for it goes on after
        // the item has been updated.
        self.shrinking.borrow_mut().remove(&id);
        self.ended.wake();
        added
    }

    /// `handleFileUpload(files)`: the files in groups of three, with a pause between the groups,
    /// then the summary line.
    pub async fn handle_file_upload(&self, files: Vec<File>) {
        let count = files.len();
        let processed = Rc::new(Cell::new(0usize));
        let successful = Rc::new(Cell::new(0usize));

        if let Some(status) = batch_start_status(count) {
            self.say_status(&status);
        }
        for group in batch_chunks(count) {
            let end = group.end;
            let handled = group.map(|index| {
                let file = files[index].clone();
                let processed = Rc::clone(&processed);
                let successful = Rc::clone(&successful);
                async move {
                    if self.add_image(file).await {
                        successful.set(successful.get() + 1);
                    }
                    processed.set(processed.get() + 1);
                    if count > 1 && self.running() {
                        self.say_status(&progress_status(processed.get(), count));
                    }
                }
            });
            join_all(handled).await;
            if !self.running() {
                return;
            }
            if end < count {
                sleep(
                    self.ctx.scheduler().as_ref(),
                    u32::try_from(BATCH_PAUSE_MS).unwrap_or(50),
                )
                .await;
                if !self.running() {
                    return;
                }
            }
        }

        self.sync_visibility();
        let kept: Vec<Option<String>> = files.iter().map(|file| self.reason_of(file)).collect();
        let single = files.first().map(File::name).unwrap_or_default();
        if let Some(status) = summary_status(count, successful.get(), &kept, &single) {
            self.say_status(&status);
        }
    }

    /// `updateImagePreviewVisibility`: the strip shows when the list holds a picture.
    pub(super) fn sync_visibility(&self) {
        let shown = !self.composer.borrow().is_empty();
        aiia_ui_core::image_rules::ListHost::visibility(&mut self.strip(None), shown);
    }
}
