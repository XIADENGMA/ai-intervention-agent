//! Element lookup, class and attribute helpers, and the setters that write text and HTML.
//!
//! The page writes text and attributes. It sets raw HTML in one place, the rendered prompt, and
//! only through [`TrustedHtml`]. A helper that a browser refuses logs a warning and goes on, so a
//! bad class name cannot take the page down.

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, HtmlElement, Node, NodeList, Window};

use crate::error::{WebError, warn};

pub fn window() -> Result<Window, WebError> {
    web_sys::window().ok_or(WebError::NoWindow)
}

pub fn document() -> Result<Document, WebError> {
    window()?.document().ok_or(WebError::NoDocument)
}

pub fn body() -> Option<HtmlElement> {
    document().ok()?.body()
}

/// The `<html>` element, where the page keeps `lang`, `dir` and `data-theme`.
pub fn document_element() -> Option<Element> {
    document().ok()?.document_element()
}

/// The element with this id, as the type `T`. `None` when there is none or it has another type.
pub fn by_id<T: JsCast>(id: &str) -> Option<T> {
    document().ok()?.get_element_by_id(id)?.dyn_into().ok()
}

pub fn query<T: JsCast>(selector: &str) -> Option<T> {
    document()
        .ok()?
        .query_selector(selector)
        .ok()??
        .dyn_into()
        .ok()
}

pub fn query_in<T: JsCast>(root: &Element, selector: &str) -> Option<T> {
    root.query_selector(selector).ok()??.dyn_into().ok()
}

pub fn query_all(selector: &str) -> Vec<Element> {
    document()
        .ok()
        .and_then(|document| document.query_selector_all(selector).ok())
        .map(elements)
        .unwrap_or_default()
}

pub fn query_all_in(root: &Element, selector: &str) -> Vec<Element> {
    root.query_selector_all(selector)
        .map(elements)
        .unwrap_or_default()
}

fn elements(list: NodeList) -> Vec<Element> {
    (0..list.length())
        .filter_map(|index| list.item(index)?.dyn_into().ok())
        .collect()
}

pub fn create(tag: &str) -> Result<Element, WebError> {
    document()?
        .create_element(tag)
        .map_err(|error| WebError::from_js(&error))
}

pub fn create_html(tag: &str) -> Result<HtmlElement, WebError> {
    create(tag)?
        .dyn_into()
        .map_err(|_| WebError::Js(format!("`{tag}` is not an HTML element")))
}

pub fn add_class(element: &Element, class: &str) {
    if let Err(error) = element.class_list().add_1(class) {
        warn("classList.add", &error);
    }
}

pub fn remove_class(element: &Element, class: &str) {
    if let Err(error) = element.class_list().remove_1(class) {
        warn("classList.remove", &error);
    }
}

pub fn toggle_class(element: &Element, class: &str, on: bool) {
    if on {
        add_class(element, class);
    } else {
        remove_class(element, class);
    }
}

pub fn has_class(element: &Element, class: &str) -> bool {
    element.class_list().contains(class)
}

/// `element[name] = value`, a JavaScript property and not an attribute. The page's translation
/// pass writes `title`, `placeholder`, `alt` and `value` this way, and the write must also work
/// on an element that has no such property, where it sets a plain property and shows nothing.
pub fn set_property(element: &Element, name: &str, value: &str) {
    if let Err(error) =
        js_sys::Reflect::set(element, &JsValue::from_str(name), &JsValue::from_str(value))
    {
        warn(name, &error);
    }
}

pub fn set_attr(element: &Element, name: &str, value: &str) {
    if let Err(error) = element.set_attribute(name, value) {
        warn("setAttribute", &error);
    }
}

pub fn remove_attr(element: &Element, name: &str) {
    if let Err(error) = element.remove_attribute(name) {
        warn("removeAttribute", &error);
    }
}

pub fn attr(element: &Element, name: &str) -> Option<String> {
    element.get_attribute(name)
}

/// Write `textContent`: the text is not parsed, so no markup in it can run.
pub fn set_text(node: &Node, text: &str) {
    node.set_text_content(Some(text));
}

/// Remove every child, as `DOMSecurity.clearContent` does.
pub fn clear(node: &Node) {
    node.set_text_content(None);
}

pub fn set_style(element: &HtmlElement, property: &str, value: &str) {
    if let Err(error) = element.style().set_property(property, value) {
        warn("style.setProperty", &error);
    }
}

pub fn remove_style(element: &HtmlElement, property: &str) {
    if let Err(error) = element.style().remove_property(property) {
        warn("style.removeProperty", &error);
    }
}

/// HTML that the page may hand to `innerHTML`.
///
/// The page sets raw HTML in one place, the rendered prompt (tier 3 of the DOM strategy in
/// `architecture.md`). The renderer escapes text and filters links and images before it builds the
/// string. A type at the call site makes each such place easy to find and to review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedHtml(String);

impl TrustedHtml {
    pub fn new(html: impl Into<String>) -> Self {
        Self(html.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub fn set_html(element: &Element, html: &TrustedHtml) {
    element.set_inner_html(html.as_str());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusted_html_keeps_the_string_it_was_given() {
        let html = TrustedHtml::new("<p>a &amp; b</p>");
        assert_eq!(html.as_str(), "<p>a &amp; b</p>");
    }
}
