//! What the browser test of this slice calls.
//!
//! The paint and the load run inside the page when other slices ask for them. The test asks
//! directly, through these functions, so it needs none of those slices. Each gives `false` or an
//! empty answer when no page is running.

use std::rc::Rc;

use aiia_ui_web::dom;
use js_sys::{Array, Promise};
use leptos::prelude::Set;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen_futures::future_to_promise;
use web_sys::Element;

use super::page::current;
use super::probe::{ProbeCountdown, ProbeFocus, ProbeOptions, ProbeTranslate, ProbeViewer};
use crate::boot;
use crate::state::{Task, TaskId};

/// `renderMarkdownContent(document.getElementById(id), text, true)`: the paint that waits for the
/// next frame.
#[wasm_bindgen]
pub fn description_render(element_id: &str, text: &str) -> bool {
    let Some(target) = dom::by_id::<Element>(element_id) else {
        return false;
    };
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    ctx.seams().render.markdown_into(&target, text);
    true
}

/// `updateDescriptionDisplay(text)`: the paint of the details of a task, at once. It goes through
/// the seam, as the call of `switchTask` will.
#[wasm_bindgen]
pub fn description_show(text: &str) -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    ctx.seams().render.show_prompt(text);
    true
}

/// `loadTaskDetails(id)`. The promise settles when the load has finished.
#[wasm_bindgen]
pub fn description_load(task_id: &str) -> Promise {
    let Some(ctx) = boot::running_ctx() else {
        return Promise::resolve(&JsValue::FALSE);
    };
    let details = ctx.seams().details;
    let id = TaskId::from(task_id);
    future_to_promise(async move {
        details.load(&id).await;
        Ok(JsValue::TRUE)
    })
}

/// How many things the description holds on to, as `[copy buttons, pictures, MathJax listeners,
/// hooks in Prism, frames that wait]`. A test uses it to see that a repaint lets the old ones go.
#[wasm_bindgen]
pub fn description_held() -> Array {
    let held = current().map_or([0; 5], |describer| describer.held());
    held.iter()
        .map(|count| JsValue::from_f64(*count as f64))
        .collect()
}

/// Put stand-ins in the seams of the viewer, the option boxes, the focus request and the
/// countdown. Each call of the description then adds a line to `window.__aiiaProbe`. The
/// translator gets the fill-in of `{{name}}` that the page does not do yet.
#[wasm_bindgen]
pub fn description_probe() -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    ctx.update_seams(|seams| {
        seams.translate = Rc::new(ProbeTranslate::new(Rc::clone(&seams.translate)));
        seams.viewer = Rc::new(ProbeViewer);
        seams.options = Rc::new(ProbeOptions);
        seams.focus = Rc::new(ProbeFocus);
        seams.countdown = Rc::new(ProbeCountdown);
    });
    true
}

/// `activeTaskId = id`.
#[wasm_bindgen]
pub fn description_set_active(task_id: Option<String>) -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    ctx.active.set(task_id.map(|id| TaskId::from(id.as_str())));
    true
}

/// `currentTasks = JSON.parse(json)`: the list of tasks that the page holds.
#[wasm_bindgen]
pub fn description_set_tasks(json: &str) -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    match serde_json::from_str::<Vec<Task>>(json) {
        Ok(tasks) => {
            ctx.tasks.set(tasks);
            true
        }
        Err(_) => false,
    }
}
