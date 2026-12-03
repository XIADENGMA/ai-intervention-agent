//! The pictures of a message that open large: `enablePromptImageZoom` (`app.js:985`).
//!
//! The Markdown pass has already dropped the pictures that the page does not allow. This makes the
//! ones that stayed behave as buttons. A click, or Enter or Space when Tab has brought focus there,
//! opens the picture in the viewer. A picture inside a link keeps doing what its link does, and a
//! picture that failed to load has nothing to show, so neither is touched.

use std::cell::RefCell;

use aiia_ui_core::js::trim;
use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlImageElement, KeyboardEvent};

use crate::app_ctx::AppCtx;
use crate::seams::Args;

/// The marker that says a picture is a button already.
const MARK: &str = "data-aiia-zoom";

/// What `openPromptImage(image)` does. Gives whether the viewer opened.
fn open_prompt_image(ctx: &AppCtx, image: &Element) -> bool {
    let Some(picture) = image.dyn_ref::<HtmlImageElement>() else {
        return false;
    };
    if picture.complete() && picture.natural_width() == 0 {
        return false;
    }
    // `image.currentSrc || image.src || image.getAttribute("src") || ""`
    let src = [
        picture.current_src(),
        picture.src(),
        dom::attr(image, "src").unwrap_or_default(),
    ]
    .into_iter()
    .find(|candidate| !candidate.is_empty())
    .unwrap_or_default();
    if src.is_empty() {
        return false;
    }
    let alt = dom::attr(image, "alt").unwrap_or_default();
    ctx.seams().viewer.open_from_prompt(&src, trim(&alt))
}

/// The key of a keydown that opens the picture, with no modifier held.
fn opens_on(event: &KeyboardEvent) -> bool {
    if event.default_prevented() {
        return false;
    }
    if event.ctrl_key() || event.meta_key() || event.alt_key() || event.shift_key() {
        return false;
    }
    matches!(event.key().as_str(), "Enter" | " " | "Spacebar")
}

fn current_element(event: &Event) -> Option<Element> {
    event
        .current_target()
        .and_then(|target| target.dyn_into::<Element>().ok())
}

/// The three listeners of one picture.
struct Zoomed {
    image: Element,
    _guards: [Listener; 3],
}

/// The pictures that have listeners, with the element they were made for.
#[derive(Default)]
pub struct Zoom {
    zoomed: RefCell<Vec<(Element, Zoomed)>>,
}

impl Zoom {
    /// `enablePromptImageZoom(container)`.
    pub fn enable(&self, ctx: AppCtx, container: &Element) {
        // The message was written again: a picture opened from the old one has nothing to belong to.
        ctx.seams().viewer.close_from_prompt();

        // The old pictures of this container left with the old markup. Their guards go now.
        self.zoomed.borrow_mut().retain(|(owner, picture)| {
            !owner.is_same_node(Some(container)) || container.contains(Some(&picture.image))
        });

        for image in dom::query_all_in(container, "img[src]") {
            if dom::attr(&image, MARK).as_deref() == Some("1") {
                continue;
            }
            if image.closest("a[href]").ok().flatten().is_some() {
                continue;
            }
            if let Some(picture) = image.dyn_ref::<HtmlImageElement>()
                && picture.complete()
                && picture.natural_width() == 0
            {
                continue;
            }
            set_attributes(&ctx, &image);
            // `addEventListener` with the same function twice adds it once: a picture that lost its
            // mark to a failed load gets the mark again and keeps its listeners.
            let known = self
                .zoomed
                .borrow()
                .iter()
                .any(|(_, zoomed)| zoomed.image.is_same_node(Some(&image)));
            if !known && let Some(zoomed) = listen(ctx, &image) {
                self.zoomed.borrow_mut().push((container.clone(), zoomed));
            }
        }
    }

    /// How many pictures the page holds listeners for. The browser test reads it.
    pub fn len(&self) -> usize {
        self.zoomed.borrow().len()
    }
}

/// The mark, the role and the label of a picture that opens large.
fn set_attributes(ctx: &AppCtx, image: &Element) {
    let alt = trim(&dom::attr(image, "alt").unwrap_or_default()).to_owned();
    dom::set_attr(image, MARK, "1");
    dom::set_attr(image, "tabindex", "0");
    dom::set_attr(image, "role", "button");
    let label = if alt.is_empty() {
        ctx.seams().translate.t("page.imageEnlarge", None)
    } else {
        let mut args = Args::new();
        args.insert("name".to_owned(), alt.into());
        ctx.seams()
            .translate
            .t("page.imageEnlargeNamed", Some(&args))
    };
    dom::set_attr(image, "aria-label", &label);
}

fn listen(ctx: AppCtx, image: &Element) -> Option<Zoomed> {
    let click = Listener::add::<Event>(image, "click", move |event| {
        if let Some(image) = current_element(&event) {
            open_prompt_image(&ctx, &image);
        }
    })
    .ok()?;
    let keydown = Listener::add::<KeyboardEvent>(image, "keydown", move |event| {
        if !opens_on(&event) {
            return;
        }
        // Keeps Space from scrolling the page, and keeps the Enter that opens the picture from
        // reaching the close button that takes focus as the picture opens.
        event.prevent_default();
        if let Some(image) = event
            .current_target()
            .and_then(|target| target.dyn_into::<Element>().ok())
        {
            open_prompt_image(&ctx, &image);
        }
    })
    .ok()?;
    let error = Listener::add::<Event>(image, "error", |event| {
        if let Some(image) = current_element(&event) {
            for name in [MARK, "tabindex", "role", "aria-label"] {
                dom::remove_attr(&image, name);
            }
        }
    })
    .ok()?;
    Some(Zoomed {
        image: image.clone(),
        _guards: [click, keydown, error],
    })
}
