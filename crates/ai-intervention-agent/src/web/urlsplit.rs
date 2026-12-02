//! The part of Python's `urllib.parse.urlsplit` that the request layer uses.
//!
//! The Host and Origin checks read the scheme, the host name and the port of a URL that an
//! operator or a browser wrote. The request target of the server (`environ`) reads the path and
//! the query as well. Python 3.13 refuses some of them with `ValueError`: a bracket that does not close, an
//! address in brackets that is no IPv6 address, a character that turns into `/` or `@` under
//! NFKC. The port to the same rules gives the same refusals.

use unicode_normalization::UnicodeNormalization;

use super::net::PyIp;

/// Python's `ValueError` from `urlsplit`, `SplitResult.port` and friends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueError;

/// The scheme, the network location, the path and the query of a URL. The fragment is cut off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitResult {
    pub scheme: String,
    pub netloc: String,
    pub path: String,
    pub query: String,
}

impl SplitResult {
    /// `(host name, port text)` as `_hostinfo` cuts them. The port is `None` when it is empty.
    fn hostinfo(&self) -> (&str, Option<&str>) {
        let hostinfo = self
            .netloc
            .rsplit_once('@')
            .map_or(self.netloc.as_str(), |(_, h)| h);
        let (hostname, port) = match hostinfo.split_once('[') {
            Some((_, bracketed)) => {
                let (hostname, after) = bracketed.split_once(']').unwrap_or((bracketed, ""));
                let port = after.split_once(':').map_or("", |(_, port)| port);
                (hostname, port)
            }
            None => hostinfo.split_once(':').unwrap_or((hostinfo, "")),
        };
        (hostname, (!port.is_empty()).then_some(port))
    }

    /// `.hostname`: lower-cased, except for the zone of a scoped IPv6 address. `None` if empty.
    pub fn hostname(&self) -> Option<String> {
        let (hostname, _) = self.hostinfo();
        if hostname.is_empty() {
            return None;
        }
        Some(match hostname.split_once('%') {
            Some((address, zone)) => format!("{}%{zone}", address.to_lowercase()),
            None => hostname.to_lowercase(),
        })
    }

    /// `.port`: `Ok(None)` when there is none, an error for anything but 0 to 65535 in ASCII
    /// digits.
    pub fn port(&self) -> Result<Option<u16>, ValueError> {
        let Some(text) = self.hostinfo().1 else {
            return Ok(None);
        };
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ValueError);
        }
        text.parse::<u16>().map(Some).map_err(|_| ValueError)
    }
}

/// `urlsplit(url)`.
pub fn urlsplit(url: &str) -> Result<SplitResult, ValueError> {
    // Leading control characters and spaces go, and so do tabs and line breaks anywhere.
    let cleaned: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut rest = cleaned.as_str();
    let mut scheme = String::new();
    if let Some(end) = rest.find(':') {
        let head = &rest[..end];
        let starts_with_letter = head.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
        let all_scheme_chars = head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if starts_with_letter && all_scheme_chars {
            scheme = head.to_ascii_lowercase();
            rest = &rest[end + 1..];
        }
    }
    let mut netloc = "";
    let mut tail = rest;
    if let Some(after) = rest.strip_prefix("//") {
        let delimiter = after.find(['/', '?', '#']).unwrap_or(after.len());
        netloc = &after[..delimiter];
        tail = &after[delimiter..];
        let opens = netloc.contains('[');
        let closes = netloc.contains(']');
        if opens != closes {
            return Err(ValueError);
        }
        if opens && closes {
            check_bracketed_netloc(netloc)?;
        }
    }
    check_netloc(netloc)?;
    let without_fragment = tail.split_once('#').map_or(tail, |(before, _)| before);
    let (path, query) = without_fragment
        .split_once('?')
        .unwrap_or((without_fragment, ""));
    Ok(SplitResult {
        scheme,
        netloc: netloc.to_owned(),
        path: path.to_owned(),
        query: query.to_owned(),
    })
}

/// `_check_bracketed_netloc`: what stands before and after the bracket, and what is inside.
fn check_bracketed_netloc(netloc: &str) -> Result<(), ValueError> {
    let hostname_and_port = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let hostname = match hostname_and_port.split_once('[') {
        Some((before, bracketed)) => {
            if !before.is_empty() {
                return Err(ValueError);
            }
            let (hostname, after) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            if !after.is_empty() && !after.starts_with(':') {
                return Err(ValueError);
            }
            hostname
        }
        None => hostname_and_port
            .split_once(':')
            .map_or(hostname_and_port, |(h, _)| h),
    };
    check_bracketed_host(hostname)
}

/// `_check_bracketed_host`: an IPv6 address or an IPvFuture literal.
fn check_bracketed_host(hostname: &str) -> Result<(), ValueError> {
    if let Some(tail) = hostname.strip_prefix(['v', 'V']) {
        let digits = tail.bytes().take_while(u8::is_ascii_hexdigit).count();
        let after = &tail[digits..];
        let valid = digits >= 1
            && after
                .strip_prefix('.')
                .is_some_and(|name| !name.is_empty() && !name.contains('\n'));
        return if valid { Ok(()) } else { Err(ValueError) };
    }
    match PyIp::parse(hostname) {
        Some(ip) if ip.is_v6() => Ok(()),
        _ => Err(ValueError),
    }
}

/// `_checknetloc`: a character that expands under NFKC must not bring in `/ ? # @ :`.
fn check_netloc(netloc: &str) -> Result<(), ValueError> {
    if netloc.is_empty() || netloc.is_ascii() {
        return Ok(());
    }
    let kept: String = netloc
        .chars()
        .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
        .collect();
    let normalized: String = kept.nfkc().collect();
    if kept == normalized {
        return Ok(());
    }
    if normalized.contains(['/', '?', '#', '@', ':']) {
        return Err(ValueError);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(url: &str) -> Option<String> {
        urlsplit(url).ok().and_then(|s| s.hostname())
    }

    #[test]
    fn scheme_and_host_are_cut_like_python() {
        let split = urlsplit("HTTPS://User@Example.COM:8443/path?q#f").expect("valid");
        assert_eq!(split.scheme, "https");
        assert_eq!(split.hostname().as_deref(), Some("example.com"));
        assert_eq!(split.port(), Ok(Some(8443)));
        assert_eq!(host("null"), None);
        assert_eq!(host("example.com:80"), None);
        assert_eq!(host("//example.com"), Some("example.com".into()));
        assert_eq!(host("  \thttp://a.b"), Some("a.b".into()));
    }

    #[test]
    fn path_and_query_are_cut_before_the_fragment() {
        let split = urlsplit("http://h/a/b?x=1?y#frag?z").expect("valid");
        assert_eq!(split.path, "/a/b");
        assert_eq!(split.query, "x=1?y");
        let split = urlsplit("//host/x").expect("valid");
        assert_eq!((split.netloc.as_str(), split.path.as_str()), ("host", "/x"));
        let split = urlsplit("/api/x?q").expect("valid");
        assert_eq!((split.netloc.as_str(), split.path.as_str()), ("", "/api/x"));
        assert_eq!(split.query, "q");
    }

    #[test]
    fn brackets_must_close_and_hold_ipv6() {
        assert_eq!(host("http://[::1]:80/"), Some("::1".into()));
        assert_eq!(
            host("http://[FE80::1%25Eth0]/"),
            Some("fe80::1%25Eth0".into())
        );
        assert!(urlsplit("http://[::1/").is_err());
        assert!(urlsplit("http://::1]/").is_err());
        assert!(urlsplit("http://[1.2.3.4]/").is_err());
        assert!(urlsplit("http://[v1.x]/").is_ok());
        assert!(urlsplit("http://[vz.x]/").is_err());
        assert!(urlsplit("http://x[::1]/").is_err());
        assert!(urlsplit("http://[::1]x/").is_err());
    }

    #[test]
    fn ports_are_ascii_digits_up_to_65535() {
        let port = |url: &str| urlsplit(url).expect("valid").port();
        assert_eq!(port("http://h"), Ok(None));
        assert_eq!(port("http://h:"), Ok(None));
        assert_eq!(port("http://h:0"), Ok(Some(0)));
        assert_eq!(port("http://h:65535"), Ok(Some(65535)));
        assert_eq!(port("http://h:65536"), Err(ValueError));
        assert_eq!(port("http://h:x"), Err(ValueError));
        assert_eq!(port("http://h:\u{0663}"), Err(ValueError));
    }

    #[test]
    fn nfkc_must_not_bring_in_delimiters() {
        assert!(urlsplit("http://a\u{2100}b/").is_err());
        assert!(urlsplit("http://a\u{ff20}b/").is_err());
        assert!(urlsplit("http://\u{ff21}b/").is_ok());
    }
}
