//! The answer of the Web UI as MCP content blocks.
//!
//! The Web UI returns the user's text, the ticked options and any images as JSON. The tool
//! turns that into text and image blocks. The answer comes over HTTP, so any field can have
//! any type, and the Python code reacts to the odd ones with its own exceptions. A message
//! that names the exception goes into the block text or the tool error, so the port keeps
//! the exception kind and message in [`PyException`].

use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::config::prompt_switching::pick_prompt_suffix;
use crate::config::pyrepr::{py_str, py_truthy, py_type_name};
use crate::pycompat::{float_repr, strip};

/// A Python exception whose text reaches the client.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct PyException {
    /// The class name, such as `TypeError`.
    pub kind: &'static str,
    pub message: String,
}

impl PyException {
    fn type_error(message: String) -> Self {
        Self {
            kind: "TypeError",
            message,
        }
    }
}

/// One block of a tool result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentBlock {
    Text(String),
    Image { data: String, mime_type: String },
}

impl ContentBlock {
    /// The block as the Python code builds it: `type` first.
    pub fn to_value(&self) -> Value {
        match self {
            Self::Text(text) => json!({"type": "text", "text": text}),
            Self::Image { data, mime_type } => {
                json!({"type": "image", "data": data, "mimeType": mime_type})
            }
        }
    }

    /// The block as the Python server writes it to the client: the keys in alphabetical order.
    pub fn to_wire_value(&self) -> Value {
        match self {
            Self::Text(text) => json!({"text": text, "type": "text"}),
            Self::Image { data, mime_type } => {
                json!({"data": data, "mimeType": mime_type, "type": "image"})
            }
        }
    }
}

/// A byte count as `12 B`, `1.5 KB` or `3.2 MB`.
///
/// The size is whatever the answer held. Python compares it with numbers, so a string, a
/// list, a map or null raises `TypeError`. A bool counts as 0 or 1 and prints as `True` or
/// `False`.
pub fn format_file_size(size: &Value) -> Result<String, PyException> {
    let (value, shown) = match size {
        Value::Bool(flag) => (
            f64::from(u8::from(*flag)),
            if *flag { "True" } else { "False" }.to_string(),
        ),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                (int as f64, int.to_string())
            } else if let Some(int) = number.as_u64() {
                (int as f64, int.to_string())
            } else {
                let float = number.as_f64().unwrap_or(f64::NAN);
                (float, float_repr(float))
            }
        }
        other => {
            return Err(PyException::type_error(format!(
                "'<' not supported between instances of '{}' and 'int'",
                py_type_name(other)
            )));
        }
    };
    Ok(if value < 1024.0 {
        format!("{shown} B")
    } else if value < 1024.0 * 1024.0 {
        format!("{:.1} KB", value / 1024.0)
    } else {
        format!("{:.1} MB", value / (1024.0 * 1024.0))
    })
}

fn base64_digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `base64.b64decode(text, validate=False)` of Python 3.13.
///
/// A character outside the alphabet is skipped. So is a pad, and the pads that count are the
/// ones after the last digit. The data is valid when the digits fill whole groups, or when
/// the trailing pads complete the last group. One leftover digit is never valid.
fn decode_base64_lenient(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut position = 0;
    let mut left = 0u8;
    let mut pads = 0;
    for &byte in text {
        if byte == b'=' {
            pads += 1;
            continue;
        }
        let Some(digit) = base64_digit(byte) else {
            continue;
        };
        pads = 0;
        match position {
            0 => {
                position = 1;
                left = digit;
            }
            1 => {
                position = 2;
                out.push((left << 2) | (digit >> 4));
                left = digit & 0x0f;
            }
            2 => {
                position = 3;
                out.push((left << 4) | (digit >> 2));
                left = digit & 0x03;
            }
            _ => {
                position = 0;
                out.push((left << 6) | digit);
                left = 0;
            }
        }
    }
    let complete = position == 0 || (position >= 2 && position + pads >= 4);
    complete.then_some(out)
}

const MIME_SIGNATURES: [(&[u8], &str); 8] = [
    (b"\x89PNG\r\n\x1a\n", "image/png"),
    (b"\xff\xd8\xff", "image/jpeg"),
    (b"GIF87a", "image/gif"),
    (b"GIF89a", "image/gif"),
    (b"BM", "image/bmp"),
    (b"II*\x00", "image/tiff"),
    (b"MM\x00*", "image/tiff"),
    (b"\x00\x00\x01\x00", "image/x-icon"),
];

/// The image type that the first bytes of the data give, or `None`.
///
/// Only the first 256 characters are read. Data that Python's lenient decoder rejects, or
/// that holds a non-ASCII character in that part, gives `None`.
pub fn guess_mime_type_from_data(base64_data: &str) -> Option<&'static str> {
    let mut snippet: String = base64_data.chars().take(256).collect();
    let missing = (4 - snippet.chars().count() % 4) % 4;
    snippet.push_str(&"=".repeat(missing));
    if !snippet.is_ascii() {
        return None;
    }
    let raw = decode_base64_lenient(snippet.as_bytes())?;
    if let Some((_, mime)) = MIME_SIGNATURES
        .iter()
        .find(|(signature, _)| raw.starts_with(signature))
    {
        return Some(mime);
    }
    if raw.starts_with(b"RIFF") && raw.len() >= 12 && &raw[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

fn image_failure(index: usize, reason: &str) -> String {
    format!("=== 图片 {} ===\n处理失败: {reason}", index + 1)
}

/// One image of the answer: the block and its description.
///
/// `index` counts from zero. An image without usable data gives no block and a failure line.
pub fn process_image(
    image: &Map<String, Value>,
    index: usize,
) -> Result<(Option<ContentBlock>, Option<String>), PyException> {
    let raw = match image.get("data") {
        Some(Value::String(text)) if !strip(text).is_empty() => strip(text),
        other => {
            tracing::warn!(
                "图片 {} 的 data 字段无效: {}",
                index + 1,
                other.map_or("NoneType", py_type_name)
            );
            return Ok((None, Some(image_failure(index, "图片数据无效"))));
        }
    };

    let mut data = raw.to_string();
    let mut inferred: Option<String> = None;
    if data.starts_with("data:")
        && data.contains(";base64,")
        && let Some((header, body)) = data.split_once(',')
    {
        inferred = header
            .strip_prefix("data:")
            .and_then(|rest| rest.split(';').next())
            .map(|mime| strip(mime).to_string())
            .filter(|mime| !mime.is_empty());
        data = strip(body).to_string();
    }

    let declared = ["content_type", "mimeType", "mime_type"]
        .iter()
        .filter_map(|key| image.get(*key))
        .find(|value| py_truthy(value))
        .map(py_str);
    let chosen = declared
        .or(inferred)
        .unwrap_or_else(|| "image/jpeg".to_string());
    let mut content_type = strip(&chosen).to_string();
    if let Some((before, _)) = content_type.split_once(';') {
        content_type = strip(before).to_string();
    }
    content_type = content_type.to_lowercase();
    if content_type == "image/jpg" {
        content_type = "image/jpeg".to_string();
    }
    if !content_type.starts_with("image/") {
        content_type = guess_mime_type_from_data(&data)
            .unwrap_or("image/jpeg")
            .to_string();
    }

    let filename = image
        .get("filename")
        .map_or_else(|| format!("image_{}", index + 1), py_str);
    let size = image
        .get("size")
        .cloned()
        .unwrap_or_else(|| json!(data.chars().count() * 3 / 4));
    let description = format!(
        "=== 图片 {} ===\n文件名: {filename}\n类型: {content_type}\n大小: {}",
        index + 1,
        format_file_size(&size)?
    );
    Ok((
        Some(ContentBlock::Image {
            data,
            mime_type: content_type,
        }),
        Some(description),
    ))
}

/// The options, one per line, each starting with `- `. A newline inside an option is
/// followed by two spaces.
pub fn options_one_per_line(options: &[String]) -> String {
    options
        .iter()
        .map(|option| format!("- {}", option.replace('\n', "\n  ")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The configured text that follows every answer, with the presets that can replace it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuffixSettings {
    pub default: String,
    pub presets: Vec<Map<String, Value>>,
}

/// Add the suffix that fits the task to `text`, unless the text already ends with it.
pub fn append_prompt_suffix(
    text: String,
    settings: &SuffixSettings,
    loop_phase: Option<&str>,
    header_label: Option<&str>,
) -> String {
    let suffix = pick_prompt_suffix(
        &settings.default,
        &settings.presets,
        loop_phase,
        header_label,
    );
    if suffix.is_empty() || text.ends_with(&suffix) {
        text
    } else {
        text + &suffix
    }
}

/// Turn the answer of the Web UI into content blocks: the images, then one text block.
///
/// The text lists the ticked options, then the typed text, then a description of each image,
/// and ends with the configured suffix. An answer that is not an object counts as empty.
pub fn parse_structured_response(
    response: &Value,
    settings: &SuffixSettings,
    loop_phase: Option<&str>,
    header_label: Option<&str>,
) -> Result<Vec<ContentBlock>, PyException> {
    let empty = Map::new();
    let data = response.as_object().unwrap_or(&empty);

    let mut user_input = data
        .get("user_input")
        .filter(|value| py_truthy(value))
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    if user_input == Value::String(String::new())
        && let Some(Value::String(legacy)) = data.get("interactive_feedback")
        && !strip(legacy).is_empty()
    {
        user_input = Value::String(legacy.clone());
    }

    let selected: Vec<String> = match data.get("selected_options") {
        Some(Value::Array(items)) => items
            .iter()
            .filter(|item| !item.is_null())
            .map(py_str)
            .collect(),
        _ => Vec::new(),
    };

    if !matches!(
        user_input,
        Value::String(_) | Value::Array(_) | Value::Object(_)
    ) {
        return Err(PyException::type_error(format!(
            "object of type '{}' has no len()",
            py_type_name(&user_input)
        )));
    }

    let mut text_parts = Vec::new();
    if !selected.is_empty() {
        text_parts.push(format!("选择的选项:\n{}", options_one_per_line(&selected)));
    }
    if py_truthy(&user_input) {
        text_parts.push(format!("用户输入: {}", py_str(&user_input)));
    }

    let mut blocks = Vec::new();
    let images: &[Value] = match data.get("images") {
        Some(Value::Array(items)) => items,
        Some(value @ (Value::Number(_) | Value::Bool(_))) if py_truthy(value) => {
            return Err(PyException::type_error(format!(
                "'{}' object is not iterable",
                py_type_name(value)
            )));
        }
        _ => &[],
    };
    for (index, image) in images.iter().enumerate() {
        let Value::Object(image) = image else {
            continue;
        };
        match process_image(image, index) {
            Ok((block, description)) => {
                blocks.extend(block);
                text_parts.extend(description);
            }
            Err(error) => {
                tracing::error!("处理图片 {} 时出错: {}", index + 1, error.message);
                text_parts.push(image_failure(index, &error.message));
            }
        }
    }

    let combined = if text_parts.is_empty() {
        "用户未提供任何内容".to_string()
    } else {
        text_parts.join("\n\n")
    };
    blocks.push(ContentBlock::Text(append_prompt_suffix(
        combined,
        settings,
        loop_phase,
        header_label,
    )));
    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_form_sorts_the_keys_and_the_recorded_form_puts_the_type_first() {
        let text = ContentBlock::Text("hi".into());
        let image = ContentBlock::Image {
            data: "AAAA".into(),
            mime_type: "image/png".into(),
        };
        let shown = |value: Value| serde_json::to_string(&value).expect("json");
        assert_eq!(
            shown(text.to_wire_value()),
            r#"{"text":"hi","type":"text"}"#
        );
        assert_eq!(
            shown(image.to_wire_value()),
            r#"{"data":"AAAA","mimeType":"image/png","type":"image"}"#
        );
        assert_eq!(shown(text.to_value()), r#"{"type":"text","text":"hi"}"#);
        assert_eq!(
            shown(image.to_value()),
            r#"{"type":"image","data":"AAAA","mimeType":"image/png"}"#
        );
    }
}
