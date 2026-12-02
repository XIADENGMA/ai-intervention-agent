//! Where the composer reads and writes: the answer box and the option boxes.
//!
//! [`WebComposerView`] is the page and [`doubles::FakeComposerView`] is a stand-in for tests.
//! The shell always has both elements, because `Els::bind` refuses to start without them, so none
//! of the calls has a case for a missing element.

use std::rc::Rc;

use aiia_ui_core::focus_request::Field;
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use aiia_ui_web::visibility;
use web_sys::{Event, EventInit, HtmlInputElement, console};

/// The attribute that `dataset.renderedTaskId` is. The slice that draws the option boxes writes it.
pub const OPTIONS_OWNER_ATTR: &str = "data-rendered-task-id";

pub trait ComposerView {
    /// `textarea.value`.
    fn text(&self) -> String;
    fn set_text(&self, text: &str);
    fn focus(&self);
    /// Put the caret after the last character, in UTF-16 units as the browser counts.
    fn caret_to_end(&self);
    /// `dispatchEvent(new Event("input", { bubbles: true }))`: every listener of the box runs, as
    /// if somebody had typed.
    fn fire_input(&self);
    /// `options-container.dataset.renderedTaskId`: the task that the boxes on screen were drawn
    /// for, or nothing before the first drawing.
    fn options_owner(&self) -> Option<String>;
    /// The `checked` flag of each `input[type="checkbox"]` in the options container, in order.
    fn option_states(&self) -> Vec<bool>;
    /// Whether the answer box takes focus: it may be hidden while the page shows another card.
    fn box_field(&self) -> Field;
    /// `document.hidden`.
    fn page_hidden(&self) -> bool;
}

/// The composer in the page.
pub struct WebComposerView {
    els: Rc<Els>,
}

impl WebComposerView {
    pub fn new(els: Rc<Els>) -> Self {
        Self { els }
    }
}

impl ComposerView for WebComposerView {
    fn text(&self) -> String {
        self.els.feedback_text.value()
    }

    fn set_text(&self, text: &str) {
        self.els.feedback_text.set_value(text);
    }

    fn focus(&self) {
        if let Err(error) = self.els.feedback_text.focus() {
            console::warn_2(&"the answer box refused the focus".into(), &error);
        }
    }

    fn caret_to_end(&self) {
        let end = u32::try_from(self.els.feedback_text.value().encode_utf16().count())
            .unwrap_or(u32::MAX);
        if let Err(error) = self.els.feedback_text.set_selection_range(end, end) {
            console::warn_2(&"the caret did not move".into(), &error);
        }
    }

    fn fire_input(&self) {
        let init = EventInit::new();
        init.set_bubbles(true);
        match Event::new_with_event_init_dict("input", &init) {
            Ok(event) => {
                if let Err(error) = self.els.feedback_text.dispatch_event(&event) {
                    console::warn_2(&"the input event was not sent".into(), &error);
                }
            }
            Err(error) => console::warn_2(&"the input event was not made".into(), &error),
        }
    }

    fn options_owner(&self) -> Option<String> {
        dom::attr(&self.els.options_container, OPTIONS_OWNER_ATTR)
    }

    fn option_states(&self) -> Vec<bool> {
        dom::query_all_in(&self.els.options_container, r#"input[type="checkbox"]"#)
            .iter()
            .map(|element| {
                wasm_bindgen::JsCast::dyn_ref::<HtmlInputElement>(element)
                    .is_some_and(HtmlInputElement::checked)
            })
            .collect()
    }

    fn box_field(&self) -> Field {
        let display = self
            .els
            .feedback_text
            .style()
            .get_property_value("display")
            .unwrap_or_default();
        if display == "none" {
            Field::Hidden
        } else {
            Field::Shown
        }
    }

    fn page_hidden(&self) -> bool {
        visibility::is_hidden()
    }
}

/// A composer view for tests: plain data.
pub mod doubles {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// The answer box and the option boxes as data. `fire_input` counts, because no listener is
    /// attached to a fake. A test that wants the listeners calls them itself.
    #[derive(Default)]
    pub struct FakeComposerView {
        pub value: RefCell<String>,
        pub owner: RefCell<Option<String>>,
        pub checkboxes: RefCell<Vec<bool>>,
        pub hidden_box: Cell<bool>,
        pub hidden_page: Cell<bool>,
        pub focused: Cell<u32>,
        pub inputs_fired: Cell<u32>,
        pub caret: Cell<Option<usize>>,
    }

    impl FakeComposerView {
        /// What the slice that draws the option boxes does: write the owner and make the boxes.
        pub fn draw_options(&self, owner: &str, states: &[bool]) {
            *self.owner.borrow_mut() = Some(owner.to_owned());
            *self.checkboxes.borrow_mut() = states.to_vec();
        }

        /// A click on a box.
        pub fn tick(&self, index: usize, checked: bool) {
            if let Some(slot) = self.checkboxes.borrow_mut().get_mut(index) {
                *slot = checked;
            }
        }
    }

    impl ComposerView for FakeComposerView {
        fn text(&self) -> String {
            self.value.borrow().clone()
        }

        fn set_text(&self, text: &str) {
            *self.value.borrow_mut() = text.to_owned();
        }

        fn focus(&self) {
            self.focused.set(self.focused.get() + 1);
        }

        fn caret_to_end(&self) {
            self.caret
                .set(Some(self.value.borrow().encode_utf16().count()));
        }

        fn fire_input(&self) {
            self.inputs_fired.set(self.inputs_fired.get() + 1);
        }

        fn options_owner(&self) -> Option<String> {
            self.owner.borrow().clone()
        }

        fn option_states(&self) -> Vec<bool> {
            self.checkboxes.borrow().clone()
        }

        fn box_field(&self) -> Field {
            if self.hidden_box.get() {
                Field::Hidden
            } else {
                Field::Shown
            }
        }

        fn page_hidden(&self) -> bool {
            self.hidden_page.get()
        }
    }
}
