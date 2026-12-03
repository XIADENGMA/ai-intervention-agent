//! An element of the page as the place where a message is painted.

use std::rc::Weak;

use aiia_ui_render::{Rendered, render_using};
use aiia_ui_web::dom::{self, TrustedHtml};
use wasm_bindgen::JsValue;
use web_sys::{Element, Url, console};

use super::page::Describer;
use super::{js, marked};
use crate::description::flow::{Body, Marks, Put, Surface};

const CONTENT_MARK: &str = "data-rendered-content";
const PROMPT_MARK: &str = "data-rendered-prompt";

/// Whether the browser reads an image source as an `http:` or `https:` address, which is the
/// question `classifyPromptImage` asks with `new URL(target, window.location.href)`.
pub fn browser_reads_a_web_url(target: &str) -> bool {
    let Some(base) = web_sys::window().and_then(|window| window.location().href().ok()) else {
        return false;
    };
    match Url::new_with_base(target, &base) {
        Ok(url) => matches!(url.protocol().as_str(), "http:" | "https:"),
        Err(_) => false,
    }
}

/// The element and the page that the steps after the markup run on. It holds the page weakly: a
/// frame that waits for its turn keeps the surface, and the page keeps the frame.
pub struct WebSurface {
    page: Weak<Describer>,
    element: Element,
}

impl WebSurface {
    pub fn new(page: Weak<Describer>, element: Element) -> Self {
        Self { page, element }
    }
}

impl Surface for WebSurface {
    fn marks(&self) -> Marks {
        Marks {
            content: dom::attr(&self.element, CONTENT_MARK),
            prompt: dom::attr(&self.element, PROMPT_MARK),
            has_children: self.element.has_child_nodes(),
        }
    }

    fn forget_i18n(&self) {
        dom::remove_attr(&self.element, "data-i18n");
    }

    fn show_loading(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let text = page.ctx().seams().translate.t("page.loading", None);
        dom::set_text(&self.element, &text);
    }

    fn render(&self, text: &str) -> Rendered {
        render_using(text, &browser_reads_a_web_url, &marked::parse)
    }

    fn put(&self, html: &str, _body: Body, how: Put) {
        let html = TrustedHtml::new(html);
        match how {
            Put::Direct => dom::set_html(&self.element, &html),
            Put::Copied => {
                // The markup is parsed in a `<div>` of its own and the children move over, as
                // `renderMarkdownContent` does. The element is empty while they move.
                let Ok(holder) = dom::create("div") else {
                    dom::set_html(&self.element, &html);
                    return;
                };
                dom::set_html(&holder, &html);
                dom::clear(&self.element);
                while let Some(child) = holder.first_child() {
                    if self.element.append_child(&child).is_err() {
                        break;
                    }
                }
            }
        }
    }

    fn mark_content(&self, content: &str) {
        dom::set_attr(&self.element, CONTENT_MARK, content);
    }

    fn mark_prompt(&self, prompt: &str) {
        dom::set_attr(&self.element, PROMPT_MARK, prompt);
    }

    fn highlight(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        // The hooks go in when Prism is first there, which may be after the page started.
        page.ensure_prism();
        let Some(prism) = js::global("Prism") else {
            return;
        };
        if let Err(error) = js::call(&prism, "highlightAllUnder", &[&self.element]) {
            console::warn_2(&JsValue::from_str("Prism highlight failed:"), &error);
        }
    }

    fn add_copy_buttons(&self) {
        if let Some(page) = self.page.upgrade() {
            page.copy().add_to(page.ctx(), &self.element);
        }
    }

    fn enable_zoom(&self) {
        if let Some(page) = self.page.upgrade() {
            page.zoom().enable(page.ctx(), &self.element);
        }
    }

    fn typeset(&self) {
        if let Some(page) = self.page.upgrade() {
            page.math().typeset_if_needed(&self.element);
        }
    }
}
