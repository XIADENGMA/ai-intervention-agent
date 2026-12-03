//! The browser side of `loadMathJaxIfNeeded` (`mathjax-loader.js:416`).
//!
//! `mathjax-loader.js` stays on the page for the part that has to be JavaScript: the configuration
//! that MathJax reads when it starts, the three flags, the list of elements that wait, and
//! `_mathJaxTypeset`, which falls back to one formula at a time when a typeset fails. This module
//! is the rest. [`crate::description::math::plan`] decides, and this does the steps.

use std::cell::RefCell;

use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use wasm_bindgen::JsValue;
use web_sys::{Element, Event, console};

use super::js;
use crate::description::math::{
    FAILED_NOTICE, FORMULA_SELECTOR, IGNORE_CLASS, LOADED_NOTICE, LOADING_NOTICE, MathState,
    SCRIPT_ID, SCRIPT_URL, Step, has_math_content, plan,
};

/// The flags of `mathjax-loader.js`.
const LOADING: &str = "_mathJaxLoading";
const LOADED: &str = "_mathJaxLoaded";
const PENDING: &str = "_mathJaxPendingElements";
const TYPESET: &str = "_mathJaxTypeset";

/// `window.MathJax && window.MathJax.typesetPromise`.
fn typeset_ready() -> bool {
    js::global("MathJax")
        .and_then(|math_jax| js::get(&math_jax, "typesetPromise"))
        .is_some_and(|function| function.is_truthy())
}

/// The listeners of the script elements that this has added to the head.
#[derive(Default)]
pub struct MathLoader {
    guards: RefCell<Vec<Listener>>,
}

impl MathLoader {
    /// `loadMathJaxIfNeeded(element, element.textContent)`.
    pub fn typeset_if_needed(&self, element: &Element) {
        let text = element.text_content().unwrap_or_default();
        // The cheap test first, as the old script does: most messages have no formula.
        if !has_math_content(&text) {
            return;
        }
        let has_formula = dom::query_in::<Element>(element, FORMULA_SELECTOR).is_some();
        let state = MathState {
            loading: js::global_flag(LOADING),
            loaded: js::global_flag(LOADED),
            typeset_ready: typeset_ready(),
        };
        for step in plan(&text, has_formula, state) {
            match step {
                Step::MarkIgnored => dom::add_class(element, IGNORE_CLASS),
                Step::Typeset => typeset(element),
                Step::Queue => queue(element),
                Step::StartLoad => self.start_load(),
            }
        }
    }

    /// The script element, the flag and the two listeners.
    fn start_load(&self) {
        js::set_global(LOADING, &JsValue::TRUE);
        console::debug_1(&JsValue::from_str(LOADING_NOTICE));
        let Ok(script) = dom::create("script") else {
            return;
        };
        script.set_id(SCRIPT_ID);
        js::set(&script, "async", &JsValue::TRUE);
        js::set(&script, "src", &JsValue::from_str(SCRIPT_URL));
        let on_load = Listener::add::<Event>(&script, "load", |_| {
            js::set_global(LOADED, &JsValue::TRUE);
            console::debug_1(&JsValue::from_str(LOADED_NOTICE));
        });
        let on_error = Listener::add::<Event>(&script, "error", |_| {
            console::error_1(&JsValue::from_str(FAILED_NOTICE));
            js::set_global(LOADING, &JsValue::FALSE);
        });
        for guard in [on_load, on_error] {
            match guard {
                Ok(guard) => self.guards.borrow_mut().push(guard),
                Err(error) => js::warn(
                    "MathJax listener failed:",
                    &JsValue::from_str(&error.to_string()),
                ),
            }
        }
        let Some(head) = dom::query::<Element>("head") else {
            return;
        };
        if let Err(error) = head.append_child(&script) {
            js::warn("MathJax script failed:", &error);
        }
    }

    /// How many listeners the page holds for the MathJax script. The browser test reads it.
    pub fn len(&self) -> usize {
        self.guards.borrow().len()
    }
}

/// `window._mathJaxTypeset(element)`.
fn typeset(element: &Element) {
    let Some(window) = web_sys::window() else {
        return;
    };
    if let Err(error) = js::call(&window, TYPESET, &[element]) {
        js::warn("MathJax typeset failed:", &error);
    }
}

/// `window._mathJaxPendingElements.push(element)`: `MathJax.startup.ready` typesets what waits
/// once the script has run.
fn queue(element: &Element) {
    let Some(pending) = js::global(PENDING) else {
        js::warn("MathJax queue is missing:", &JsValue::from_str(PENDING));
        return;
    };
    if let Err(error) = js::call(&pending, "push", &[element]) {
        js::warn("MathJax queue failed:", &error);
    }
}
