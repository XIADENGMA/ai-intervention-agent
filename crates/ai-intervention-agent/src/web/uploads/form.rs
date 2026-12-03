//! What a form request holds once it is read: the text fields and the files, laid out as
//! Werkzeug lays them out in `request.form` and `request.files`.

use indexmap::IndexMap;

use super::limits::{MAX_FILE_SIZE_BYTES, is_image_field};
use crate::tasks::answer::ANSWER_FIELDS;
use crate::web::body::{MAX_CONTENT_LENGTH, MAX_FORM_MEMORY_SIZE, MAX_FORM_PARTS};

/// The fields of a form, in the order of their first appearance. A name can hold several values.
/// A part without a `name` has the key `None`, as in Python, where it is a `None` key.
///
/// `get` gives the first value of a name, as `MultiDict.get` and `[]` do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiDict<V> {
    entries: IndexMap<Option<String>, Vec<V>>,
}

impl<V> Default for MultiDict<V> {
    fn default() -> Self {
        Self {
            entries: IndexMap::new(),
        }
    }
}

impl<V> MultiDict<V> {
    pub fn from_pairs(pairs: impl IntoIterator<Item = (Option<String>, V)>) -> Self {
        let mut entries: IndexMap<Option<String>, Vec<V>> = IndexMap::new();
        for (name, value) in pairs {
            entries.entry(name).or_default().push(value);
        }
        Self { entries }
    }

    /// The number of distinct names, which is `len(request.files)`.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `not request.files`.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `name in request.form`.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(&Some(name.to_owned()))
    }

    /// The first value of `name`.
    pub fn get(&self, name: &str) -> Option<&V> {
        self.get_all(name).first()
    }

    /// Every value of `name`, in the order sent.
    pub fn get_all(&self, name: &str) -> &[V] {
        self.entries
            .get(&Some(name.to_owned()))
            .map_or(&[], Vec::as_slice)
    }

    /// The names, once each, in the order of their first appearance. `None` is a part that had no
    /// name.
    pub fn names(&self) -> impl Iterator<Item = Option<&str>> {
        self.entries.keys().map(Option::as_deref)
    }

    /// Each name with all of its values.
    pub fn iter(&self) -> impl Iterator<Item = (Option<&str>, &[V])> {
        self.entries
            .iter()
            .map(|(name, values)| (name.as_deref(), values.as_slice()))
    }
}

/// A file of a form. It has the size of the whole file. It has the bytes only when the reader was
/// told to keep them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePart {
    filename: String,
    content_type: Option<String>,
    size: u64,
    data: Option<Vec<u8>>,
}

impl FilePart {
    pub fn new(
        filename: String,
        content_type: Option<String>,
        size: u64,
        data: Option<Vec<u8>>,
    ) -> Self {
        Self {
            filename,
            content_type,
            size,
            data,
        }
    }

    /// `file.filename`. It is empty when the browser sent no file.
    pub fn filename(&self) -> &str {
        &self.filename
    }

    /// `file.content_type`: the `Content-Type` header of the part.
    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    /// The length of the file in bytes, whether or not the bytes were kept.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// `bool(file)`: Werkzeug takes a file with a name as a file.
    pub fn is_present(&self) -> bool {
        !self.filename.is_empty()
    }

    /// `file.read(limit)`: up to `limit` bytes from the start. `None` when the reader did not keep
    /// the bytes of this file.
    pub fn read(&self, limit: usize) -> Option<&[u8]> {
        let data = self.data.as_deref()?;
        Some(&data[..limit.min(data.len())])
    }
}

pub type Form = MultiDict<String>;
pub type Files = MultiDict<FilePart>;

/// A part has no name, and Python would fail on the `None` where a name is needed: it would raise
/// an `AttributeError` and answer `500`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a part of the form has no name")]
pub struct NamelessField;

/// The text fields and the files of a request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedForm {
    pub form: Form,
    pub files: Files,
}

impl ParsedForm {
    /// `request_holds_an_answer()`: an upload in a field named `image_*`, or one of the answer
    /// fields in the form. A field counts by its name, not by its value.
    ///
    /// The files are looked at first and the search stops at the first image field, so a part
    /// without a name matters only when no image field comes before it.
    pub fn holds_an_answer(&self) -> Result<bool, NamelessField> {
        for name in self.files.names() {
            if is_image_field(name.ok_or(NamelessField)?) {
                return Ok(true);
            }
        }
        Ok(ANSWER_FIELDS.iter().any(|name| self.form.contains(name)))
    }
}

/// Which bytes of the files the reader keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    /// Every byte of every file.
    All,
    /// The first file under each name that starts with `image_`, up to `limit` bytes. The route
    /// reads no other file, so no memory is spent on them. They keep their size.
    ImageFields { limit: usize },
}

/// The limits a form is read under, and what is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormConfig {
    /// `MAX_CONTENT_LENGTH`: the largest body, and the largest `Content-Length` that is accepted.
    pub max_content_length: u64,
    /// `MAX_FORM_MEMORY_SIZE`: the largest text field, and the largest amount of unread text that
    /// the reader holds.
    pub max_form_memory_size: usize,
    /// `MAX_FORM_PARTS`: the most parts of a multipart form.
    pub max_form_parts: u32,
    pub retention: Retention,
}

impl FormConfig {
    /// The settings of the Web UI.
    ///
    /// A file is read up to one byte past `MAX_FILE_SIZE_BYTES`, which is how a file that is too
    /// large shows.
    pub const WEB_UI: Self = Self {
        max_content_length: MAX_CONTENT_LENGTH,
        max_form_memory_size: MAX_FORM_MEMORY_SIZE as usize,
        max_form_parts: MAX_FORM_PARTS,
        retention: Retention::ImageFields {
            limit: MAX_FILE_SIZE_BYTES as usize + 1,
        },
    };
}
