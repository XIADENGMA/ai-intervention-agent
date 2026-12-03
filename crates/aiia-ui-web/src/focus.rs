//! Focus helpers that the dialogs share: `focus({ preventScroll: true })` and the Tab trap of
//! `DOMSecurity.trapTabFocus`.

use js_sys::{Function, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, HtmlElement, KeyboardEvent};

use crate::dom;

/// The controls that a Tab can reach inside a panel, as the old selector lists them.
const FOCUSABLE: &str = "button:not([disabled]),[href],input:not([disabled]):not([type=\"hidden\"]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex=\"-1\"])";

/// `element.focus(options)`. `Err` when the element has no `focus` function or the call threw.
fn call_focus(element: &Element, options: Option<&JsValue>) -> Result<(), JsValue> {
    let function = Reflect::get(element, &JsValue::from_str("focus"))?
        .dyn_into::<Function>()
        .map_err(|_| JsValue::UNDEFINED)?;
    match options {
        Some(options) => function.call1(element, options),
        None => function.call0(element),
    }
    .map(|_| ())
}

/// `element.focus({ preventScroll: true })`, and plain `element.focus()` when that throws. `true`
/// when a call went through, which is not the same as the focus having moved: an element that
/// cannot take the focus takes the call in silence. `false` when the element has no `focus`
/// function or both calls threw.
pub fn focus_without_scroll(element: &Element) -> bool {
    let options = Object::new();
    let marked = Reflect::set(
        &options,
        &JsValue::from_str("preventScroll"),
        &JsValue::TRUE,
    )
    .is_ok();
    if marked && call_focus(element, Some(&options)).is_ok() {
        return true;
    }
    call_focus(element, None).is_ok()
}

/// `DOMSecurity.trapTabFocus(panel, event)`: on the last visible control of the panel Tab goes to
/// the first, and on the first Shift+Tab goes to the last. A control counts when it is rendered
/// (`offsetParent` is not null) and has no `aria-hidden`. Any other key is left alone.
pub fn trap_tab_focus(panel: &Element, event: &KeyboardEvent) {
    if event.key() != "Tab" {
        return;
    }
    let mut first: Option<Element> = None;
    let mut last: Option<Element> = None;
    for control in dom::query_all_in(panel, FOCUSABLE) {
        // An element that is not an HTML element has no `offsetParent`, which is `undefined` and
        // not `null`, so the old test keeps it.
        let hidden = control
            .dyn_ref::<HtmlElement>()
            .is_some_and(|html| html.offset_parent().is_none());
        if hidden || control.has_attribute("aria-hidden") {
            continue;
        }
        if first.is_none() {
            first = Some(control.clone());
        }
        last = Some(control);
    }
    let (Some(first), Some(last)) = (first, last) else {
        return;
    };
    let active = dom::document()
        .ok()
        .and_then(|document| document.active_element());
    if event.shift_key() && active.as_ref() == Some(&first) {
        event.prevent_default();
        let _ = call_focus(&last, None);
    } else if !event.shift_key() && active.as_ref() == Some(&last) {
        event.prevent_default();
        let _ = call_focus(&first, None);
    }
}
