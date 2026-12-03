//! The files the Web UI serves, and the rules for serving them.
//!
//! `embedded` holds the bytes. `mime` and `http` hold the Flask and Werkzeug rules that decide a
//! content type, a date, an entity tag and a byte range. `serve` builds the answer for one file,
//! `negotiate` picks a minified or precompressed copy and `compress` is the `flask-compress`
//! hook. `routing` finds the endpoint of a path the way the Flask URL map does, and `template`
//! renders the two pages. `wasm` holds the build of the Rust page, which Python does not have.
//! The cache lifetime of the static prefixes is not here: the request pipeline of the web core
//! sets it on every answer, as the Python hook does.

pub mod compress;
pub mod embedded;
pub mod http;
pub mod mime;
pub mod negotiate;
pub mod routing;
pub mod serve;
pub mod template;
pub mod wasm;
