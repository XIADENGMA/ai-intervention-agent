//! The message format of the page: the `{{name}}` filler and the `plural`, `selectordinal` and
//! `select` blocks of ICU, as `i18n.js` renders them.
//!
//! The old code is a small hand written subset. It is not a full ICU parser, and its odd corners
//! are part of the contract: an unbalanced brace ends the search for blocks, a block without a
//! `other` option gives the empty text, and `#` is replaced at depth 0 only. Every function here
//! copies one function of the old file, and says which.
//!
//! The old code counts UTF-16 units and the Rust code counts bytes. Every delimiter is ASCII, and
//! UTF-8 never holds an ASCII byte inside a longer character, so the two agree on the text between
//! delimiters. The offsets that [`find_block`] gives are byte offsets.

use std::collections::BTreeMap;

use crate::intl::{NumberFormat, PluralRules};
use crate::jscompat::{self, JsValue};

/// The arguments of a message: a plain object with its own properties.
pub type Params = BTreeMap<String, JsValue>;

// Private use characters stand in for the characters that a quote has made plain text, so that
// the block scanner does not see them. `unescape_pua` turns them back at the end.
const PUA_BRACE_OPEN: char = '\u{E001}';
const PUA_BRACE_CLOSE: char = '\u{E002}';
const PUA_PIPE: char = '\u{E003}';
const PUA_HASH: char = '\u{E004}';
const PUA_APOSTROPHE: char = '\u{E005}';

/// The names that every plain object inherits. `params[name]` finds them on a real object, and
/// they are neither strings that a select can match nor numbers.
const OBJECT_PROTOTYPE_NAMES: [&str; 12] = [
    "constructor",
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "__proto__",
    "toLocaleString",
];

fn pua_for(ch: char) -> char {
    match ch {
        '{' => PUA_BRACE_OPEN,
        '}' => PUA_BRACE_CLOSE,
        '|' => PUA_PIPE,
        '#' => PUA_HASH,
        other => other,
    }
}

/// Port of `_icuEscapeApostrophes`. `''` is a quote, and `'` in front of `{`, `}`, `|` or `#`
/// opens a quoted run that ends at the next single `'` or at the end of the text. Inside the run
/// the four characters turn into private use characters. Any other `'` stays.
pub fn escape_apostrophes(text: &str) -> String {
    if !text.contains('\'') {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        let ch = chars[i];
        if ch != '\'' {
            out.push(ch);
            i += 1;
            continue;
        }
        let next = chars.get(i + 1).copied();
        if next == Some('\'') {
            out.push(PUA_APOSTROPHE);
            i += 2;
            continue;
        }
        if matches!(next, Some('{' | '}' | '|' | '#')) {
            let mut j = i + 1;
            while j < n {
                if chars[j] == '\'' {
                    if chars.get(j + 1) == Some(&'\'') {
                        j += 2;
                        continue;
                    }
                    break;
                }
                j += 1;
            }
            let end = j.min(n);
            let mut k = i + 1;
            while k < end {
                let cc = chars[k];
                if cc == '\'' && k + 1 < end && chars[k + 1] == '\'' {
                    out.push(PUA_APOSTROPHE);
                    k += 2;
                    continue;
                }
                out.push(pua_for(cc));
                k += 1;
            }
            // The closing quote, when there is one, is not part of the text.
            i = end + usize::from(j < n);
            continue;
        }
        out.push('\'');
        i += 1;
    }
    out
}

/// Port of `_icuUnescapePua`. It also changes a private use character that the text had from the
/// start, as the old code does.
pub fn unescape_pua(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            PUA_BRACE_OPEN => '{',
            PUA_BRACE_CLOSE => '}',
            PUA_PIPE => '|',
            PUA_HASH => '#',
            PUA_APOSTROPHE => '\'',
            other => other,
        })
        .collect()
}

/// The kind of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plural,
    SelectOrdinal,
    Select,
}

/// The options of a block, by name. A name that a plain object cannot hold as its own property
/// (`__proto__`) is dropped, as the old code drops it. A later option of the same name wins.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    entries: BTreeMap<String, String>,
}

impl Options {
    fn insert(&mut self, key: String, value: String) {
        if key == "__proto__" {
            return;
        }
        self.entries.insert(key, value);
    }

    /// The text of the option, when the block has it.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// The options in the order of their names.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

/// One block of a message, as `_findIcuBlock` returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Where the opening brace is.
    pub start: usize,
    /// One past the closing brace.
    pub end: usize,
    /// The name of the argument that picks the option.
    pub arg: String,
    pub kind: Kind,
    pub options: Options,
}

/// `/^(plural|selectordinal|select)\s*,\s*/`. Returns the kind and how many bytes it covers.
fn match_kind(rest: &str) -> Option<(Kind, usize)> {
    for (word, kind) in [
        ("plural", Kind::Plural),
        ("selectordinal", Kind::SelectOrdinal),
        ("select", Kind::Select),
    ] {
        if let Some(tail) = rest.strip_prefix(word) {
            let after_space = tail.trim_start_matches(jscompat::is_js_space);
            if let Some(after_comma) = after_space.strip_prefix(',') {
                let after = after_comma.trim_start_matches(jscompat::is_js_space);
                return Some((kind, rest.len() - after.len()));
            }
        }
    }
    None
}

/// Port of `_findIcuBlock`: the first block at or after `from`, which must lie on a character
/// boundary.
///
/// `{{name}}` is a filler and is skipped, and a `{{` without `}}` ends the search. A brace that
/// never closes ends it too. A brace pair without a comma, or with a kind that is not one of the
/// three, is skipped.
pub fn find_block(text: &str, from: usize) -> Option<Block> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        let open = i + text.get(i..)?.find('{')?;
        if bytes.get(open + 1) == Some(&b'{') {
            let close = open + 2 + text.get(open + 2..)?.find("}}")?;
            i = close + 2;
            continue;
        }
        let mut depth = 1usize;
        let mut j = open + 1;
        while j < bytes.len() && depth > 0 {
            match bytes[j] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
            j += 1;
        }
        if depth != 0 {
            return None;
        }
        let body = &text[open + 1..j];
        let Some(comma) = body.find(',') else {
            i = j + 1;
            continue;
        };
        let arg = jscompat::trim(&body[..comma]);
        let rest = jscompat::trim_start(&body[comma + 1..]);
        let Some((kind, consumed)) = match_kind(rest) else {
            i = j + 1;
            continue;
        };
        return Some(Block {
            start: open,
            end: j + 1,
            arg: arg.to_owned(),
            kind,
            options: parse_options(&rest[consumed..]),
        });
    }
    None
}

/// Port of `_parseIcuOptions`: `name {text} name {text}`. A name ends at white space or `{`. The
/// text runs to the matching brace. A name with no brace after it, a brace that never closes, or
/// an empty name stops the parse, and the options read so far stay.
pub fn parse_options(src: &str) -> Options {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut out = Options::default();
    let mut i = 0;
    while i < n {
        while i < n && jscompat::is_js_space(chars[i]) {
            i += 1;
        }
        if i >= n {
            break;
        }
        let key_start = i;
        while i < n && !jscompat::is_js_space(chars[i]) && chars[i] != '{' {
            i += 1;
        }
        let key: String = chars[key_start..i].iter().collect();
        if key.is_empty() {
            break;
        }
        while i < n && jscompat::is_js_space(chars[i]) {
            i += 1;
        }
        if chars.get(i) != Some(&'{') {
            break;
        }
        let mut depth = 1usize;
        let body_start = i + 1;
        i += 1;
        while i < n && depth > 0 {
            match chars[i] {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
            i += 1;
        }
        if depth != 0 {
            break;
        }
        out.insert(key, chars[body_start..i].iter().collect());
        i += 1;
    }
    out
}

/// Port of `_selectPluralOption`. The exact option `=n` wins. Then comes the category of the
/// number, then `other`, then the empty text. Without plural rules a cardinal is `one` for the
/// number 1 and `other` for the rest, and an ordinal is `other`.
pub fn select_plural_option<'a, I>(
    options: &'a Options,
    count: f64,
    lang: &str,
    ordinal: bool,
    intl: &I,
) -> &'a str
where
    I: PluralRules + ?Sized,
{
    let exact = format!("={}", jscompat::number_to_string(count));
    if let Some(text) = options.get(&exact) {
        return text;
    }
    let category = match intl.select(lang, ordinal, count) {
        Some(category) => category.as_str(),
        None if ordinal => "other",
        None if count == 1.0 => "one",
        None => "other",
    };
    options
        .get(category)
        .or_else(|| options.get("other"))
        .unwrap_or("")
}

/// Port of `_selectSelectOption`: the option named like the value, else `other`, else nothing.
pub fn select_select_option<'a>(options: &'a Options, value: &JsValue) -> &'a str {
    options
        .get(&value.to_js_string())
        .or_else(|| options.get("other"))
        .unwrap_or("")
}

/// Port of `_replaceHashAtDepth0`: `#` becomes `replacement` where no brace is open.
pub fn replace_hash_at_depth0(text: &str, replacement: &str) -> String {
    if !text.contains('#') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for ch in text.chars() {
        match ch {
            '{' => {
                depth += 1;
                out.push(ch);
            }
            '}' => {
                depth = depth.saturating_sub(1);
                out.push(ch);
            }
            '#' if depth == 0 => out.push_str(replacement),
            other => out.push(other),
        }
    }
    out
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The text that `{{name}}` becomes, or `None` when the filler stays as it is: a name that could
/// reach the prototype of an object, a name that the arguments do not have as their own, and a
/// value that is `undefined`.
fn filler(params: &Params, name: &str) -> Option<String> {
    if matches!(name, "__proto__" | "constructor" | "prototype") {
        return None;
    }
    match params.get(name) {
        None | Some(JsValue::Undefined) => None,
        Some(value) => Some(value.to_js_string()),
    }
}

/// Port of `_interpolateMustache`: `{{name}}` with a name of letters, digits and `_`. Without
/// arguments the text stays as it is.
pub fn interpolate_mustache(template: &str, params: Option<&Params>) -> String {
    let Some(params) = params else {
        return template.to_owned();
    };
    let bytes = template.as_bytes();
    let mut out = String::with_capacity(template.len());
    let mut copied = 0;
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'{' && bytes[i + 1] == b'{' {
            let name_start = i + 2;
            let mut j = name_start;
            while j < bytes.len() && is_word_byte(bytes[j]) {
                j += 1;
            }
            if j > name_start && bytes.get(j) == Some(&b'}') && bytes.get(j + 1) == Some(&b'}') {
                let end = j + 2;
                out.push_str(&template[copied..i]);
                match filler(params, &template[name_start..j]) {
                    Some(text) => out.push_str(&text),
                    None => out.push_str(&template[i..end]),
                }
                copied = end;
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&template[copied..]);
    out
}

/// `params[name]` as the old code reads it: an own value, or the value that every object
/// inherits under some names, or `undefined`.
fn argument(params: &Params, name: &str) -> JsValue {
    match params.get(name) {
        Some(value) => value.clone(),
        None if OBJECT_PROTOTYPE_NAMES.contains(&name) => JsValue::Object,
        None => JsValue::Undefined,
    }
}

/// Port of `_formatNumber`: the number as the language writes it, or the plain text without
/// `Intl`.
fn format_count<I: NumberFormat + ?Sized>(n: f64, lang: &str, intl: &I) -> String {
    intl.format(Some(lang), n)
        .unwrap_or_else(|| jscompat::number_to_string(n))
}

/// Port of `_renderIcu`: every block of the template becomes the text of its chosen option, and
/// the fillers inside that text are filled. Without arguments, or without a `{`, the template
/// stays as it is.
pub fn render_blocks<I>(template: &str, params: Option<&Params>, lang: &str, intl: &I) -> String
where
    I: PluralRules + NumberFormat + ?Sized,
{
    let Some(params) = params else {
        return template.to_owned();
    };
    if !template.contains('{') {
        return template.to_owned();
    }
    let mut blocks = Vec::new();
    let mut cursor = 0;
    while let Some(block) = find_block(template, cursor) {
        cursor = block.end;
        blocks.push(block);
    }
    if blocks.is_empty() {
        return template.to_owned();
    }
    let mut result = String::with_capacity(template.len());
    let mut cursor = 0;
    for block in &blocks {
        result.push_str(&template[cursor..block.start]);
        let value = argument(params, &block.arg);
        let chosen = match block.kind {
            Kind::Plural | Kind::SelectOrdinal => {
                let mut n = value.to_number();
                if !n.is_finite() {
                    n = 0.0;
                }
                let ordinal = block.kind == Kind::SelectOrdinal;
                let option = select_plural_option(&block.options, n, lang, ordinal, intl);
                replace_hash_at_depth0(option, &format_count(n, lang, intl))
            }
            Kind::Select => select_select_option(&block.options, &value).to_owned(),
        };
        let chosen = render_blocks(&chosen, Some(params), lang, intl);
        result.push_str(&interpolate_mustache(&chosen, Some(params)));
        cursor = block.end;
    }
    result.push_str(&template[cursor..]);
    result
}

/// What `t` does with a template once it has found it, when it has arguments: quotes are hidden,
/// the blocks are rendered, the fillers outside the blocks are filled, and the quotes come back.
/// Without arguments `t` returns the template untouched, so the caller does not call this.
pub fn render_message<I>(template: &str, params: &Params, lang: &str, intl: &I) -> String
where
    I: PluralRules + NumberFormat + ?Sized,
{
    let escaped = escape_apostrophes(template);
    let rendered = render_blocks(&escaped, Some(params), lang, intl);
    let filled = interpolate_mustache(&rendered, Some(params));
    unescape_pua(&filled)
}
