//! The large view of a picture: `openImageModal` and its neighbours in `image-upload.js`.
//!
//! The view is one element that shows one image and one caption. The old code keeps four things
//! outside the DOM: the element that had the focus when the view opened, whether the keydown
//! listeners are on the document, who opened the picture that shows, and a serial that tells a
//! late `load` event which opening it belongs to. [`Modal`] keeps the same four. Everything that
//! touches the page goes through [`ModalHost`], so the order of the calls is the order of the old
//! code and a host test can record it.

use super::tile::Words;
use crate::jscompat;

/// Who opened the picture that shows. The message of the agent opens its own pictures with the
/// source `prompt`, so that writing the message again closes them. A picture that the user
/// attached has no source and stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    Attached,
    Prompt,
}

/// What the browser knows of the pixels of the image of the view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pixels {
    /// `complete`: the image holds the pixels of its present `src`, not those of the one before.
    pub complete: bool,
    /// `naturalWidth`.
    pub width: f64,
    /// `naturalHeight`.
    pub height: f64,
}

/// The page, as far as the view touches it. `E` is an element of the page that can get the focus.
pub trait ModalHost<E> {
    /// `#image-modal`, `#modal-image` and `#modal-info` are all in the page.
    fn has_parts(&self) -> bool;
    /// The view has the class `show`.
    fn is_shown(&self) -> bool;
    /// `modalImage.src = src` and then `modalImage.alt = alt`.
    fn set_image(&mut self, src: &str, alt: &str);
    /// `modalInfo.textContent = text`.
    fn set_caption(&mut self, text: &str);
    /// The pixels of the image now.
    fn pixels(&self) -> Pixels;
    /// Listen once for the next `load` of the image. When the event comes, the host calls
    /// [`Modal::on_load`] with this `serial` and `label`. A listener of an older opening stays
    /// where it is, and is ignored by the serial.
    fn listen_load(&mut self, serial: u64, label: &str);
    /// `document.activeElement`.
    fn active_element(&self) -> Option<E>;
    /// `modal.removeAttribute("hidden")`, then `modal.classList.add("show")`.
    fn show(&mut self);
    /// `modal.classList.remove("show")`, then `modal.setAttribute("hidden", "")`. Is false when
    /// the modal is not in the page, and then nothing was done.
    fn hide(&mut self) -> bool;
    /// Add the two keydown listeners to the document: the one for Escape, then the one for Tab.
    fn attach_keys(&mut self);
    /// Remove them.
    fn detach_keys(&mut self);
    /// The close button is in the page.
    fn has_close_button(&self) -> bool;
    /// Focus the close button. The page ignores a refusal.
    fn focus_close_button(&mut self);
    /// `event.preventDefault()` of the key that is being handled.
    fn prevent_default(&mut self);
    /// `modalImage.removeAttribute("src")` when the image is in the page.
    fn clear_image_src(&mut self);
    /// `document.contains(element)`.
    fn in_document(&self, element: &E) -> bool;
    /// Focus `element`. The page ignores a refusal.
    fn focus(&mut self, element: &E);
}

/// The call that opens the view.
#[derive(Debug, Clone, Copy)]
pub struct Open<'a> {
    /// The source of the image: an object URL, a data URI, or a link.
    pub src: &'a str,
    pub name: &'a str,
    /// The size in bytes of a picture that the user attached. `None` for a picture of the
    /// message, and for a size that is no number. A size that is no finite number counts as none.
    pub size: Option<f64>,
    pub source: Source,
}

/// The state of the view.
#[derive(Debug, Clone)]
pub struct Modal<E> {
    previous: Option<E>,
    keys_attached: bool,
    source: Source,
    serial: u64,
}

impl<E> Default for Modal<E> {
    fn default() -> Self {
        Modal {
            previous: None,
            keys_attached: false,
            source: Source::Attached,
            serial: 0,
        }
    }
}

impl<E> Modal<E> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn source(&self) -> Source {
        self.source
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn keys_attached(&self) -> bool {
        self.keys_attached
    }

    /// The element that gets the focus back when the view closes.
    pub fn previous(&self) -> Option<&E> {
        self.previous.as_ref()
    }

    /// `openImageModal`. It is true when the view opened, and false when a part of it is missing.
    ///
    /// The element that had the focus is kept only by the opening that shows the view. Another
    /// opening while it shows keeps the first one, and does not move the focus.
    pub fn open(
        &mut self,
        request: Open<'_>,
        host: &mut dyn ModalHost<E>,
        words: &dyn Words,
    ) -> bool {
        if !host.has_parts() {
            return false;
        }
        let was_open = host.is_shown();
        self.serial += 1;
        self.source = request.source;

        host.set_image(request.src, request.name);
        self.set_caption(request.name, request.size, host, words);

        if !was_open {
            self.previous = host.active_element();
        }
        host.show();
        if !self.keys_attached {
            host.attach_keys();
            self.keys_attached = true;
        }
        if !was_open && host.has_close_button() {
            host.focus_close_button();
        }
        true
    }

    /// `_setImageModalCaption`. A picture that the user attached has a file size, and the caption
    /// gives it. A picture of the message has none, so the caption gives the pixels that the
    /// browser read from it, as soon as the image is complete.
    fn set_caption(
        &self,
        name: &str,
        size: Option<f64>,
        host: &mut dyn ModalHost<E>,
        words: &dyn Words,
    ) {
        if let Some(size) = size.filter(|size| size.is_finite()) {
            let number = words.number(size / 1024.0, 2);
            host.set_caption(&words.t("status.sizeLabelKB", &[("name", name), ("size", &number)]));
            return;
        }
        let label = if name.is_empty() {
            words.t("page.imagePreview", &[])
        } else {
            name.to_owned()
        };
        host.set_caption(&label);
        if !show_pixels(&label, host, words) {
            host.listen_load(self.serial, &label);
        }
    }

    /// The `load` event of an opening. A load that belongs to an older opening, or to a view that
    /// has closed since, writes nothing.
    pub fn on_load(
        &self,
        serial: u64,
        label: &str,
        host: &mut dyn ModalHost<E>,
        words: &dyn Words,
    ) {
        if serial == self.serial {
            show_pixels(label, host, words);
        }
    }

    /// `closeImageModal`. It is true when the view is in the page.
    pub fn close(&mut self, host: &mut dyn ModalHost<E>) -> bool {
        let present = host.hide();
        if self.keys_attached {
            host.detach_keys();
            self.keys_attached = false;
        }
        // Nothing is open any more, so a `load` on its way has no caption to write, and the image
        // lets go of its picture.
        self.serial += 1;
        self.source = Source::Attached;
        host.clear_image_src();
        if let Some(previous) = self.previous.take()
            && host.in_document(&previous)
        {
            host.focus(&previous);
        }
        present
    }

    /// `closeImageModalFromPrompt`: the message was written again, so the large picture of the old
    /// one goes with it. A picture that the user attached is not the message's and stays.
    pub fn close_from_prompt(&mut self, host: &mut dyn ModalHost<E>) -> bool {
        if self.source != Source::Prompt {
            return false;
        }
        self.close(host)
    }

    /// A key while the keydown listeners are on the document. Escape closes the view. Tab stays
    /// on the close button, so the focus cannot leave the view.
    pub fn on_key(&mut self, key: &str, host: &mut dyn ModalHost<E>) {
        if key == "Escape" {
            self.close(host);
        }
        if key == "Tab" && host.has_close_button() {
            host.prevent_default();
            host.focus_close_button();
        }
    }

    /// A click that reached the view. A click on the dark background closes it, and a click on
    /// anything inside does not.
    pub fn on_click(&mut self, on_background: bool, host: &mut dyn ModalHost<E>) {
        if on_background {
            self.close(host);
        }
    }
}

/// `showPixels`: the dimensions in the caption, when the browser has them for this image.
fn show_pixels<E>(label: &str, host: &mut dyn ModalHost<E>, words: &dyn Words) -> bool {
    let pixels = host.pixels();
    // A size that is not a number is no size, so the test is written to fail for NaN.
    let has_size = pixels.width > 0.0 && pixels.height > 0.0;
    if !pixels.complete || !has_size {
        return false;
    }
    let width = jscompat::number_to_string(pixels.width.round());
    let height = jscompat::number_to_string(pixels.height.round());
    host.set_caption(&words.t(
        "status.imageDimensionsLabel",
        &[("name", label), ("width", &width), ("height", &height)],
    ));
    true
}
