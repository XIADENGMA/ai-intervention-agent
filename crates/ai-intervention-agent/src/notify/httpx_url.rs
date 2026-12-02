//! The address of a push, read as `httpx` reads it. Port of `httpx/_urlparse.py` for the part
//! that a request uses.
//!
//! `httpx` splits an address with its own regular expressions, checks the host and the port,
//! drops `.` and `..` segments, and percent-encodes the path and query with the sets of the
//! WHATWG URL standard. The request line holds the path that comes out. The Bark server must see
//! the path that Python sent, so the same rules run here, and the result is handed to the HTTP
//! client in its normal form.
//!
//! The scheme and the port stay as they are written when the scheme is not lower case: the
//! default port is looked up with the written scheme, so `HTTP://host:80/` keeps `:80` in its
//! `Host` header.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::urls::{ipv4_from_str, ipv6_from_str};
use crate::pycompat::{decimal_digit, strip};

const MAX_URL_LENGTH: usize = 65536;
const SUB_DELIMS: &str = "!$&'()*+,;=";
/// `"`, `` ` ``, `{`, `}`, `%`, `|` and `\`: characters that a host may hold in the WHATWG rules.
const WHATWG_HOST_SAFE: &str = "\"`{}%|\\";

/// An address that `httpx` refuses. The text says why. The push is not sent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidUrl(pub String);

impl InvalidUrl {
    fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

/// The parts of an address after the checks and the encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestUrl {
    /// Lower case.
    pub scheme: String,
    /// The percent-encoded text before `@`, with the `:` between user and password.
    pub userinfo: String,
    /// An IPv6 address has no brackets here.
    pub host: String,
    /// `None` when the port is empty or is the default one of the written scheme.
    pub port: Option<i64>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

/// `httpx.URL(url)` for a text address.
pub fn parse(url: &str) -> Result<RequestUrl, InvalidUrl> {
    if url.chars().count() > MAX_URL_LENGTH {
        return Err(InvalidUrl::new("URL too long"));
    }
    if let Some((position, c)) = url
        .chars()
        .enumerate()
        .find(|(_, c)| c.is_ascii() && (*c < ' ' || *c == '\u{7f}'))
    {
        return Err(InvalidUrl::new(format!(
            "Invalid non-printable ASCII character in URL, {c:?} at position {position}."
        )));
    }

    let (scheme, rest) = split_scheme(url);
    let (authority, rest) = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            (&after[..end], &after[end..])
        }
        None => ("", rest),
    };
    let path_end = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = &rest[..path_end];
    let mut tail = &rest[path_end..];
    let query = match tail.strip_prefix('?') {
        Some(after) => {
            let end = after.find('#').unwrap_or(after.len());
            tail = &after[end..];
            Some(&after[..end])
        }
        None => None,
    };
    let fragment = tail.strip_prefix('#');

    let (userinfo, host, port) = split_authority(authority);

    let parsed_scheme = scheme.to_ascii_lowercase();
    let parsed_userinfo = quote(userinfo, is_userinfo_safe);
    let parsed_host = encode_host(host)?;
    let parsed_port = normalize_port(port, scheme)?;

    let has_scheme = !parsed_scheme.is_empty();
    let has_authority =
        !parsed_userinfo.is_empty() || !parsed_host.is_empty() || parsed_port.is_some();
    // With an authority, the path is empty or starts with a slash.
    if has_authority && !path.is_empty() && !path.starts_with('/') {
        return Err(InvalidUrl::new(
            "For absolute URLs, path must be empty or begin with '/'",
        ));
    }
    if !has_scheme && !has_authority {
        if path.starts_with("//") {
            return Err(InvalidUrl::new(
                "Relative URLs cannot have a path starting with '//'",
            ));
        }
        if path.starts_with(':') {
            return Err(InvalidUrl::new(
                "Relative URLs cannot have a path starting with ':'",
            ));
        }
    }
    let path = if has_scheme || has_authority {
        normalize_path(path)
    } else {
        path.to_owned()
    };

    Ok(RequestUrl {
        scheme: parsed_scheme,
        userinfo: parsed_userinfo,
        host: parsed_host,
        port: parsed_port,
        path: quote(&path, is_path_safe),
        query: query.map(|text| quote(text, is_query_safe)),
        fragment: fragment.map(|text| quote(text, is_fragment_safe)),
    })
}

impl RequestUrl {
    /// `URL.netloc`: the host, in brackets for an IPv6 address, and the port when it is set.
    pub fn netloc(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        match self.port {
            Some(port) => format!("{host}:{port}"),
            None => host,
        }
    }

    /// `URL.raw_path`: the request target, which is the path (`/` when empty) and the query.
    pub fn raw_path(&self) -> String {
        let path = if self.path.is_empty() {
            "/"
        } else {
            &self.path
        };
        match &self.query {
            Some(query) => format!("{path}?{query}"),
            None => path.to_owned(),
        }
    }

    /// The `Authorization` value that `httpx` builds from the user and password in the address.
    pub fn basic_authorization(&self) -> Option<String> {
        let (user, password) = match self.userinfo.split_once(':') {
            Some((user, password)) => (user, password),
            None => (self.userinfo.as_str(), ""),
        };
        let (user, password) = (unquote(user), unquote(password));
        if user.is_empty() && password.is_empty() {
            return None;
        }
        let token = STANDARD.encode(format!("{user}:{password}"));
        Some(format!("Basic {token}"))
    }

    /// The address to connect to, as `scheme://netloc/raw_path`. The user and password stay
    /// out: they go in the `Authorization` header.
    pub fn connect_url(&self) -> Result<reqwest::Url, InvalidUrl> {
        if self.scheme.is_empty() {
            return Err(InvalidUrl::new(
                "Request URL is missing an 'http://' or 'https://' protocol.",
            ));
        }
        if self.scheme != "http" && self.scheme != "https" {
            return Err(InvalidUrl::new(format!(
                "Request URL has an unsupported protocol '{}://'.",
                self.scheme
            )));
        }
        if self.host.is_empty() {
            return Err(InvalidUrl::new("Request URL is missing a host."));
        }
        if self.port.is_some_and(|port| !(0..=65535).contains(&port)) {
            return Err(InvalidUrl::new("Request URL has a port out of range."));
        }
        // The `url` crate reads a backslash in a path as a slash, which would turn `/a\b` into
        // two segments. Python sends the backslash as it is, so here it stays one character of
        // one segment. The crate also writes `^` in a path and `'` in a query as `%5E` and
        // `%27`, where Python keeps them raw. A server decodes both forms to the same text.
        let raw = self.raw_path();
        let (path, query) = match raw.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (raw.as_str(), None),
        };
        let mut text = format!(
            "{}://{}{}",
            self.scheme,
            self.netloc(),
            path.replace('\\', "%5C")
        );
        if let Some(query) = query {
            text.push('?');
            text.push_str(query);
        }
        reqwest::Url::parse(&text).map_err(|error| InvalidUrl::new(error.to_string()))
    }
}

/// `(?:(?P<scheme>([a-zA-Z][a-zA-Z0-9+.-]*)?):)?`: a scheme is only taken when a colon follows.
fn split_scheme(url: &str) -> (&str, &str) {
    let bytes = url.as_bytes();
    let mut length = 0;
    if bytes.first().is_some_and(u8::is_ascii_alphabetic) {
        length = 1;
        while bytes
            .get(length)
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            length += 1;
        }
    }
    if bytes.get(length) == Some(&b':') {
        (&url[..length], &url[length + 1..])
    } else {
        ("", url)
    }
}

/// `(?:(?P<userinfo>.*)@)?(?P<host>(\[.*\]|[^:@]*)):?(?P<port>.*)?` as the backtracking
/// engine settles it: the user ends at the last `@`, a bracketed host ends at the last `]`,
/// any other host ends at the first `:`.
fn split_authority(authority: &str) -> (&str, &str, &str) {
    let (userinfo, rest) = match authority.rfind('@') {
        Some(at) => (&authority[..at], &authority[at + 1..]),
        None => ("", authority),
    };
    let closing = if rest.starts_with('[') {
        rest.rfind(']')
    } else {
        None
    };
    let host_end = match closing {
        Some(close) => close + 1,
        None => rest.find(':').unwrap_or(rest.len()),
    };
    let (host, after) = rest.split_at(host_end);
    let port = after.strip_prefix(':').unwrap_or(after);
    (userinfo, host, port)
}

fn encode_host(host: &str) -> Result<String, InvalidUrl> {
    if host.is_empty() {
        return Ok(String::new());
    }
    if is_ipv4_style(host) {
        if ipv4_from_str(host).is_none() {
            return Err(InvalidUrl::new(format!("Invalid IPv4 address: {host:?}")));
        }
        return Ok(host.to_owned());
    }
    if host.len() >= 2 && host.starts_with('[') && host.ends_with(']') {
        let inner = &host[1..host.len() - 1];
        if ipv6_from_str(inner).is_none() {
            return Err(InvalidUrl::new(format!("Invalid IPv6 address: {host:?}")));
        }
        return Ok(inner.to_owned());
    }
    if host.is_ascii() {
        return Ok(quote(&host.to_ascii_lowercase(), is_host_safe));
    }
    // The IDNA step goes through the URL parser of the HTTP client. It follows UTS 46, and
    // `httpx` follows IDNA 2008. The two give the same host for ordinary names.
    let lower = host.to_lowercase();
    reqwest::Url::parse(&format!("http://{lower}/"))
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .ok_or_else(|| InvalidUrl::new(format!("Invalid IDNA hostname: {host:?}")))
}

/// `^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$`.
fn is_ipv4_style(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn normalize_port(port: &str, scheme: &str) -> Result<Option<i64>, InvalidUrl> {
    if port.is_empty() {
        return Ok(None);
    }
    let value =
        python_int(port).ok_or_else(|| InvalidUrl::new(format!("Invalid port: {port:?}")))?;
    let default = match scheme {
        "ftp" => Some(21),
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        _ => None,
    };
    Ok((Some(value) != default).then_some(value))
}

/// `int(text)`: white space around, a sign, decimal digits of any script, single underscores
/// between digits. A value beyond the `i64` range is kept as the largest one.
fn python_int(text: &str) -> Option<i64> {
    let text = strip(text);
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let mut value: i128 = 0;
    let mut after_digit = false;
    for c in digits.chars() {
        if c == '_' {
            if !after_digit {
                return None;
            }
            after_digit = false;
            continue;
        }
        let digit = decimal_digit(c)?;
        value = value
            .saturating_mul(10)
            .saturating_add(i128::from(digit))
            .min(i128::from(i64::MAX));
        after_digit = true;
    }
    if !after_digit {
        return None;
    }
    let value = i64::try_from(value).unwrap_or(i64::MAX);
    Some(if negative { -value } else { value })
}

/// Drop `.` and `..` segments, as RFC 3986 section 5.2.4 does.
fn normalize_path(path: &str) -> String {
    if !path.contains('.') {
        return path.to_owned();
    }
    let components: Vec<&str> = path.split('/').collect();
    if !components.contains(&".") && !components.contains(&"..") {
        return path.to_owned();
    }
    let mut output: Vec<&str> = Vec::new();
    for component in components {
        match component {
            "." => {}
            ".." => {
                if !output.is_empty() && output != [""] {
                    output.pop();
                }
            }
            other => output.push(other),
        }
    }
    output.join("/")
}

fn is_unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~')
}

fn is_printable_ascii(c: char) -> bool {
    (' '..='~').contains(&c)
}

fn is_fragment_safe(c: char) -> bool {
    is_unreserved(c) || (is_printable_ascii(c) && !matches!(c, ' ' | '"' | '<' | '>' | '`'))
}

fn is_query_safe(c: char) -> bool {
    is_unreserved(c) || (is_printable_ascii(c) && !matches!(c, ' ' | '"' | '#' | '<' | '>'))
}

fn is_path_safe(c: char) -> bool {
    is_unreserved(c)
        || (is_printable_ascii(c)
            && !matches!(c, ' ' | '"' | '#' | '<' | '>' | '?' | '`' | '{' | '}'))
}

fn is_userinfo_safe(c: char) -> bool {
    is_unreserved(c)
        || (is_printable_ascii(c)
            && !matches!(
                c,
                ' ' | '"'
                    | '#'
                    | '<'
                    | '>'
                    | '?'
                    | '`'
                    | '{'
                    | '}'
                    | '/'
                    | ';'
                    | '='
                    | '@'
                    | '['
                    | '\\'
                    | ']'
                    | '^'
                    | '|'
            ))
}

fn is_host_safe(c: char) -> bool {
    is_unreserved(c) || SUB_DELIMS.contains(c) || WHATWG_HOST_SAFE.contains(c)
}

fn percent_encode(out: &mut String, c: char) {
    let mut buffer = [0; 4];
    for byte in c.encode_utf8(&mut buffer).bytes() {
        out.push_str(&format!("%{byte:02X}"));
    }
}

/// `quote(text, safe)` of `httpx`: every character outside the safe set becomes `%XX` of its
/// UTF-8 bytes, and an existing `%XX` sequence stays as it is.
fn quote(text: &str, is_safe: fn(char) -> bool) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices();
    while let Some((index, c)) = chars.next() {
        if c == '%'
            && bytes.get(index + 1).is_some_and(u8::is_ascii_hexdigit)
            && bytes.get(index + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            out.push_str(&text[index..index + 3]);
            chars.next();
            chars.next();
        } else if is_safe(c) {
            out.push(c);
        } else {
            percent_encode(&mut out, c);
        }
    }
    out
}

/// `urllib.parse.unquote`: a valid `%XX` becomes its byte, and the bytes are read as UTF-8
/// with U+FFFD for the bad ones.
fn unquote(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |offset: usize| {
            bytes
                .get(index + offset)
                .and_then(|b| char::from(*b).to_digit(16))
        };
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (hex(1), hex(2))
        {
            out.push(u8::try_from(high * 16 + low).unwrap_or_default());
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
