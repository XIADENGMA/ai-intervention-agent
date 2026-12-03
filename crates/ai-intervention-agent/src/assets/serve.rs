//! `flask.send_from_directory`, for the embedded files.
//!
//! [`send_file`] builds the answer Flask builds for a file: the headers of `werkzeug.send_file`,
//! then the work of `Response.make_conditional`, which turns the answer into a 206, a 304 or a 412
//! when the request headers ask for it. The result is a [`Sent`], an answer that no hook has
//! touched yet. The caller adds its own headers, the cache policy and the compression, and then
//! calls [`Sent::into_response`], which does what the WSGI layer does last: it drops the entity
//! headers of a 304 and the body of a HEAD answer.

use axum::body::{Body, Bytes};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::response::Response;

use super::embedded::{File, Root};
use super::http::{self, Conditions};
use super::mime;

/// What the file routes read from the request. Values are the text WSGI would hand to Python: one
/// character per header byte, equal headers joined with a comma.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    pub head: bool,
    pub range: Option<String>,
    pub if_range: Option<String>,
    pub if_modified_since: Option<String>,
    pub if_none_match: Option<String>,
    pub if_match: Option<String>,
    pub accept_encoding: String,
}

/// The values of a header as one text, the way the Werkzeug development server builds `HTTP_*`.
pub fn header_text(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    let mut text = http::latin1(first.as_bytes());
    for value in values {
        text.push(',');
        text.push_str(&http::latin1(value.as_bytes()));
    }
    Some(text)
}

impl Ask {
    pub fn from_request(method: &Method, headers: &HeaderMap) -> Self {
        Self {
            head: method == Method::HEAD,
            range: header_text(headers, &header::RANGE),
            if_range: header_text(headers, &header::IF_RANGE),
            if_modified_since: header_text(headers, &header::IF_MODIFIED_SINCE),
            if_none_match: header_text(headers, &header::IF_NONE_MATCH),
            if_match: header_text(headers, &header::IF_MATCH),
            accept_encoding: header_text(headers, &header::ACCEPT_ENCODING).unwrap_or_default(),
        }
    }

    pub fn conditions(&self) -> Conditions<'_> {
        Conditions {
            range: self.range.as_deref(),
            if_range: self.if_range.as_deref(),
            if_modified_since: self.if_modified_since.as_deref(),
            if_none_match: self.if_none_match.as_deref(),
            if_match: self.if_match.as_deref(),
        }
    }
}

/// Why a file could not be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// No such file, or a path that leaves the directory. Flask answers 404.
    NotFound,
    /// The `Range` header is malformed or names bytes beyond the end. Flask answers 416.
    RangeNotSatisfiable { length: u64 },
    /// A page template failed to render. Flask answers 500.
    Render,
}

/// An answer before the last steps of the WSGI layer.
#[derive(Debug, Clone)]
pub struct Sent {
    pub status: StatusCode,
    pub headers: HeaderMap,
    /// The bytes of the body. A 206 holds the range only.
    pub body: Bytes,
    pub head: bool,
    /// The answer carries a file, which Werkzeug streams. `flask-compress` treats such an answer
    /// differently from a page held in memory.
    pub streamed: bool,
    /// The answer comes from Flask's own `static` endpoint.
    pub endpoint_static: bool,
    /// The answer is the WebAssembly page. Its CSP lets the browser compile the module.
    pub wasm_page: bool,
}

/// What a handler leaves in the response extensions for the compression layer.
#[derive(Debug, Clone, Copy)]
pub struct FileAnswer {
    pub streamed: bool,
    pub endpoint_static: bool,
}

/// What the page handler leaves in the response extensions when the answer is the WebAssembly
/// page. The security headers read it, because only this answer needs `'wasm-unsafe-eval'` in
/// its CSP. Every other answer keeps the header that the Python server sent.
#[derive(Debug, Clone, Copy)]
pub struct WasmPage;

/// Entity headers, which Werkzeug removes from a 304.
const ENTITY_HEADERS: [&str; 10] = [
    "allow",
    "content-encoding",
    "content-language",
    "content-length",
    "content-location",
    "content-md5",
    "content-range",
    "content-type",
    "expires",
    "last-modified",
];

impl Sent {
    /// An answer held in memory, with no headers and no body yet.
    pub fn new(status: StatusCode, head: bool) -> Self {
        Self {
            status,
            headers: HeaderMap::new(),
            body: Bytes::new(),
            head,
            streamed: false,
            endpoint_static: false,
            wasm_page: false,
        }
    }

    /// Replace a header. The name must be a valid header name.
    pub fn set(&mut self, name: &str, value: &str) {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            self.headers.insert(name, value);
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    /// The `Content-Length` header as a number, as `response.content_length` reads it.
    pub fn content_length(&self) -> Option<u64> {
        self.get("content-length")
            .and_then(|v| v.trim().parse().ok())
    }

    /// The steps of `Response.get_wsgi_headers` and `get_app_iter` that come after every hook.
    pub fn into_response(mut self) -> Response {
        if self.status == StatusCode::NOT_MODIFIED {
            // Entity headers go, except `Expires` and `Content-Location`.
            for name in ENTITY_HEADERS {
                if name != "expires" && name != "content-location" {
                    self.headers.remove(name);
                }
            }
        }
        let empty = self.head
            || self.status == StatusCode::NOT_MODIFIED
            || self.status == StatusCode::NO_CONTENT
            || self.status.is_informational();
        let body = if empty { Bytes::new() } else { self.body };
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = self.status;
        *response.headers_mut() = self.headers;
        response.extensions_mut().insert(FileAnswer {
            streamed: self.streamed,
            endpoint_static: self.endpoint_static,
        });
        if self.wasm_page {
            response.extensions_mut().insert(WasmPage);
        }
        response
    }
}

/// `posixpath.normpath` for a relative path.
fn normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let rooted = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part != ".." || (!rooted && parts.is_empty()) || parts.last() == Some(&"..") {
            parts.push(part);
        } else if !parts.is_empty() {
            parts.pop();
        }
    }
    let joined = parts.join("/");
    let joined = if rooted {
        // A path may start with one or two slashes. Three or more count as one.
        let slashes = if path.starts_with("//") && !path.starts_with("///") {
            "//"
        } else {
            "/"
        };
        format!("{slashes}{joined}")
    } else {
        joined
    };
    if joined.is_empty() {
        ".".to_owned()
    } else {
        joined
    }
}

/// `werkzeug.security.safe_join(directory, filename)` reduced to the part below the directory:
/// the normalized relative path, or `None` when the name would leave the directory.
pub fn safe_name(filename: &str) -> Option<String> {
    let name = if filename.is_empty() {
        String::new()
    } else {
        normpath(filename)
    };
    if name.starts_with('/') || name == ".." || name.starts_with("../") {
        return None;
    }
    Some(name)
}

/// The file `filename` of `directory` (a path below `root`, or empty for the root itself), found
/// the way `send_from_directory` finds it. `None` is a 404.
pub fn find(root: Root, directory: &str, filename: &str) -> Option<File> {
    let name = safe_name(filename)?;
    if name.is_empty() || name == "." {
        return None;
    }
    let path = if directory.is_empty() {
        name
    } else {
        format!("{directory}/{name}")
    };
    root.get(&path)
}

/// Python's `zlib.adler32`, which Werkzeug mixes into the entity tag.
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn header_value(text: &str) -> HeaderValue {
    HeaderValue::from_str(text).unwrap_or_else(|_| HeaderValue::from_static(""))
}

/// `werkzeug.send_file` plus `make_conditional`, for a file of the binary.
///
/// `mimetype` is what the route passes. When it is `None`, the type comes from the file name, and
/// a name such as `x.json.br` also gives a `Content-Encoding`.
pub fn send_file(file: &File, mimetype: Option<&str>, ask: &Ask) -> Result<Sent, SendError> {
    let size = file.len() as u64;
    let modified = file.modified as i64;
    let mut headers = HeaderMap::new();

    let mimetype = match mimetype {
        Some(given) => given.to_owned(),
        None => {
            let (guessed, encoding) = mime::guess_type(file.name());
            if let Some(encoding) = encoding {
                headers.insert(header::CONTENT_ENCODING, header_value(encoding));
            }
            guessed.unwrap_or("application/octet-stream").to_owned()
        }
    };
    headers.insert(
        header::CONTENT_DISPOSITION,
        header_value(&http::content_disposition_inline(file.name())),
    );
    headers.insert(
        header::CONTENT_TYPE,
        header_value(&mime::content_type(&mimetype)),
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    headers.insert(
        header::LAST_MODIFIED,
        header_value(&http::format_date(modified)),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    // Python mixes the modification time, the size and a checksum of the absolute path.
    let path_key = format!("{}/{}", file.root.dir(), file.path);
    let etag = format!(
        "\"{}.0-{}-{}\"",
        file.modified,
        size,
        adler32(path_key.as_bytes())
    );
    headers.insert(header::ETAG, header_value(&etag));

    // `make_conditional(environ, accept_ranges=True, complete_length=size)`.
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let conditions = ask.conditions();
    let mut status = StatusCode::OK;
    let mut body = file.bytes();
    let mut partial = false;
    if size > 0 {
        let processable = conditions.range.is_some()
            && (conditions.if_range.is_none()
                || !http::is_resource_modified(&conditions, Some(&etag), Some(modified), false));
        if processable {
            let range = conditions
                .range
                .and_then(http::parse_range)
                .and_then(|parsed| parsed.for_length(size))
                .ok_or(SendError::RangeNotSatisfiable { length: size })?;
            let (start, stop) = range;
            body = body.slice(start as usize..stop as usize);
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(stop - start));
            headers.insert(
                header::CONTENT_RANGE,
                header_value(&format!("bytes {start}-{}/{size}", stop - 1)),
            );
            status = StatusCode::PARTIAL_CONTENT;
            partial = true;
        }
    }
    if !partial && !http::is_resource_modified(&conditions, Some(&etag), Some(modified), true) {
        status = if http::parse_etags(conditions.if_match).is_set() {
            StatusCode::PRECONDITION_FAILED
        } else {
            StatusCode::NOT_MODIFIED
        };
    }
    Ok(Sent {
        status,
        headers,
        body,
        head: ask.head,
        streamed: true,
        endpoint_static: false,
        wasm_page: false,
    })
}

/// The page Werkzeug sends for `RequestedRangeNotSatisfiable`.
pub fn range_not_satisfiable(length: u64, head: bool) -> Sent {
    let page = "<!doctype html>\n<html lang=en>\n<title>416 Requested Range Not Satisfiable</title>\n\
<h1>Requested Range Not Satisfiable</h1>\n<p>The server cannot provide the requested range.</p>\n";
    let mut sent = Sent::new(StatusCode::RANGE_NOT_SATISFIABLE, head);
    sent.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    sent.headers.insert(
        header::CONTENT_RANGE,
        header_value(&format!("bytes */{length}")),
    );
    sent.headers
        .insert(header::CONTENT_LENGTH, HeaderValue::from(page.len()));
    sent.body = Bytes::from_static(page.as_bytes());
    sent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn css() -> File {
        Root::Static.get("css/main.min.css").expect("main.min.css")
    }

    fn ask(range: Option<&str>) -> Ask {
        Ask {
            range: range.map(str::to_owned),
            ..Ask::default()
        }
    }

    #[test]
    fn normpath_matches_posixpath() {
        assert_eq!(normpath("a/b"), "a/b");
        assert_eq!(normpath("a//b/./c/"), "a/b/c");
        assert_eq!(normpath("a/../b"), "b");
        assert_eq!(normpath("../a"), "../a");
        assert_eq!(normpath("a/../../b"), "../b");
        assert_eq!(normpath(""), ".");
        assert_eq!(normpath("."), ".");
        assert_eq!(normpath("/a/../.."), "/");
        assert_eq!(normpath("//a"), "//a");
        assert_eq!(normpath("///a"), "/a");
    }

    #[test]
    fn names_that_leave_the_directory_are_refused() {
        assert_eq!(safe_name("a.css").as_deref(), Some("a.css"));
        assert_eq!(safe_name("a/../b.css").as_deref(), Some("b.css"));
        assert_eq!(safe_name("css/").as_deref(), Some("css"));
        assert_eq!(safe_name("").as_deref(), Some(""));
        assert_eq!(safe_name(".").as_deref(), Some("."));
        for bad in ["..", "../x", "a/../../x", "/etc/passwd", "//x"] {
            assert_eq!(safe_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn find_stays_inside_the_directory() {
        assert!(find(Root::Static, "css", "main.min.css").is_some());
        assert!(find(Root::Static, "css", "../css/main.min.css").is_none());
        assert!(find(Root::Static, "css", "css/../main.min.css").is_some());
        assert!(find(Root::Static, "css", "").is_none());
        assert!(find(Root::Static, "css", ".").is_none());
        assert!(find(Root::Static, "", "css").is_none());
        assert!(find(Root::Static, "css", "missing.css").is_none());
    }

    #[test]
    fn a_plain_request_gets_the_whole_file() {
        let file = css();
        let sent = send_file(&file, Some("text/css"), &Ask::default()).expect("sent");
        assert_eq!(sent.status, StatusCode::OK);
        assert_eq!(sent.body.len(), file.len());
        assert_eq!(sent.get("content-type"), Some("text/css; charset=utf-8"));
        assert_eq!(sent.get("accept-ranges"), Some("bytes"));
        assert_eq!(
            sent.get("content-disposition"),
            Some("inline; filename=main.min.css")
        );
        assert!(
            sent.get("etag")
                .is_some_and(|t| t.starts_with('"') && t.ends_with('"'))
        );
        assert!(
            sent.get("last-modified")
                .is_some_and(|t| t.ends_with(" GMT"))
        );
        assert_eq!(sent.get("cache-control"), Some("no-cache"));
        assert!(sent.get("content-encoding").is_none());
    }

    #[test]
    fn a_name_with_an_encoding_suffix_sets_content_encoding_without_a_mimetype() {
        let file = Root::Static.get("css/main.min.css.br").expect("br copy");
        let sent = send_file(&file, None, &Ask::default()).expect("sent");
        assert_eq!(sent.get("content-encoding"), Some("br"));
        assert_eq!(sent.get("content-type"), Some("text/css; charset=utf-8"));
        let forced = send_file(&file, Some("text/css"), &Ask::default()).expect("sent");
        assert!(forced.get("content-encoding").is_none());
    }

    #[test]
    fn a_range_gives_a_206_and_a_bad_range_a_416() {
        let file = css();
        let sent = send_file(&file, Some("text/css"), &ask(Some("bytes=0-9"))).expect("sent");
        assert_eq!(sent.status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(sent.body.as_ref(), &file.data[..10]);
        assert_eq!(sent.get("content-length"), Some("10"));
        let total = file.len();
        let expected = format!("bytes 0-9/{total}");
        assert_eq!(sent.get("content-range"), Some(expected.as_str()));
        let past = format!("bytes={total}-");
        assert_eq!(
            send_file(&file, Some("text/css"), &ask(Some(&past))).unwrap_err(),
            SendError::RangeNotSatisfiable {
                length: total as u64
            }
        );
        assert_eq!(
            send_file(&file, Some("text/css"), &ask(Some("bytes=oops"))).unwrap_err(),
            SendError::RangeNotSatisfiable {
                length: total as u64
            }
        );
        assert_eq!(
            send_file(&file, Some("text/css"), &ask(Some(""))).unwrap_err(),
            SendError::RangeNotSatisfiable {
                length: total as u64
            }
        );
    }

    #[test]
    fn conditional_headers_give_304_and_412() {
        let file = css();
        let first = send_file(&file, Some("text/css"), &Ask::default()).expect("sent");
        let etag = first.get("etag").expect("etag").to_owned();
        let same = Ask {
            if_none_match: Some(etag.clone()),
            ..Ask::default()
        };
        let sent = send_file(&file, Some("text/css"), &same).expect("sent");
        assert_eq!(sent.status, StatusCode::NOT_MODIFIED);
        let response = sent.into_response();
        assert!(response.headers().get("content-type").is_none());
        assert!(response.headers().get("last-modified").is_none());
        assert!(response.headers().get("etag").is_some());
        assert!(response.headers().get("content-disposition").is_some());
        let failed = Ask {
            if_match: Some("\"other\"".to_owned()),
            ..Ask::default()
        };
        let sent = send_file(&file, Some("text/css"), &failed).expect("sent");
        assert_eq!(sent.status, StatusCode::PRECONDITION_FAILED);
        let matching = Ask {
            if_match: Some(etag.clone()),
            ..Ask::default()
        };
        let sent = send_file(&file, Some("text/css"), &matching).expect("sent");
        assert_eq!(sent.status, StatusCode::OK);
        let star = Ask {
            if_match: Some("*".to_owned()),
            ..Ask::default()
        };
        let sent = send_file(&file, Some("text/css"), &star).expect("sent");
        assert_eq!(sent.status, StatusCode::PRECONDITION_FAILED);
        assert_eq!(sent.body.len(), file.len());
    }

    #[test]
    fn if_range_with_a_wrong_tag_gives_the_whole_file() {
        let file = css();
        let ask = Ask {
            range: Some("bytes=0-9".to_owned()),
            if_range: Some("\"nope\"".to_owned()),
            ..Ask::default()
        };
        let sent = send_file(&file, Some("text/css"), &ask).expect("sent");
        assert_eq!(sent.status, StatusCode::OK);
        assert_eq!(sent.body.len(), file.len());
    }
}
