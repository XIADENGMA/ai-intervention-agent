//! Uploads: what the submit routes read from a form, and the check that a file is an image.
//!
//! Python: `web_ui_routes/_upload_helpers.py` and `file_validator.py`, plus the form reading
//! that Werkzeug does for `request.files` and `request.form`.

pub mod extract;
pub mod form;
pub mod limits;
pub mod multipart;
pub mod options;
pub mod reader;
pub mod validator;
