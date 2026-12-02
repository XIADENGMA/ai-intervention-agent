//! The byte counter under the answer box on the page (F-017).
//!
//! The rules are in [`aiia_ui_core::bytes`], which replays a recording of
//! `feedback_char_counter.js`: the bytes of the trimmed text with every line break counted as two,
//! the limit that the server wrote on the counter, and the words of the label. This file reads the
//! box and the counter, asks the rules what to show, and writes it. The counter follows the
//! `input` events of the box by itself. A caller that sets the text without such an event asks the
//! [`CounterControl`] seam to count again.
//!
//! Like the old file, the counter does not listen to a change of language. The label is
//! translated again at the next count.

use std::rc::Rc;

use aiia_ui_core::bytes::{
    CounterView, DANGER_CLASS, I18N_KEY, LIMIT_ATTRIBUTE, WARN_CLASS, counter_view,
};
use aiia_ui_core::intl::NumberFormat;
use aiia_ui_web::dom;
use aiia_ui_web::number_format;
use serde_json::Value;
use wasm_bindgen::prelude::*;
use web_sys::{Event, EventTarget, HtmlElement, HtmlTextAreaElement};

use crate::app_ctx::AppCtx;
use crate::boot;
use crate::listen;
use crate::seams::{Args, CounterControl};

/// `new Intl.NumberFormat().format(n)` of the browser.
struct WebNumbers;

impl NumberFormat for WebNumbers {
    fn format(&self, lang: Option<&str>, n: f64) -> Option<String> {
        number_format::format(lang, n)
    }
}

/// The answer box, the counter under it and the translator.
pub struct Counter {
    ctx: AppCtx,
    textarea: HtmlTextAreaElement,
    counter: HtmlElement,
}

impl Counter {
    pub fn new(ctx: AppCtx) -> Self {
        let els = ctx.els();
        Self {
            textarea: els.feedback_text.clone(),
            counter: els.feedback_char_counter.clone(),
            ctx,
        }
    }

    /// What the counter shows for the text that the box holds. `translate` answers for
    /// `feedback.byteCounter` with the size text, or says that there is no translator.
    pub fn view(&self, translate: &dyn Fn(&str) -> Option<String>) -> CounterView {
        let limit = dom::attr(&self.counter, LIMIT_ATTRIBUTE);
        counter_view(
            &self.textarea.value(),
            limit.as_deref(),
            &WebNumbers,
            translate,
        )
    }

    /// `updateCounter(textarea, counter)`: gives the bytes that it measured.
    pub fn update(&self) -> u64 {
        let seams = self.ctx.seams();
        let view = self.view(&|size| {
            let mut args = Args::new();
            args.insert("size".to_owned(), Value::String(size.to_owned()));
            Some(seams.translate.t(I18N_KEY, Some(&args)))
        });
        self.counter.set_hidden(view.hidden);
        dom::set_text(&self.counter, &view.text);
        dom::remove_class(&self.counter, WARN_CLASS);
        dom::remove_class(&self.counter, DANGER_CLASS);
        if let Some(class) = view.level.class() {
            dom::add_class(&self.counter, class);
        }
        view.bytes
    }
}

impl CounterControl for Counter {
    fn refresh(&self) {
        self.update();
    }
}

/// `init()` of the old file: count once, listen to the box, and register the seam.
pub fn init(ctx: &AppCtx) {
    let counter = Rc::new(Counter::new(*ctx));
    let target: EventTarget = ctx.els().feedback_text.clone().into();
    let listening = counter.clone();
    listen::keep(
        ctx,
        "the byte counter",
        &target,
        "input",
        move |_: Event| {
            listening.update();
        },
    );
    counter.update();
    ctx.update_seams(|seams| seams.counter = counter);
}

/// What the counter would show for the text in the box now, as JSON: `bytes`, `hidden`, `text` and
/// `class`. The label is the plain English fallback of the old file, which is also the English
/// translation, so a test can compare it with the old page at a time when the translator of the
/// page does not fill in `{{size}}` yet. The browser test calls it. Gives `None` when the page is
/// not running.
#[wasm_bindgen]
pub fn byte_counter_view() -> Option<String> {
    let counter = Counter::new(boot::running_ctx()?);
    let view = counter.view(&|_| None);
    Some(
        serde_json::json!({
            "bytes": view.bytes,
            "hidden": view.hidden,
            "text": view.text,
            "class": view.level.class(),
        })
        .to_string(),
    )
}
