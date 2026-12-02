//! The check that an uploaded file is a real image. Port of `file_validator.py`.
//!
//! The check reads magic numbers and scans bytes. It never decodes pixels, so a small file with
//! huge dimensions costs the same as any other file. The texts of the errors and warnings are the
//! Chinese literals of Python, because the Web UI shows them as they are.

use std::sync::LazyLock;

use regex::bytes::{Regex, RegexBuilder};
use thiserror::Error;

use crate::pycompat;

/// The default `max_file_size` of `FileValidator`: ten mebibytes.
pub const DEFAULT_MAX_FILE_SIZE: u64 = 10 * 1024 * 1024;

/// The longest file name accepted, in characters.
const MAX_FILENAME_CHARS: usize = 255;

/// One entry of `IMAGE_MAGIC_NUMBERS`: what a file starts with and what that says about it.
#[derive(Debug, Clone, Copy)]
pub struct ImageType {
    /// The key of the Python dict.
    pub magic: &'static [u8],
    pub extension: &'static str,
    pub mime_type: &'static str,
    pub description: &'static str,
    /// `additional_check`: a second test on the whole file. Only WebP has one.
    extra_check: Option<fn(&[u8]) -> bool>,
}

impl ImageType {
    /// Whether the entry has an `additional_check` besides the magic number.
    pub fn has_additional_check(&self) -> bool {
        self.extra_check.is_some()
    }
}

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

/// `IMAGE_MAGIC_NUMBERS`, in the order of the Python dict. The entry of PNG and the five entries
/// of JPEG are never reached by the loop, because the two fast paths in front of it answer first.
pub const IMAGE_MAGIC_NUMBERS: [ImageType; 13] = [
    ImageType {
        magic: PNG_MAGIC,
        extension: ".png",
        mime_type: "image/png",
        description: "PNG图片",
        extra_check: None,
    },
    ImageType {
        magic: b"\xff\xd8\xff\xe0",
        extension: ".jpg",
        mime_type: "image/jpeg",
        description: "JPEG图片 (JFIF)",
        extra_check: None,
    },
    ImageType {
        magic: b"\xff\xd8\xff\xe1",
        extension: ".jpg",
        mime_type: "image/jpeg",
        description: "JPEG图片 (EXIF)",
        extra_check: None,
    },
    ImageType {
        magic: b"\xff\xd8\xff\xe2",
        extension: ".jpg",
        mime_type: "image/jpeg",
        description: "JPEG图片 (Canon)",
        extra_check: None,
    },
    ImageType {
        magic: b"\xff\xd8\xff\xe3",
        extension: ".jpg",
        mime_type: "image/jpeg",
        description: "JPEG图片 (Samsung)",
        extra_check: None,
    },
    ImageType {
        magic: b"\xff\xd8\xff\xdb",
        extension: ".jpg",
        mime_type: "image/jpeg",
        description: "JPEG图片 (标准)",
        extra_check: None,
    },
    ImageType {
        magic: b"GIF87a",
        extension: ".gif",
        mime_type: "image/gif",
        description: "GIF图片 (87a)",
        extra_check: None,
    },
    ImageType {
        magic: b"GIF89a",
        extension: ".gif",
        mime_type: "image/gif",
        description: "GIF图片 (89a)",
        extra_check: None,
    },
    ImageType {
        magic: b"RIFF",
        extension: ".webp",
        mime_type: "image/webp",
        description: "WebP图片",
        extra_check: Some(is_webp),
    },
    ImageType {
        magic: b"BM",
        extension: ".bmp",
        mime_type: "image/bmp",
        description: "BMP图片",
        extra_check: None,
    },
    ImageType {
        magic: b"II*\x00",
        extension: ".tiff",
        mime_type: "image/tiff",
        description: "TIFF图片 (Little Endian)",
        extra_check: None,
    },
    ImageType {
        magic: b"MM\x00*",
        extension: ".tiff",
        mime_type: "image/tiff",
        description: "TIFF图片 (Big Endian)",
        extra_check: None,
    },
    ImageType {
        magic: b"\x00\x00\x01\x00",
        extension: ".ico",
        mime_type: "image/x-icon",
        description: "ICO图标",
        extra_check: None,
    },
];

/// `data[8:12] == b"WEBP"`. A shorter file has a shorter slice and fails.
fn is_webp(data: &[u8]) -> bool {
    data.get(8..12) == Some(b"WEBP".as_slice())
}

/// `DANGEROUS_EXTENSIONS`: a file with one of these extensions is refused, whatever it holds.
pub const DANGEROUS_EXTENSIONS: [&str; 39] = [
    ".exe", ".bat", ".cmd", ".com", ".scr", ".pif", ".vbs", ".js", ".jar", ".msi", ".dll", ".sys",
    ".drv", ".ocx", ".cpl", ".inf", ".reg", ".ps1", ".sh", ".bash", ".zsh", ".fish", ".py", ".pl",
    ".rb", ".php", ".asp", ".jsp", ".war", ".ear", ".deb", ".rpm", ".dmg", ".pkg", ".app", ".svg",
    ".htm", ".html", ".xhtml",
];

/// `MALICIOUS_PATTERNS`: byte patterns matched without regard to case. The first match in any
/// window of a file is an error. Each pattern needs the syntax that must follow a short marker,
/// so that a compressed image does not hit it by chance.
pub const MALICIOUS_PATTERNS: [&str; 18] = [
    r"<script[^>]*>",
    r"javascript:",
    r"eval\s*\(",
    r"document\.write",
    r"window\.location",
    r"<\?php",
    r"<\?=\s*\$[A-Za-z_]",
    r"<\?=\s*`[^`\r\n]{1,100}`",
    r"system\s*\(",
    r"exec\s*\(",
    r"#!/bin/",
    r"rm\s+-rf",
    r"wget\s+",
    r"curl\s+",
    r"union\s+select",
    r"drop\s+table",
    r"insert\s+into",
    r"delete\s+from",
];

/// The patterns, compiled once. `unicode(false)` gives the rules of a Python bytes pattern: `\s`
/// is ASCII white space and the folding of case is ASCII only. The patterns are constants, and
/// a test compiles each of them, so a failure here is a bug in this file.
static COMPILED_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    MALICIOUS_PATTERNS
        .iter()
        .map(|pattern| {
            let compiled = RegexBuilder::new(pattern)
                .case_insensitive(true)
                .unicode(false)
                .build()
                .expect("a constant pattern of the scan compiles");
            (compiled, *pattern)
        })
        .collect()
});

/// What a magic number says about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Detected {
    extension: &'static str,
    mime_type: &'static str,
    description: &'static str,
}

impl Detected {
    fn of(entry: &ImageType) -> Self {
        Self {
            extension: entry.extension,
            mime_type: entry.mime_type,
            description: entry.description,
        }
    }
}

/// `FileValidationResult`. `file_type` is the description of the format, `mime_type` and
/// `extension` come from the magic number and not from the name the client sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileValidationResult {
    pub valid: bool,
    pub file_type: Option<&'static str>,
    pub mime_type: Option<&'static str>,
    pub extension: Option<&'static str>,
    pub size: usize,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

impl FileValidationResult {
    fn new(size: usize) -> Self {
        Self {
            valid: false,
            file_type: None,
            mime_type: None,
            extension: None,
            size,
            warnings: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// The answer for a call that cannot be checked at all.
    fn refused(error: &str) -> Self {
        let mut result = Self::new(0);
        result.errors.push(error.to_owned());
        result
    }
}

/// `FileValidator(max_file_size)` with a size that is not positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("max_file_size 必须为正数，当前值: {0}")]
pub struct InvalidMaxFileSize(pub i64);

/// `FileValidator`: magic number, file name and content checks for one size limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileValidator {
    max_file_size: u64,
}

impl Default for FileValidator {
    fn default() -> Self {
        Self {
            max_file_size: DEFAULT_MAX_FILE_SIZE,
        }
    }
}

impl FileValidator {
    /// `FileValidator(max_file_size)`. The size must be above zero.
    pub fn new(max_file_size: i64) -> Result<Self, InvalidMaxFileSize> {
        match u64::try_from(max_file_size) {
            Ok(size) if size > 0 => Ok(Self {
                max_file_size: size,
            }),
            _ => Err(InvalidMaxFileSize(max_file_size)),
        }
    }

    pub fn max_file_size(&self) -> u64 {
        self.max_file_size
    }

    /// `validate_file`. `None` as the data is a caller that has nothing to check.
    ///
    /// The Python method has a catch-all around the checks that turns an exception into an
    /// error entry. With typed arguments nothing in the checks can fail, so the Rust method has
    /// no such branch.
    pub fn validate_file(
        &self,
        file_data: Option<&[u8]>,
        filename: &str,
        declared_mime_type: Option<&str>,
    ) -> FileValidationResult {
        if pycompat::strip(filename).is_empty() {
            return FileValidationResult::refused("文件名为空");
        }
        let Some(data) = file_data else {
            return FileValidationResult::refused("文件数据为空（None）");
        };

        let mut result = FileValidationResult::new(data.len());
        self.validate_basic_properties(data, filename, &mut result);
        let detected = validate_magic_number(data, &mut result);
        validate_filename(filename, &mut result);
        if let Some(declared) = declared_mime_type.filter(|text| !text.is_empty()) {
            validate_mime_consistency(declared, detected, &mut result);
        }
        scan_malicious_content(data, &mut result);

        result.valid = result.errors.is_empty();
        if result.valid {
            tracing::debug!(
                filename,
                file_type = result.file_type,
                "the file passed the validation"
            );
        } else {
            tracing::warn!(filename, errors = ?result.errors, "the file failed the validation");
        }
        result
    }

    /// `_validate_basic_properties`: size, length of the name and dangerous extension.
    fn validate_basic_properties(
        &self,
        data: &[u8],
        filename: &str,
        result: &mut FileValidationResult,
    ) {
        if data.is_empty() {
            result.errors.push("文件为空".to_owned());
        }
        if data.len() as u64 > self.max_file_size {
            result.errors.push(format!(
                "文件大小超过限制: {} > {}",
                data.len(),
                self.max_file_size
            ));
        }
        if filename.chars().count() > MAX_FILENAME_CHARS {
            result.errors.push("文件名过长".to_owned());
        }
        if let Some((_, after_dot)) = filename.rsplit_once('.') {
            let extension = format!(".{after_dot}").to_lowercase();
            if DANGEROUS_EXTENSIONS.contains(&extension.as_str()) {
                result.errors.push(format!("危险的文件扩展名: {extension}"));
            }
        }
    }
}

/// `_validate_magic_number`: PNG and JPEG first, then the table.
fn validate_magic_number(data: &[u8], result: &mut FileValidationResult) -> Option<Detected> {
    let fast = if data.starts_with(PNG_MAGIC) {
        Some(Detected {
            extension: ".png",
            mime_type: "image/png",
            description: "PNG图片",
        })
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some(Detected {
            extension: ".jpg",
            mime_type: "image/jpeg",
            description: "JPEG图片",
        })
    } else {
        None
    };
    let detected = fast.or_else(|| {
        IMAGE_MAGIC_NUMBERS
            .iter()
            .filter(|entry| !is_skipped_magic(entry.magic))
            .find(|entry| {
                data.starts_with(entry.magic) && entry.extra_check.is_none_or(|check| check(data))
            })
            .map(Detected::of)
    });
    match detected {
        Some(found) => {
            result.file_type = Some(found.description);
            result.mime_type = Some(found.mime_type);
            result.extension = Some(found.extension);
        }
        None => result
            .errors
            .push("无法识别的文件格式或不支持的文件类型".to_owned()),
    }
    detected
}

/// `_SKIP_MAGIC_BYTES`: the entries that the fast paths of PNG and JPEG already cover.
fn is_skipped_magic(magic: &[u8]) -> bool {
    magic == PNG_MAGIC
        || matches!(
            magic,
            b"\xff\xd8\xff\xe0"
                | b"\xff\xd8\xff\xe1"
                | b"\xff\xd8\xff\xe2"
                | b"\xff\xd8\xff\xe3"
                | b"\xff\xd8\xff\xdb"
        )
}

/// `_validate_filename`: path separators, NUL, names of dots only, odd characters.
fn validate_filename(filename: &str, result: &mut FileValidationResult) {
    let stripped = pycompat::strip(filename);
    if stripped.trim_matches('.').is_empty() {
        result.errors.push("文件名无效（空或只包含点）".to_owned());
    }
    if filename.contains('\0') {
        result
            .errors
            .push("文件名包含 NUL 字节（path-truncation 攻击向量）".to_owned());
    }
    if filename.contains('/') || filename.contains('\\') {
        result.errors.push("文件名包含非法字符".to_owned());
    }
    if filename
        .chars()
        .any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        result.warnings.push("文件名包含特殊字符".to_owned());
    }
    if filename.starts_with('.') {
        result.warnings.push("隐藏文件".to_owned());
    }
}

/// `_validate_mime_consistency`: a declared type that differs from the detected one is a warning.
fn validate_mime_consistency(
    declared: &str,
    detected: Option<Detected>,
    result: &mut FileValidationResult,
) {
    let Some(detected) = detected else {
        return;
    };
    let declared_main = pycompat::strip(declared.split(';').next().unwrap_or("")).to_lowercase();
    if declared_main != detected.mime_type.to_lowercase() {
        result.warnings.push(format!(
            "MIME类型不一致: 声明={declared}, 检测={}",
            detected.mime_type
        ));
    }
}

/// `_scan_malicious_content`: the patterns on the head, the tail and, for a file over twice the
/// window, the middle. The same pattern is reported once.
fn scan_malicious_content(data: &[u8], result: &mut FileValidationResult) {
    const WINDOW: usize = 64 * 1024;
    let size = data.len();
    let mut windows: Vec<&[u8]> = Vec::with_capacity(3);
    if size <= WINDOW {
        windows.push(data);
    } else {
        windows.push(&data[..WINDOW]);
        windows.push(&data[size - WINDOW..]);
        if size > WINDOW * 2 {
            let start = (size / 2).saturating_sub(WINDOW / 2);
            windows.push(&data[start..(start + WINDOW).min(size)]);
        }
    }
    for (compiled, pattern) in COMPILED_PATTERNS.iter() {
        if windows.iter().any(|window| compiled.is_match(window)) {
            result.errors.push(format!("检测到可疑内容模式: {pattern}"));
        }
    }
}

/// `validate_uploaded_file`: the check with the default validator.
pub fn validate_uploaded_file(
    file_data: Option<&[u8]>,
    filename: &str,
    mime_type: Option<&str>,
) -> FileValidationResult {
    FileValidator::default().validate_file(file_data, filename, mime_type)
}

/// `is_safe_image_file`: whether the file passes the default validator.
pub fn is_safe_image_file(file_data: &[u8], filename: &str) -> bool {
    validate_uploaded_file(Some(file_data), filename, None).valid
}
