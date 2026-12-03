# API map: ui-s6-images (slice S6)

JavaScript sources of S6: `image-upload.js` (all) and `createImagePreview` of `dom-security.js`.
Rust: `aiia-ui-core::image_rules::{compress, drag, intake, list, modal, paste, tile, urls}` (rules, host-testable) and
`aiia-ui::images::{mod, pool, words, strip, viewer, codec, intake, wire, exports}` (the page side).

The first worker ported the rules of lines 1 to 330 and the checks at the start of `addImageToList` (`ui-composer.md`).
This slice adds the rest of the rules (list, paste, tile, modal, drag) and the whole page side. Every row below is
ported and checked against the old script, unless the Rust column says `dropped` or `none`. The Notes column gives the
reason for a drop and the quirks of a port.

## What S6 gives the page

| Piece | Rust | Started by |
| --- | --- | --- |
| The list of pictures, the strip, the counter, the clear button | `aiia_ui::images::ImagePage`, the seam `Images::{collect, clear, count}` | `registry::INITS` step `images` |
| Pick, paste and drop | `images::wire` (`initialize_file_selection`, `initialize_paste_function`, `initialize_drag_and_drop`) | `wire::initialize_image_features` |
| Compression through a canvas | `images::codec`, rules in `image_rules::Compressor` | `ImagePage::add_image` |
| The large view of a picture | `images::viewer`, rules in `image_rules::Modal` | `wire::init_modal_once`, a click on a tile |
| Object URLs and their cleanup | `image_rules::UrlRegistry`, host `images::strip::UrlOps` | `ImagePage::create_object_url`, `wire::object_url_lifecycle` |

The step `images` is one line in `registry::INITS`. It does nothing when the page has no `Els`. It registers the seam,
then it keeps the listeners in `ctx.keep`. Every long-lived closure of the module holds a `Weak<ImagePage>`, and every
timer goes through `images::pool::Pool`, so nothing needs `Closure::forget`.

`aiia_ui::state::ImageItem` is now `images::ImageItem = image_rules::Item<web_sys::File>`. The fields are the old
ones (`id`, `name`, `size`, `original_size`, `last_modified`, `preview_url`, `processing`, the file). `size` is `f64`
and `last_modified` is `Option<f64>`, because a `File` holds numbers and a missing date is possible. Code that built the
old struct must change.

## What the other slices call

The seam `Images` has three calls. S3, S4 and S7 need more, and those exist as methods of `ImagePage`. They are not on
the trait yet, because the trait belongs to the foundation. The lead adds them to the trait when it merges.

| Slice | JavaScript | Rust method | Notes |
| --- | --- | --- | --- |
| S3 tabs | `saveTaskImages`, `selectedImages` (`multi_task.js:455`) | `ImagePage::current() -> Vec<ImageItem>` | A copy of each item. The entries keep their identity. |
| S3 tabs | `restoreTaskImages` (`multi_task.js:487`) | `ImagePage::replace(&[ImageItem])` | Sets the list, draws each tile, updates the counter and the container. |
| S4 submit | `waitForImageProcessing(selectedImages)` (`app.js:1858`) | `ImagePage::composer_files() -> Vec<Option<File>>` | Waits up to `PROCESSING_WAIT_MS` (10 s), as the old wait does. |
| S4 submit | `collectImagesForTask`, the wait of `multi_task.js:3536,3728` | `ImagePage::task_files(&TaskId) -> Vec<File>`, the seam `Images::collect` | A task that is not the open one reads its parked list. |
| S4 submit | `clearAllImages` after a send | the seam `Images::clear`, `ImagePage::clear_all_images` | |
| S4 keys | `closeImageModal` (`keyboard-shortcuts.js:202`) | `ImagePage::close_modal() -> bool` | `true` when the view was in the page. |
| S7 render | `openImageModal(src, alt, undefined, { source: "prompt" })` (`app.js:959`) | `ImagePage::open_from_prompt(src, alt) -> bool` | |
| S7 render | `closeImageModalFromPrompt` (`app.js:991`) | `ImagePage::close_modal_from_prompt() -> bool` | Closes only a view that came from the prompt. |

## Exports of the WASM module for browser tests

These let `tools/browser/s6_images.mjs` reach the page before the slices that call it have landed. A later slice may
drop them.

| Export | What it gives |
| --- | --- |
| `image_files()`, `image_list()` | The live `File` objects, and a JSON list of the items (id, name, size, originalSize, lastModified, previewUrl, processing, type). |
| `image_urls()` | `{ tracked, interval }` of the URL registry, or `"null"` when no page runs. |
| `image_answer_files()`, `image_task_files(task)` | A promise of the files that a send would take (the wait included). |
| `image_park(task)`, `image_unpark(task)`, `image_parked(task)`, `image_set_active_task(task)` | What a task switch of S3 does to the list. |
| `image_modal_open_from_prompt(src, alt)`, `image_modal_close_from_prompt()`, `image_modal_is_open()`, `image_modal_close()` | The calls of S4 and S7 above. |

## image-upload.js

Rules are replayed against the old script (see "Proof"). The page side is checked in Chromium and WebKit
(`tools/browser/s6_images.mjs`, rows D-09 to D-15 and F-019).

### Helpers and constants

| JS | Rust | Notes |
| --- | --- | --- |
| `selectedImages` | `Composer<File>` in `ImagePage::composer`, `Composer::{entries, items, len}` | The list holds `Entry` (`Rc<RefCell<Item>>`). An item keeps its identity while it is processed, as the object does in the script. |
| `isImageItemActive` | `Composer::is_active` | True when the same entry, with the same id, is still in the list. |
| `dataTransferHasFiles` | `drag::Transfer::has_files`, `wire::transfer_of` | Reads `dataTransfer.types` for `Files`. |
| `forEachClipboardEntry` | `wire::read_clipboard` | One loop by index. The script had an iterator branch and a length branch for old browsers. |
| `throttle` | `Drag` with three gates (`ENTER_THROTTLE_MS` 100, `LEAVE_THROTTLE_MS` 50, `OVER_THROTTLE_MS` 50) | The timers go through `DragHost::set_timeout`. |
| `rafUpdate` | `DragHost::request_frame`, `DragOps::request_frame` | The fallback to `setTimeout(16)` is not ported. Every supported browser has `requestAnimationFrame`. |
| `SUPPORTED_IMAGE_TYPES`, `MAX_IMAGE_COUNT`, `MAX_IMAGE_DIMENSION`, `COMPRESS_QUALITY` | same names in `image_rules` | |
| `MAX_IMAGE_SIZE` | `image_rules::MAX_FILE_SIZE` | The name that `ValidationUtils` uses. |
| `validateImageFile` | `validate_image_file`, used by `intake::admit` | The copy of the checks inside the script runs only without `ValidationUtils`. The page always has it, so the copy is dead and not ported. |
| `sanitizeFileName` | `sanitize_file_name` | The same dead fallback is not ported. |

### Object URLs

Rules: `image_rules::UrlRegistry` and the host trait `UrlHost`. Page: `images::strip::UrlOps`, `ImagePage::urls`.

| JS | Rust | Notes |
| --- | --- | --- |
| `OBJECT_URL_MAX_AGE_MS`, `OBJECT_URL_CLEANUP_INTERVAL_MS` | `urls::{OBJECT_URL_MAX_AGE_MS, OBJECT_URL_CLEANUP_INTERVAL_MS}` | 20 minutes and 5 minutes. |
| `objectURLs`, `urlCreationTime`, `objectURLCleanupIntervalId` | `UrlRegistry::{tracked, creation_times, interval}` | |
| `urlToFileMap` | dropped | The script writes it and never reads it. |
| `objectURLLifecycleListenersInstalled`, `setupObjectURLCleanupLifecycle` | `wire::object_url_lifecycle` | Listeners are added once per page. The Rust page also adds `pagehide` here (see `cleanupOnPageExit`). |
| `shouldRunObjectURLCleanupInterval` | `UrlHost::can_set_interval`, `UrlRegistry::start_periodic` | |
| `stopPeriodicCleanup`, `stopPeriodicCleanupIfIdle` | `UrlRegistry::stop_periodic`, private `stop_if_idle` | |
| `createObjectURL` | `ImagePage::create_object_url`, `UrlRegistry::track` | A failure logs `createObjectURL failed:` and gives `None`. |
| `revokeObjectURL` | `ImagePage::revoke_object_url`, `UrlRegistry::revoke` | Revokes only URLs that the registry holds. |
| `cleanupAllObjectURLs` | `UrlRegistry::cleanup_all` | |
| `_previewUrlsInUse` | `UrlHost::urls_in_use` in `UrlOps` | The open list and every parked list of `ctx.per_task`. |
| `cleanupExpiredObjectURLs` | `UrlRegistry::cleanup_expired` | Keeps a URL that is in use, even when it is old. |
| `startPeriodicCleanup` | `UrlRegistry::start_periodic`, `UrlOps::set_interval` | The interval token lives in `ImagePage::intervals`. |
| `syncObjectURLCleanupWithVisibility` | `UrlRegistry::sync_visibility` | Called on `visibilitychange` and `pageshow`. |

### Decoding and compression

Rules: `image_rules::Compressor` (`begin`, `first_request`, `on_blob`), `compresses`, `canvas_has_alpha`, the constants
`MAX_RETURN_BYTES`, `LARGE_FILE_BYTES`, `MAX_ATTEMPTS`. Page: `images::codec`.

| JS | Rust | Notes |
| --- | --- | --- |
| `_loadImageViaObjectURL` | `ImagePage::load_via_object_url` | The `Image` fallback when `createImageBitmap` is missing or fails. |
| `decodeImageSource` | `ImagePage::decode`, `Decoded` | `createImageBitmap` first, the `Image` fallback when it is missing or fails. `Decoded` frees what it holds when it drops: `close()` of the bitmap, or the revoke of the fallback's object URL. |
| `compressImage` | `ImagePage::compress`, `Compressor`, `to_blob`, `context_of`, `smooth`, `file_of` | `toBlob` is wrapped in a promise. The canvas gets `alpha` only for PNG and WebP, and `imageSmoothingQuality = "high"` after each resize. A picture that cannot be decoded keeps the message `status.imageUndecodable`. |
| `_failureReasonByFile` | `ImagePage::reasons` (a `WeakMap`), `remember_reason`, `reason_of`, `forget_reason` | |
| `_reportImageFailure` | `ImagePage::report`, `ListHost::report_failure` | |
| `MAX_BATCH_FAILURE_REASONS` | `intake::MAX_BATCH_FAILURE_REASONS` | 3. |
| `_batchFailureReasons` | `intake::failure_reasons`, `failure_reason` | |

### The list and the strip

Rules: `image_rules::{Composer, Entry, Item, ListHost, Wait}`. Page: `images::{mod, intake, strip}`.

| JS | Rust | Notes |
| --- | --- | --- |
| `_imageCopiesWithId`, `adoptCompressedImageCopies`, `dropImageCopies` | private `Composer::{has_copies, adopt, drop_copies, first_copy}` | The copies are the items of the open list and of the parked lists. |
| `waitForImageProcessing` | `Wait`, `ImagePage::wait_for`, `composer_files`, `task_files` | `Notify` wakes the wait when a picture ends. |
| `addImageToList` | `intake::admit`, `Refusal`, `Composer::{begin, finish}`, `ImagePage::add_image` | The duplicate check uses `originalSize`. A preview is drawn on the next frame when the item is still active. |
| `renderImagePreview` | `ListHost::render`, `Strip::render`, `strip::{draw, fill, build, on_click}`, `tile::tile` | The tile is built from a tree of plain values. |
| `prepareImageRemoval` | private `Composer::take_by_id` | |
| `removeImage` | `Composer::remove`, `ImagePage::remove_image` | |
| `clearAllImages` | `Composer::clear_all`, `ImagePage::clear_all_images` | The call of `window.gc` is dropped. It exists only in a browser started with a flag. |
| `cleanupOnPageExit` | `ImagePage::cleanup_on_page_exit(persisted)` | A cached page (`persisted`) only stops the interval. The rest calls the seam `Animations::retire`, then clears the URLs and the list. |
| `updateImageCounter` | `ListHost::counter` | |
| `updateImagePreviewVisibility` | `ListHost::visibility`, `ImagePage::sync_visibility` | |
| the `pagehide` listener | `wire::object_url_lifecycle` | |
| `createImagePreview` (`dom-security.js`) | `tile::{tile, tile_id, open_arguments}`, `strip::build` | The info line is the key `status.sizeLabelKB` with `name` and `size` (KB, two digits), through `Words`. A tile that still loads shows `status.processing`. |

### Upload, drop, paste and pick

| JS | Rust | Notes |
| --- | --- | --- |
| `handleFileUpload` | `ImagePage::handle_file_upload`, `intake::{batch_chunks, batch_start_status, progress_status, summary_status}`, `MAX_CONCURRENT_UPLOADS`, `BATCH_PAUSE_MS` | Batches of 3, a pause of 50 ms between batches. Each step after an await asks `ImagePage::running`, because the context panics when it is used after the teardown. |
| `initializeDragAndDrop` | `wire::{initialize_drag_and_drop, on_drag_event, after_drop}`, `Drag`, `DragHost`, `DragOps`, `drag::WIRING` | Eight listeners, as the script adds them. |
| `window.__aiInterventionAgentDragDropCleanup` | dropped | The listeners end with the page (`ctx.keep`). Nothing else reads the global. |
| `initializePasteFunction` | `wire::{initialize_paste_function, on_paste}`, `paste::{plan, clipboard_status}`, `MAX_DATA_URI_CHARS`, `atob` | Pastes only while `#feedback-text` has the focus. |
| `window.__aiInterventionAgentPasteHandler` | dropped | Nothing reads it. |
| `initializeFileSelection` | `wire::initialize_file_selection` | The button opens the picker. The input is emptied after its files go to the upload. |
| the clear button wiring in `initializeImageFeatures` | `wire::initialize_clear_button` | The marker `data-aiia-image-upload-wired` is kept. |

### The large view

Rules: `image_rules::{Modal, ModalHost, Open, Source, Pixels}`. Page: `images::viewer`, `wire::init_modal_once`.

| JS | Rust | Notes |
| --- | --- | --- |
| `_imageModalPreviouslyFocusedElement`, `_imageModalKeydownHandlersAttached`, `_imageModalSource`, `_imageModalOpenSerial` | `Modal::{previous, keys_attached, source, serial}` | The serial drops a late `load` of an older picture. |
| `_imageModalBackgroundClickHandler` | `Modal::on_click`, `ImagePage::on_modal_click` | |
| `_imageModalTabTrapHandler` | `Modal::on_key` | Tab and Shift+Tab stay on the close button. |
| `_initImageModalOnce`, the `readyState` check below it | `wire::init_modal_once` | Marker `data-aiia-inited=1`. The module runs after the document is ready, so the wait is not needed. |
| `_attachImageModalKeydownHandlers`, `_detachImageModalKeydownHandlers` | `ModalHost::{attach_keys, detach_keys}` | Two listeners in the order Escape, Tab. The detach drops them while one may be running. |
| `_getImageModalPartsForOpen` | `ModalHost::has_parts` | |
| `_setImageModalCaption` | private `Modal::set_caption`, `Modal::on_load`, `ModalHost::{pixels, listen_load}` | A number as `size` gives `status.sizeLabelKB`. Without it the caption is the name (or `page.imagePreview`), and `status.imageDimensionsLabel` replaces it once the picture is complete. A `load` that belongs to an older serial writes nothing. |
| `openImageModal` | `Modal::open`, `ImagePage::{open_modal, open_from_prompt}` | `source: "prompt"` is `Source::Prompt`. A view that is already open keeps the first element for the focus return, and the focus moves to the close button only on the first open. |
| `closeImageModal` | `Modal::close`, `ImagePage::close_modal` | Removes `src` of the image, raises the serial, and returns the focus to the element that had it, when it is still in the page. |
| `handleModalKeydown` | `Modal::on_key`, `ImagePage::on_modal_key` | |
| `closeImageModalFromPrompt` | `Modal::close_from_prompt`, `ImagePage::close_modal_from_prompt` | |

### Start up

| JS | Rust | Notes |
| --- | --- | --- |
| `checkBrowserCompatibility` | `wire::browser_is_compatible` | Statuses `status.noFileAPI` and `status.noCanvas`. The debug line of the features is dropped. |
| `initializeImageFeatures` | `wire::initialize_image_features`, `images::init` | A failure shows `status.imageInitFailed`. `app.js:2488` called it. The step `images` does now. |
| `module.exports`, `_getObjectURLLifecycleState` | dropped | For the Node tests of the old script. |
| `console.debug` lines | dropped | Debug level. Nothing reads them. |

## Proof

| What | Recorder | Vector | Replay |
| --- | --- | --- | --- |
| Validation, names, security, sanitize, compression steps, URLs, admit, batches, reasons | `tools/golden/js/ui_image_rules.mjs` | `ui_image_rules.json.gz` | `vectors_ui_image_rules.rs` |
| The list (add, finish, remove, clear, replace, wait) | `ui_images_list.mjs` | `ui_images_list.json.gz` (72 scripts) | `vectors_ui_images_list.rs` |
| The tile | `ui_images_tile.mjs` | `ui_images_tile.json` (176 cases) | `vectors_ui_images_tile.rs` |
| Paste | `ui_images_paste.mjs` | `ui_images_paste.json.gz` (437 cases, 439 `atob`) | `vectors_ui_images_paste.rs` |
| The large view | `ui_images_modal.mjs` | `ui_images_modal.json.gz` (107 scripts) | `vectors_ui_images_modal.rs` |
| Drag and drop | `ui_images_drag.mjs` | `ui_images_drag.json.gz` (81 scripts) | `vectors_ui_images_drag.rs` |
| The page in a browser | `tools/browser/s6_images.mjs` | | Chromium and WebKit, old page against Rust page. Evidence in `frontend/evidence/ui-s6-images.md`. |

The decision log is `decisions/ui-s6-images.tsv`.

## Size

`cargo xtask build-ui` and `cargo xtask size-gate`, brotli:

| | boot.js | app.js | app_bg.wasm | Total |
| --- | --- | --- | --- | --- |
| Before S6 (`rust-rewrite` at `b2249bfb`) | not recorded | not recorded | not recorded | 154,963 |
| With S6 | 323 | 10,269 | 197,966 | 208,558 |
| S6 adds | | | | 53,595 |

The budget is 430,000 bytes, so 221,442 bytes are left. The slice makes `image-upload.js` unneeded on the page, and
the part of `dom-security.js` that built the tile.

## What the next slice needs

- Done in `ui-join-1`: the real lookup of `aiia_ui_core::i18n` replaced the stopgap `FlatCatalog`. S6 passes its
  parameters (`filename`, `count`, `name`, `size`, and the plural counts) through `Translate::translate_with`, and the
  texts show as sentences. `s6_images.mjs` counts the texts that still show a template (`S6-i18n`, must be 0).
- The lead adds `current`, `replace`, `composer_files`, `task_files`, `close_modal`, `open_from_prompt` and
  `close_modal_from_prompt` to the traits that S3, S4 and S7 call (table above).
- The drop of `Files` on the answer box and the key `Delete` on a focused tile belong to S4 (`keyboard-shortcuts.js`).
