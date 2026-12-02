//! Cross-origin writes: which requests a page of another origin may not cause.
//!
//! This is `is_cross_origin_write` and its helpers in `web_ui_security.py`. A page on any web site
//! can make a browser send a form `POST` to `http://127.0.0.1:<port>`. CORS only decides whether
//! the page may read the answer, so the server refuses the write itself.

use crate::pycompat;

use super::urlsplit::urlsplit;

/// `GET` paths that read and clear state. A cross-site `<img src=...>` runs them as a form runs a
/// `POST`, so they count as writes.
pub const STATE_CONSUMING_GET_PATHS: [&str; 1] = ["/api/feedback"];

/// The origin of a VS Code webview. `re.compile(r"^vscode-webview://")` in the CORS list.
pub const VSCODE_WEBVIEW_PREFIX: &str = "vscode-webview://";

/// One entry of the allow-list: an origin or base URL, or a pattern that the whole origin starts
/// with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowedOrigin {
    Exact(String),
    Prefix(&'static str),
}

/// `_may_change_state`: does a request with this method and path run a handler that changes
/// state? `OPTIONS` is answered by CORS and never reaches a view. Every method but `GET` and `HEAD`
/// is a write. `GET` and `HEAD` count only for the state-consuming paths.
pub fn may_change_state(method: &str, path: &str) -> bool {
    let method = method.to_uppercase();
    if method == "OPTIONS" {
        return false;
    }
    !matches!(method.as_str(), "GET" | "HEAD") || STATE_CONSUMING_GET_PATHS.contains(&path)
}

/// `_origin_parts`: `(scheme, host[:port])` of an origin or base URL. The host is lower-cased and
/// the default port of the scheme dropped, so `http://Example.com:80` and `http://example.com`
/// compare equal. `null`, other schemes and unusable values give `None`.
pub fn origin_parts(value: &str) -> Option<(String, String)> {
    let split = urlsplit(pycompat::strip(value)).ok()?;
    let port = split.port().ok()?;
    let scheme = split.scheme.to_lowercase();
    let default_port: u16 = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let hostname = split.hostname().filter(|h| !h.is_empty())?;
    let mut host = hostname.to_lowercase();
    if host.contains(':') {
        host = format!("[{host}]");
    }
    match port {
        None => Some((scheme, host)),
        Some(p) if p == default_port => Some((scheme, host)),
        Some(p) => Some((scheme, format!("{host}:{p}"))),
    }
}

/// `_origin_is_allowed`: is `origin` the Web UI's own origin (the same authority as `host`) or in
/// the allow-list?
fn origin_is_allowed(origin: &str, host: &str, allowed: &[AllowedOrigin]) -> bool {
    let parts = origin_parts(origin);
    for entry in allowed {
        match entry {
            AllowedOrigin::Prefix(prefix) => {
                if origin.starts_with(prefix) {
                    return true;
                }
            }
            AllowedOrigin::Exact(url) => {
                if parts.is_some() && origin_parts(url) == parts {
                    return true;
                }
            }
        }
    }
    let Some((scheme, authority)) = parts else {
        return false;
    };
    origin_parts(&format!("{scheme}://{host}")).is_some_and(|(_, own)| own == authority)
}

/// `is_cross_origin_write`: should the request be refused because a page of another origin caused
/// it? In this order:
///
/// * `Sec-Fetch-Site: same-origin` or `none` is the browser's word (a page cannot set it) that the
///   request came from this very origin. It is allowed whatever a proxy did to `Host`.
/// * Neither `Origin` nor `Sec-Fetch-Site`: not a browser (the MCP server, curl). Allowed.
/// * `Sec-Fetch-Site` without `Origin`: a browser calls the request cross-site and gives nothing to
///   identify it by. Refused.
/// * Otherwise the `Origin` must be this server's own or in the allow-list. `null` is refused.
pub fn is_cross_origin_write(
    method: &str,
    origin: Option<&str>,
    fetch_site: Option<&str>,
    host: &str,
    allowed: &[AllowedOrigin],
    path: &str,
) -> bool {
    if !may_change_state(method, path) {
        return false;
    }
    let site = pycompat::strip(fetch_site.unwrap_or("")).to_lowercase();
    if site == "same-origin" || site == "none" {
        return false;
    }
    let origin = pycompat::strip(origin.unwrap_or(""));
    if origin.is_empty() {
        return !site.is_empty();
    }
    !origin_is_allowed(origin, host, allowed)
}

/// The allow-list for writes: the CORS origins of the Web UI and each usable `external_base_url`
/// (the command-line value and the one in the settings). Behind a proxy that rewrites `Host`, that
/// URL is the origin the browser uses.
pub fn allowed_write_origins(
    host: &str,
    port: u16,
    external_base_urls: &[&str],
) -> Vec<AllowedOrigin> {
    let mut allowed = vec![
        AllowedOrigin::Exact(format!("http://localhost:{port}")),
        AllowedOrigin::Exact(format!("http://127.0.0.1:{port}")),
        AllowedOrigin::Prefix(VSCODE_WEBVIEW_PREFIX),
    ];
    if !matches!(host, "127.0.0.1" | "localhost" | "::1") {
        allowed.push(AllowedOrigin::Exact(format!("http://{host}:{port}")));
    }
    for url in external_base_urls {
        if origin_parts(url).is_some() {
            allowed.push(AllowedOrigin::Exact((*url).to_owned()));
        }
    }
    allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(port: u16) -> Vec<AllowedOrigin> {
        allowed_write_origins("127.0.0.1", port, &[])
    }

    #[test]
    fn only_writes_and_the_feedback_read_change_state() {
        assert!(may_change_state("POST", "/api/submit"));
        assert!(may_change_state("delete", "/x"));
        assert!(!may_change_state("GET", "/api/tasks"));
        assert!(may_change_state("GET", "/api/feedback"));
        assert!(may_change_state("HEAD", "/api/feedback"));
        assert!(!may_change_state("OPTIONS", "/api/feedback"));
    }

    #[test]
    fn origins_compare_by_scheme_host_and_effective_port() {
        assert_eq!(
            origin_parts("HTTP://Example.COM:80"),
            Some(("http".into(), "example.com".into()))
        );
        assert_eq!(
            origin_parts("https://example.com:8443/path"),
            Some(("https".into(), "example.com:8443".into()))
        );
        assert_eq!(
            origin_parts("http://[::1]:8081"),
            Some(("http".into(), "[::1]:8081".into()))
        );
        assert_eq!(origin_parts("null"), None);
        assert_eq!(origin_parts("vscode-webview://abc"), None);
        assert_eq!(origin_parts("http://h:99999"), None);
    }

    #[test]
    fn the_browsers_own_word_and_missing_headers_decide_first() {
        let allowed = own(8081);
        let check = |origin: Option<&str>, site: Option<&str>| {
            is_cross_origin_write(
                "POST",
                origin,
                site,
                "127.0.0.1:8081",
                &allowed,
                "/api/submit",
            )
        };
        assert!(!check(None, None));
        assert!(!check(Some("http://evil.example"), Some("same-origin")));
        assert!(!check(None, Some("none")));
        assert!(check(None, Some("cross-site")));
        assert!(check(Some("http://evil.example"), None));
        assert!(check(Some("null"), None));
        assert!(!check(Some("http://127.0.0.1:8081"), None));
        assert!(!check(Some("http://localhost:8081"), Some("same-site")));
        assert!(!check(Some("vscode-webview://x"), None));
        assert!(!check(Some("http://127.0.0.1:8081"), Some("cross-site")));
    }

    #[test]
    fn the_origin_may_match_the_host_or_an_external_url() {
        let allowed = allowed_write_origins("0.0.0.0", 8081, &["https://ai.example.com", "nope"]);
        assert_eq!(allowed.len(), 5);
        let check = |origin: &str, host: &str| {
            is_cross_origin_write("POST", Some(origin), None, host, &allowed, "/x")
        };
        assert!(!check("https://ai.example.com", "127.0.0.1:8081"));
        assert!(!check("http://192.168.1.5:8081", "192.168.1.5:8081"));
        assert!(check("http://192.168.1.5:8081", "192.168.1.6:8081"));
        assert!(!check("http://0.0.0.0:8081", "x"));
    }
}
