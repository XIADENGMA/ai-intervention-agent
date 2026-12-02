//! Page visibility: `document.hidden` and the `visibilitychange` event.

use crate::dom;
use crate::error::WebError;
use crate::events::Listener;

/// `true` while the tab is in the background. A page without a document counts as visible.
pub fn is_hidden() -> bool {
    dom::document().is_ok_and(|document| document.hidden())
}

/// Call `handler` with the new `hidden` value each time the tab goes to the background or comes
/// back.
pub fn on_change(mut handler: impl FnMut(bool) + 'static) -> Result<Listener, WebError> {
    let document = dom::document()?;
    Listener::add(
        document.as_ref(),
        "visibilitychange",
        move |_: web_sys::Event| {
            handler(is_hidden());
        },
    )
}
