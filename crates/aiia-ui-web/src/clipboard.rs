//! Copy text to the clipboard, with the fallback of `DOMSecurity.writeTextToClipboard`.
//!
//! Safari lets a clipboard write through only when the call starts inside the click handler.
//! [`begin_write`] therefore does its first step at once, and the waiting goes to
//! [`PendingCopy::finish`]:
//!
//! ```ignore
//! let pending = clipboard::begin_write(&text);   // in the handler, before any await
//! spawn_local(async move { let copied = pending.finish().await; /* show the result */ });
//! ```

use js_sys::{Function, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Document, Element, HtmlDocument, HtmlElement, HtmlTextAreaElement, Range, Selection,
};

use crate::dom;
use crate::error::warn;

/// A copy that has started. The result is known at once when the browser has no clipboard API,
/// and after the promise settles when it has.
pub enum PendingCopy {
    Done(bool),
    Waiting(Promise, String),
}

impl PendingCopy {
    /// Wait for the write. When the browser refuses, for example for lack of permission, the
    /// copy through a selection runs as a second try. The result says whether any way worked.
    pub async fn finish(self) -> bool {
        match self {
            Self::Done(copied) => copied,
            Self::Waiting(promise, text) => match JsFuture::from(promise).await {
                Ok(_) => true,
                Err(_) => copy_through_selection(&text),
            },
        }
    }
}

/// Start the copy. Call it from inside the user's gesture, before the first `await`.
pub fn begin_write(text: &str) -> PendingCopy {
    match call_write_text(text) {
        Some(promise) => PendingCopy::Waiting(promise, text.to_owned()),
        None => PendingCopy::Done(copy_through_selection(text)),
    }
}

/// `navigator.clipboard.writeText(text)`, or `None` when the page has no such function or the
/// call threw. The lookup goes through `Reflect` because `navigator.clipboard` does not exist on
/// an insecure page, and a typed call on `undefined` would trap.
fn call_write_text(text: &str) -> Option<Promise> {
    let navigator = dom::window().ok()?.navigator();
    let clipboard = Reflect::get(&navigator, &JsValue::from_str("clipboard")).ok()?;
    if clipboard.is_undefined() || clipboard.is_null() {
        return None;
    }
    let write: Function = Reflect::get(&clipboard, &JsValue::from_str("writeText"))
        .ok()?
        .dyn_into()
        .ok()?;
    write
        .call1(&clipboard, &JsValue::from_str(text))
        .ok()?
        .dyn_into()
        .ok()
}

/// Copy with a hidden `<textarea>` and `document.execCommand("copy")`. The focus and the
/// selection of the page come back afterwards, whatever the result.
pub fn copy_through_selection(text: &str) -> bool {
    let Ok(document) = dom::document() else {
        return false;
    };
    let previous_focus = document.active_element();
    let selection = document.get_selection().ok().flatten();
    let saved = saved_ranges(selection.as_ref());
    let helper = place_helper(&document, text);
    let copied = helper.is_some() && exec_copy(&document);
    if let Some(helper) = helper {
        helper.remove();
    }
    restore(previous_focus.as_ref(), selection.as_ref(), &saved);
    copied
}

fn saved_ranges(selection: Option<&Selection>) -> Vec<Range> {
    selection
        .map(|selection| {
            (0..selection.range_count())
                .filter_map(|index| selection.get_range_at(index).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn place_helper(document: &Document, text: &str) -> Option<HtmlTextAreaElement> {
    let helper: HtmlTextAreaElement = document.create_element("textarea").ok()?.dyn_into().ok()?;
    helper.set_value(text);
    dom::set_attr(&helper, "readonly", "");
    dom::set_attr(&helper, "aria-hidden", "true");
    for (property, value) in [
        ("position", "fixed"),
        ("top", "-1000px"),
        ("left", "-1000px"),
        ("opacity", "0"),
    ] {
        dom::set_style(&helper, property, value);
    }
    document.body()?.append_child(&helper).ok()?;
    helper.select();
    Some(helper)
}

fn exec_copy(document: &Document) -> bool {
    document
        .dyn_ref::<HtmlDocument>()
        .and_then(|document| document.exec_command("copy").ok())
        .unwrap_or(false)
}

fn restore(previous_focus: Option<&Element>, selection: Option<&Selection>, saved: &[Range]) {
    if let Some(element) = previous_focus.and_then(|element| element.dyn_ref::<HtmlElement>()) {
        let options = web_sys::FocusOptions::new();
        options.set_prevent_scroll(true);
        if let Err(error) = element.focus_with_options(&options) {
            warn("focus", &error);
        }
    }
    let Some(selection) = selection else {
        return;
    };
    if saved.is_empty() {
        return;
    }
    if let Err(error) = selection.remove_all_ranges() {
        warn("removeAllRanges", &error);
        return;
    }
    for range in saved {
        if let Err(error) = selection.add_range(range) {
            warn("addRange", &error);
        }
    }
}
