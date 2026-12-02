//! What the upload says when files are picked: port of the checks at the start of `addImageToList`
//! and of the summaries of `handleFileUpload`.
//!
//! The page takes a file in when the list has room, the file passes the checks, and the list does
//! not hold it yet. [`admit`] decides that. A batch is handled in groups of three files with a short
//! pause between the groups, and the status line says how far it got and, at the end, what became of
//! it. The functions here give the text of those lines as a key and arguments ([`Status`]), which the
//! page translates.

use std::ops::Range;

use super::{FileMeta, Issue, MAX_IMAGE_COUNT, validate_image_file};
use crate::i18n::Params;
use crate::jscompat::JsValue;

/// How many files of a batch are handled at the same time.
pub const MAX_CONCURRENT_UPLOADS: usize = 3;

/// The pause between two groups, in milliseconds.
pub const BATCH_PAUSE_MS: u64 = 50;

/// How many distinct reasons the message of a failed batch names.
pub const MAX_BATCH_FAILURE_REASONS: usize = 3;

/// The kind of a line of the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Success,
    Error,
    /// The image rules never use it. The settings rules do, and share the kind.
    Warning,
}

impl Level {
    /// The word that `showStatus` takes.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Success => "success",
            Level::Error => "error",
            Level::Warning => "warning",
        }
    }
}

/// A line of the status bar: the key of the message, its arguments and its kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub key: &'static str,
    pub params: Params,
    pub level: Level,
}

fn params_of(pairs: &[(&str, JsValue)]) -> Params {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

fn status(key: &'static str, level: Level, pairs: &[(&str, JsValue)]) -> Status {
    Status {
        key,
        params: params_of(pairs),
        level,
    }
}

fn count(n: usize) -> JsValue {
    JsValue::Number(n as f64)
}

/// A picked file as `addImageToList` sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct PickedFile {
    pub meta: FileMeta,
    /// `lastModified`. A file whose time is not known has none, and two such files are alike.
    pub last_modified: Option<f64>,
}

/// An item that the list holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedImage {
    pub name: String,
    /// The size of the file the item holds now, which is the shrunk size once it is ready.
    pub size: f64,
    /// The size of the file that was picked. An item without it falls back on `size`.
    pub original_size: Option<f64>,
    pub last_modified: Option<f64>,
}

/// Why a file is not taken in.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// The list is full. The message is `status.maxImages` with `count` set to the limit.
    TooMany,
    /// The checks found these issues. The message joins their texts with `; `.
    Invalid(Vec<Issue>),
    /// The list holds this file. The message is `status.imageDuplicate`.
    Duplicate,
}

impl Refusal {
    /// The text of the message, and the reason that the summary repeats: the same text. `translate`
    /// is the `t` of the page.
    pub fn text(&self, translate: &mut dyn FnMut(&str, Option<&Params>) -> String) -> String {
        match self {
            Refusal::TooMany => {
                let params = params_of(&[("count", count(MAX_IMAGE_COUNT))]);
                translate("status.maxImages", Some(&params))
            }
            Refusal::Invalid(issues) => issues
                .iter()
                .map(|issue| issue.text(translate))
                .collect::<Vec<_>>()
                .join("; "),
            Refusal::Duplicate => translate("status.imageDuplicate", None),
        }
    }
}

/// The first three checks of `addImageToList`, in order: room in the list, the checks of the file,
/// and a duplicate.
///
/// A file is a duplicate when an item has its name and its time and the size that the file had
/// when it was picked. The size of an item is not that size once the picture is shrunk, which is
/// why `original_size` is the one that counts.
pub fn admit(listed: &[ListedImage], file: Option<&PickedFile>) -> Result<(), Refusal> {
    if listed.len() >= MAX_IMAGE_COUNT {
        return Err(Refusal::TooMany);
    }
    let issues = validate_image_file(file.map(|file| &file.meta));
    if !issues.is_empty() {
        return Err(Refusal::Invalid(issues));
    }
    let Some(file) = file else {
        return Ok(());
    };
    let duplicate = listed.iter().any(|item| {
        item.name == file.meta.name
            && item.original_size.unwrap_or(item.size) == file.meta.size
            && item.last_modified == file.last_modified
    });
    if duplicate {
        return Err(Refusal::Duplicate);
    }
    Ok(())
}

/// The groups of a batch of `file_count` files: three at a time, in order. The page waits
/// [`BATCH_PAUSE_MS`] after each group but the last.
pub fn batch_chunks(file_count: usize) -> Vec<Range<usize>> {
    (0..file_count)
        .step_by(MAX_CONCURRENT_UPLOADS)
        .map(|start| start..(start + MAX_CONCURRENT_UPLOADS).min(file_count))
        .collect()
}

/// The line before a batch of more than one file starts.
pub fn batch_start_status(file_count: usize) -> Option<Status> {
    (file_count > 1).then(|| {
        status(
            "status.processingBatch",
            Level::Info,
            &[("count", count(file_count))],
        )
    })
}

/// The line after a file of a batch of more than one file was handled. `done` counts the files
/// that were handled, whatever came of them.
pub fn progress_status(done: usize, total: usize) -> Status {
    status(
        "status.processProgress",
        Level::Info,
        &[("done", count(done)), ("total", count(total))],
    )
}

/// What `_reportImageFailure` keeps for a file: the reason when there is one, else the message.
pub fn failure_reason(message: &str, reason: Option<&str>) -> String {
    match reason {
        Some(reason) if !reason.is_empty() => reason.to_owned(),
        _ => message.to_owned(),
    }
}

/// `_batchFailureReasons`: the distinct reasons in the order of the files, three at most, joined
/// with `; `, and `; …` after them when there are more. `kept` holds what each file kept, in the
/// order of the batch, `None` for a file that kept nothing. An empty reason counts as none.
pub fn failure_reasons(kept: &[Option<String>]) -> String {
    let mut reasons: Vec<&str> = Vec::new();
    for reason in kept.iter().flatten() {
        if !reason.is_empty() && !reasons.contains(&reason.as_str()) {
            reasons.push(reason);
        }
    }
    let shown = reasons
        .iter()
        .take(MAX_BATCH_FAILURE_REASONS)
        .copied()
        .collect::<Vec<_>>()
        .join("; ");
    if reasons.len() > MAX_BATCH_FAILURE_REASONS {
        format!("{shown}; …")
    } else {
        shown
    }
}

/// The line at the end of `handleFileUpload`.
///
/// For a batch of more than one file: when nothing was added and some file kept a reason, the
/// reasons ([`failure_reasons`]); else the count of what was added, as a success when something was.
/// For one file: a success line when it was added, the reason when it was not and kept one, and no
/// line when it was cancelled. `kept` is what each file kept, `single_name` the name of the file of
/// a batch of one.
pub fn summary_status(
    file_count: usize,
    successful: usize,
    kept: &[Option<String>],
    single_name: &str,
) -> Option<Status> {
    if file_count > 1 {
        let reasons = if successful == 0 {
            failure_reasons(kept)
        } else {
            String::new()
        };
        if !reasons.is_empty() {
            return Some(status(
                "status.batchFailed",
                Level::Error,
                &[
                    ("total", count(file_count)),
                    ("reasons", JsValue::String(reasons)),
                ],
            ));
        }
        let level = if successful > 0 {
            Level::Success
        } else {
            Level::Error
        };
        return Some(status(
            "status.batchComplete",
            level,
            &[
                ("successful", count(successful)),
                ("total", count(file_count)),
            ],
        ));
    }
    if file_count == 1 {
        if successful > 0 {
            return Some(status(
                "status.fileProcessSuccess",
                Level::Success,
                &[("filename", JsValue::String(single_name.to_owned()))],
            ));
        }
        let reason = kept
            .first()
            .and_then(|reason| reason.as_deref())
            .filter(|reason| !reason.is_empty());
        return reason.map(|reason| {
            status(
                "status.fileProcessFailed",
                Level::Error,
                &[
                    ("filename", JsValue::String(single_name.to_owned())),
                    ("reason", JsValue::String(reason.to_owned())),
                ],
            )
        });
    }
    None
}
