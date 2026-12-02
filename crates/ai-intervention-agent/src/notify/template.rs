//! The Bark click-URL template: `str.format` syntax over a few values. Port of
//! `render_bark_url_template` in `notification_providers.py`.
//!
//! Python renders it with `string.Formatter().vformat(template, (), values)`, and a name that is
//! not in `values` stays as `{name}`. The port follows CPython's own rules for the template
//! syntax (`MarkupIterator`, `field_name_split` and the format-spec mini-language for `str`)
//! because a user writes the template in the settings page and any mistake must give the same
//! result as before: an empty URL, with the push sent and no click link.
//!
//! One rule is not ported. A field such as `{task_id.upper}` reads an attribute of the Python
//! `str` object. That fails for nearly every name, and the few names that work print an object
//! such as `<class 'str'>`, which no URL contains. The port treats every attribute access as a
//! failure.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::pyrepr::{ascii_str, repr_str};
use crate::pycompat::{self, decimal_digit, float_repr};

/// Python's `Formatter` raises one of several exceptions. The caller only needs to know that it
/// failed, so the error carries nothing.
struct Failed;

type Rendered<T> = Result<T, Failed>;

/// How deep the format spec of a format spec may go. `string.Formatter.vformat` starts at 2.
const RECURSION_DEPTH: i32 = 2;
/// The widest field that the port builds. Python would try, and fail with `MemoryError` far
/// beyond this.
const MAX_WIDTH: usize = 1 << 24;

/// `_coerce_bark_format_value`: `None` is empty, a string, number or boolean is its `str()`,
/// and anything else is empty.
pub fn coerce_bark_format_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                int.to_string()
            } else if let Some(int) = number.as_u64() {
                int.to_string()
            } else {
                float_repr(number.as_f64().unwrap_or_default())
            }
        }
        Value::Null | Value::Array(_) | Value::Object(_) => String::new(),
    }
}

/// Render `template` with `params`. A broken template gives an empty string and a warning, not
/// an error, so that the push still goes out.
pub fn render_bark_url_template(template: &str, params: &Map<String, Value>) -> String {
    let template = pycompat::strip(template);
    if template.is_empty() {
        return String::new();
    }
    let values: HashMap<&str, String> = params
        .iter()
        .map(|(name, value)| (name.as_str(), coerce_bark_format_value(value)))
        .collect();
    let chars: Vec<char> = template.chars().collect();
    match (Renderer { values: &values }).vformat(&chars, RECURSION_DEPTH) {
        Ok(text) => pycompat::strip(&text).to_owned(),
        Err(Failed) => {
            tracing::warn!(
                template,
                "the Bark URL template did not render; using an empty URL"
            );
            String::new()
        }
    }
}

struct Renderer<'a> {
    values: &'a HashMap<&'a str, String>,
}

/// One step of the template: the text before a field, and the field if there is one.
struct Piece {
    literal: String,
    field: Option<Field>,
}

struct Field {
    name: Vec<char>,
    spec: Vec<char>,
    conversion: Option<char>,
}

/// `MarkupIterator`: splits a template into literal text and fields.
struct Markup<'a> {
    text: &'a [char],
    at: usize,
}

impl Markup<'_> {
    fn next_piece(&mut self) -> Rendered<Option<Piece>> {
        let text = self.text;
        if self.at >= text.len() {
            return Ok(None);
        }
        let start = self.at;
        let mut last = '\0';
        let mut markup_follows = false;
        while self.at < text.len() {
            last = text[self.at];
            self.at += 1;
            if last == '{' || last == '}' {
                markup_follows = true;
                break;
            }
        }
        let at_end = self.at >= text.len();
        let mut length = self.at - start;
        if last == '}' && (at_end || text[self.at] != '}') {
            return Err(Failed);
        }
        if at_end && last == '{' {
            return Err(Failed);
        }
        if !at_end {
            if text[self.at] == last {
                // `{{` and `}}`: one brace stays in the text and the second one is skipped.
                self.at += 1;
                markup_follows = false;
            } else {
                length -= 1;
            }
        }
        let literal: String = text[start..start + length].iter().collect();
        if !markup_follows {
            return Ok(Some(Piece {
                literal,
                field: None,
            }));
        }
        let field = self.field()?;
        Ok(Some(Piece {
            literal,
            field: Some(field),
        }))
    }

    /// The part after `{`: name, optional `!conversion`, optional `:spec`, then `}`.
    fn field(&mut self) -> Rendered<Field> {
        let text = self.text;
        let name_start = self.at;
        let mut last = '\0';
        while self.at < text.len() {
            last = text[self.at];
            self.at += 1;
            match last {
                '{' => return Err(Failed),
                '[' => {
                    // A bracket hides `:`, `!` and `}` up to its `]`.
                    while self.at < text.len() && text[self.at] != ']' {
                        self.at += 1;
                    }
                }
                '}' | ':' | '!' => break,
                _ => {}
            }
        }
        let name = text[name_start..self.at.saturating_sub(1).max(name_start)].to_vec();
        if last != '!' && last != ':' {
            return if last == '}' {
                Ok(Field {
                    name,
                    spec: Vec::new(),
                    conversion: None,
                })
            } else {
                Err(Failed)
            };
        }
        let mut conversion = None;
        if last == '!' {
            if self.at >= text.len() {
                return Err(Failed);
            }
            conversion = Some(text[self.at]);
            self.at += 1;
            if self.at < text.len() {
                let next = text[self.at];
                self.at += 1;
                if next == '}' {
                    return Ok(Field {
                        name,
                        spec: Vec::new(),
                        conversion,
                    });
                }
                if next != ':' {
                    return Err(Failed);
                }
            }
        }
        let spec_start = self.at;
        let mut depth = 1usize;
        while self.at < text.len() {
            let c = text[self.at];
            self.at += 1;
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(Field {
                            name,
                            spec: text[spec_start..self.at - 1].to_vec(),
                            conversion,
                        });
                    }
                }
                _ => {}
            }
        }
        Err(Failed)
    }
}

/// `get_integer`: the value of a run of decimal digits. `Ok(None)` when the text is empty or
/// holds something else. Too many digits is an error, as in Python.
fn decimal_integer(text: &[char]) -> Rendered<Option<usize>> {
    if text.is_empty() {
        return Ok(None);
    }
    let mut value: usize = 0;
    for c in text {
        let Some(digit) = decimal_digit(*c) else {
            return Ok(None);
        };
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(usize::from(digit)))
            .filter(|v| i64::try_from(*v).is_ok())
            .ok_or(Failed)?;
    }
    Ok(Some(value))
}

impl Renderer<'_> {
    fn vformat(&self, template: &[char], depth: i32) -> Rendered<String> {
        if depth < 0 {
            return Err(Failed);
        }
        let mut out = String::new();
        let mut markup = Markup {
            text: template,
            at: 0,
        };
        while let Some(piece) = markup.next_piece()? {
            out.push_str(&piece.literal);
            let Some(field) = piece.field else { continue };
            let value = self.field_value(&field.name)?;
            let value = match field.conversion {
                // Python's parser reports a NUL conversion character as no conversion.
                None | Some('\0' | 's') => value,
                Some('r') => repr_str(&value),
                Some('a') => ascii_str(&value),
                Some(_) => return Err(Failed),
            };
            let spec: String = self.vformat(&field.spec, depth - 1)?;
            out.push_str(&format_str(&value, &spec)?);
        }
        Ok(out)
    }

    /// `get_field`: the value of the name, then the `[index]` steps that follow it.
    fn field_value(&self, name: &[char]) -> Rendered<String> {
        let split = name
            .iter()
            .position(|c| matches!(c, '.' | '['))
            .unwrap_or(name.len());
        let (first, mut rest) = name.split_at(split);
        // An empty name numbers the arguments, and a number picks one. There are none.
        if first.is_empty() && !rest.is_empty() {
            // `{[0]}`: the name is the empty string, which is not in the values.
        } else if first.is_empty() || decimal_integer(first)?.is_some() {
            return Err(Failed);
        }
        let key: String = first.iter().collect();
        let mut value = match self.values.get(key.as_str()) {
            Some(known) => known.clone(),
            None => format!("{{{key}}}"),
        };
        while let Some(&lead) = rest.first() {
            rest = &rest[1..];
            match lead {
                '.' => return Err(Failed),
                '[' => {
                    let close = rest.iter().position(|c| *c == ']').ok_or(Failed)?;
                    let inner = &rest[..close];
                    rest = &rest[close + 1..];
                    if inner.is_empty() {
                        return Err(Failed);
                    }
                    let index = decimal_integer(inner)?.ok_or(Failed)?;
                    let picked = value.chars().nth(index).ok_or(Failed)?;
                    value = picked.to_string();
                    if !rest.is_empty() && !matches!(rest[0], '.' | '[') {
                        return Err(Failed);
                    }
                }
                _ => return Err(Failed),
            }
        }
        Ok(value)
    }
}

/// `format(text, spec)` for a `str`: `[[fill]align][sign][z][#][0][width][grouping][.precision][type]`
/// where only a width, a precision, an alignment, a fill and the type `s` are allowed.
fn format_str(text: &str, spec: &str) -> Rendered<String> {
    if spec.is_empty() {
        return Ok(text.to_owned());
    }
    let spec: Vec<char> = spec.chars().collect();
    let is_align = |c: char| matches!(c, '<' | '>' | '=' | '^');
    let mut at = 0;
    let mut fill = ' ';
    let mut align = '<';
    let mut fill_given = false;
    if spec.len() >= 2 && is_align(spec[1]) {
        fill = spec[0];
        align = spec[1];
        fill_given = true;
        at = 2;
    } else if !spec.is_empty() && is_align(spec[0]) {
        align = spec[0];
        at = 1;
    }
    // None of sign, `z` and `#` is allowed for a string, so each is a failure.
    if spec
        .get(at)
        .is_some_and(|c| matches!(c, ' ' | '+' | '-' | 'z' | '#'))
    {
        return Err(Failed);
    }
    if !fill_given && spec.get(at) == Some(&'0') {
        fill = '0';
        at += 1;
    }
    let (width, next) = spec_integer(&spec, at)?;
    at = next;
    // A thousands separator is not allowed for a string.
    if spec.get(at).is_some_and(|c| matches!(c, ',' | '_')) {
        return Err(Failed);
    }
    let mut precision = None;
    if spec.get(at) == Some(&'.') {
        let (value, next) = spec_integer(&spec, at + 1)?;
        if value.is_none() {
            return Err(Failed);
        }
        precision = value;
        at = next;
    }
    match spec.len() - at {
        0 => {}
        1 if spec[at] == 's' => {}
        _ => return Err(Failed),
    }
    if align == '=' {
        return Err(Failed);
    }
    let length = text.chars().count();
    let used = precision.map_or(length, |p| p.min(length));
    let total = width.map_or(used, |w| w.max(used));
    if total > MAX_WIDTH {
        return Err(Failed);
    }
    let left = match align {
        '>' => total - used,
        '^' => (total - used) / 2,
        _ => 0,
    };
    let right = total - used - left;
    let mut out = String::with_capacity(total);
    out.extend(std::iter::repeat_n(fill, left));
    out.extend(text.chars().take(used));
    out.extend(std::iter::repeat_n(fill, right));
    Ok(out)
}

/// The run of decimal digits at `at`: its value, and where it ends.
fn spec_integer(spec: &[char], at: usize) -> Rendered<(Option<usize>, usize)> {
    let digits = spec[at..]
        .iter()
        .take_while(|c| decimal_digit(**c).is_some())
        .count();
    if digits == 0 {
        return Ok((None, at));
    }
    let value = decimal_integer(&spec[at..at + digits])?;
    Ok((value, at + digits))
}
