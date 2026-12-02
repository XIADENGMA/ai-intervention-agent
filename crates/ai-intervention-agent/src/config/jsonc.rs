//! JSON with comments, the format of the config files before TOML. A port of `parse_jsonc`.

use serde_json::Value;

use crate::pycompat::is_space;

/// The text without `//` and `/* */` comments. A comment marker inside a string stays.
///
/// A comma that stands before a closing bracket, with white space between them or not, is
/// removed afterwards. That second step looks at the whole text, strings included, so a string
/// that holds `,}` or `, ]` loses its comma as well. Python's `re.sub(r",\s*([}\]])", r"\1")`
/// does the same.
pub fn strip_jsonc(content: &str) -> String {
    let chars: Vec<char> = content.chars().collect();
    let mut cleaned = String::with_capacity(content.len());
    let mut in_string = false;
    let mut escape_next = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        let next = chars.get(index + 1).copied();
        if in_line_comment {
            if c == '\n' {
                in_line_comment = false;
                cleaned.push(c);
            }
            index += 1;
            continue;
        }
        if in_block_comment {
            if c == '*' && next == Some('/') {
                in_block_comment = false;
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if in_string {
            cleaned.push(c);
            if escape_next {
                escape_next = false;
            } else if c == '\\' {
                escape_next = true;
            } else if c == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            cleaned.push(c);
            index += 1;
            continue;
        }
        if c == '/' && next == Some('/') {
            in_line_comment = true;
            index += 2;
            continue;
        }
        if c == '/' && next == Some('*') {
            in_block_comment = true;
            index += 2;
            continue;
        }
        cleaned.push(c);
        index += 1;
    }
    drop_trailing_commas(&cleaned)
}

fn drop_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == ',' {
            let mut ahead = index + 1;
            while ahead < chars.len() && is_space(chars[ahead]) {
                ahead += 1;
            }
            if matches!(chars.get(ahead), Some('}' | ']')) {
                out.push(chars[ahead]);
                index = ahead + 1;
                continue;
            }
        }
        out.push(c);
        index += 1;
    }
    out
}

/// `parse_jsonc`: the value of the text. Python casts the result to a dict without looking, so
/// a list or a number is returned as it is, and the caller finds out when it uses it as a
/// table.
pub fn parse_jsonc(content: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&strip_jsonc(content))
}
