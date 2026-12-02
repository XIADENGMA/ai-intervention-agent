//! Python's `json.dumps`.
//!
//! The info resource and `--print-config` print JSON the way `json.dumps` does: a space after
//! the comma and the colon, and either escaped or raw non-ASCII text. The wire format of
//! MCP messages has no spaces, so it stays with `serde_json`.

use std::fmt::Write;

use serde_json::Value;

use crate::pycompat::float_repr;

/// `json.dumps(value, ensure_ascii=ensure_ascii)`.
pub fn dumps(value: &Value, ensure_ascii: bool) -> String {
    let mut out = String::new();
    write_value(&mut out, value, ensure_ascii, None, 0);
    out
}

/// `json.dumps(value, ensure_ascii=ensure_ascii, indent=indent)`.
pub fn dumps_indented(value: &Value, ensure_ascii: bool, indent: usize) -> String {
    let mut out = String::new();
    write_value(&mut out, value, ensure_ascii, Some(indent), 0);
    out
}

fn write_value(
    out: &mut String,
    value: &Value,
    ensure_ascii: bool,
    indent: Option<usize>,
    depth: usize,
) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => {
            if number.is_f64() {
                out.push_str(&float_repr(number.as_f64().unwrap_or(f64::NAN)));
            } else {
                out.push_str(&number.to_string());
            }
        }
        Value::String(text) => write_string(out, text, ensure_ascii),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                    if indent.is_none() {
                        out.push(' ');
                    }
                }
                newline(out, indent, depth + 1);
                write_value(out, item, ensure_ascii, indent, depth + 1);
            }
            newline(out, indent, depth);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                    if indent.is_none() {
                        out.push(' ');
                    }
                }
                newline(out, indent, depth + 1);
                write_string(out, key, ensure_ascii);
                out.push_str(": ");
                write_value(out, item, ensure_ascii, indent, depth + 1);
            }
            newline(out, indent, depth);
            out.push('}');
        }
    }
}

fn newline(out: &mut String, indent: Option<usize>, depth: usize) {
    if let Some(width) = indent {
        out.push('\n');
        out.push_str(&" ".repeat(width * depth));
    }
}

fn write_string(out: &mut String, text: &str, ensure_ascii: bool) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            _ if !ensure_ascii => out.push(c),
            _ => {
                let mut units = [0_u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_default_form_has_spaces_after_the_separators() {
        let value = json!({"a": [1, 2.5, "x"], "b": {}, "c": [], "d": null, "e": true});
        assert_eq!(
            dumps(&value, true),
            r#"{"a": [1, 2.5, "x"], "b": {}, "c": [], "d": null, "e": true}"#
        );
    }

    #[test]
    fn non_ascii_text_is_escaped_unless_asked_not_to() {
        let value = json!("é中😀\u{1}\u{7f}\"\\\n");
        assert_eq!(
            dumps(&value, true),
            "\"\\u00e9\\u4e2d\\ud83d\\ude00\\u0001\\u007f\\\"\\\\\\n\""
        );
        assert_eq!(dumps(&value, false), "\"é中😀\\u0001\u{7f}\\\"\\\\\\n\"");
    }

    #[test]
    fn the_indented_form_puts_each_item_on_its_own_line() {
        let value = json!({"a": [1, {"b": []}], "c": "x"});
        assert_eq!(
            dumps_indented(&value, false, 2),
            "{\n  \"a\": [\n    1,\n    {\n      \"b\": []\n    }\n  ],\n  \"c\": \"x\"\n}"
        );
    }

    #[test]
    fn floats_print_the_way_python_repr_does() {
        assert_eq!(
            dumps(&json!([1.0, 1e16, 1e-5, 0.1]), true),
            "[1.0, 1e+16, 1e-05, 0.1]"
        );
    }
}
