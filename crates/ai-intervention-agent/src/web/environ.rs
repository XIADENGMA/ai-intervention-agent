//! The request as the Python server sees it.
//!
//! Werkzeug's development server builds a WSGI `environ` from the request line and the headers,
//! and the checks of the Web UI read that `environ`. Its rules differ from what a plain HTTP
//! library hands over, and the checks depend on them:
//!
//! * A header name with an underscore is dropped. `X_Forwarded_For` never reaches the app.
//! * The values of a header that came twice are joined with a comma, except `Content-Type` and
//!   `Content-Length`, where the last one wins.
//! * Header text is latin-1: each byte is one character.
//! * The path is cut from the request target with `urlsplit`, percent-decoded as UTF-8 with
//!   replacement characters, and `request.path` starts with exactly one slash. A target such as
//!   `//host/x` has no scheme, so `urlsplit` takes `host` for a network location, and the server
//!   puts it back into the path.
//! * A target that is an absolute URL sets the `Host` to its network location.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::http::{HeaderMap, Method, Uri};
use percent_encoding::percent_decode_str;

use crate::pycompat;

use super::cookie::{cookie_value, parse_cookie};
use super::urlsplit::urlsplit;

/// The request target cannot be split. Python fails to build its `environ` in this case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadTarget;

/// What the checks read from a request. The values are the ones that Flask's `request` gives.
#[derive(Debug, Clone)]
pub struct RequestView {
    pub method: String,
    /// `request.path`.
    pub path: String,
    /// `QUERY_STRING`, as sent.
    pub query: String,
    /// `REMOTE_ADDR`: the address of the connection.
    pub remote_addr: String,
    /// Lower-case names. The values are latin-1 text, joined like `environ` joins them.
    headers: BTreeMap<String, String>,
}

impl RequestView {
    pub fn new(
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
        peer: SocketAddr,
    ) -> Result<Self, BadTarget> {
        let split = urlsplit(&raw_target(uri)).map_err(|_| BadTarget)?;
        let path_info = if split.scheme.is_empty() && !split.netloc.is_empty() {
            format!("/{}{}", split.netloc, split.path)
        } else {
            split.path
        };
        let decoded = percent_decode_str(&path_info).decode_utf8_lossy();
        let path = format!("/{}", decoded.trim_start_matches('/'));

        let mut joined: BTreeMap<String, String> = BTreeMap::new();
        for (name, value) in headers {
            let name = name.as_str();
            if name.contains('_') {
                continue;
            }
            let text: String = value.as_bytes().iter().map(|&b| char::from(b)).collect();
            let last_wins = matches!(name, "content-type" | "content-length");
            match joined.get_mut(name) {
                Some(existing) if !last_wins => {
                    existing.push(',');
                    existing.push_str(&text);
                }
                Some(existing) => *existing = text,
                None => {
                    joined.insert(name.to_owned(), text);
                }
            }
        }
        if !split.scheme.is_empty() && !split.netloc.is_empty() {
            joined.insert("host".to_owned(), split.netloc);
        }
        Ok(Self {
            method: method.as_str().to_owned(),
            path,
            query: split.query,
            remote_addr: peer.ip().to_string(),
            headers: joined,
        })
    }

    /// The header `name` (lower case), as `request.headers.get` gives it.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    /// The names of the headers, as `request.headers.keys()` lists them (lower case here).
    pub fn header_names(&self) -> impl Iterator<Item = &str> {
        self.headers.keys().map(String::as_str)
    }

    /// `request.args.get(key)`: the first value of `key` in the query, percent-decoded.
    pub fn query_first(&self, key: &str) -> Option<String> {
        self.query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .find_map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                (unquote_plus(name) == key).then(|| unquote_plus(value))
            })
    }

    /// `request.cookies`.
    pub fn cookies(&self) -> Vec<(String, String)> {
        parse_cookie(self.header("cookie").unwrap_or(""))
    }

    /// `request.cookies.get(name, "")`.
    pub fn cookie(&self, name: &str) -> String {
        let cookies = self.cookies();
        cookie_value(&cookies, name).unwrap_or("").to_owned()
    }

    /// `request.content_length`: `None` for a chunked body or no header, else a number of zero or
    /// more. A value that is no integer counts as 0.
    pub fn content_length(&self) -> Option<u64> {
        if self.header("transfer-encoding") == Some("chunked") {
            return None;
        }
        let text = pycompat::strip(self.header("content-length")?);
        let digits = text.strip_prefix('-').unwrap_or(text);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Some(0);
        }
        if text.starts_with('-') {
            return Some(0);
        }
        Some(digits.parse::<u64>().unwrap_or(u64::MAX))
    }
}

/// `self.path` of the Werkzeug request handler: the request target as written.
fn raw_target(uri: &Uri) -> String {
    if uri.scheme().is_some() {
        return uri.to_string();
    }
    uri.path_and_query()
        .map_or_else(|| "/".to_owned(), |p| p.as_str().to_owned())
}

/// `urllib.parse.unquote_plus`.
fn unquote_plus(text: &str) -> String {
    percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// What `g` holds in Flask while a request runs, and what a route may read from it.
#[derive(Debug, Clone)]
pub struct RequestFacts {
    pub view: Arc<RequestView>,
    /// `g.client_ip`: the visitor, behind a proxy on this computer when there is one.
    pub client_ip: String,
    /// `g.connection_ip`: who connected, whatever the proxy headers say.
    pub connection_ip: String,
    /// `g.visitor_is_hidden`: a proxy on this computer did not say who the visitor is.
    pub visitor_is_hidden: bool,
    /// `g.csp_nonce`. It is empty until the access check passed.
    pub csp_nonce: String,
    /// The name a client has in the rate limiter.
    pub limiter_key: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn view(method: &str, target: &str, headers: &[(&str, &[u8])]) -> RequestView {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.append(
                axum::http::HeaderName::from_bytes(name.as_bytes()).expect("name"),
                HeaderValue::from_bytes(value).expect("value"),
            );
        }
        RequestView::new(
            &Method::from_bytes(method.as_bytes()).expect("method"),
            &target.parse::<Uri>().expect("uri"),
            &map,
            "127.0.0.1:5555".parse().expect("peer"),
        )
        .expect("view")
    }

    #[test]
    fn the_path_is_decoded_and_starts_with_one_slash() {
        assert_eq!(view("GET", "/api/health", &[]).path, "/api/health");
        assert_eq!(view("GET", "//api/health", &[]).path, "/api/health");
        assert_eq!(view("GET", "/api/%68ealth?x=1", &[]).path, "/api/health");
        assert_eq!(view("GET", "/a%2Fb", &[]).path, "/a/b");
        assert_eq!(view("GET", "/%FF", &[]).path, "/\u{fffd}");
        assert_eq!(view("GET", "/a%20b", &[]).path, "/a b");
        assert_eq!(view("GET", "//host/x", &[]).path, "/host/x");
        assert_eq!(view("OPTIONS", "*", &[]).path, "/*");
    }

    #[test]
    fn an_absolute_target_sets_the_host() {
        let request = view(
            "GET",
            "http://example.com:81/p?q=1",
            &[("host", b"other.test")],
        );
        assert_eq!(request.path, "/p");
        assert_eq!(request.query, "q=1");
        assert_eq!(request.header("host"), Some("example.com:81"));
    }

    #[test]
    fn headers_follow_the_rules_of_the_werkzeug_server() {
        let request = view(
            "POST",
            "/x",
            &[
                ("x-forwarded-for", b"1.1.1.1"),
                ("x-forwarded-for", b"2.2.2.2"),
                ("x_forwarded_for", b"3.3.3.3"),
                ("content-type", b"a/b"),
                ("content-type", b"c/d"),
                ("origin", b"caf\xe9"),
            ],
        );
        assert_eq!(request.header("x-forwarded-for"), Some("1.1.1.1,2.2.2.2"));
        assert_eq!(request.header("x_forwarded_for"), None);
        assert_eq!(request.header("content-type"), Some("c/d"));
        assert_eq!(request.header("origin"), Some("caf\u{e9}"));
    }

    #[test]
    fn query_and_content_length_read_like_werkzeug() {
        let request = view("GET", "/s?a=1&v=&v=2&w=x%20y+z", &[]);
        assert_eq!(request.query_first("v").as_deref(), Some(""));
        assert_eq!(request.query_first("w").as_deref(), Some("x y z"));
        assert_eq!(request.query_first("nope"), None);
        let length = |value: &'static [u8]| {
            view("POST", "/x", &[("content-length", value)]).content_length()
        };
        assert_eq!(length(b"12"), Some(12));
        assert_eq!(length(b" 12 "), Some(12));
        assert_eq!(length(b"-5"), Some(0));
        assert_eq!(length(b"x"), Some(0));
        assert_eq!(view("POST", "/x", &[]).content_length(), None);
        let chunked = view(
            "POST",
            "/x",
            &[("transfer-encoding", b"chunked"), ("content-length", b"5")],
        );
        assert_eq!(chunked.content_length(), None);
    }

    #[test]
    fn cookies_come_from_the_joined_header() {
        let request = view("GET", "/x", &[("cookie", b"a=1; aiia_session_1=zz")]);
        assert_eq!(request.cookie("aiia_session_1"), "zz");
        assert_eq!(request.cookie("nope"), "");
    }
}
