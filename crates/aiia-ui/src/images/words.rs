//! The words of the picture code: the translator and the number format of the language on screen.

use aiia_ui_core::image_rules::{Level, Status, Words};
use aiia_ui_core::jscompat::{self, JsValue as Plain};
use aiia_ui_core::status::StatusKind;
use leptos::prelude::GetUntracked;
use serde_json::{Map, Value};
use wasm_bindgen::JsCast;

use crate::app_ctx::AppCtx;
use crate::seams::Args;

/// The arguments of a message, as the translator takes them. A number keeps its type, because a
/// plural message reads it as one.
pub(super) fn args_of<'a>(params: impl IntoIterator<Item = (&'a String, &'a Plain)>) -> Args {
    let mut args = Map::new();
    for (name, value) in params {
        let value = match value {
            Plain::String(text) => Value::String(text.clone()),
            Plain::Number(number) => jscompat::json_number(*number),
            Plain::Bool(flag) => Value::Bool(*flag),
            _ => Value::Null,
        };
        args.insert(name.clone(), value);
    }
    args
}

/// The kind of a line of the status bar for the level that the rules name.
pub(super) fn kind_of(level: Level) -> StatusKind {
    match level {
        Level::Info => StatusKind::Info,
        Level::Success => StatusKind::Success,
        Level::Error => StatusKind::Error,
        Level::Warning => StatusKind::Warning,
    }
}

/// The translator of the page, for the language that is on screen now.
pub(super) struct PageWords {
    ctx: AppCtx,
}

impl PageWords {
    pub(super) fn new(ctx: AppCtx) -> Self {
        Self { ctx }
    }

    /// `t(key, params)` with the arguments that the rules built.
    pub(super) fn translate(&self, key: &str, args: Option<&Args>) -> String {
        self.ctx.seams().translate.t(key, args)
    }

    /// The text of a status line of the rules.
    pub(super) fn status_text(&self, status: &Status) -> String {
        let args = args_of(&status.params);
        self.translate(status.key, (!status.params.is_empty()).then_some(&args))
    }
}

impl Words for PageWords {
    fn t(&self, key: &str, params: &[(&str, &str)]) -> String {
        if params.is_empty() {
            return self.translate(key, None);
        }
        let args: Args = params
            .iter()
            .map(|(name, value)| ((*name).to_owned(), Value::String((*value).to_owned())))
            .collect();
        self.translate(key, Some(&args))
    }

    fn number(&self, value: f64, max_fraction_digits: u32) -> String {
        format_number(
            self.ctx.lang.get_untracked().code(),
            value,
            max_fraction_digits,
        )
    }
}

/// `AIIA_I18N.formatNumber(value, { maximumFractionDigits })`: `new Intl.NumberFormat(lang,
/// options).format(value)`, and `String(value)` when `Intl` is missing or throws.
pub(super) fn format_number(lang: &str, value: f64, max_fraction_digits: u32) -> String {
    try_format_number(lang, value, max_fraction_digits)
        .unwrap_or_else(|| jscompat::number_to_string(value))
}

fn try_format_number(lang: &str, value: f64, max_fraction_digits: u32) -> Option<String> {
    let global = js_sys::global();
    let intl = js_sys::Reflect::get(&global, &"Intl".into()).ok()?;
    let constructor: js_sys::Function = js_sys::Reflect::get(&intl, &"NumberFormat".into())
        .ok()?
        .dyn_into()
        .ok()?;
    let options = js_sys::Object::new();
    js_sys::Reflect::set(
        &options,
        &"maximumFractionDigits".into(),
        &f64::from(max_fraction_digits).into(),
    )
    .ok()?;
    let args = js_sys::Array::of2(&lang.into(), &options);
    let format = js_sys::Reflect::construct(&constructor, &args).ok()?;
    let method: js_sys::Function = js_sys::Reflect::get(&format, &"format".into())
        .ok()?
        .dyn_into()
        .ok()?;
    method.call1(&format, &value.into()).ok()?.as_string()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn numbers_keep_their_type_and_texts_their_value() {
        let mut params: BTreeMap<String, Plain> = BTreeMap::new();
        params.insert("count".to_owned(), Plain::Number(10.0));
        params.insert("reason".to_owned(), Plain::String("too big".to_owned()));
        let args = args_of(&params);
        assert_eq!(args["count"].as_f64(), Some(10.0));
        assert!(args["count"].is_number());
        assert_eq!(args["reason"], serde_json::json!("too big"));
    }

    #[test]
    fn a_level_has_the_kind_of_the_same_name() {
        assert_eq!(kind_of(Level::Info), StatusKind::Info);
        assert_eq!(kind_of(Level::Success), StatusKind::Success);
        assert_eq!(kind_of(Level::Error), StatusKind::Error);
        assert_eq!(kind_of(Level::Warning), StatusKind::Warning);
    }
}
