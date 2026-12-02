//! Errors of the config layer. A port of `ConfigError` and its two children in
//! `exceptions.py`, with the failures that Python raised as plain `RuntimeError` or `OSError`.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// `ConfigFileNotFoundError`.
    #[error("config file not found: {}", .0.display())]
    FileNotFound(PathBuf),
    /// `ConfigValidationError`: a value does not meet a constraint.
    #[error("{0}")]
    Validation(String),
    /// The file or its directory could not be read.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The file or its directory could not be written.
    #[error("cannot write {}: {source}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The file on disk cannot be parsed. It is not overwritten.
    #[error("the config file cannot be parsed, not written so that your content stays: {}", .0.display())]
    UnreadableOnDisk(PathBuf),
    /// The text is no valid config: bad syntax, a duplicate key, or a wrong structure.
    #[error("{0}")]
    Content(String),
    /// A failure that has no kind of its own, such as a key path that runs through a value
    /// that is not a table (Python raises `TypeError` there).
    #[error("{0}")]
    Other(String),
}
