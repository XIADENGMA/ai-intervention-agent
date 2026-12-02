//! `str.casefold()` of Python.
//!
//! The function and its table live in [`crate::config::casefold`], the one copy. This path stays
//! because the origin check of the Web UI reaches the function from here.

pub use crate::config::casefold::casefold;
