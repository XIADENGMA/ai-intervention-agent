//! Listen for an event and keep the guard until the page is torn down.
//!
//! Every widget of the composer binds a handful of elements. This is the one place that turns an
//! `addEventListener` that failed into a line in the console, so that the other widgets keep
//! working. `what` names the binding in that line.

use aiia_ui_web::WebError;
use aiia_ui_web::events::Listener;
use wasm_bindgen::JsValue;
use wasm_bindgen::convert::FromWasmAbi;
use web_sys::{EventTarget, console};

use crate::app_ctx::AppCtx;

/// `target.addEventListener(kind, handler)`. The guard lives until [`AppCtx::dispose`].
pub fn keep<E>(
    ctx: &AppCtx,
    what: &str,
    target: &EventTarget,
    kind: &str,
    handler: impl FnMut(E) + 'static,
) where
    E: FromWasmAbi + 'static,
{
    report(what, kind, Listener::add(target, kind, handler), ctx);
}

/// Like [`keep`], in the capture phase.
pub fn keep_capture<E>(
    ctx: &AppCtx,
    what: &str,
    target: &EventTarget,
    kind: &str,
    handler: impl FnMut(E) + 'static,
) where
    E: FromWasmAbi + 'static,
{
    report(
        what,
        kind,
        Listener::add_capture(target, kind, handler),
        ctx,
    );
}

fn report(what: &str, kind: &str, result: Result<Listener, WebError>, ctx: &AppCtx) {
    match result {
        Ok(listener) => ctx.keep(listener),
        Err(error) => console::warn_1(&JsValue::from_str(&format!(
            "{what} does not hear `{kind}`: {error}"
        ))),
    }
}
