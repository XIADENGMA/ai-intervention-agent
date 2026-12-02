//! The cache lifetime of static answers, as `add_security_headers` sets it in Python.
//!
//! Python decides by the request path in an `after_request` hook that sees every response. Only
//! the static routes can reach these prefixes, so the file routes apply the rule themselves. If the
//! web core layer takes the hook over, the two settings agree and the second one changes nothing.

use axum::http::StatusCode;
use axum::http::header::{self, HeaderMap, HeaderValue};

/// The `Cache-Control` value for a path, when the path is one of the cached prefixes.
///
/// `versioned` is whether the query has a non-empty `v`. A versioned URL names one build of the
/// file, so it may be kept for a year.
pub fn policy(path: &str, versioned: bool) -> Option<&'static str> {
    if path.starts_with("/static/js/")
        || path.starts_with("/static/css/")
        || path.starts_with("/static/locales/")
    {
        return Some(if versioned {
            "public, max-age=31536000, immutable"
        } else {
            "public, max-age=86400"
        });
    }
    if path.starts_with("/static/lottie/") || path.starts_with("/fonts/") {
        return Some("public, max-age=2592000, immutable");
    }
    if path.starts_with("/sounds/") || (path.starts_with("/icons/") && !path.ends_with(".ico")) {
        return Some("public, max-age=604800");
    }
    None
}

/// Set `Cache-Control` on an answer the way the hook does. An error is never kept: a 404 for a
/// missing font would otherwise stay in the browser for a month.
pub fn apply(headers: &mut HeaderMap, status: StatusCode, path: &str, versioned: bool) {
    if let Some(policy) = policy(path, versioned) {
        let value = if status.as_u16() < 400 {
            policy
        } else {
            "no-store"
        };
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    }
}

/// Whether the query string has a `v` argument with a value, as `request.args.get("v")` would be
/// true. Werkzeug splits on `&`, keeps blank values, decodes `+` and percent escapes in the name,
/// and `get` returns the first `v`.
pub fn query_has_version(query: &str) -> bool {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_query_name(name) == "v" {
            return !value.is_empty();
        }
    }
    false
}

fn decode_query_name(name: &str) -> String {
    let spaced = name.replace('+', " ");
    String::from_utf8_lossy(&percent_decode(spaced.as_bytes())).into_owned()
}

/// `urllib.parse.unquote_to_bytes`: a `%` followed by two hex digits becomes that byte.
pub fn percent_decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%'
            && i + 2 < input.len()
            && let (Some(high), Some(low)) = (hex(input[i + 1]), hex(input[i + 2]))
        {
            out.push(high << 4 | low);
            i += 3;
            continue;
        }
        out.push(input[i]);
        i += 1;
    }
    out
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_decide_the_policy() {
        assert_eq!(
            policy("/static/css/main.css", false),
            Some("public, max-age=86400")
        );
        assert_eq!(
            policy("/static/js/app.js", true),
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(
            policy("/static/locales/en.json", false),
            Some("public, max-age=86400")
        );
        assert_eq!(
            policy("/static/lottie/x.json", true),
            Some("public, max-age=2592000, immutable")
        );
        assert_eq!(
            policy("/fonts/a.woff2", false),
            Some("public, max-age=2592000, immutable")
        );
        assert_eq!(
            policy("/sounds/deng.wav", false),
            Some("public, max-age=604800")
        );
        assert_eq!(
            policy("/icons/icon.svg", false),
            Some("public, max-age=604800")
        );
        assert_eq!(policy("/icons/icon.ico", false), None);
        assert_eq!(policy("/favicon.ico", false), None);
        assert_eq!(policy("/static/other.txt", false), None);
        assert_eq!(policy("/static/js", false), None);
    }

    #[test]
    fn an_error_is_never_cached() {
        let mut headers = HeaderMap::new();
        apply(&mut headers, StatusCode::NOT_FOUND, "/static/js/x.js", true);
        assert_eq!(headers.get("cache-control").unwrap(), "no-store");
        apply(
            &mut headers,
            StatusCode::PARTIAL_CONTENT,
            "/static/js/x.js",
            true,
        );
        assert_eq!(
            headers.get("cache-control").unwrap(),
            "public, max-age=31536000, immutable"
        );
        let mut untouched = HeaderMap::new();
        apply(&mut untouched, StatusCode::NOT_FOUND, "/nowhere", false);
        assert!(untouched.is_empty());
    }

    #[test]
    fn the_version_argument_is_read_like_werkzeug() {
        assert!(query_has_version("v=1"));
        assert!(query_has_version("a=2&v=abc"));
        assert!(query_has_version("%76=1"));
        assert!(query_has_version("v=0"));
        assert!(query_has_version("v=%20"));
        assert!(!query_has_version("v="));
        assert!(!query_has_version("v"));
        assert!(!query_has_version(""));
        assert!(!query_has_version("V=1"));
        assert!(!query_has_version("vv=1"));
        assert!(!query_has_version("v+=1"));
        // The first `v` wins.
        assert!(!query_has_version("v=&v=1"));
        assert!(query_has_version("v=1&v="));
        assert!(!query_has_version("a=v&b=1"));
        assert!(!query_has_version("&&"));
        assert!(!query_has_version("v;x=1"));
    }

    #[test]
    fn percent_decoding_keeps_bad_escapes() {
        assert_eq!(percent_decode(b"a%2Fb"), b"a/b");
        assert_eq!(percent_decode(b"%zz%4"), b"%zz%4");
        assert_eq!(percent_decode(b"%e5%99%94"), "噔".as_bytes());
        assert_eq!(percent_decode(b"100%"), b"100%");
    }
}
