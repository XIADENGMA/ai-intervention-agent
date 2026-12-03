//! Taking the images out of the files of a form: `extract_uploaded_images` of
//! `web_ui_routes/_upload_helpers.py`.
//!
//! Only the first file of each field whose name starts with `image_` is looked at. A file is taken
//! when it passes the size limits and the validator. A limit drops the file it refuses and the loop
//! goes on, so a small file after a large one can still be taken.
//!
//! Each event of the log carries a `reason`, so that a test can tell the events apart.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::form::{Files, NamelessField};
use super::limits::{IMAGE_FIELD_PREFIX, UploadCaps, is_image_field};
use super::validator::validate_uploaded_file;

/// The MIME type of an image whose detected type and declared type are both empty. The validator
/// always detects a type for a file that passes, so this is not reached.
const FALLBACK_MIME_TYPE: &str = "image/jpeg";

/// How many field names the warning about ignored files lists, and how long each may be.
const IGNORED_NAMES_SHOWN: usize = 5;
const IGNORED_NAME_CHARS: usize = 40;

/// What `include_metadata=True` adds to an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageMetadata {
    /// A name to store the file under: a random identifier and the extension of the detected type.
    pub safe_filename: String,
    /// The first 16 hex digits of the SHA-256 of the file.
    pub file_hash: String,
    /// The description of the detected format.
    pub validated_type: Option<String>,
    /// The warnings of the validator.
    pub validation_warnings: Vec<String>,
}

/// An image that passed the limits and the validator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedImage {
    /// The last part of the name that the client sent.
    pub filename: String,
    /// The file in base64.
    pub data: String,
    /// The MIME type of the detected format.
    pub content_type: String,
    /// The length of the file in bytes.
    pub size: usize,
    pub metadata: Option<ImageMetadata>,
}

impl UploadedImage {
    /// The dict that Python returns, with its keys in the same order.
    pub fn to_json(&self) -> Value {
        let mut entry = json!({
            "filename": self.filename,
            "data": self.data,
            "content_type": self.content_type,
            "size": self.size,
        });
        if let Some(metadata) = &self.metadata {
            entry["safe_filename"] = json!(metadata.safe_filename);
            entry["file_hash"] = json!(metadata.file_hash);
            entry["validated_type"] = json!(metadata.validated_type);
            entry["validation_warnings"] = json!(metadata.validation_warnings);
        }
        entry
    }
}

/// `Path(name.replace("\\", "/")).name`: the last part of a path, as `PurePosixPath` reads it. Empty
/// parts and `.` are dropped. A path with no part has an empty name.
pub fn posix_file_name(filename: &str) -> String {
    filename
        .replace('\\', "/")
        .rsplit('/')
        .find(|part| !part.is_empty() && *part != ".")
        .unwrap_or("")
        .to_owned()
}

/// `uuid.uuid4().hex`.
fn random_id() -> String {
    crate::mcp::taskid::uuid4().replace('-', "")
}

/// `extract_uploaded_images(request, include_metadata=...)` with the limits of the Web UI.
///
/// A part without a name is an error, because Python calls `startswith` on its `None` name.
pub fn extract_uploaded_images(
    files: &Files,
    include_metadata: bool,
) -> Result<Vec<UploadedImage>, NamelessField> {
    extract_uploaded_images_with(files, include_metadata, UploadCaps::WEB_UI, &mut random_id)
}

/// The same with the limits and the source of identifiers given, which a test sets.
///
/// Python wraps the work on each file in `try/except Exception` and logs the error. Nothing in
/// that work can fail on the types that Rust has, so there is no such branch here.
pub fn extract_uploaded_images_with(
    files: &Files,
    include_metadata: bool,
    caps: UploadCaps,
    new_id: &mut dyn FnMut() -> String,
) -> Result<Vec<UploadedImage>, NamelessField> {
    // A file is read up to one byte past its limit, which is how a file that is too large shows.
    let read_limit =
        usize::try_from(caps.max_file_bytes).map_or(usize::MAX, |n| n.saturating_add(1));
    let mut images: Vec<UploadedImage> = Vec::new();
    let mut total_bytes: u64 = 0;
    let mut logged_count_cap = false;
    let mut logged_bytes_cap = false;
    let mut ignored: Vec<&str> = Vec::new();

    for (name, parts) in files.iter() {
        let key = name.ok_or(NamelessField)?;
        if !is_image_field(key) {
            ignored.push(key);
            continue;
        }

        if images.len() >= caps.max_images {
            if !logged_count_cap {
                tracing::warn!(
                    reason = "count_cap",
                    limit = caps.max_images,
                    "reached the limit of images for one request: the later {IMAGE_FIELD_PREFIX}* fields are dropped"
                );
                logged_count_cap = true;
            }
            continue;
        }
        if total_bytes >= caps.max_total_bytes {
            if !logged_bytes_cap {
                tracing::warn!(
                    reason = "bytes_cap_reached",
                    limit = caps.max_total_bytes,
                    "reached the limit of bytes for one request: the later {IMAGE_FIELD_PREFIX}* fields are dropped"
                );
                logged_bytes_cap = true;
            }
            continue;
        }

        // The form reader keeps the bytes of the first file of an image field and nothing else.
        let Some(file) = parts.first() else {
            continue;
        };
        if !file.is_present() {
            continue;
        }
        let Some(content) = file.read(read_limit) else {
            continue;
        };
        if content.len() as u64 > caps.max_file_bytes {
            tracing::warn!(
                reason = "file_too_large",
                filename = ?file.filename(),
                read = content.len(),
                limit = caps.max_file_bytes,
                "a file is over the limit for one file and is refused"
            );
            continue;
        }
        if total_bytes + content.len() as u64 > caps.max_total_bytes {
            if !logged_bytes_cap {
                tracing::warn!(
                    reason = "bytes_cap_exceeded",
                    limit = caps.max_total_bytes,
                    "the limit of bytes for one request would be passed: the {IMAGE_FIELD_PREFIX}* fields that do not fit are dropped"
                );
                logged_bytes_cap = true;
            }
            continue;
        }

        let result = validate_uploaded_file(Some(content), file.filename(), file.content_type());
        if !result.valid {
            tracing::warn!(
                reason = "invalid_file",
                filename = ?file.filename(),
                errors = %result.errors.join("; "),
                "a file failed the validation and is dropped"
            );
            continue;
        }
        if !result.warnings.is_empty() {
            tracing::info!(
                reason = "file_warnings",
                filename = ?file.filename(),
                warnings = %result.warnings.join("; "),
                "a file passed the validation with warnings"
            );
        }

        let filename = posix_file_name(file.filename());
        let content_type = result
            .mime_type
            .filter(|mime| !mime.is_empty())
            .or(file.content_type().filter(|mime| !mime.is_empty()))
            .unwrap_or(FALLBACK_MIME_TYPE)
            .to_owned();
        let metadata = include_metadata.then(|| ImageMetadata {
            safe_filename: format!("{}{}", new_id(), result.extension.unwrap_or(".bin")),
            file_hash: sha256_prefix(content),
            validated_type: result.file_type.map(str::to_owned),
            validation_warnings: result.warnings.clone(),
        });
        tracing::debug!(
            reason = "processed",
            filename = ?filename,
            size = content.len(),
            file_type = result.file_type,
            "an image was taken"
        );
        images.push(UploadedImage {
            filename,
            data: STANDARD.encode(content),
            content_type,
            size: content.len(),
            metadata,
        });
        total_bytes += content.len() as u64;
    }

    if !ignored.is_empty() {
        let shown: Vec<String> = ignored
            .iter()
            .take(IGNORED_NAMES_SHOWN)
            .map(|name| name.chars().take(IGNORED_NAME_CHARS).collect())
            .collect();
        tracing::warn!(
            reason = "ignored_fields",
            count = ignored.len(),
            names = ?shown,
            "files in fields whose name does not start with {IMAGE_FIELD_PREFIX} were ignored"
        );
    }
    Ok(images)
}

fn sha256_prefix(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
