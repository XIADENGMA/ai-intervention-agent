//! The address of the page: what it asks for when it opens, and the link that a tab copies.
//!
//! The choice between the query names, the length limit and the Bark test flag are in
//! `aiia_ui_core::deep_link`. This file reads the address with the browser's own parser, so the
//! decoding of `%20` and `+` is the browser's, as it was in the old script.

use aiia_ui_core::deep_link::{Linked, read};
use aiia_ui_web::dom;
use web_sys::{Url, UrlSearchParams};

/// `getDeepLinkedTaskIdFromUrl`: what the address of the page asks for. An address that cannot be
/// read asks for nothing.
pub fn read_location() -> Linked {
    let Ok(window) = dom::window() else {
        return Linked::default();
    };
    let Ok(search) = window.location().search() else {
        return Linked::default();
    };
    let Ok(params) = UrlSearchParams::new_with_str(&search) else {
        return Linked::default();
    };
    read(&search, &|name| params.get(name))
}

/// `buildTaskDeepLink`: the address of the page with `task_id` set to `id`. Every other part of
/// the address stays, and the query is written again by the browser's own serializer. Nothing for
/// an empty id or an address that is not a URL.
pub fn build_task_deep_link(id: &str) -> Option<String> {
    if id.is_empty() {
        return None;
    }
    let href = dom::window().ok()?.location().href().ok()?;
    let url = Url::new(&href).ok()?;
    url.search_params().set("task_id", id);
    Some(url.href())
}
