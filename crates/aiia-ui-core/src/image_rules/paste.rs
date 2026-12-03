//! The paste of pictures: what `initializePasteFunction` of `image-upload.js` makes of a clipboard.
//!
//! The page reads the clipboard once, in the event, and gives the snapshot to [`plan`]. The plan
//! says which files to hand to `addImageToList`, in order, and whether the paste event is
//! cancelled so that the browser does not also paste text. The page keeps what needs the browser:
//! the check that the answer box has the focus, the `await` on every file, the strip refresh and
//! the status line.
//!
//! A picture reaches the clipboard in one of three ways. The browser may put it in `items`, or in
//! `files`, or the clipboard may hold a data URI as text or in html. The three are tried in that
//! order and the first that gives a file wins. The data URI scan is a port of two regular
//! expressions, written out by hand because the page crates do not use a regex crate. Their quirks
//! are kept (see the notes on [`plan`]).

use super::{Level, MAX_IMAGE_COUNT, Status};
use crate::i18n::Params;
use crate::jscompat::{self, JsValue, is_js_space};

/// The most base64 characters that one pasted picture may have. The check runs after the white
/// space is removed, and a longer text is skipped.
pub const MAX_DATA_URI_CHARS: usize = 15 * 1024 * 1024;

const HEAD: &str = "data:image/";
const BASE64: &str = ";base64,";

/// One entry of `clipboardData.items`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipItem<F> {
    /// `kind`: `file` or `string`.
    pub kind: String,
    /// `type`, as the browser gives it.
    pub mime: String,
    /// What `getAsFile()` gives. The plan reads it only for an item of kind `file` and of an image
    /// type.
    pub file: Option<F>,
}

/// One entry of `clipboardData.files`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipFile<F> {
    pub mime: String,
    pub file: F,
}

/// The clipboard of a paste event as the page reads it. An entry that is `None` stands for a hole
/// in the collection, which the page skips.
#[derive(Debug, Clone, PartialEq)]
pub struct Clipboard<F> {
    pub items: Vec<Option<ClipItem<F>>>,
    pub files: Vec<Option<ClipFile<F>>>,
    /// `getData("text/html")`, or the empty text.
    pub html: String,
    /// `getData("text/plain")`, or else `getData("text")`, or the empty text.
    pub plain: String,
}

/// A picture that the paste made out of a data URI.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    /// `pasted-image-<ms>.<ext>`. The extension is `jpg` for `image/jpeg`, `webp` for
    /// `image/webp`, and `png` for every other type.
    pub name: String,
    /// The type of the URI, which the browser lower-cases when it makes the `File`.
    pub mime: String,
    pub bytes: Vec<u8>,
    pub last_modified: f64,
}

/// A file for `addImageToList`.
#[derive(Debug, Clone, PartialEq)]
pub enum Pasted<F> {
    /// A file that the clipboard held.
    File(F),
    /// A file that the page makes from a data URI.
    Decoded(Decoded),
}

/// What a paste does.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan<F> {
    /// The files, in the order that `addImageToList` gets them.
    pub files: Vec<Pasted<F>>,
    /// Whether the event is cancelled before the first file is added.
    pub prevent_default: bool,
}

/// `clipboardData` of the event to the files that the page adds. `None` is a paste that holds no
/// picture. The page then does nothing, and the browser pastes the text as it always does.
///
/// `now` is `Date.now()`. The old code reads it twice for a file, once for the name and once for
/// `lastModified`, and the two may differ by a millisecond. This reads it once.
///
/// What the old code does, and this does too:
///
/// - Files from `items` and from `files` are not counted against the limit. `addImageToList`
///   refuses the ones that do not fit.
/// - The scan for data URIs reads at most [`MAX_IMAGE_COUNT`] of them. The check for a paste of
///   only a URI counts all of them.
/// - The scan takes in every letter, digit, `+`, `/`, `=` and white space after `base64,`. A word
///   that follows a URI after a space, or after a line break, joins it. The line break then makes
///   the file fail, and a word that is no base64 makes `atob` fail. The text that the page glues
///   in front of the plain text is a line break, so html that ends in a URI joins the text.
/// - A URI with a line break or a line separator inside is skipped, but a URI with a space,
///   a tab or a no-break space inside is decoded without it. A payload of white space only gives
///   an empty file.
/// - The paste is cancelled when the text is empty or is a data URI and nothing else. The test of
///   the text ignores the case of the letters. It also holds when the pictures came from the html
///   and the text was a URI that the scan did not find, such as one in capitals.
pub fn plan<F>(clip: Clipboard<F>, now: f64) -> Option<Plan<F>> {
    let Clipboard {
        items,
        files,
        html,
        plain,
    } = clip;

    let mut found: Vec<Pasted<F>> = Vec::new();
    for item in items.into_iter().flatten() {
        if item.kind == "file" && item.mime.starts_with("image/") {
            found.extend(item.file.map(Pasted::File));
        }
    }
    if found.is_empty() {
        for entry in files.into_iter().flatten() {
            if entry.mime.starts_with("image/") {
                found.push(Pasted::File(entry.file));
            }
        }
    }

    let mut matches = 0;
    if found.is_empty() {
        let combined = format!("{html}\n{plain}");
        let uris = scan(&combined);
        matches = uris.len();
        for uri in uris.iter().take(MAX_IMAGE_COUNT) {
            found.extend(data_uri_to_file(uri, now).map(Pasted::Decoded));
        }
    }
    if found.is_empty() {
        return None;
    }

    let text = jscompat::trim(&plain);
    let only_a_uri = matches > 0 && {
        let squeezed: String = text.chars().filter(|c| !is_js_space(*c)).collect();
        is_data_uri_only(&squeezed)
    };
    Some(Plan {
        files: found,
        prevent_default: text.is_empty() || only_a_uri,
    })
}

/// The line of the status bar after the files were added, when at least one was.
pub fn clipboard_status(added: usize) -> Option<Status> {
    (added > 0).then(|| Status {
        key: "status.clipboardAdded",
        params: Params::from([("count".to_owned(), JsValue::Number(added as f64))]),
        level: Level::Success,
    })
}

/// `atob`: the forgiving base64 decoding of the HTML standard, which the browsers share. `None`
/// is a text that makes `atob` throw.
///
/// White space (tab, line feed, form feed, carriage return, space) is dropped first. A length that
/// is a multiple of four may end in one or two `=`, which are dropped. Any other `=`, any other
/// character outside the alphabet, and a length that leaves one character over are errors. Bits
/// that do not fill a last byte are dropped without a check.
pub fn atob(input: &str) -> Option<Vec<u8>> {
    let mut data: Vec<u8> = Vec::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '\t' | '\n' | '\u{c}' | '\r' | ' ' => {}
            c if c.is_ascii() => data.push(c as u8),
            _ => return None,
        }
    }
    decode(data)
}

/// The decoding of `atob` for text that has no white space left.
fn decode(mut data: Vec<u8>) -> Option<Vec<u8>> {
    if data.len().is_multiple_of(4) {
        if data.ends_with(b"==") {
            data.truncate(data.len() - 2);
        } else if data.ends_with(b"=") {
            data.truncate(data.len() - 1);
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    let mut bits = 0u32;
    let mut have = 0u32;
    for byte in data {
        bits = (bits << 6) | sextet(byte)?;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

fn sextet(byte: u8) -> Option<u32> {
    let value = match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(u32::from(value))
}

/// The length of the run of `[a-zA-Z0-9.+-]` at the start, which is the part of a type after
/// `image/`.
fn type_run(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(**b, b'.' | b'+' | b'-'))
        .count()
}

/// The characters that the scan takes in after `base64,`: `[A-Za-z0-9+/=\s]`.
fn in_payload(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=') || is_js_space(c)
}

/// A match of the scan, split where the second expression of the page splits it.
struct Uri<'a> {
    /// What follows `image/`, one character or more.
    kind: &'a str,
    /// What follows `base64,`, one character or more.
    payload: &'a str,
}

/// `text.match(/data:image\/[a-zA-Z0-9.+-]+;base64,[A-Za-z0-9+/=\s]+/g)`. The page matches again
/// with `/^data:(image\/[a-zA-Z0-9.+-]+);base64,(.+)$/` to split what it found, and the match here
/// is split at once.
fn scan(text: &str) -> Vec<Uri<'_>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = text[from..].find(HEAD) {
        let start = from + offset;
        let after_head = start + HEAD.len();
        let kind = type_run(&text.as_bytes()[after_head..]);
        let after_kind = after_head + kind;
        if kind > 0 && text[after_kind..].starts_with(BASE64) {
            let payload = after_kind + BASE64.len();
            let length: usize = text[payload..]
                .chars()
                .take_while(|c| in_payload(*c))
                .map(char::len_utf8)
                .sum();
            if length > 0 {
                found.push(Uri {
                    kind: &text[after_head..after_kind],
                    payload: &text[payload..payload + length],
                });
                from = payload + length;
                continue;
            }
        }
        // `d` is one byte, so the next start is a character boundary.
        from = start + 1;
    }
    found
}

/// `dataUriToFile`, after the second expression. In that one `.` stops at a line break, a
/// carriage return and the two line separators, and `$` holds only at the end, so a payload with
/// one of them gives no file.
fn data_uri_to_file(uri: &Uri<'_>, now: f64) -> Option<Decoded> {
    let Uri { kind, payload } = uri;
    let mut base64: Vec<u8> = Vec::with_capacity(payload.len());
    for c in payload.chars() {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            return None;
        }
        if is_js_space(c) {
            continue;
        }
        // A character that is no byte is no base64 either, and `atob` throws on it.
        base64.push(u8::try_from(c).ok()?);
    }
    // What is left is ASCII, so the byte length is the count of UTF-16 units that the page checks.
    if base64.len() > MAX_DATA_URI_CHARS {
        return None;
    }
    let bytes = decode(base64)?;
    let mime = format!("image/{kind}");
    let extension = match mime.as_str() {
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => "png",
    };
    Some(Decoded {
        name: format!(
            "pasted-image-{}.{extension}",
            jscompat::number_to_string(now)
        ),
        mime,
        bytes,
        last_modified: now,
    })
}

/// `/^data:image\/[a-zA-Z0-9.+-]+;base64,[A-Za-z0-9+/=]+$/i`. The `i` flag folds the case of ASCII
/// letters only, because a letter outside ASCII never matches one inside it.
fn is_data_uri_only(text: &str) -> bool {
    let bytes = text.as_bytes();
    let Some(rest) = strip_prefix_ignoring_case(bytes, HEAD) else {
        return false;
    };
    let kind = type_run(rest);
    if kind == 0 {
        return false;
    }
    let Some(payload) = strip_prefix_ignoring_case(&rest[kind..], BASE64) else {
        return false;
    };
    !payload.is_empty()
        && payload
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'+' | b'/' | b'='))
}

fn strip_prefix_ignoring_case<'a>(bytes: &'a [u8], prefix: &str) -> Option<&'a [u8]> {
    let head = bytes.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix.as_bytes())
        .then(|| &bytes[prefix.len()..])
}
