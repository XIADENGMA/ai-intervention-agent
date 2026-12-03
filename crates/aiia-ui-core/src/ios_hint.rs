//! The rules of the iOS "Add to Home Screen" hint: which browsers get it, when it counts as
//! dismissed, and what a dismissal writes.
//!
//! Each rule is checked against the real `ios_a2hs_hint.js`, run in Node by
//! `tools/golden/js/ui_ios_hint.mjs`.

use serde_json::{Value, json};

use crate::notify::json_number;

/// The `localStorage` key of the dismissal.
pub const STORAGE_KEY: &str = "aiia.iosA2hsDismissed.v1";

/// How long after the page starts the banner shows.
pub const SHOW_DELAY_MS: u32 = 1500;

/// Safari on an iPhone, an iPod or an iPad, and an iPad that asks for the desktop site and says it
/// is a Mac. The browsers that wrap the engine under their own name (Chrome, Firefox, Edge and Opera
/// on iOS) cannot add the page to the home screen, so they get no hint.
pub fn is_ios_safari(user_agent: &str, platform: &str, max_touch_points: f64) -> bool {
    let ua = user_agent.to_lowercase();
    let has = |names: &[&str]| names.iter().any(|name| ua.contains(name));
    let ios_agent = has(&["iphone", "ipad", "ipod"]);
    let ipad_desktop_mode = platform == "MacIntel" && max_touch_points > 1.0 && !ios_agent;
    if !(ios_agent || ipad_desktop_mode) {
        return false;
    }
    if has(&["crios", "fxios", "edgios", "opios"]) {
        return false;
    }
    ua.contains("safari")
}

/// Whether the stored text says the hint was dismissed.
pub fn dismissed_in_storage(raw: Option<&str>) -> bool {
    let Some(raw) = raw.filter(|text| !text.is_empty()) else {
        return false;
    };
    matches!(
        serde_json::from_str::<Value>(raw),
        Ok(Value::Object(fields)) if fields.get("dismissed") == Some(&Value::Bool(true))
    )
}

/// The text that a dismissal stores.
pub fn dismissed_record(now: f64) -> String {
    json!({
        "dismissed": true,
        "dismissed_at": json_number(now),
        "schema_version": 1,
    })
    .to_string()
}
