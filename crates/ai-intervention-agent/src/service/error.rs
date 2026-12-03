//! The errors that the service manager raises, with the code that Python gives each one.
//!
//! `exceptions.py` has one base class and a few subclasses. The service manager raises four of
//! them, and each carries a `code` that a test or a log can match on.

use crate::mcp::webui::WebUiError;

/// Which class Python raises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// `ServiceConnectionError`: a request failed, or the answer was not what the manager reads.
    Connection,
    /// `ServiceUnavailableError`: the Web UI is not there, or cannot be started.
    Unavailable,
    /// `ServiceTimeoutError`: a request or a start took too long.
    Timeout,
    /// `ValidationError`: the Web UI refused the parameters.
    Validation,
}

/// A failure of the service manager.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ServiceError {
    pub kind: ErrorKind,
    pub code: &'static str,
    pub message: String,
}

impl ServiceError {
    pub fn connection(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Connection, code, message)
    }

    pub fn unavailable(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Unavailable, code, message)
    }

    pub fn timeout(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Timeout, code, message)
    }

    pub fn validation(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Validation, code, message)
    }

    fn new(kind: ErrorKind, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            message: message.into(),
        }
    }

    /// The name of the Python class.
    pub fn class_name(&self) -> &'static str {
        match self.kind {
            ErrorKind::Connection => "ServiceConnectionError",
            ErrorKind::Unavailable => "ServiceUnavailableError",
            ErrorKind::Timeout => "ServiceTimeoutError",
            ErrorKind::Validation => "ValidationError",
        }
    }
}

impl From<ServiceError> for WebUiError {
    /// All four are errors of this project, whose messages are written for people. A failure
    /// text shows the message alone.
    fn from(error: ServiceError) -> Self {
        Self {
            class: None,
            message: error.message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_the_python_class_name() {
        assert_eq!(
            ServiceError::connection("c", "m").class_name(),
            "ServiceConnectionError"
        );
        assert_eq!(
            ServiceError::unavailable("c", "m").class_name(),
            "ServiceUnavailableError"
        );
        assert_eq!(
            ServiceError::timeout("c", "m").class_name(),
            "ServiceTimeoutError"
        );
        assert_eq!(
            ServiceError::validation("c", "m").class_name(),
            "ValidationError"
        );
    }

    #[test]
    fn the_message_alone_reaches_the_failure_text() {
        let error = ServiceError::unavailable("port_in_use", "端口被占用");
        assert_eq!(error.to_string(), "端口被占用");
        let web: WebUiError = error.into();
        assert_eq!(web.class, None);
        assert_eq!(web.message, "端口被占用");
    }
}
