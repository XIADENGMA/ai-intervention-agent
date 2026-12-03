//! The large view of a picture: the page side of `openImageModal`, `closeImageModal` and
//! `handleModalKeydown` in `image-upload.js`.
//!
//! `Modal` holds the rules and `ModalOps` is the page that it asks: the classes and attributes of
//! `#image-modal`, the image and its caption, the listeners on the document while the view is
//! open, and the focus.

use std::cell::Cell;
use std::rc::Rc;

use aiia_ui_core::image_rules::{ModalHost, Open, Pixels, Source};
use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, KeyboardEvent};

use super::ImagePage;
use crate::seams::ImageViewer;

/// The page, as far as the large view touches it. `event` is the key that is being handled, so
/// that a Tab can be cancelled.
pub(super) struct ModalOps<'a> {
    page: &'a ImagePage,
    event: Option<&'a Event>,
}

const CLOSE_BUTTON: &str = ".image-modal-close";

/// The large view for the other slices. S7 opens the pictures of the message of the agent in it,
/// and the Escape shortcut of S4 closes it when it shows one of them.
impl ImageViewer for ImagePage {
    /// `openImageModal(src, alt, undefined, { source: "prompt" })`.
    fn open_from_prompt(&self, src: &str, alt: &str) -> bool {
        self.open_modal(Open {
            src,
            name: alt,
            size: None,
            source: Source::Prompt,
        })
    }

    /// `closeImageModalFromPrompt`: closes the view when it shows a picture of the message, and
    /// leaves an attached picture alone.
    fn close_from_prompt(&self) -> bool {
        self.modal
            .borrow_mut()
            .close_from_prompt(&mut self.modal_ops())
    }
}

impl ImagePage {
    fn modal_ops(&self) -> ModalOps<'_> {
        ModalOps {
            page: self,
            event: None,
        }
    }

    /// `openImageModal(src, name, size, options)`. Gives `false` when a part of the view is
    /// missing.
    pub fn open_modal(&self, request: Open<'_>) -> bool {
        // The listeners of an earlier opening would be ignored by their serial, so they go.
        self.modal_loads.borrow_mut().clear();
        let words = self.words();
        self.modal
            .borrow_mut()
            .open(request, &mut self.modal_ops(), &words)
    }

    /// `closeImageModal`. Gives whether the view is in the page.
    pub fn close_modal(&self) -> bool {
        self.modal.borrow_mut().close(&mut self.modal_ops())
    }

    /// Whether the view has the class `show`.
    pub fn modal_is_open(&self) -> bool {
        self.modal_ops().is_shown()
    }

    /// A key of the document while the view is open.
    fn on_modal_key(&self, event: &KeyboardEvent) {
        let Ok(mut modal) = self.modal.try_borrow_mut() else {
            return;
        };
        let mut ops = ModalOps {
            page: self,
            event: Some(event.as_ref()),
        };
        modal.on_key(&event.key(), &mut ops);
    }

    /// A `load` of the image of the view.
    fn on_modal_load(&self, serial: u64, label: &str) {
        let Ok(modal) = self.modal.try_borrow() else {
            return;
        };
        modal.on_load(serial, label, &mut self.modal_ops(), &self.words());
    }

    /// A click on the view: on the dark background it closes, and on anything inside it does not.
    pub(super) fn on_modal_click(&self, event: &Event) {
        let Ok(mut modal) = self.modal.try_borrow_mut() else {
            return;
        };
        let background = match (
            event.target(),
            dom::by_id::<web_sys::EventTarget>("image-modal"),
        ) {
            (Some(target), Some(modal_element)) => target == modal_element,
            _ => false,
        };
        modal.on_click(background, &mut self.modal_ops());
    }
}

impl ModalHost<HtmlElement> for ModalOps<'_> {
    fn has_parts(&self) -> bool {
        true
    }

    fn is_shown(&self) -> bool {
        dom::has_class(self.page.els().image_modal.as_ref(), "show")
    }

    fn set_image(&mut self, src: &str, alt: &str) {
        let image = &self.page.els().modal_image;
        image.set_src(src);
        image.set_alt(alt);
    }

    fn set_caption(&mut self, text: &str) {
        dom::set_text(self.page.els().modal_info.as_ref(), text);
    }

    fn pixels(&self) -> Pixels {
        let els = self.page.els();
        Pixels {
            complete: els.modal_image.complete(),
            width: f64::from(els.modal_image.natural_width()),
            height: f64::from(els.modal_image.natural_height()),
        }
    }

    fn listen_load(&mut self, serial: u64, label: &str) {
        let weak = self.page.me.clone();
        let label = label.to_owned();
        let fired = Rc::new(Cell::new(false));
        let listener = Listener::add(
            self.page.els().modal_image.as_ref(),
            "load",
            move |_: Event| {
                // The old listener is made with `{ once: true }`.
                if fired.replace(true) {
                    return;
                }
                if let Some(page) = ImagePage::live(&weak) {
                    page.on_modal_load(serial, &label);
                }
            },
        );
        if let Ok(listener) = listener {
            self.page.modal_loads.borrow_mut().push(listener);
        }
    }

    fn active_element(&self) -> Option<HtmlElement> {
        dom::document()
            .ok()?
            .active_element()?
            .dyn_into::<HtmlElement>()
            .ok()
    }

    fn show(&mut self) {
        let els = self.page.els();
        dom::remove_attr(els.image_modal.as_ref(), "hidden");
        dom::add_class(els.image_modal.as_ref(), "show");
    }

    fn hide(&mut self) -> bool {
        let els = self.page.els();
        dom::remove_class(els.image_modal.as_ref(), "show");
        dom::set_attr(els.image_modal.as_ref(), "hidden", "");
        true
    }

    fn attach_keys(&mut self) {
        let Ok(document) = dom::document() else {
            return;
        };
        let mut keys = Vec::new();
        // One listener for Escape and one for Tab, in that order, as the old script adds them.
        for wanted in ["Escape", "Tab"] {
            let weak = self.page.me.clone();
            let listener =
                Listener::add(document.as_ref(), "keydown", move |event: KeyboardEvent| {
                    if event.key() != wanted {
                        return;
                    }
                    if let Some(page) = ImagePage::live(&weak) {
                        page.on_modal_key(&event);
                    }
                });
            if let Ok(listener) = listener {
                keys.push(listener);
            }
        }
        *self.page.modal_keys.borrow_mut() = keys;
    }

    fn detach_keys(&mut self) {
        // One of these listeners may be the one that is running. The browser frees the closure of
        // a running call when the call returns.
        let keys = std::mem::take(&mut *self.page.modal_keys.borrow_mut());
        drop(keys);
    }

    fn has_close_button(&self) -> bool {
        dom::query::<HtmlElement>(CLOSE_BUTTON).is_some()
    }

    fn focus_close_button(&mut self) {
        if let Some(button) = dom::query::<HtmlElement>(CLOSE_BUTTON) {
            // A refusal to take the focus is not an error for the view.
            let _ = button.focus();
        }
    }

    fn prevent_default(&mut self) {
        if let Some(event) = self.event {
            event.prevent_default();
        }
    }

    fn clear_image_src(&mut self) {
        dom::remove_attr(self.page.els().modal_image.as_ref(), "src");
    }

    fn in_document(&self, element: &HtmlElement) -> bool {
        dom::document()
            .map(|document| document.contains(Some(element.as_ref())))
            .unwrap_or(false)
    }

    fn focus(&mut self, element: &HtmlElement) {
        let _ = element.focus();
    }
}
