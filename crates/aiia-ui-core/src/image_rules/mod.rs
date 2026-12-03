//! The rules of the image upload.
//!
//! The old page keeps them in `validation-utils.js` and in the first part of `image-upload.js`:
//! which files are accepted, how a name is cleaned, how a picture is shrunk before it is sent, how
//! long an object URL lives, and what the upload says about a file or a batch of files.
//!
//! Every function here is pure. The page owns the canvas, the decoder, `URL.createObjectURL`, the
//! timers and the status line. A rule that needs one of them asks through a value (the decoded
//! size, the answer of `toBlob`) or through a trait ([`UrlHost`]).
//!
//! `validation-utils.js` loads before `image-upload.js`, and `image-upload.js` calls it when it is
//! there. It always is, so this port follows `ValidationUtils`. The copies of `validateImageFile`
//! and `sanitizeFileName` that `image-upload.js` keeps for a page without it are dead code and are
//! not ported.
//!
//! Text is not written here. A check gives an [`Issue`] (the key of the message, its arguments and
//! a suffix), and the caller turns it into text with its `t`.

mod compress;
mod drag;
mod intake;
mod list;
mod modal;
mod paste;
mod tile;
mod urls;

pub use compress::{
    Begin, Blob, Compressor, EncodeRequest, LARGE_FILE_BYTES, MAX_ATTEMPTS, MAX_RETURN_BYTES,
    Outcome, Step, UNDECODABLE_KEY, canvas_has_alpha, compresses,
};
pub use drag::{
    Drag, DragEvent, DragHost, Dropped, ENTER_THROTTLE_MS, HIDE_DELAY_MS, LEAVE_THROTTLE_MS,
    Listen, OVER_THROTTLE_MS, OVERLAY_HIDDEN, Role, TEXTAREA_DRAG_OVER, Transfer, WIRING,
    says_limit_again,
};
pub use intake::{
    BATCH_PAUSE_MS, Level, ListedImage, MAX_BATCH_FAILURE_REASONS, MAX_CONCURRENT_UPLOADS,
    PickedFile, Refusal, Status, admit, batch_chunks, batch_start_status, failure_reason,
    failure_reasons, progress_status, summary_status,
};
pub use list::{
    CREATE_URL_FAILED, Composer, Entry, Item, ListHost, Parked, Processed, Wait, with_file,
};
pub use modal::{Modal, ModalHost, Open, Pixels, Source};
pub use paste::{
    ClipFile, ClipItem, Clipboard, Decoded, MAX_DATA_URI_CHARS, Pasted, Plan, atob,
    clipboard_status, plan,
};
pub use tile::{Click, Node, OpenArguments, Words, open_arguments, tile, tile_id};
pub use urls::{OBJECT_URL_CLEANUP_INTERVAL_MS, OBJECT_URL_MAX_AGE_MS, UrlHost, UrlRegistry};

use crate::i18n::Params;
use crate::jscompat::{self, JsValue};

/// `SUPPORTED_IMAGE_TYPES`. The match is exact, so `IMAGE/PNG` is not a supported type.
pub const SUPPORTED_IMAGE_TYPES: [&str; 6] = [
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/gif",
    "image/webp",
    "image/bmp",
];

/// `MIN_FILE_SIZE`: a smaller file is no picture.
pub const MIN_FILE_SIZE: f64 = 100.0;

/// `MAX_FILE_SIZE`: 10 MiB.
pub const MAX_FILE_SIZE: f64 = 10.0 * 1024.0 * 1024.0;

/// `MAX_FILENAME_LENGTH`, in UTF-16 code units.
pub const MAX_FILENAME_LENGTH: usize = 255;

/// `MAX_IMAGE_COUNT`: pictures that one answer may hold.
pub const MAX_IMAGE_COUNT: usize = 10;

/// `MAX_IMAGE_DIMENSION`: the longest side of a shrunk picture.
pub const MAX_IMAGE_DIMENSION: u32 = 1920;

/// `COMPRESS_QUALITY`: the quality at which the canvas encodes.
pub const COMPRESS_QUALITY: f64 = 0.8;

/// The length that `sanitizeFileName` keeps, in UTF-16 code units.
pub const SANITIZED_NAME_LENGTH: usize = 100;

/// `SUSPICIOUS_EXTENSIONS`, in the order of the old list. The first one that a name ends with is
/// the one that the message names.
pub const SUSPICIOUS_EXTENSIONS: [&str; 12] = [
    ".exe", ".bat", ".cmd", ".scr", ".com", ".pif", ".vbs", ".js", ".jar", ".msi", ".dll", ".ps1",
];

/// What the checks need to know of a picked file.
///
/// A file without a name or without a type has the empty text for it, and the old code reads the
/// two alike. A size that is not known is NaN, which passes both size checks, as `undefined` does.
#[derive(Debug, Clone, PartialEq)]
pub struct FileMeta {
    pub name: String,
    pub mime: String,
    pub size: f64,
}

impl FileMeta {
    pub fn new(name: &str, mime: &str, size: f64) -> Self {
        FileMeta {
            name: name.to_owned(),
            mime: mime.to_owned(),
            size,
        }
    }
}

/// One reason why a file is refused: the key of the message, its arguments, and the text that the
/// old code appends to the translated message (the length of a long name).
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub key: &'static str,
    pub params: Params,
    pub suffix: String,
}

impl Issue {
    fn bare(key: &'static str) -> Self {
        Issue {
            key,
            params: Params::new(),
            suffix: String::new(),
        }
    }

    fn with(key: &'static str, params: &[(&str, JsValue)]) -> Self {
        Issue {
            key,
            params: params
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect(),
            suffix: String::new(),
        }
    }

    /// The text of the message. `translate` is the `t` of the page. A message without arguments is
    /// asked for with none, as the old code does.
    pub fn text(&self, translate: &mut dyn FnMut(&str, Option<&Params>) -> String) -> String {
        let params = (!self.params.is_empty()).then_some(&self.params);
        let mut text = translate(self.key, params);
        text.push_str(&self.suffix);
        text
    }
}

/// `ValidationUtils.validateImageFile(file).errors`. No file, or a file with no type, is one
/// issue and nothing else. The checks that follow are the type, the smallest size, the largest
/// size, the name and the security of the name.
pub fn validate_image_file(file: Option<&FileMeta>) -> Vec<Issue> {
    let Some(file) = file else {
        return vec![Issue::bare("validation.invalidFile")];
    };
    if file.mime.is_empty() {
        return vec![Issue::bare("validation.invalidFile")];
    }
    let mut issues = Vec::new();
    if !SUPPORTED_IMAGE_TYPES.contains(&file.mime.as_str()) {
        issues.push(Issue::with(
            "validation.unsupportedFormat",
            &[("type", JsValue::String(file.mime.clone()))],
        ));
    }
    if file.size < MIN_FILE_SIZE {
        issues.push(Issue::with(
            "validation.fileTooSmall",
            &[("size", JsValue::Number(file.size))],
        ));
    }
    if file.size > MAX_FILE_SIZE {
        let actual = jscompat::to_fixed(file.size / 1024.0 / 1024.0, 2);
        let limit = jscompat::to_fixed(MAX_FILE_SIZE / 1024.0 / 1024.0, 0);
        issues.push(Issue::with(
            "validation.fileSizeExceeded",
            &[
                ("actual", JsValue::String(actual)),
                ("limit", JsValue::String(limit)),
            ],
        ));
    }
    issues.extend(validate_filename(&file.name));
    issues.extend(check_file_security(file));
    issues
}

/// `ValidationUtils.validateFilename`: an empty name, a name over 255 units (the message carries
/// the length), a forbidden character, and a name that is only dots or holds a slash.
pub fn validate_filename(name: &str) -> Vec<Issue> {
    if name.is_empty() {
        return vec![Issue::bare("validation.filenameEmpty")];
    }
    let mut issues = Vec::new();
    let length = jscompat::utf16_len(name);
    if length > MAX_FILENAME_LENGTH {
        let mut issue = Issue::bare("validation.fileNameTooLong");
        issue.suffix = format!(" ({length} > {MAX_FILENAME_LENGTH})");
        issues.push(issue);
    }
    if name.chars().any(is_forbidden) {
        issues.push(Issue::bare("validation.filenameIllegalChars"));
    }
    // `/^\s*\.+\s*$/`: nothing but dots, with white space around them.
    let dots_only = {
        let inner = jscompat::trim(name);
        !inner.is_empty() && inner.chars().all(|c| c == '.')
    };
    if dots_only || name.contains('/') || name.contains('\\') {
        issues.push(Issue::bare("validation.filenamePathTraversal"));
    }
    issues
}

/// `ValidationUtils.checkFileSecurity`: a name that ends with a suspicious extension, and a name
/// with a second extension in front of a suspicious one (`photo.png.exe` is both).
pub fn check_file_security(file: &FileMeta) -> Vec<Issue> {
    let name = jscompat::to_lower_case(&file.name);
    let mut issues = Vec::new();
    if let Some(ext) = SUSPICIOUS_EXTENSIONS
        .iter()
        .find(|ext| name.ends_with(*ext))
    {
        issues.push(Issue::with(
            "validation.suspiciousExt",
            &[("ext", JsValue::String((*ext).to_owned()))],
        ));
    }
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() > 2
        && let Some(last) = parts.last()
    {
        let ext = format!(".{last}");
        if SUSPICIOUS_EXTENSIONS.contains(&ext.as_str()) {
            issues.push(Issue::bare("validation.maskedExecutable"));
        }
    }
    issues
}

/// `FORBIDDEN_FILENAME_CHARS`: `< > : " / \ | ? *` and the control characters below the space.
fn is_forbidden(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c <= '\u{1f}'
}

/// `ValidationUtils.sanitizeFilename(name, max_length)`.
///
/// The forbidden characters go first (that includes tab and line feed), then each run of white
/// space becomes one underscore, then a run of dots becomes one dot, then the ends are trimmed, and
/// at last the text is cut to `max_length` UTF-16 units. A cut in the middle of a surrogate pair
/// leaves U+FFFD where the old code leaves half of the pair, because a Rust string holds no lone
/// surrogate.
pub fn sanitize_filename(name: &str, max_length: usize) -> String {
    if name.is_empty() {
        return String::new();
    }
    let mut spaced = String::with_capacity(name.len());
    let mut in_space = false;
    for c in name.chars().filter(|c| !is_forbidden(*c)) {
        if jscompat::is_js_space(c) {
            if !in_space {
                spaced.push('_');
            }
            in_space = true;
        } else {
            spaced.push(c);
            in_space = false;
        }
    }
    let mut collapsed = String::with_capacity(spaced.len());
    let mut dots = 0usize;
    for c in spaced.chars() {
        if c == '.' {
            dots += 1;
            if dots == 1 {
                collapsed.push('.');
            }
        } else {
            dots = 0;
            collapsed.push(c);
        }
    }
    cut_utf16(jscompat::trim(&collapsed), max_length)
}

/// `sanitizeFileName` of the page: `sanitize_filename` at 100 units.
pub fn sanitize_file_name(name: &str) -> String {
    sanitize_filename(name, SANITIZED_NAME_LENGTH)
}

/// `text.substring(0, limit)` for a limit in UTF-16 units.
fn cut_utf16(text: &str, limit: usize) -> String {
    let mut used = 0usize;
    let mut out = String::new();
    for c in text.chars() {
        let units = c.len_utf16();
        if used + units <= limit {
            out.push(c);
            used += units;
        } else {
            if used < limit {
                // One unit is left and the character takes two: the old code keeps its first half.
                out.push('\u{FFFD}');
            }
            break;
        }
    }
    out
}
