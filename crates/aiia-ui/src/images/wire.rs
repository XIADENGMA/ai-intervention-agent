//! The listeners of the picture code: the picker, the paste, the drop of files, the clear button,
//! the large view and the lifecycle of the object URLs.
//!
//! `initializeImageFeatures` of `image-upload.js` wires the first four, and the script wires the
//! rest when it loads. `start` does both and gives back every listener, which the context keeps
//! until the page is torn down.

use std::rc::Rc;

use aiia_ui_core::image_rules::{
    ClipFile, ClipItem, Clipboard, Decoded, Drag, DragEvent, DragHost, Dropped, MAX_IMAGE_COUNT,
    OVERLAY_HIDDEN, Pasted, Role, TEXTAREA_DRAG_OVER, Transfer, WIRING, clipboard_status, plan,
    says_limit_again,
};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use aiia_ui_web::visibility;
use js_sys::{Array, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    ClipboardEvent, DataTransfer, DragEvent as BrowserDrag, Event, File, FileList, FilePropertyBag,
    HtmlElement, PageTransitionEvent,
};

use super::ImagePage;

/// The attribute that marks an element whose listener this script added.
const WIRED: &str = "data-aiia-image-upload-wired";

/// Start everything and give back the listeners.
pub(super) fn start(page: &Rc<ImagePage>) -> Vec<Listener> {
    let mut guards = Vec::new();
    guards.extend(init_modal_once(page));
    guards.extend(object_url_lifecycle(page));
    guards.extend(initialize_image_features(page));
    guards
}

fn window_target() -> Option<web_sys::EventTarget> {
    dom::window().ok().map(Into::into)
}

/// `_initImageModalOnce`: the click on the dark background and the click on the close button.
fn init_modal_once(page: &Rc<ImagePage>) -> Vec<Listener> {
    let els = page.els();
    let modal: &web_sys::Element = els.image_modal.as_ref();
    if dom::attr(modal, "data-aiia-inited").as_deref() == Some("1") {
        return Vec::new();
    }
    let mut guards = Vec::new();
    let weak = Rc::downgrade(page);
    if let Ok(listener) = Listener::add(modal.as_ref(), "click", move |event: Event| {
        if let Some(page) = ImagePage::live(&weak) {
            page.on_modal_click(&event);
        }
    }) {
        guards.push(listener);
    }
    if let Some(button) = dom::query_in::<web_sys::Element>(modal, ".image-modal-close") {
        let weak = Rc::downgrade(page);
        if let Ok(listener) = Listener::add(button.as_ref(), "click", move |_: Event| {
            if let Some(page) = ImagePage::live(&weak) {
                page.close_modal();
            }
        }) {
            guards.push(listener);
        }
    }
    dom::set_attr(modal, "data-aiia-inited", "1");
    guards
}

/// `setupObjectURLCleanupLifecycle` and the `pagehide` listener.
fn object_url_lifecycle(page: &Rc<ImagePage>) -> Vec<Listener> {
    let mut guards = Vec::new();
    let sync = |page: &Rc<ImagePage>| {
        let weak = Rc::downgrade(page);
        move || {
            if let Some(page) = ImagePage::live(&weak) {
                page.registry
                    .borrow_mut()
                    .sync_visibility(page.now(), &mut page.urls());
            }
        }
    };
    let on_visibility = sync(page);
    if let Ok(listener) = visibility::on_change(move |_| on_visibility()) {
        guards.push(listener);
    }
    if let Some(window) = window_target() {
        let on_show = sync(page);
        if let Ok(listener) = Listener::add(&window, "pageshow", move |_: Event| on_show()) {
            guards.push(listener);
        }
        let weak = Rc::downgrade(page);
        if let Ok(listener) = Listener::add(&window, "pagehide", move |event: Event| {
            let persisted = event
                .dyn_ref::<PageTransitionEvent>()
                .is_some_and(PageTransitionEvent::persisted);
            if let Some(page) = ImagePage::live(&weak) {
                page.cleanup_on_page_exit(persisted);
            }
        }) {
            guards.push(listener);
        }
    }
    guards
}

fn has_function(target: &JsValue, name: &str) -> bool {
    Reflect::get(target, &name.into()).is_ok_and(|value| value.is_function())
}

/// `checkBrowserCompatibility`: without the File API nothing is wired. Without a canvas the page
/// says so and goes on.
fn browser_is_compatible(page: &ImagePage) -> bool {
    let words = page.words();
    let file_api = dom::window().is_ok_and(|window| {
        ["File", "FileReader", "FileList", "Blob"]
            .iter()
            .all(|name| has_function(window.as_ref(), name))
    });
    if !file_api {
        page.say(
            &words.translate("status.noFileAPI", None),
            StatusKind::Warning,
        );
        return false;
    }
    let canvas =
        dom::create("canvas").is_ok_and(|canvas| has_function(canvas.as_ref(), "getContext"));
    if !canvas {
        page.say(
            &words.translate("status.noCanvas", None),
            StatusKind::Warning,
        );
    }
    true
}

/// `initializeImageFeatures`.
fn initialize_image_features(page: &Rc<ImagePage>) -> Vec<Listener> {
    if !browser_is_compatible(page) {
        web_sys::console::error_1(&"Browser compatibility check failed".into());
        return Vec::new();
    }
    let mut guards = Vec::new();
    let mut failed = false;
    for made in [
        initialize_drag_and_drop(page),
        initialize_paste_function(page),
        initialize_file_selection(page),
        initialize_clear_button(page),
    ] {
        match made {
            Ok(mut listeners) => guards.append(&mut listeners),
            Err(error) => {
                web_sys::console::error_2(
                    &"Image features init failed:".into(),
                    &error.to_string().into(),
                );
                failed = true;
            }
        }
    }
    if failed {
        let text = page.words().translate("status.imageInitFailed", None);
        page.say(&text, StatusKind::Error);
    }
    guards
}

fn data_transfer(event: &Event) -> Option<DataTransfer> {
    event.dyn_ref::<BrowserDrag>()?.data_transfer()
}

fn files_of(list: &FileList) -> Vec<File> {
    (0..list.length())
        .filter_map(|index| list.item(index))
        .collect()
}

/// `event.dataTransfer`, as far as the drop reads it. The files are read for a drop only, because
/// the browser empties the list when the event is over.
fn transfer_of(event: &Event, with_files: bool) -> Option<Transfer<File>> {
    let transfer = data_transfer(event)?;
    let types = transfer
        .types()
        .iter()
        .filter_map(|kind| kind.as_string())
        .collect();
    let files = if with_files {
        transfer
            .files()
            .map(|list| files_of(&list))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Some(Transfer { types, files })
}

/// The page, as far as the drag asks for it. `event` is the event that is being handled.
struct DragOps<'a> {
    page: &'a Rc<ImagePage>,
    event: Option<&'a Event>,
}

impl DragOps<'_> {
    /// What a frame of the old script does: show the overlay or hide it.
    fn paint(page: &ImagePage, show: bool) {
        let els = page.els();
        let overlay: &web_sys::Element = els.drag_overlay.as_ref();
        let textarea: &web_sys::Element = els.feedback_text.as_ref();
        if show {
            dom::remove_class(overlay, OVERLAY_HIDDEN);
            dom::add_class(textarea, TEXTAREA_DRAG_OVER);
        } else {
            dom::add_class(overlay, OVERLAY_HIDDEN);
            dom::remove_class(textarea, TEXTAREA_DRAG_OVER);
        }
    }
}

impl DragHost for DragOps<'_> {
    fn prevent_default(&mut self) {
        if let Some(event) = self.event {
            event.prevent_default();
        }
    }

    fn stop_propagation(&mut self) {
        if let Some(event) = self.event {
            event.stop_propagation();
        }
    }

    fn copy_effect(&mut self) {
        if let Some(transfer) = self.event.and_then(data_transfer) {
            transfer.set_drop_effect("copy");
        }
    }

    fn request_frame(&mut self, show: bool) {
        let weak = Rc::downgrade(self.page);
        let scheduler = self.page.ctx.scheduler();
        self.page.pool.once(
            move |task| scheduler.next_frame(task),
            move || {
                if let Some(page) = ImagePage::live(&weak) {
                    DragOps::paint(&page, show);
                }
            },
        );
    }

    fn set_timeout(&mut self, ms: u64) -> u64 {
        let id = self.page.pool.next_id();
        let weak = Rc::downgrade(self.page);
        let scheduler = self.page.ctx.scheduler();
        self.page.pool.once_as(
            id,
            move |task| scheduler.after(u32::try_from(ms).unwrap_or(u32::MAX), task),
            move || {
                let Some(page) = ImagePage::live(&weak) else {
                    return;
                };
                let mut ops = DragOps {
                    page: &page,
                    event: None,
                };
                page.drag.borrow_mut().timer_fired(id, &mut ops);
            },
        );
        id
    }

    fn clear_timeout(&mut self, id: Option<u64>) {
        if let Some(id) = id {
            self.page.pool.cancel(id);
        }
    }
}

/// `initializeDragAndDrop`: the four listeners that cancel the browser's own handling of files, then
/// the four that show the overlay and take the drop.
fn initialize_drag_and_drop(page: &Rc<ImagePage>) -> Result<Vec<Listener>, aiia_ui_web::WebError> {
    let document = dom::document()?;
    let mut guards = Vec::new();
    for listen in WIRING {
        let weak = Rc::downgrade(page);
        let event = listen.event;
        let handler = move |raw: Event| {
            let Some(page) = ImagePage::live(&weak) else {
                return;
            };
            on_drag_event(&page, event, listen.role, &raw);
        };
        guards.push(Listener::add(
            document.as_ref(),
            listen.event.name(),
            handler,
        )?);
    }
    Ok(guards)
}

fn on_drag_event(page: &Rc<ImagePage>, event: DragEvent, role: Role, raw: &Event) {
    let transfer = transfer_of(raw, event == DragEvent::Drop);
    let mut ops = DragOps {
        page,
        event: Some(raw),
    };
    if role == Role::PreventDefaults {
        Drag::prevent_defaults(transfer.as_ref(), &mut ops);
        return;
    }
    let Ok(mut drag) = page.drag.try_borrow_mut() else {
        return;
    };
    match event {
        DragEvent::Enter => drag.enter(transfer.as_ref(), &mut ops),
        DragEvent::Over => drag.over(transfer.as_ref(), &mut ops),
        DragEvent::Leave => drag.leave(transfer.as_ref(), &mut ops),
        DragEvent::Drop => {
            let strip = page.composer.borrow().len();
            let limit_message = || {
                let args = serde_json::Map::from_iter([(
                    "count".to_owned(),
                    aiia_ui_core::jscompat::json_number(MAX_IMAGE_COUNT as f64),
                )]);
                page.words().translate("status.maxImages", Some(&args))
            };
            let dropped = drag.drop(transfer.as_ref(), strip, limit_message, &mut ops);
            drop(drag);
            after_drop(page, dropped);
        }
    }
}

/// The end of `dropHandler`: say that the strip is full, or upload, and then say the limit once
/// more when a file was refused because of it.
fn after_drop(page: &Rc<ImagePage>, dropped: Dropped<File>) {
    match dropped {
        Dropped::Nothing => {}
        Dropped::Full(message) => page.say(&message, StatusKind::Error),
        Dropped::Upload { files, limit } => {
            let page = Rc::clone(page);
            let spawner = page.ctx.spawner();
            spawner.spawn(Box::pin(async move {
                page.handle_file_upload(files.clone()).await;
                if !page.running() {
                    return;
                }
                if says_limit_again(&files, &limit, |file| page.reason_of(file)) {
                    page.say(&limit, StatusKind::Error);
                }
            }));
        }
    }
}

/// The `clipboardData` of a paste event as the rules read it.
fn read_clipboard(data: &DataTransfer) -> Clipboard<File> {
    let list = data.items();
    let items = (0..list.length())
        .map(|index| {
            list.get(index).map(|item| {
                let kind = item.kind();
                let mime = item.type_();
                let file = if kind == "file" && mime.starts_with("image/") {
                    item.get_as_file().ok().flatten()
                } else {
                    None
                };
                ClipItem { kind, mime, file }
            })
        })
        .collect();
    let files = data
        .files()
        .map(|list| {
            files_of(&list)
                .into_iter()
                .map(|file| {
                    Some(ClipFile {
                        mime: file.type_(),
                        file,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let html = data.get_data("text/html").unwrap_or_default();
    let mut plain = data.get_data("text/plain").unwrap_or_default();
    if plain.is_empty() {
        plain = data.get_data("text").unwrap_or_default();
    }
    Clipboard {
        items,
        files,
        html,
        plain,
    }
}

/// `new File([bytes], name, { type, lastModified })` for a picture that came as a data URI.
fn file_of_decoded(decoded: &Decoded) -> Option<File> {
    let options = FilePropertyBag::new();
    options.set_type(&decoded.mime);
    options.set_last_modified(decoded.last_modified);
    let bytes = Uint8Array::from(decoded.bytes.as_slice());
    File::new_with_u8_array_sequence_and_options(&Array::of1(&bytes), &decoded.name, &options).ok()
}

/// `initializePasteFunction`.
fn initialize_paste_function(page: &Rc<ImagePage>) -> Result<Vec<Listener>, aiia_ui_web::WebError> {
    let document = dom::document()?;
    let weak = Rc::downgrade(page);
    let listener = Listener::add(document.as_ref(), "paste", move |event: Event| {
        let Some(page) = ImagePage::live(&weak) else {
            return;
        };
        on_paste(&page, &event);
    })?;
    Ok(vec![listener])
}

fn on_paste(page: &Rc<ImagePage>, event: &Event) {
    let Some(data) = event
        .dyn_ref::<ClipboardEvent>()
        .and_then(ClipboardEvent::clipboard_data)
    else {
        return;
    };
    // The paste works only while the answer box has the focus.
    let focused = dom::document()
        .ok()
        .and_then(|document| document.active_element());
    let els = page.els();
    let textarea: &web_sys::Element = els.feedback_text.as_ref();
    if focused.as_ref() != Some(textarea) {
        return;
    }
    let Some(plan) = plan(read_clipboard(&data), page.now()) else {
        return;
    };
    if plan.prevent_default {
        event.prevent_default();
    }
    let page = Rc::clone(page);
    let spawner = page.ctx.spawner();
    spawner.spawn(Box::pin(async move {
        let mut added = 0usize;
        for pasted in plan.files {
            let file = match pasted {
                Pasted::File(file) => Some(file),
                Pasted::Decoded(decoded) => file_of_decoded(&decoded),
            };
            if let Some(file) = file
                && page.add_image(file).await
            {
                added += 1;
            }
            if !page.running() {
                return;
            }
        }
        page.sync_visibility();
        if let Some(status) = clipboard_status(added) {
            page.say_status(&status);
        }
    }));
}

/// `initializeFileSelection`: the button opens the picker of the file input, and the input hands
/// its files to the upload.
fn initialize_file_selection(page: &Rc<ImagePage>) -> Result<Vec<Listener>, aiia_ui_web::WebError> {
    let els = page.els();
    let input = els.file_upload_input.clone();
    let button = els.upload_image_btn.clone();
    let mut guards = Vec::new();
    if dom::attr(button.as_ref(), WIRED).is_none() {
        dom::set_attr(button.as_ref(), WIRED, "1");
        let input = input.clone();
        guards.push(Listener::add(button.as_ref(), "click", move |_: Event| {
            input.click();
        })?);
    }
    if dom::attr(input.as_ref(), WIRED).is_none() {
        dom::set_attr(input.as_ref(), WIRED, "1");
        let weak = Rc::downgrade(page);
        let source = input.clone();
        guards.push(Listener::add(input.as_ref(), "change", move |_: Event| {
            let Some(page) = ImagePage::live(&weak) else {
                return;
            };
            let files = source
                .files()
                .map(|list| files_of(&list))
                .unwrap_or_default();
            if files.is_empty() {
                return;
            }
            let upload = Rc::clone(&page);
            page.ctx.spawner().spawn(Box::pin(async move {
                upload.handle_file_upload(files).await;
            }));
            // The list of the input is live, and the files were copied before it is emptied.
            source.set_value("");
        })?);
    }
    Ok(guards)
}

/// The click on `#clear-all-images-btn`.
fn initialize_clear_button(page: &Rc<ImagePage>) -> Result<Vec<Listener>, aiia_ui_web::WebError> {
    let els = page.els();
    let button: &HtmlElement = els.clear_all_images_btn.as_ref();
    if dom::attr(button.as_ref(), WIRED).is_some() {
        return Ok(Vec::new());
    }
    dom::set_attr(button.as_ref(), WIRED, "1");
    let weak = Rc::downgrade(page);
    let listener = Listener::add(button.as_ref(), "click", move |_: Event| {
        if let Some(page) = ImagePage::live(&weak) {
            page.clear_all_images();
        }
    })?;
    Ok(vec![listener])
}
