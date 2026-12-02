//! The page side of the composer: the listeners that call the autosave handlers, the drafts and
//! the two buttons of the unsent bar.
//!
//! Every listener guard goes into the context, which drops them when the page goes.

use std::rc::Rc;

use aiia_ui_web::WebError;
use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use aiia_ui_web::visibility;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Event, EventTarget, HtmlInputElement, console};

use super::drafts::Drafts;
use super::{WebComposer, WebComposerView};
use crate::app_ctx::AppCtx;
use crate::host::Host;
use crate::unsent_bar::{UnsentBar, WebUnsentView};

fn keep(ctx: &AppCtx, what: &str, listener: Result<Listener, WebError>) {
    match listener {
        Ok(listener) => ctx.keep(listener),
        Err(error) => console::warn_2(
            &JsValue::from_str(&format!("[aiia] no listener for {what}")),
            &JsValue::from_str(&error.to_string()),
        ),
    }
}

/// Make the composer, put it into the `ComposerPort` slot and bind it to the page.
pub fn init(ctx: &AppCtx, host: Rc<dyn Host>) -> Rc<WebComposer> {
    let els = ctx.els();
    let view = Rc::new(WebComposerView::new(Rc::clone(&els)));
    let unsent = Rc::new(UnsentBar::new(
        ctx,
        Rc::new(WebUnsentView::new(Rc::clone(&els))),
        view.clone(),
    ));
    let composer = WebComposer::new(ctx, view.clone(), host, Rc::clone(&unsent));
    ctx.update_seams(|seams| seams.composer = composer.clone());

    let drafts = Drafts::new(ctx, view);
    if drafts.start(visibility::is_hidden()).is_some() {
        let on_input = drafts.clone();
        keep(
            ctx,
            "the drafts of the answer box",
            Listener::add::<Event>(&els.feedback_text, "input", move |_| on_input.on_input()),
        );
        let on_change = drafts.clone();
        keep(
            ctx,
            "the visibility of the page",
            visibility::on_change(move |hidden| on_change.on_visibility(hidden)),
        );
        let on_hide = drafts.clone();
        match dom::window() {
            Ok(window) => keep(
                ctx,
                "pagehide",
                Listener::add::<Event>(&window, "pagehide", move |_| on_hide.on_page_hide()),
            ),
            Err(error) => console::warn_1(&JsValue::from_str(&error.to_string())),
        }
    }
    ctx.keep(drafts);

    let typed = Rc::clone(&composer);
    keep(
        ctx,
        "the autosave of the text",
        Listener::add::<Event>(&els.feedback_text, "input", move |_| typed.on_text_input()),
    );
    let ticked = Rc::clone(&composer);
    let options: &EventTarget = &els.options_container;
    keep(
        ctx,
        "the autosave of the options",
        Listener::add::<Event>(options, "change", move |event| {
            let is_checkbox = event
                .target()
                .and_then(|target| target.dyn_into::<HtmlInputElement>().ok())
                .is_some_and(|input| input.type_() == "checkbox");
            if is_checkbox {
                ticked.on_option_change();
            }
        }),
    );

    let restore = Rc::clone(&unsent);
    keep(
        ctx,
        "the restore button of the unsent bar",
        Listener::add::<Event>(&els.unsent_text_restore_btn, "click", move |_| {
            restore.restore();
        }),
    );
    let dismiss = unsent;
    keep(
        ctx,
        "the dismiss button of the unsent bar",
        Listener::add::<Event>(&els.unsent_text_dismiss_btn, "click", move |_| {
            dismiss.dismiss();
        }),
    );
    composer
}
