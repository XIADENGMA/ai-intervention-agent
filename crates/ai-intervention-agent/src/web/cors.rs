//! Cross-origin resource sharing, as Flask-CORS 6.0.5 does it for the Web UI.
//!
//! `CORS(app, origins=[...], supports_credentials=False)` with the other options at their
//! defaults: every path, `always_send`, `vary_header`, `allow_headers="*"` and all methods. The
//! rules below are the ones of `flask_cors.core`, including the ones that look odd:
//!
//! * An origin that holds one of `*\]?$^[]()` is a regular expression, not a literal. It is
//!   compiled without case sensitivity and matched at the start of the `Origin`. An IPv6 bind
//!   address with brackets falls under this rule, and its entry then matches the wrong strings.
//! * Without an `Origin` header, the first of the literal origins in sorted order is sent.
//! * `Access-Control-Request-Method` is checked with a substring test on the list of methods.

use regex::{Regex, RegexBuilder};

use crate::pycompat;

/// The characters that make Flask-CORS read a string as a pattern.
const REGEX_HINT_CHARS: &str = "*\\]?$^[]()";

/// `sorted(ALL_METHODS)`, joined. Flask-CORS sorts the list and upper-cases it.
const METHODS: &str = "DELETE, GET, HEAD, OPTIONS, PATCH, POST, PUT";

#[derive(Debug, Clone)]
enum Entry {
    Literal(String),
    Pattern(Regex),
    /// A pattern that does not compile. Python stops the server at start, here it matches nothing.
    Never,
}

/// The origin list of one Web UI.
#[derive(Debug, Clone)]
pub struct Cors {
    entries: Vec<Entry>,
}

/// What the CORS step reads from a request.
#[derive(Debug, Clone, Copy, Default)]
pub struct CorsRequest<'a> {
    pub method: &'a str,
    /// `Origin`.
    pub origin: Option<&'a str>,
    /// `Access-Control-Request-Method`.
    pub request_method: Option<&'a str>,
    /// `Access-Control-Request-Headers`.
    pub request_headers: Option<&'a str>,
    /// `Access-Control-Request-Private-Network`.
    pub private_network: Option<&'a str>,
}

impl Cors {
    /// The list that `WebFeedbackUI.__init__` gives to `CORS`: the page itself on `localhost` and
    /// `127.0.0.1`, the VS Code webview, and the bind address when it is not a loopback name.
    pub fn new(host: &str, port: u16) -> Self {
        let mut entries = vec![
            resolve(format!("http://localhost:{port}")),
            resolve(format!("http://127.0.0.1:{port}")),
            // A compiled pattern in Python, so it keeps the case sensitivity of `re.compile`.
            compile(r"\Avscode-webview://", false),
        ];
        if !matches!(host, "127.0.0.1" | "localhost" | "::1") {
            entries.push(resolve(format!("http://{host}:{port}")));
        }
        Self { entries }
    }

    /// The headers to add to the answer, `get_cors_headers`. None when CORS does not apply.
    pub fn headers(&self, request: &CorsRequest<'_>) -> Vec<(&'static str, String)> {
        let Some(origin) = self.origin_to_set(request.origin) else {
            return Vec::new();
        };
        let mut headers = vec![("Access-Control-Allow-Origin", origin)];
        if request.private_network == Some("true") {
            headers.push(("Access-Control-Allow-Private-Network", "false".to_owned()));
        }
        if request.method == "OPTIONS" {
            let asked = request.request_method.unwrap_or("").to_uppercase();
            if !asked.is_empty() && METHODS.contains(asked.as_str()) {
                if let Some(allowed) = allow_headers(request.request_headers)
                    && !allowed.is_empty()
                {
                    headers.push(("Access-Control-Allow-Headers", allowed));
                }
                headers.push(("Access-Control-Allow-Methods", METHODS.to_owned()));
            }
        }
        // More than one origin can match, so the answer varies with the `Origin`.
        headers.push(("Vary", "Origin".to_owned()));
        headers
    }

    /// `get_cors_origins`, reduced to the one origin that ends up in the header. Flask-CORS
    /// collects every literal origin when there is no `Origin`, and then keeps the first.
    fn origin_to_set(&self, origin: Option<&str>) -> Option<String> {
        match origin.filter(|o| !o.is_empty()) {
            Some(origin) => self
                .entries
                .iter()
                .any(|entry| matches(entry, origin))
                .then(|| origin.to_owned()),
            None => self
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    Entry::Literal(text) => Some(text),
                    Entry::Pattern(_) | Entry::Never => None,
                })
                .min()
                .cloned(),
        }
    }
}

/// `get_allow_headers` with `allow_headers="*"`: every header that was asked for, sorted. The
/// pattern `.*` also lets an empty name through.
fn allow_headers(asked: Option<&str>) -> Option<String> {
    let asked = asked.filter(|text| !text.is_empty())?;
    let mut names: Vec<&str> = asked.split(',').map(pycompat::strip).collect();
    names.sort_unstable();
    Some(names.join(", "))
}

/// `probably_regex` then `_resolve_pattern`.
fn resolve(text: String) -> Entry {
    if text.chars().any(|c| REGEX_HINT_CHARS.contains(c)) {
        compile(&text, true)
    } else {
        Entry::Literal(text)
    }
}

/// `re.compile(text, flags)` and `re.match`: the pattern must hold at the start of the origin.
fn compile(text: &str, ignore_case: bool) -> Entry {
    let anchored = if text.starts_with(r"\A") {
        text.to_owned()
    } else {
        format!(r"\A(?:{text})")
    };
    RegexBuilder::new(&anchored)
        .case_insensitive(ignore_case)
        .build()
        .map_or(Entry::Never, Entry::Pattern)
}

/// `try_match_pattern(origin, entry, caseSensitive=False)`.
fn matches(entry: &Entry, origin: &str) -> bool {
    match entry {
        Entry::Literal(text) => casefold(origin) == casefold(text),
        Entry::Pattern(pattern) => pattern.is_match(origin),
        Entry::Never => false,
    }
}

/// `str.casefold` for the characters that fold to ASCII letters. Python also folds the rest of
/// Unicode, which no origin of this server needs.
fn casefold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{17f}' => out.push('s'),
            '\u{212a}' => out.push('k'),
            '\u{df}' | '\u{1e9e}' => out.push_str("ss"),
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request<'a>(method: &'a str, origin: Option<&'a str>) -> CorsRequest<'a> {
        CorsRequest {
            method,
            origin,
            ..CorsRequest::default()
        }
    }

    #[test]
    fn a_request_without_origin_gets_the_first_literal_origin() {
        let cors = Cors::new("127.0.0.1", 8081);
        let headers = cors.headers(&request("GET", None));
        assert_eq!(
            headers[0],
            (
                "Access-Control-Allow-Origin",
                "http://127.0.0.1:8081".to_owned()
            )
        );
        assert!(headers.contains(&("Vary", "Origin".to_owned())));
        let any_host = Cors::new("0.0.0.0", 8081).headers(&request("GET", None));
        assert_eq!(any_host[0].1, "http://0.0.0.0:8081");
    }

    #[test]
    fn an_origin_on_the_list_is_echoed_and_another_gets_nothing() {
        let cors = Cors::new("127.0.0.1", 8081);
        assert_eq!(
            cors.headers(&request("GET", Some("HTTP://LOCALHOST:8081")))[0].1,
            "HTTP://LOCALHOST:8081"
        );
        assert_eq!(
            cors.headers(&request("GET", Some("vscode-webview://abc")))[0].1,
            "vscode-webview://abc"
        );
        assert!(
            cors.headers(&request("GET", Some("http://evil.test")))
                .is_empty()
        );
        assert!(
            cors.headers(&request("GET", Some("VSCODE-WEBVIEW://abc")))
                .is_empty()
        );
    }

    #[test]
    fn a_preflight_names_the_methods_and_the_headers_that_were_asked() {
        let cors = Cors::new("127.0.0.1", 8081);
        let headers = cors.headers(&CorsRequest {
            method: "OPTIONS",
            origin: Some("http://localhost:8081"),
            request_method: Some("post"),
            request_headers: Some("X-B, content-type ,X-A"),
            private_network: None,
        });
        assert!(headers.contains(&(
            "Access-Control-Allow-Headers",
            "X-A, X-B, content-type".to_owned()
        )));
        assert!(headers.contains(&("Access-Control-Allow-Methods", METHODS.to_owned())));
        let substring = cors.headers(&CorsRequest {
            method: "OPTIONS",
            origin: Some("http://localhost:8081"),
            request_method: Some("et, he"),
            ..CorsRequest::default()
        });
        assert!(
            substring
                .iter()
                .any(|(name, _)| *name == "Access-Control-Allow-Methods")
        );
        let unknown = cors.headers(&CorsRequest {
            method: "OPTIONS",
            origin: Some("http://localhost:8081"),
            request_method: Some("TRACE"),
            ..CorsRequest::default()
        });
        assert!(
            !unknown
                .iter()
                .any(|(name, _)| *name == "Access-Control-Allow-Methods")
        );
    }

    #[test]
    fn an_ipv6_bind_address_with_brackets_turns_into_a_pattern() {
        let cors = Cors::new("[::1]", 8081);
        let headers = cors.headers(&request("GET", None));
        assert_eq!(headers[0].1, "http://127.0.0.1:8081");
        assert!(
            cors.headers(&request("GET", Some("http://[::1]:8081")))
                .is_empty()
        );
        assert!(
            !cors
                .headers(&request("GET", Some("http://1:8081")))
                .is_empty()
        );
    }
}
