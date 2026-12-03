//! The notification sounds: which files a person may keep, how a kept file is read back, the
//! built-in chime, and the volume that reaches the speaker.
//!
//! Each rule is checked against the real `notification-manager.js`, run in Node by
//! `tools/golden/js/ui_notify_rules.mjs`.

use std::f64::consts::PI;

use serde_json::{Value, json};

use crate::js;
use crate::notify::{json_number, json_text_or, json_to_number};

/// The `localStorage` key of the kept sound.
pub const STORAGE_KEY: &str = "aiia.notif.customSound.v1";

/// The built-in sound, a file of the server.
pub const DEFAULT_URL: &str = "/sounds/deng.wav";

pub const MAX_BYTES: f64 = 700.0 * 1024.0;
pub const MAX_DURATION_SECONDS: f64 = 30.0;

const MIMES: [&str; 13] = [
    "audio/mpeg",
    "audio/wav",
    "audio/wave",
    "audio/x-wav",
    "audio/ogg",
    "audio/webm",
    "audio/aac",
    "audio/mp4",
    "audio/flac",
    "audio/x-m4a",
    "audio/m4a",
    "audio/x-flac",
    "audio/vnd.wave",
];

/// A browser names the type of a chosen file by its extension, and browsers disagree (`.m4a` is
/// `audio/x-m4a` in Chrome and may be `video/mp4` in Firefox), so one of these extensions is
/// enough as well. Decoding the file is the real check.
const EXTENSIONS: [&str; 9] = [
    "mp3", "wav", "ogg", "oga", "opus", "m4a", "flac", "webm", "aac",
];

/// The text after the last dot of a file name, in lower case. A leading dot is not an extension.
pub fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Why a chosen file is refused before any byte is read.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    InvalidMime { mime: String },
    TooLarge { size: f64 },
}

/// The type and the size rules of an upload. Gives the type in lower case, which the record keeps.
pub fn check_file(name: &str, mime: &str, size: f64) -> Result<String, Refusal> {
    let mime = mime.to_lowercase();
    if !MIMES.contains(&mime.as_str()) && !EXTENSIONS.contains(&extension(name).as_str()) {
        return Err(Refusal::InvalidMime { mime });
    }
    if size > MAX_BYTES {
        return Err(Refusal::TooLarge { size });
    }
    Ok(mime)
}

/// The text after the comma of a `data:` URI whose media part ends in `;base64`.
fn base64_payload(uri: &str) -> Option<&str> {
    let rest = uri.strip_prefix("data:")?;
    let (media, payload) = rest.split_once(',')?;
    let media = media.as_bytes();
    if media.len() < 7 || !media[media.len() - 7..].eq_ignore_ascii_case(b";base64") {
        return None;
    }
    Some(payload)
}

/// The bytes of a base64 `data:` URI. The page reads them itself, because the policy of the page
/// forbids `fetch` of a data URI. Anything else, or text that `atob` refuses, is not a sound.
pub fn data_uri_bytes(uri: &str) -> Option<Vec<u8>> {
    forgiving_base64(base64_payload(uri)?)
}

/// The message of the error that `customSoundBytes` throws for a URI that is not base64.
pub const NOT_BASE64_MESSAGE: &str = "not a base64 data URI";

/// The message that Chrome gives when `atob` refuses a text. Other browsers word it in their own
/// way, and the page only passes it on as the detail of a failed upload.
pub const UNDECODABLE_MESSAGE: &str =
    "Failed to execute 'atob' on 'Window': The string to be decoded is not correctly encoded.";

/// The message of the error that the old page gets for a URI that [`data_uri_bytes`] refuses.
pub fn data_uri_failure(uri: &str) -> &'static str {
    if base64_payload(uri).is_some() {
        UNDECODABLE_MESSAGE
    } else {
        NOT_BASE64_MESSAGE
    }
}

/// `atob`, which the HTML standard calls forgiving: it skips ASCII white space, takes the padding
/// or leaves it, and refuses a length that no byte count gives.
fn forgiving_base64(text: &str) -> Option<Vec<u8>> {
    let mut data: Vec<u8> = text
        .bytes()
        .filter(|byte| !matches!(byte, b'\t' | b'\n' | 0x0c | b'\r' | b' '))
        .collect();
    if data.len().is_multiple_of(4) {
        for _ in 0..2 {
            if data.last() == Some(&b'=') {
                data.pop();
            }
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    let (mut bits, mut held) = (0u32, 0u32);
    for byte in data {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    Some(out)
}

/// What the settings show of a kept sound.
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub name: String,
    pub mime: String,
    pub size: f64,
}

/// `getCustomSoundMeta`: the record may be hand-edited, so each field reads as JavaScript reads it.
/// Anything that is not an object, or is not JSON, is no record.
pub fn stored_meta(raw: Option<&str>) -> Option<Meta> {
    let value: Value = serde_json::from_str(raw.filter(|text| !text.is_empty())?).ok()?;
    if !js::truthy(&value) || !matches!(value, Value::Object(_) | Value::Array(_)) {
        return None;
    }
    let field = |name: &str| value.get(name);
    let size = field("size").filter(|size| js::truthy(size));
    Some(Meta {
        name: json_text_or(field("name"), "custom"),
        mime: json_text_or(field("mime"), ""),
        size: size.map_or(0.0, json_to_number),
    })
}

/// What `loadCustomSoundFromStorage` finds in the record.
#[derive(Debug, Clone, PartialEq)]
pub enum Stored {
    /// No record.
    Missing,
    /// The record is not JSON.
    NotJson,
    /// The record has no `dataUri` text.
    NoData,
    Data {
        uri: String,
    },
}

pub fn read_stored(raw: Option<&str>) -> Stored {
    let Some(raw) = raw.filter(|text| !text.is_empty()) else {
        return Stored::Missing;
    };
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return Stored::NotJson;
    };
    match value.get("dataUri") {
        Some(Value::String(uri)) => Stored::Data { uri: uri.clone() },
        _ => Stored::NoData,
    }
}

/// The name that a record keeps for a file with this name.
pub fn upload_name(name: &str) -> String {
    if name.is_empty() { "custom" } else { name }.to_owned()
}

/// The size that a record keeps: `Number(file.size || 0)`.
pub fn upload_size(size: f64) -> f64 {
    if size == 0.0 || size.is_nan() {
        0.0
    } else {
        size
    }
}

/// The text written to `localStorage` for a kept sound.
pub fn stored_text(meta: &Meta, uploaded_at: f64, data_uri: &str) -> String {
    json!({
        "name": meta.name,
        "mime": meta.mime,
        "size": json_number(meta.size),
        "uploadedAt": json_number(uploaded_at),
        "dataUri": data_uri,
    })
    .to_string()
}

/// `Math.max(0, Math.min(1, volume))`. A volume that is not a number stays one.
pub fn clamp_volume(volume: f64) -> f64 {
    if volume.is_nan() {
        return f64::NAN;
    }
    js::max(0.0, volume.min(1.0))
}

const MAX_CHIME_FRAMES: f64 = 2_000_000.0;

/// The built-in chime, for a browser that cannot play the file: two notes a major third apart that
/// fade out over 0.22 s, as one channel.
pub fn chime_samples(sample_rate: f64) -> Vec<f32> {
    const NOTES: (f64, f64) = (523.25, 659.25);
    let length = (sample_rate * 0.22).ceil();
    // The browser refuses a rate that gives more, and the guard keeps a bad rate from filling memory.
    if !(0.0..=MAX_CHIME_FRAMES).contains(&length) {
        return Vec::new();
    }
    (0..length as usize)
        .map(|index| {
            let t = index as f64 / sample_rate;
            let envelope = (-t * 12.0).exp();
            let wave = (2.0 * PI * NOTES.0 * t).sin() + 0.6 * (2.0 * PI * NOTES.1 * t).sin();
            (envelope * 0.35 * wave) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_failure_names_what_was_wrong_with_the_uri() {
        let cases = [
            ("http://example.test/a.wav", NOT_BASE64_MESSAGE),
            ("data:audio/wav,AAAA", NOT_BASE64_MESSAGE),
            ("data:audio/wav;base64", NOT_BASE64_MESSAGE),
            ("data:audio/wav;base64,A", UNDECODABLE_MESSAGE),
            ("data:audio/wav;base64,@@@@", UNDECODABLE_MESSAGE),
        ];
        for (uri, want) in cases {
            assert!(data_uri_bytes(uri).is_none(), "{uri}");
            assert_eq!(data_uri_failure(uri), want, "{uri}");
        }
    }

    #[test]
    fn the_media_type_may_be_in_any_case() {
        assert_eq!(
            data_uri_bytes("data:audio/wav;BASE64,AAAA"),
            Some(vec![0, 0, 0])
        );
    }
}
