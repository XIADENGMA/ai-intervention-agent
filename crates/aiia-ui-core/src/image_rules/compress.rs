//! How a picture is shrunk before it is sent: port of `compressImage`.
//!
//! The page decodes the picture, draws it on a canvas and asks the canvas for a blob. This module
//! decides everything in between: whether to shrink at all, at which size and quality, in which
//! format, what to do with the answer, and when to give up. It never touches a canvas. The page
//! reports each answer of `toBlob` and gets the next request, or the end.
//!
//! The steps for the page:
//!
//! 1. Ask [`compresses`] and return the file as it is when it says no (SVG and GIF).
//! 2. Make the canvas with the context options that [`canvas_has_alpha`] gives. No context means
//!    the file is returned as it is.
//! 3. Decode the picture and call [`Compressor::begin`] with its size, or with the failure.
//! 4. For an [`Begin::Encode`], draw and ask the canvas for the request of
//!    [`Compressor::first_request`], then report each answer to [`Compressor::on_blob`] until it
//!    says [`Step::Done`]. A request with `draw` set means: resize the canvas to the request and
//!    draw the picture again before asking.

use super::{
    COMPRESS_QUALITY, FileMeta, MAX_IMAGE_DIMENSION, SANITIZED_NAME_LENGTH, sanitize_filename,
};

/// A file that is not bigger than this goes out as it is. A bigger one is shrunk until it is.
pub const MAX_RETURN_BYTES: f64 = 2.0 * 1024.0 * 1024.0;

/// A file bigger than this is shrunk harder.
pub const LARGE_FILE_BYTES: f64 = 5.0 * 1024.0 * 1024.0;

/// The number of answers of the canvas after which the page takes what it has.
pub const MAX_ATTEMPTS: u32 = 8;

/// The key of the message for a picture that no decoder reads.
pub const UNDECODABLE_KEY: &str = "status.imageUndecodable";

/// A picture of more pixels than this is shrunk harder.
const LARGE_AREA: f64 = 4_000_000.0;

/// The longest side of a picture that is shrunk harder.
const SHRUNK_DIMENSION: f64 = 1200.0;

/// A forced shrink does not go below this side. A picture that is smaller already grows to it.
const SMALLEST_SIDE: f64 = 320.0;

/// The lowest quality of a forced shrink.
const LOWEST_QUALITY: f64 = 0.55;

/// Whether the page shrinks a file of this type at all. SVG and GIF go out as they are.
pub fn compresses(mime: &str) -> bool {
    mime != "image/svg+xml" && mime != "image/gif"
}

/// The `alpha` option of the canvas context. A canvas without alpha starts black, so a transparent
/// pixel would turn black. PNG and WebP can be transparent, and a WebP is exported as a WebP.
pub fn canvas_has_alpha(mime: &str) -> bool {
    mime == "image/png" || mime == "image/webp"
}

/// What the page asks of the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodeRequest {
    pub mime: &'static str,
    pub quality: f64,
    pub width: u32,
    pub height: u32,
    /// The canvas has a new size, or is new: resize it, draw the picture, then ask.
    pub draw: bool,
}

/// What the canvas answered. An empty `mime` stands for a blob with no type.
#[derive(Debug, Clone, PartialEq)]
pub struct Blob<'a> {
    pub size: f64,
    pub mime: &'a str,
}

/// The end of the shrinking.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Send the file that was picked.
    Original,
    /// Send the blob under this name and type. The page makes a `File` of it and keeps the
    /// `lastModified` of the original.
    Compressed { name: String, mime: String },
}

/// What happens after an answer of the canvas.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Done(Outcome),
    Encode(EncodeRequest),
}

/// What happens when the picture is decoded.
#[derive(Debug)]
pub enum Begin {
    /// Send the file as it is: a type that is not shrunk, or a picture with no size.
    Keep,
    /// No decoder reads the picture. The page throws an error with the text of
    /// [`UNDECODABLE_KEY`].
    Undecodable,
    Encode(Compressor),
}

/// The state of one shrink.
#[derive(Debug)]
pub struct Compressor {
    name: String,
    size: f64,
    force: bool,
    candidates: Vec<&'static str>,
    quality: f64,
    width: f64,
    height: f64,
    mime_index: usize,
    attempt: u32,
    draw_pending: bool,
}

impl Compressor {
    /// Port of the start of `compressImage` after the decoding. `decoded` is the width and height
    /// of the picture, or `None` when no decoder reads it.
    pub fn begin(file: &FileMeta, decoded: Option<(u32, u32)>) -> Begin {
        if !compresses(&file.mime) {
            return Begin::Keep;
        }
        let Some((decoded_width, decoded_height)) = decoded else {
            return Begin::Undecodable;
        };
        if decoded_width == 0 || decoded_height == 0 {
            return Begin::Keep;
        }
        let force = file.size > MAX_RETURN_BYTES;
        let large = file.size > LARGE_FILE_BYTES;
        let mut width = f64::from(decoded_width);
        let mut height = f64::from(decoded_height);
        let area = width * height;
        let harder = force || large || area > LARGE_AREA;

        let mut max_dimension = f64::from(MAX_IMAGE_DIMENSION);
        if harder {
            max_dimension = max_dimension.min(SHRUNK_DIMENSION);
        }
        if width > max_dimension || height > max_dimension {
            let ratio = (max_dimension / width).min(max_dimension / height);
            width = (width * ratio).floor();
            height = (height * ratio).floor();
        }

        let mut quality = COMPRESS_QUALITY;
        if large {
            quality = 0.6_f64.max(COMPRESS_QUALITY - 0.2);
        }
        if force {
            quality = quality.min(0.75);
        }

        let candidates = match file.mime.as_str() {
            "image/png" if harder => vec!["image/webp", "image/jpeg"],
            "image/png" => vec!["image/png"],
            "image/webp" => vec!["image/webp", "image/jpeg"],
            _ if force => vec!["image/webp", "image/jpeg"],
            _ => vec!["image/jpeg"],
        };
        Begin::Encode(Compressor {
            name: file.name.clone(),
            size: file.size,
            force,
            candidates,
            quality,
            width,
            height,
            mime_index: 0,
            attempt: 0,
            draw_pending: true,
        })
    }

    /// The first request: draw the picture and ask for the first format.
    pub fn first_request(&mut self) -> EncodeRequest {
        self.request()
    }

    fn request(&mut self) -> EncodeRequest {
        EncodeRequest {
            mime: self.candidates[self.mime_index],
            quality: self.quality,
            // The sides are whole numbers that came from `u32` sides, shrunk or grown to 320.
            width: self.width as u32,
            height: self.height as u32,
            draw: std::mem::take(&mut self.draw_pending),
        }
    }

    /// The format that comes after the one that gave no usable blob, or the end when there is none.
    fn next_format(&mut self) -> Step {
        self.mime_index += 1;
        if self.mime_index >= self.candidates.len() {
            Step::Done(Outcome::Original)
        } else {
            Step::Encode(self.request())
        }
    }

    /// Port of the callback of `canvas.toBlob`. `None` is a canvas that gave no blob.
    pub fn on_blob(&mut self, blob: Option<Blob<'_>>) -> Step {
        let Some(blob) = blob.filter(|blob| !blob.mime.is_empty()) else {
            return self.next_format();
        };
        let compressed = || {
            let name = match extension_for(blob.mime) {
                Some(ext) => replace_extension(&self.name, ext),
                None => self.name.clone(),
            };
            Step::Done(Outcome::Compressed {
                name,
                mime: blob.mime.to_owned(),
            })
        };

        if !self.force {
            // A file that is not bigger than 2 MiB is sent as it is unless the blob is smaller.
            return if blob.size < self.size {
                compressed()
            } else {
                Step::Done(Outcome::Original)
            };
        }
        if blob.size <= MAX_RETURN_BYTES {
            return compressed();
        }
        self.attempt += 1;
        if self.attempt >= MAX_ATTEMPTS {
            return compressed();
        }
        if self.quality > LOWEST_QUALITY {
            self.quality = LOWEST_QUALITY.max(self.quality - 0.1);
            self.mime_index = 0;
            return Step::Encode(self.request());
        }
        let next_width = SMALLEST_SIDE.max((self.width * 0.85).floor());
        let next_height = SMALLEST_SIDE.max((self.height * 0.85).floor());
        if next_width == self.width && next_height == self.height {
            return compressed();
        }
        self.width = next_width;
        self.height = next_height;
        self.draw_pending = true;
        self.mime_index = 0;
        Step::Encode(self.request())
    }
}

/// `getExtensionForMime`. The match is exact, so a type with capitals has none.
fn extension_for(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some(".png"),
        "image/webp" => Some(".webp"),
        "image/jpeg" => Some(".jpg"),
        _ => None,
    }
}

/// `replaceExtension`: the cleaned name without its last extension, and the new extension. An empty
/// name stays empty.
fn replace_extension(name: &str, new_ext: &str) -> String {
    if name.is_empty() || new_ext.is_empty() {
        return name.to_owned();
    }
    let safe = sanitize_filename(name, SANITIZED_NAME_LENGTH);
    // `/\.[^/.]+$/`: the last dot, when at least one character that is no slash follows it.
    let without = match safe.rfind('.') {
        Some(dot) if dot + 1 < safe.len() && !safe[dot + 1..].contains('/') => &safe[..dot],
        _ => safe.as_str(),
    };
    format!("{without}{new_ext}")
}
