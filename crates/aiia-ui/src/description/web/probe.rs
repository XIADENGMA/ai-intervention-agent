//! Recorders for the seams of other slices, for the browser test of this slice.
//!
//! The viewer and the option boxes belong to other slices. The browser test swaps them for these,
//! which write a line into `window.__aiiaProbe` for each call, so a test can read what the
//! description asked of them.

use js_sys::{Array, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};

use crate::seams::{ImageViewer, OptionsView};
use crate::state::TaskId;

/// `window.__aiiaProbe.push({ kind, ...fields })`. The array is made on the first call.
fn log(kind: &str, fields: &[(&str, JsValue)]) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let key = JsValue::from_str("__aiiaProbe");
    // `Array::from` would copy the list, so the entry would go into the copy. The cast keeps it.
    let list = match Reflect::get(&window, &key) {
        Ok(list) if Array::is_array(&list) => list.unchecked_into::<Array>(),
        _ => {
            let fresh = Array::new();
            let _ = Reflect::set(&window, &key, &fresh);
            fresh
        }
    };
    let entry = Object::new();
    let _ = Reflect::set(&entry, &"kind".into(), &JsValue::from_str(kind));
    for (name, value) in fields {
        let _ = Reflect::set(&entry, &JsValue::from_str(name), value);
    }
    list.push(&entry);
}

fn strings(items: &[String]) -> JsValue {
    items
        .iter()
        .map(|item| JsValue::from_str(item))
        .collect::<Array>()
        .into()
}

fn flags(items: &[bool]) -> JsValue {
    items
        .iter()
        .map(|item| JsValue::from_bool(*item))
        .collect::<Array>()
        .into()
}

pub struct ProbeViewer;

impl ImageViewer for ProbeViewer {
    fn open_from_prompt(&self, src: &str, alt: &str) -> bool {
        log("viewer-open", &[("src", src.into()), ("alt", alt.into())]);
        true
    }

    fn close_from_prompt(&self) -> bool {
        log("viewer-close", &[]);
        false
    }
}

pub struct ProbeOptions;

impl OptionsView for ProbeOptions {
    fn show(&self, options: &[String], defaults: &[bool]) {
        log(
            "options",
            &[("options", strings(options)), ("defaults", flags(defaults))],
        );
    }

    fn remember(&self, _id: &TaskId, _options: &[String], _defaults: &[bool]) {}

    fn show_remembered(&self) {}

    fn placeholder(&self, placeholder: Option<&str>) {
        log(
            "placeholder",
            &[("text", placeholder.map_or(JsValue::NULL, JsValue::from_str))],
        );
    }
}
