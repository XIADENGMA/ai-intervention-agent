//! Plain-text helpers for notification bodies.
//!
//! On wasm the strip rules live in `strip_markdown.inc.js` and run in the browser, so the
//! `fancy-regex` port stays out of the page bundle. On the host, the pure Rust port in
//! `aiia-ui-core` is the oracle.

#[cfg(target_arch = "wasm32")]
mod wasm {
    use js_sys::Function;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::JsValue;

    thread_local! {
        static STRIP: Function = {
            let source = include_str!("strip_markdown.inc.js")
                .replace("export function stripMarkdown", "function stripMarkdown");
            Function::new_no_args(&format!("{source}\n; return stripMarkdown;"))
                .call0(&JsValue::NULL)
                .expect("stripMarkdown factory")
                .dyn_into::<Function>()
                .expect("stripMarkdown function")
        };
    }

    pub fn strip_markdown(raw: &str) -> String {
        STRIP.with(
            |strip| match strip.call1(&JsValue::NULL, &JsValue::from_str(raw)) {
                Ok(value) => value.as_string().unwrap_or_else(|| raw.to_owned()),
                Err(_) => raw.to_owned(),
            },
        )
    }
}

/// Strip Markdown markers for a notification body.
pub fn strip_markdown(raw: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        wasm::strip_markdown(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        aiia_ui_core::notify::strip_markdown(raw)
    }
}
