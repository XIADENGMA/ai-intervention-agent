//! The `prompt_images` field of a task payload: `parse_prompt_images` of `local_images.py`.
//!
//! The limits and `sniff_image_mime` are shared with the MCP side, which reads files from the
//! disk. They live in `crate::images` and are re-exported here.

use aiia_types::PromptImage;
use serde_json::Value;

use crate::images::SNIFF_BYTES;
pub use crate::images::{MAX_IMAGE_BYTES, MAX_IMAGES, MAX_TOTAL_BYTES, sniff_image_mime};

/// The limits of `parse_prompt_images`. Python reads them from the constants of its module, and a
/// test sets them there. A value lets a test use limits of a few dozen bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptLimits {
    /// The most entries that are looked at.
    pub max_images: usize,
    /// The most bytes of one image.
    pub max_image_bytes: u64,
    /// The most bytes of all the images.
    pub max_total_bytes: u64,
}

impl PromptLimits {
    /// The limits of a task.
    pub const TASK: Self = Self {
        max_images: MAX_IMAGES,
        max_image_bytes: MAX_IMAGE_BYTES,
        max_total_bytes: MAX_TOTAL_BYTES,
    };
}

/// `parse_prompt_images(raw)` with the limits of a task.
///
/// The result keeps the position of each entry of the request. An entry that is not an object,
/// holds no text in `data`, is not base64, is not an image or is over a limit is `None`, so that
/// `/api/tasks/<id>/images/<n>` of the later images still answers for the same `n`. The type that
/// a client claims is ignored. A value that is not a list gives an empty result.
pub fn parse_prompt_images(raw: &Value) -> Vec<Option<PromptImage>> {
    parse_prompt_images_with(raw, PromptLimits::TASK)
}

/// The same with the limits given.
pub fn parse_prompt_images_with(raw: &Value, limits: PromptLimits) -> Vec<Option<PromptImage>> {
    let Some(entries) = raw.as_array() else {
        return Vec::new();
    };
    let mut images = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.iter().take(limits.max_images) {
        let remaining = limits.max_total_bytes.saturating_sub(total);
        let image = decode_prompt_image(entry, limits.max_image_bytes.min(remaining));
        if let Some(image) = &image {
            total += image.data.len() as u64;
        }
        images.push(image);
    }
    images
}

/// `_decode_prompt_image`: one entry, whose image may hold `limit` bytes at most.
fn decode_prompt_image(entry: &Value, limit: u64) -> Option<PromptImage> {
    let encoded = entry.as_object()?.get("data")?.as_str()?;
    // No image of `limit` bytes is written in more characters than this. Python skips the decoding
    // of a longer text, which costs time and memory, and the result is the same.
    let longest = limit.saturating_mul(4) / 3 + 8;
    if encoded.len() as u64 > longest {
        return None;
    }
    let data = decode_strict(encoded.as_bytes())?;
    if data.len() as u64 > limit {
        return None;
    }
    let mime = sniff_image_mime(&data[..data.len().min(SNIFF_BYTES)])?;
    Some(PromptImage {
        mime_type: mime.to_owned(),
        data,
    })
}

/// The value of a character of the standard alphabet.
fn alphabet_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `base64.b64decode(text, validate=True)`, which since Python 3.11 is
/// `binascii.a2b_base64(text, strict_mode=True)`.
///
/// Only the characters of the standard alphabet are allowed, and `=` only as the last one or two
/// characters of a group that is not full. The check is of the form and not of the value: the bits
/// that the last character holds beyond the last byte are dropped, whatever they are. A text
/// outside ASCII fails like any other byte outside the alphabet.
fn decode_strict(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len().div_ceil(4) * 3);
    // The place in the group of four characters, the bits not yet used, and the `=` seen since
    // the last character of the alphabet.
    let mut position: usize = 0;
    let mut pending: u8 = 0;
    let mut pads: usize = 0;
    for &byte in text {
        if byte == b'=' {
            pads += 1;
            if position >= 2 && position + pads <= 4 {
                continue;
            }
            return None;
        }
        let value = alphabet_value(byte)?;
        if pads > 0 {
            return None;
        }
        match position {
            0 => {
                position = 1;
                pending = value;
            }
            1 => {
                position = 2;
                out.push((pending << 2) | (value >> 4));
                pending = value & 0x0f;
            }
            2 => {
                position = 3;
                out.push((pending << 4) | (value >> 2));
                pending = value & 0x03;
            }
            _ => {
                position = 0;
                out.push((pending << 6) | value);
                pending = 0;
            }
        }
    }
    // A group that ends the text must be whole, or be completed by `=`. A group of one character
    // cannot be completed.
    if position != 0 && position + pads < 4 {
        return None;
    }
    Some(out)
}
