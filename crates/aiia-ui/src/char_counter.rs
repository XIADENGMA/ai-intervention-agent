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
use aiia_ui_core::i18n::{Params, interpolate_mustache};
use aiia_ui_core::intl::NumberFormat;
use aiia_ui_core::jscompat::JsValue;
use aiia_ui_web::dom;
use aiia_ui_web::number_format;
use serde_json::Value;
use web_sys::{Event, EventTarget, HtmlElement, HtmlTextAreaElement};

use crate::app_ctx::AppCtx;
use crate::listen;
use crate::seams::{Args, CounterControl, Translate};

/// `new Intl.NumberFormat().format(n)` of the browser.
struct WebNumbers;

impl NumberFormat for WebNumbers {
    fn format(&self, lang: Option<&str>, n: f64) -> Option<String> {
        number_format::format(lang, n)
    }
}

/// What the translator gives for the label of `size`. The `t` of the old page always fills the
/// arguments in. The translator of this page may hand the template back, because its lookup does
/// not render messages yet, and the label must never show the braces. So the size is filled in
/// here too. A text that is filled already has no `{{size}}` left and stays as it is.
fn translated_label(translate: &dyn Translate, size: &str) -> String {
    let mut args = Args::new();
    args.insert("size".to_owned(), Value::String(size.to_owned()));
    let text = translate.t(I18N_KEY, Some(&args));
    let mut params = Params::new();
    params.insert("size".to_owned(), JsValue::String(size.to_owned()));
    interpolate_mustache(&text, Some(&params))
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
    use aiia_ui_core::intl::NoIntl;
    use aiia_ui_core::lang::Lang;

    use super::*;

    /// A translator with one text for the label. `fills` says whether it fills the arguments in,
    /// as the `t` of the old page does, or hands the template back, as the lookup of this page
    /// does until it renders messages.
    struct Label {
        text: &'static str,
        fills: bool,
    }

    impl Translate for Label {
        fn lang(&self) -> Lang {
            Lang::DEFAULT
        }

        fn t(&self, key: &str, args: Option<&Args>) -> String {
            if key != I18N_KEY {
                return key.to_owned();
            }
            let size = args
                .and_then(|args| args.get("size"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if self.fills {
                self.text.replace("{{size}}", size)
            } else {
                self.text.to_owned()
            }
        }
    }

    #[test]
    fn the_label_shows_the_size_and_never_the_braces() {
        let long = "x".repeat(85);
        let cases = [
            ("{{size}} bytes", false, "hello", None, "5 bytes"),
            ("{{size}} bytes", true, "hello", None, "5 bytes"),
            ("{{size}} 字节", false, "hello", None, "5 字节"),
            ("{{size}} 字节", true, "hello", None, "5 字节"),
            (
                "{{size}} bytes",
                false,
                long.as_str(),
                Some("100"),
                "85 / 100 bytes",
            ),
            (
                "{{size}} 位元組",
                false,
                long.as_str(),
                Some("100"),
                "85 / 100 位元組",
            ),
            (
                "used {{size}} of {{size}}",
                false,
                "hello",
                None,
                "used 5 of 5",
            ),
            ("{{other}} bytes", false, "hello", None, "{{other}} bytes"),
            (I18N_KEY, false, "hello", None, "5 bytes"),
            ("", false, "hello", None, "5 bytes"),
        ];
        for (text, fills, value, limit, want) in cases {
            let translator = Label { text, fills };
            let view = counter_view(value, limit, &NoIntl, &|size| {
                Some(translated_label(&translator, size))
            });
            assert_eq!(
                view.text, want,
                "template {text:?}, translator fills in {fills}, {} bytes",
                view.bytes
            );
        }
    }
}
