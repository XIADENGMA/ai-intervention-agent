//! Plain-text helpers for notification bodies.
//!
//! On wasm the strip rules live in `strip_markdown.inc.js` and run in the browser, so the
//! `fancy-regex` port stays out of the page bundle. On the host, the pure Rust port in
//! `aiia-ui-core` is the oracle.

#[cfg(target_arch = "wasm32")]
mod wasm {
    use wasm_bindgen::prelude::*;

    // The page CSP allows a module and forbids `eval` and `new Function`. `boot.js` defines
    // `globalThis.AIIA_stripMarkdown` from the same rules before the glue starts. A missing
    // helper fails closed: the notification body stays empty instead of showing raw Markdown.
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = globalThis, js_name = AIIA_stripMarkdown, catch)]
        fn aiia_strip_markdown(raw: &str) -> Result<String, JsValue>;
    }

    pub fn strip_markdown(raw: &str) -> String {
        aiia_strip_markdown(raw).unwrap_or_default()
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
