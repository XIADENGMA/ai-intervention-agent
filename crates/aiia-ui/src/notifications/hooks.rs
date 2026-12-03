//! Calls for the browser test of the slice.
//!
//! The slices that use the manager are not in the page yet: S3 reports new tasks, S4 and S9 send
//! test notifications, and S9 changes the settings and keeps the custom sound. A test page needs
//! those calls now, so each is exported here, with JSON for what does not cross the boundary as
//! it is. The old page offers the same calls through `window.notificationManager`.
//!
//! Remove this file when those slices call the manager from their own code.

use std::cell::RefCell;
use std::rc::Rc;

use aiia_ui_core::notify::{ChannelResult, json_number};
use aiia_ui_web::audio::WebSoundFile;
use js_sys::Promise;
use serde_json::{Map, Value, json};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use super::{ConfigUpdate, NoticeOptions, Notifications};
use crate::seams::{Notifier, NotifyEvent};
use crate::state::TaskId;

thread_local! {
    /// The manager of the page that runs. [`teardown`](crate::boot::teardown) clears it.
    static RUNNING: RefCell<Option<Notifications>> = const { RefCell::new(None) };
}

pub(super) fn set_running(manager: Option<Notifications>) {
    RUNNING.with(|running| *running.borrow_mut() = manager);
}

fn running() -> Option<Notifications> {
    RUNNING.with(|running| running.borrow().clone())
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(ToOwned::to_owned)
}

fn channels(results: &[ChannelResult]) -> Value {
    Value::Array(
        results
            .iter()
            .map(|entry| {
                let mut line = Map::new();
                line.insert("type".into(), entry.channel.code().into());
                line.insert("success".into(), entry.success.into());
                if let Some(reason) = entry.reason {
                    line.insert("reason".into(), reason.code().into());
                }
                if let Some(hint) = &entry.hint {
                    line.insert("hint".into(), hint.clone().into());
                }
                Value::Object(line)
            })
            .collect(),
    )
}

fn answer(value: &Value) -> Result<JsValue, JsValue> {
    Ok(JsValue::from_str(&value.to_string()))
}

/// `notificationManager.init()`. The promise settles when the setup is done.
#[wasm_bindgen]
pub fn s8_init() -> Promise {
    let init = running().map(|manager| manager.init());
    future_to_promise(async move {
        if let Some(init) = init {
            init.await;
        }
        Ok(JsValue::UNDEFINED)
    })
}

/// What S3 does when tasks arrive: `dispatchEvent({type: "new_tasks", ...})`.
#[wasm_bindgen]
pub fn s8_dispatch_new_tasks(count: f64, task_ids: Vec<String>, summary: &str) -> bool {
    let Some(manager) = running() else {
        return false;
    };
    manager.dispatch(&NotifyEvent::NewTasks {
        count,
        task_ids: task_ids.into_iter().map(TaskId::new).collect(),
        summary: summary.to_owned(),
    });
    true
}

/// `sendNotification(title, message, options)`. `options` is JSON with `tag`, `requireInteraction`
/// and `sound`. The promise gives the JSON of the channels that were tried.
#[wasm_bindgen]
pub fn s8_send(title: &str, message: &str, options: &str) -> Promise {
    let options: Value = serde_json::from_str(options).unwrap_or(Value::Null);
    let options = NoticeOptions {
        tag: text(&options["tag"]),
        require_interaction: options["requireInteraction"] == json!(true),
        sound: text(&options["sound"]),
    };
    let sent = running().map(|manager| manager.send(title, message, &options));
    future_to_promise(async move {
        match sent {
            Some(sent) => answer(&channels(&sent.await)),
            None => answer(&Value::Null),
        }
    })
}

/// `playSound(name)`. The promise gives whether a sound started.
#[wasm_bindgen]
pub fn s8_play_sound(name: Option<String>) -> Promise {
    let played = running().map(|manager| manager.play_sound(name.as_deref()));
    future_to_promise(async move {
        let played = match played {
            Some(played) => played.await,
            None => false,
        };
        Ok(JsValue::from_bool(played))
    })
}

/// `getStatus()` without the config, as JSON.
#[wasm_bindgen]
pub fn s8_status() -> String {
    let Some(manager) = running() else {
        return Value::Null.to_string();
    };
    let status = manager.status();
    json!({
        "supported": status.supported,
        "permission": status.permission.as_str(),
        "serviceWorkerRegistered": status.service_worker_registered,
        "audioContext": status.audio_state.unwrap_or_else(|| "unavailable".to_owned()),
    })
    .to_string()
}

/// `updateConfig(update)`, with the keys of the old class as JSON.
#[wasm_bindgen]
pub fn s8_update_config(update: &str) -> bool {
    let (Some(manager), Ok(Value::Object(fields))) = (running(), serde_json::from_str(update))
    else {
        return false;
    };
    let mut change = ConfigUpdate::default();
    for (key, value) in &fields {
        match key.as_str() {
            "enabled" => change.enabled = value.as_bool(),
            "webEnabled" => change.web_enabled = value.as_bool(),
            "soundEnabled" => change.sound_enabled = value.as_bool(),
            "soundVolume" => change.sound_volume = value.as_f64(),
            "soundMute" => change.sound_mute = value.as_bool(),
            "autoRequestPermission" => change.auto_request_permission = value.as_bool(),
            "timeout" => change.timeout = value.as_f64(),
            "icon" => change.icon = text(value),
            "mobileOptimized" => change.mobile_optimized = value.as_bool(),
            "mobileVibrate" => change.mobile_vibrate = value.as_bool(),
            _ => {}
        }
    }
    manager.update_config(&change);
    true
}

/// `saveCustomSoundFromFile(file)`. The promise gives JSON with `success`, and `error` or `meta`.
#[wasm_bindgen]
pub fn s8_save_sound(file: web_sys::File) -> Promise {
    let saved =
        running().map(|manager| manager.save_custom_sound(Rc::new(WebSoundFile::new(file))));
    future_to_promise(async move {
        let Some(saved) = saved else {
            return answer(&Value::Null);
        };
        match saved.await {
            Ok(saved) => answer(&json!({
                "success": true,
                "meta": {
                    "name": saved.meta.name,
                    "mime": saved.meta.mime,
                    "size": json_number(saved.meta.size),
                },
            })),
            Err(error) => answer(&json!({"success": false, "error": error.code()})),
        }
    })
}

/// `clearCustomSound()`.
#[wasm_bindgen]
pub fn s8_clear_sound() {
    if let Some(manager) = running() {
        manager.clear_custom_sound();
    }
}

/// `getCustomSoundMeta()` as JSON: `null` when there is no custom sound.
#[wasm_bindgen]
pub fn s8_sound_meta() -> String {
    let meta = running().and_then(|manager| manager.custom_sound_meta());
    match meta {
        Some(meta) => json!({
            "name": meta.name,
            "mime": meta.mime,
            "size": json_number(meta.size),
        })
        .to_string(),
        None => Value::Null.to_string(),
    }
}

/// `testNotification()`.
#[wasm_bindgen]
pub fn s8_run_test() {
    if let Some(manager) = running() {
        manager.run_test();
    }
}
