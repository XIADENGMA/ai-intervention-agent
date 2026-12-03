//! The part of the shell that the live updates write and read: the status pill of the stream, the
//! two pages (a task or the waiting card), the answer box and the path of the config file.
//!
//! The driver codes against [`Page`]. [`WebPage`] writes the elements of the shell. A test uses the
//! fake in `fakes.rs`, which keeps the same facts in memory.

use std::rc::Rc;

use aiia_ui_web::dom;
use aiia_ui_web::els::Els;

use crate::seams::Render;
use crate::tasks_sync::pill::Pill;

/// The parts of the shell that take a `display` of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// `#content-container`: the page of a task.
    Content,
    /// `#no-content-container`: the waiting card.
    NoContent,
    /// `#no-content-buttons`: the buttons under the waiting card.
    NoContentButtons,
}

pub trait Page {
    /// `_setSseStatus`: write the pill (`multi_task.js:940-964`).
    fn show_pill(&self, pill: &Pill);
    /// `element.style.display` of a part, as the text that the script wrote. Empty when it wrote
    /// none.
    fn display(&self, part: Part) -> String;
    /// `setElementDisplayById` (`app.js:1106`).
    fn set_display(&self, part: Part, value: &str);
    /// `document.body.classList` gains or loses `no-content-mode`.
    fn set_no_content_mode(&self, on: bool);
    /// `#task-tabs-container` gains the class `hidden`.
    fn hide_task_tabs(&self);
    /// `enableSubmitButton` (`app.js:1146`): the submit button, the insert button and the answer
    /// box take input.
    fn enable_inputs(&self);
    /// `document.getElementById("feedback-text").value`.
    fn answer_text(&self) -> String;
    /// `renderMarkdownContent(#description, text, true)` of `loadConfig`.
    fn render_prompt(&self, render: &dyn Render, text: &str);
    /// The config path of the settings dialog: `#config-file-path` takes the value and loses its
    /// translation key (`multi_task.js:821-827`).
    fn set_config_file_path(&self, path: &str);
}

/// The shell of the page.
pub struct WebPage {
    els: Rc<Els>,
}

impl WebPage {
    pub fn new(els: Rc<Els>) -> Self {
        Self { els }
    }

    fn element(&self, part: Part) -> &web_sys::HtmlElement {
        match part {
            Part::Content => &self.els.content_container,
            Part::NoContent => &self.els.no_content_container,
            Part::NoContentButtons => &self.els.no_content_buttons,
        }
    }
}

impl Page for WebPage {
    fn show_pill(&self, pill: &Pill) {
        let element = &self.els.sse_status_indicator;
        dom::set_attr(element, "data-sse-state", pill.state);
        dom::set_attr(element, "title", &pill.description);
        dom::set_attr(element, "aria-label", &pill.description);
        dom::set_attr(element, "data-i18n-title", pill.description_key);
        dom::set_attr(element, "data-i18n-aria-label", pill.description_key);
        if let Some(words) = dom::query_in::<web_sys::Element>(element, ".sse-status-label") {
            dom::set_attr(&words, "data-i18n", pill.words_key);
            dom::set_text(&words, &pill.words);
        }
    }

    fn display(&self, part: Part) -> String {
        self.element(part)
            .style()
            .get_property_value("display")
            .unwrap_or_default()
    }

    fn set_display(&self, part: Part, value: &str) {
        dom::set_style(self.element(part), "display", value);
    }

    fn set_no_content_mode(&self, on: bool) {
        if let Some(body) = dom::body() {
            dom::toggle_class(&body, "no-content-mode", on);
        }
    }

    fn hide_task_tabs(&self) {
        dom::add_class(&self.els.task_tabs_container, "hidden");
    }

    fn enable_inputs(&self) {
        self.els.submit_btn.set_disabled(false);
        self.els.insert_code_btn.set_disabled(false);
        self.els.feedback_text.set_disabled(false);
    }

    fn answer_text(&self) -> String {
        self.els.feedback_text.value()
    }

    fn render_prompt(&self, render: &dyn Render, text: &str) {
        render.markdown_into(&self.els.description, text);
    }

    fn set_config_file_path(&self, path: &str) {
        self.els.config_file_path.set_value(path);
        dom::remove_attr(&self.els.config_file_path, "data-i18n-value");
    }
}
