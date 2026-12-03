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
use aiia_ui_web::dom;
use serde_json::Value;
use web_sys::{Event, EventTarget, HtmlElement, HtmlTextAreaElement};

use crate::app_ctx::AppCtx;
use crate::listen;
use crate::seams::{Args, CounterControl, Translate};
use crate::web_intl::WebIntl;

/// What the translator gives for the label of `size`: `feedback.byteCounter` with `{{size}}`
/// filled in, as `_t` of the old file asks for it.
fn translated_label(translate: &dyn Translate, size: &str) -> String {
    let mut args = Args::new();
    args.insert("size".to_owned(), Value::String(size.to_owned()));
    translate.t(I18N_KEY, Some(&args))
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
            &WebIntl,
            translate,
        )
    }

    /// `updateCounter(textarea, counter)`: gives the bytes that it measured.
    pub fn update(&self) -> u64 {
        let seams = self.ctx.seams();
        let view = self.view(&|size| Some(translated_label(&*seams.translate, size)));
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use aiia_ui_core::i18n::Translator;
    use aiia_ui_core::intl::NoIntl;
    use leptos::reactive::owner::Owner;
    use serde_json::json;

    use super::*;
    use crate::i18n::I18n;
    use crate::i18n::doubles::FakeLangPage;

    /// The label that the page shows for `value` when the English table holds `text` for
    /// `feedback.byteCounter`, and none when `text` is `None`. The translator is the runtime of
    /// the page over the real tables, so the `{{size}}` of the text is filled by the lookup.
    fn label(text: Option<&str>, value: &str, limit: Option<&str>) -> String {
        let owner = Owner::new();
        let shown = owner.with(|| {
            let (ctx, _handles) = AppCtx::for_tests();
            let i18n = I18n::for_ctx(
                &ctx,
                Rc::new(FakeLangPage::default()),
                Box::new(Translator::new(NoIntl)),
                BTreeMap::new(),
            );
            if let Some(text) = text {
                i18n.register_locale("en", json!({"feedback": {"byteCounter": text}}));
            }
            counter_view(value, limit, &NoIntl, &|size| {
                Some(translated_label(&i18n, size))
            })
            .text
        });
        owner.cleanup();
        shown
    }

    #[test]
    fn the_label_shows_the_size_and_never_the_braces() {
        let long = "x".repeat(85);
        let cases = [
            (Some("{{size}} bytes"), "hello", None, "5 bytes"),
            (Some("{{size}} 字节"), "hello", None, "5 字节"),
            (
                Some("{{size}} bytes"),
                long.as_str(),
                Some("100"),
                "85 / 100 bytes",
            ),
            (
                Some("{{size}} 位元組"),
                long.as_str(),
                Some("100"),
                "85 / 100 位元組",
            ),
            (
                Some("used {{size}} of {{size}}"),
                "hello",
                None,
                "used 5 of 5",
            ),
            // A filler that the arguments do not name stays, as it does in the old `t`.
            (Some("{{other}} bytes"), "hello", None, "{{other}} bytes"),
            // No table text: the translator hands the key back, and the English words take over.
            (None, "hello", None, "5 bytes"),
            (Some(""), "hello", None, "5 bytes"),
        ];
        for (text, value, limit, want) in cases {
            assert_eq!(label(text, value, limit), want, "table text {text:?}");
        }
    }
}
