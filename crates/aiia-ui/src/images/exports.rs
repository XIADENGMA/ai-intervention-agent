//! What the browser test of the slice calls. Each function reaches the page that is running.
//!
//! The slices that submit an answer and switch tasks come later, so the test cannot press their
//! buttons. These functions show the same things the old page shows to `page.evaluate`: the
//! pictures of the composer, the files that an answer would send, the object URLs that are
//! tracked, and what a task switch does to the list.

use js_sys::{Array, Promise};
use leptos::prelude::Set;
use serde_json::json;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen_futures::future_to_promise;

use super::active;
use crate::seams::ImageViewer;
use crate::state::TaskId;

/// The files of the pictures in the composer, in order. A picture without a file is left out.
#[wasm_bindgen]
pub fn image_files() -> Array {
    let files = Array::new();
    if let Some(page) = active() {
        for item in page.current() {
            if let Some(file) = item.file {
                files.push(&file);
            }
        }
    }
    files
}

/// The pictures of the composer as JSON: the same fields as `selectedImages` of the old page.
#[wasm_bindgen]
pub fn image_list() -> String {
    let items: Vec<serde_json::Value> = active()
        .map(|page| page.current())
        .unwrap_or_default()
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "name": item.name,
                "size": item.size,
                "originalSize": item.original_size,
                "lastModified": item.last_modified,
                "previewUrl": item.preview_url,
                "processing": item.processing,
                "type": item.file.as_ref().map(|file| file.type_()),
                "fileSize": item.file.as_ref().map(|file| file.size()),
                "fileName": item.file.as_ref().map(|file| file.name()),
            })
        })
        .collect();
    serde_json::Value::Array(items).to_string()
}

/// The object URLs that the page tracks, and whether the cleanup interval runs, as JSON.
#[wasm_bindgen]
pub fn image_urls() -> String {
    let Some(page) = active() else {
        return "null".to_owned();
    };
    let registry = page.registry.borrow();
    json!({
        "tracked": registry.tracked(),
        "interval": registry.interval().is_some(),
    })
    .to_string()
}

/// What an answer would send now: the files of the composer at their places after the wait for the
/// pictures that are still being shrunk. A place without a file holds `undefined`.
#[wasm_bindgen]
pub fn image_answer_files() -> Promise {
    future_to_promise(async {
        let Some(page) = active() else {
            return Ok(JsValue::from(Array::new()));
        };
        let files = Array::new();
        for file in page.composer_files().await {
            files.push(&file.map_or(JsValue::UNDEFINED, JsValue::from));
        }
        Ok(JsValue::from(files))
    })
}

/// The same for the pictures that are saved for a task, as the countdown of a task in the
/// background sends them.
#[wasm_bindgen]
pub fn image_task_files(task: String) -> Promise {
    future_to_promise(async move {
        let Some(page) = active() else {
            return Ok(JsValue::from(Array::new()));
        };
        let files = Array::new();
        for file in page.task_files(&TaskId::from(task.as_str())).await {
            files.push(&file);
        }
        Ok(JsValue::from(files))
    })
}

/// Park the composer for `task` as a task switch does, and empty it: the list is copied into the
/// page state and the strip is drawn from an empty list.
#[wasm_bindgen]
pub fn image_park(task: String) -> bool {
    let Some(page) = active() else {
        return false;
    };
    let copies = page.current();
    page.ctx
        .with_task_local(&TaskId::from(task.as_str()), |record| {
            record.images = copies
        });
    page.replace(&[]);
    true
}

/// Bring back what [`image_park`] parked for `task`: the list becomes copies of it.
#[wasm_bindgen]
pub fn image_unpark(task: String) -> bool {
    let Some(page) = active() else {
        return false;
    };
    let parked = page
        .ctx
        .with_task_local(&TaskId::from(task.as_str()), |record| record.images.clone());
    page.replace(&parked);
    true
}

/// The pictures parked for `task`, as JSON: id, name, size, type of the file, and the preview.
#[wasm_bindgen]
pub fn image_parked(task: String) -> String {
    let Some(page) = active() else {
        return "[]".to_owned();
    };
    let parked = page
        .ctx
        .with_task_local(&TaskId::from(task.as_str()), |record| record.images.clone());
    let items: Vec<serde_json::Value> = parked
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "name": item.name,
                "size": item.size,
                "processing": item.processing,
                "previewUrl": item.preview_url,
                "type": item.file.as_ref().map(|file| file.type_()),
            })
        })
        .collect();
    serde_json::Value::Array(items).to_string()
}

/// Open a picture of the message of the agent in the large view, through the `viewer` seam that
/// the description (S7) calls.
#[wasm_bindgen]
pub fn image_modal_open_from_prompt(src: String, alt: String) -> bool {
    active().is_some_and(|page| page.open_from_prompt(&src, &alt))
}

/// Close the large view when it shows a picture of the message, through the `viewer` seam that the
/// Escape shortcut (S4) calls.
#[wasm_bindgen]
pub fn image_modal_close_from_prompt() -> bool {
    active().is_some_and(|page| page.close_from_prompt())
}

/// Whether the large view is open.
#[wasm_bindgen]
pub fn image_modal_is_open() -> bool {
    active().is_some_and(|page| page.modal_is_open())
}

/// Close the large view whatever it shows: `closeImageModal`.
#[wasm_bindgen]
pub fn image_modal_close() -> bool {
    active().is_some_and(|page| page.close_modal())
}

/// Make `task` the task on screen, so that `collect` and the waits tell its pictures from the
/// pictures of a task in the background.
#[wasm_bindgen]
pub fn image_set_active_task(task: Option<String>) -> bool {
    let Some(page) = active() else {
        return false;
    };
    page.ctx
        .active
        .set(task.map(|id| TaskId::from(id.as_str())));
    true
}
