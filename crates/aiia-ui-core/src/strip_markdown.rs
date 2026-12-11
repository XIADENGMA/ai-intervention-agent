//! `NotificationManager.stripMarkdown`.
//!
//! The lookaround rules need `fancy-regex`, which is too large for the page wasm budget. Host
//! builds use that port. Wasm builds leave the text as-is here; the page strips with the JS
//! oracle in `aiia-ui` before it builds a notification body.

#[cfg(not(target_arch = "wasm32"))]
#[path = "strip_markdown_host.rs"]
mod host;

/// Strip Markdown markers for a notification body.
pub fn strip_markdown(raw: &str) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        host::strip_markdown(raw)
    }
    #[cfg(target_arch = "wasm32")]
    {
        raw.to_owned()
    }
}
