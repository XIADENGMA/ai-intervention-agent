//! The page side of the tabs: the listeners on the bar and the events that a switch sends to
//! `window`.
//!
//! The old page put a click handler on each tab, a double-click handler on each label and an
//! `animationend` handler on each tab that came or went. Those elements are made and removed all
//! the time, so here one listener of each kind sits on the bar and finds the tab from the target
//! of the event. The events bubble, so a listener on the bar sees the ones that a listener on the
//! tab saw.

use std::rc::Rc;

use aiia_ui_web::dom;
use aiia_ui_web::events::{Listener, dispatch_custom};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, Event, EventTarget, MouseEvent, console};

use super::{SwitchPage, WebTabs, WebTabsView};
use crate::app_ctx::AppCtx;
use crate::seams::Tabs;
use crate::state::TaskId;

/// The events and the log of a switch, in the page.
pub struct WebSwitchPage;

impl SwitchPage for WebSwitchPage {
    fn announce(&self, name: &str, task_id: &str) {
        let detail = js_sys::Object::new();
        if js_sys::Reflect::set(&detail, &"taskId".into(), &task_id.into()).is_err() {
            return;
        }
        let Ok(window) = dom::window() else {
            return;
        };
        if let Err(error) = dispatch_custom(&window, name, &detail) {
            console::warn_1(&JsValue::from_str(&error.to_string()));
        }
    }

    fn log_error(&self, text: &str) {
        console::error_1(&JsValue::from_str(text));
    }
}

fn keep(ctx: &AppCtx, what: &str, listener: Result<Listener, aiia_ui_web::WebError>) {
    match listener {
        Ok(listener) => ctx.keep(listener),
        Err(error) => console::warn_2(
            &JsValue::from_str(&format!("[aiia] no listener for {what}")),
            &JsValue::from_str(&error.to_string()),
        ),
    }
}

fn element_of(event: &Event) -> Option<Element> {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
}

/// Bind the bar and the language change to the tabs.
pub fn bind(ctx: &AppCtx, tabs: &Rc<WebTabs>, view: &Rc<WebTabsView>) {
    let els = ctx.els();
    let bar: &EventTarget = &els.task_tabs;

    let on_click = Rc::clone(tabs);
    keep(
        ctx,
        "a click on a tab",
        Listener::add::<Event>(bar, "click", move |event| {
            if let Some((_, id)) =
                element_of(&event).and_then(|target| WebTabsView::tab_of(&target))
            {
                on_click.switch(&TaskId::from(id.as_str()));
            }
        }),
    );

    let on_double = Rc::clone(tabs);
    keep(
        ctx,
        "a double click on a label",
        Listener::add::<MouseEvent>(bar, "dblclick", move |event| {
            let Some(id) = element_of(&event).and_then(|target| WebTabsView::label_of(&target))
            else {
                return;
            };
            event.prevent_default();
            event.stop_propagation();
            if event.shift_key() {
                on_double.copy_link(&id);
            } else {
                on_double.copy_id(&id);
            }
        }),
    );

    let on_end = Rc::clone(view);
    keep(
        ctx,
        "the end of an animation of a tab",
        Listener::add::<Event>(bar, "animationend", move |event| {
            if let Some(target) = element_of(&event) {
                on_end.animation_ended(&target);
            }
        }),
    );

    let on_language = Rc::clone(tabs);
    match dom::window() {
        Ok(window) => keep(
            ctx,
            "a change of language",
            Listener::add::<Event>(&window, "aiia:langchange", move |_| {
                on_language.refresh_tooltips();
            }),
        ),
        Err(error) => console::warn_1(&JsValue::from_str(&error.to_string())),
    }
}
