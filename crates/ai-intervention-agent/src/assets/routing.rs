//! The Flask URL map of the file routes.
//!
//! Flask finds the endpoint of a request on the decoded path. A `%2F` is a slash by then, and a
//! `%0A` is a newline. Axum matches the raw path instead, so the file routes cannot lean on it.
//! Each route hands its request to [`route`], which walks the same state machine Werkzeug builds
//! for these 13 rules: static parts first, then the converters, with a second try on the path
//! with merged slashes that ends in a 308 redirect.
//!
//! Only the rules of this slice are in the machine. No other rule of the Web UI has a converter
//! at the root, so the answer for these paths does not depend on the others.

use super::cache::percent_decode;

/// The view functions of `static.py`, the index view and Flask's builtin `static` endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// `/`
    Index,
    /// `/favicon.ico`
    Favicon,
    /// `/manifest.webmanifest`
    Manifest,
    /// `/notification-service-worker.js`
    ServiceWorker,
    /// `/offline.html`
    Offline,
    /// `/fonts/<filename>`
    Fonts,
    /// `/icons/<filename>`
    Icons,
    /// `/sounds/<filename>`
    Sounds,
    /// `/static/css/<filename>`
    Css,
    /// `/static/js/<filename>`
    Js,
    /// `/static/locales/<filename>`
    Locales,
    /// `/static/lottie/<filename>`
    Lottie,
    /// `/static/<path:filename>`, Flask's own endpoint.
    Static,
}

impl Endpoint {
    /// The endpoint name Flask gives the rule.
    pub fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Favicon => "favicon",
            Self::Manifest => "serve_webmanifest",
            Self::ServiceWorker => "serve_notification_service_worker",
            Self::Offline => "serve_offline_html",
            Self::Fonts => "serve_fonts",
            Self::Icons => "serve_icons",
            Self::Sounds => "serve_sounds",
            Self::Css => "serve_css",
            Self::Js => "serve_js",
            Self::Locales => "serve_locales",
            Self::Lottie => "serve_lottie",
            Self::Static => "static",
        }
    }
}

/// What the URL map makes of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Routed {
    /// A rule matches. `filename` is the converter value, or empty for a rule without one.
    Found {
        endpoint: Endpoint,
        filename: String,
    },
    /// The path matches once its doubled slashes are merged. Flask answers 308 to this path.
    Redirect { path: String },
    /// No rule has this path.
    NotFound,
    /// Rules have this path, but none takes the method.
    MethodNotAllowed,
}

#[derive(Clone, Copy)]
enum Converter {
    /// `<filename>`: one segment, at least one character.
    Segment,
    /// `<path:filename>`: everything that is left.
    Path,
}

impl Converter {
    fn accepts(self, text: &str) -> bool {
        match self {
            Self::Segment => !text.is_empty() && !text.contains('/'),
            // The pattern is `[^/].*?\Z` and a dot does not match a newline.
            Self::Path => {
                let mut chars = text.chars();
                chars.next().is_some_and(|first| first != '/') && !chars.any(|c| c == '\n')
            }
        }
    }
}

struct State {
    rules: &'static [Endpoint],
    statics: &'static [(&'static str, &'static State)],
    dynamic: &'static [(Converter, &'static State)],
}

macro_rules! leaf {
    ($rule:ident) => {
        State {
            rules: &[Endpoint::$rule],
            statics: &[],
            dynamic: &[],
        }
    };
}

/// A directory with one converter below it.
macro_rules! directory {
    ($file:ident) => {
        State {
            rules: &[],
            statics: &[],
            dynamic: &[(Converter::Segment, &$file)],
        }
    };
}

static INDEX: State = leaf!(Index);
static FAVICON: State = leaf!(Favicon);
static MANIFEST: State = leaf!(Manifest);
static SERVICE_WORKER: State = leaf!(ServiceWorker);
static OFFLINE: State = leaf!(Offline);
static FONTS_FILE: State = leaf!(Fonts);
static ICONS_FILE: State = leaf!(Icons);
static SOUNDS_FILE: State = leaf!(Sounds);
static CSS_FILE: State = leaf!(Css);
static JS_FILE: State = leaf!(Js);
static LOCALES_FILE: State = leaf!(Locales);
static LOTTIE_FILE: State = leaf!(Lottie);
static STATIC_FILE: State = leaf!(Static);

static FONTS: State = directory!(FONTS_FILE);
static ICONS: State = directory!(ICONS_FILE);
static SOUNDS: State = directory!(SOUNDS_FILE);
static CSS: State = directory!(CSS_FILE);
static JS: State = directory!(JS_FILE);
static LOCALES: State = directory!(LOCALES_FILE);
static LOTTIE: State = directory!(LOTTIE_FILE);
static STATIC_DIR: State = State {
    rules: &[],
    statics: &[
        ("css", &CSS),
        ("js", &JS),
        ("locales", &LOCALES),
        ("lottie", &LOTTIE),
    ],
    dynamic: &[(Converter::Path, &STATIC_FILE)],
};

/// The state after the leading slash. The domain part of every rule is empty and is skipped.
static AFTER_SLASH: State = State {
    rules: &[],
    statics: &[
        ("", &INDEX),
        ("favicon.ico", &FAVICON),
        ("manifest.webmanifest", &MANIFEST),
        ("notification-service-worker.js", &SERVICE_WORKER),
        ("offline.html", &OFFLINE),
        ("fonts", &FONTS),
        ("icons", &ICONS),
        ("sounds", &SOUNDS),
        ("static", &STATIC_DIR),
    ],
    dynamic: &[],
};

#[derive(Default)]
struct Walk {
    /// The method is one of GET, HEAD and OPTIONS.
    method_ok: bool,
    /// A rule had the path but not the method.
    mismatch: bool,
}

fn walk(
    state: &State,
    parts: &[&str],
    context: &mut Walk,
    values: &mut Vec<String>,
) -> Option<(Endpoint, String)> {
    let Some((part, rest)) = parts.split_first() else {
        for &rule in state.rules {
            if context.method_ok {
                return Some((rule, values.first().cloned().unwrap_or_default()));
            }
            context.mismatch = true;
        }
        return None;
    };
    if let Some((_, next)) = state.statics.iter().find(|(name, _)| name == part)
        && let Some(found) = walk(next, rest, context, values)
    {
        return Some(found);
    }
    for (converter, next) in state.dynamic {
        let (target, remaining): (String, &[&str]) = match converter {
            Converter::Segment => ((*part).to_owned(), rest),
            // A converter that matches slashes takes every part that is left.
            Converter::Path => (parts.join("/"), &[]),
        };
        if !converter.accepts(&target) {
            continue;
        }
        values.push(target);
        if let Some(found) = walk(next, remaining, context, values) {
            return Some(found);
        }
        values.pop();
    }
    None
}

fn attempt(path: &str, context: &mut Walk) -> Option<(Endpoint, String)> {
    // The first piece is the empty text before the leading slash, which the state stands for.
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    let mut values = Vec::new();
    walk(&AFTER_SLASH, &parts, context, &mut values)
}

/// `re.sub("/{2,}", "/", path)`: every run of slashes becomes one slash.
fn merge_slashes(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut previous_was_slash = false;
    for c in path.chars() {
        if c == '/' && previous_was_slash {
            continue;
        }
        previous_was_slash = c == '/';
        out.push(c);
    }
    out
}

/// `MapAdapter.match`: the endpoint of the decoded `path_info`.
///
/// `method_ok` says whether the method is GET, HEAD or OPTIONS. Flask adds the last two to every
/// rule, and no rule here takes another method.
pub fn route(path_info: &str, method_ok: bool) -> Routed {
    let mut context = Walk {
        method_ok,
        mismatch: false,
    };
    // An empty path matches nothing. Werkzeug redirects it to the root when the method fits the
    // root rule, and answers 404 when it does not.
    if path_info.is_empty() {
        return if method_ok {
            Routed::Redirect {
                path: "/".to_owned(),
            }
        } else {
            Routed::NotFound
        };
    }
    // Any number of leading slashes count as one.
    let path = format!("/{}", path_info.trim_start_matches('/'));
    if let Some((endpoint, filename)) = attempt(&path, &mut context) {
        return Routed::Found { endpoint, filename };
    }
    let merged = merge_slashes(&path);
    if attempt(&merged, &mut context).is_some() {
        return Routed::Redirect { path: merged };
    }
    if context.mismatch {
        Routed::MethodNotAllowed
    } else {
        Routed::NotFound
    }
}

/// `urllib.parse.unquote(path)`: percent escapes become bytes and the bytes are read as UTF-8,
/// with U+FFFD for what is not.
pub fn unquote(raw: &str) -> String {
    String::from_utf8_lossy(&percent_decode(raw.as_bytes())).into_owned()
}

/// `PATH_INFO` as the Werkzeug development server builds it from the path of a request target.
///
/// `urlsplit` reads `//name/rest` as a host `name` and a path `/rest`. The server puts the host
/// back in front of the path, so a leading `//` shrinks to one slash. A target with three or
/// more leading slashes loses its first two. The result is unquoted.
pub fn path_info(raw_path: &str) -> String {
    let path = match raw_path.strip_prefix("//") {
        Some(rest) => {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let (netloc, path) = rest.split_at(end);
            if netloc.is_empty() {
                path.to_owned()
            } else {
                format!("/{netloc}{path}")
            }
        }
        None => raw_path.to_owned(),
    };
    unquote(&path)
}

/// `urllib.parse.quote(text, safe=safe)`: the UTF-8 bytes of every character outside the letters,
/// digits, `_.-~` and `safe`, as `%XX`.
pub fn quote(text: &str, safe: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(byte, b'_' | b'.' | b'-' | b'~')
            || (byte.is_ascii() && safe.as_bytes().contains(&byte));
        if keep {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The absolute URL Werkzeug redirects to, and the same URL as the `Location` header carries it.
///
/// The URL is built from the `Host` header of the request. The server name is that header in
/// lower case, without `:80`. The path is quoted. The query string is appended as it came. The
/// header value then passes `iri_to_uri`, which quotes the query again where it holds bytes that
/// a URL may not.
pub fn redirect_location(
    host_header: Option<&str>,
    fallback_host: &str,
    path: &str,
    query: &str,
) -> (String, String) {
    let host = host_header.unwrap_or(fallback_host).to_lowercase();
    let host = host.strip_suffix(":80").unwrap_or(&host);
    let quoted = quote(path, "!$&'()*+,/:;=@");
    let mut url = format!("http://{host}/{}", quoted.trim_start_matches('/'));
    if !query.is_empty() {
        url.push('?');
        url.push_str(query);
    }
    // The path is quoted already, and `iri_to_uri` leaves a percent escape alone.
    let mut header = format!("http://{host}/{}", quoted.trim_start_matches('/'));
    if !query.is_empty() {
        header.push('?');
        header.push_str(&quote(query, "%!$&'()*+,/:;=?@"));
    }
    (url, header)
}

/// markupsafe's `escape`.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\'' => out.push_str("&#39;"),
            '"' => out.push_str("&#34;"),
            other => out.push(other),
        }
    }
    out
}

/// The body of `werkzeug.utils.redirect`.
pub fn redirect_page(location: &str) -> String {
    let location = escape_html(location);
    format!(
        "<!doctype html>\n<html lang=en>\n<title>Redirecting...</title>\n<h1>Redirecting...</h1>\n\
         <p>You should be redirected automatically to the target URL: \
         <a href=\"{location}\">{location}</a>. If not, click the link.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str) -> (Endpoint, String) {
        match route(path, true) {
            Routed::Found { endpoint, filename } => (endpoint, filename),
            other => panic!("{path:?} gave {other:?}"),
        }
    }

    #[test]
    fn every_rule_is_found() {
        assert_eq!(found("/"), (Endpoint::Index, String::new()));
        assert_eq!(found("/favicon.ico"), (Endpoint::Favicon, String::new()));
        assert_eq!(found("/manifest.webmanifest").0, Endpoint::Manifest);
        assert_eq!(
            found("/notification-service-worker.js").0,
            Endpoint::ServiceWorker
        );
        assert_eq!(found("/offline.html").0, Endpoint::Offline);
        assert_eq!(found("/fonts/a.woff2"), (Endpoint::Fonts, "a.woff2".into()));
        assert_eq!(
            found("/icons/icon.svg"),
            (Endpoint::Icons, "icon.svg".into())
        );
        assert_eq!(
            found("/sounds/deng.wav"),
            (Endpoint::Sounds, "deng.wav".into())
        );
        assert_eq!(
            found("/static/css/main.css"),
            (Endpoint::Css, "main.css".into())
        );
        assert_eq!(found("/static/js/app.js"), (Endpoint::Js, "app.js".into()));
        assert_eq!(
            found("/static/locales/en.json"),
            (Endpoint::Locales, "en.json".into())
        );
        assert_eq!(
            found("/static/lottie/x.json"),
            (Endpoint::Lottie, "x.json".into())
        );
    }

    #[test]
    fn the_builtin_static_endpoint_takes_the_rest() {
        assert_eq!(
            found("/static/other.txt"),
            (Endpoint::Static, "other.txt".into())
        );
        assert_eq!(
            found("/static/js/input/tex/extensions/ams.js"),
            (Endpoint::Static, "js/input/tex/extensions/ams.js".into())
        );
        assert_eq!(
            found("/static/locales/_pseudo/pseudo.json"),
            (Endpoint::Static, "locales/_pseudo/pseudo.json".into())
        );
        // A trailing slash after a file name falls through to the builtin endpoint.
        assert_eq!(
            found("/static/css/main.css/"),
            (Endpoint::Static, "css/main.css/".into())
        );
        assert_eq!(found("/static/css/"), (Endpoint::Static, "css/".into()));
        assert_eq!(found("/static/css"), (Endpoint::Static, "css".into()));
    }

    #[test]
    fn nothing_matches_an_empty_or_unknown_path() {
        assert_eq!(route("/static/", true), Routed::NotFound);
        assert_eq!(route("/static", true), Routed::NotFound);
        assert_eq!(route("/fonts/", true), Routed::NotFound);
        assert_eq!(route("/fonts/a/b.woff", true), Routed::NotFound);
        assert_eq!(route("/offline.html/", true), Routed::NotFound);
        assert_eq!(route("/nowhere", true), Routed::NotFound);
    }

    #[test]
    fn a_newline_stops_the_path_converter_but_not_the_segment_converter() {
        assert_eq!(route("/static/a\nb.css", true), Routed::NotFound);
        assert_eq!(found("/fonts/a\nb.woff").0, Endpoint::Fonts);
        // The first character of a path value may be a newline, because `[^/]` matches it.
        assert_eq!(found("/static/\n"), (Endpoint::Static, "\n".into()));
    }

    #[test]
    fn doubled_slashes_redirect_to_the_merged_path() {
        assert_eq!(
            route("/static//css/main.css", true),
            Routed::Redirect {
                path: "/static/css/main.css".into()
            }
        );
        assert_eq!(
            route("/fonts//a.woff2", true),
            Routed::Redirect {
                path: "/fonts/a.woff2".into()
            }
        );
        // The builtin endpoint takes a doubled slash inside its path, so there is no redirect.
        assert_eq!(
            found("/static/css//main.css"),
            (Endpoint::Static, "css//main.css".into())
        );
        assert_eq!(
            route("/offline.html//", true),
            Routed::NotFound,
            "the merged path has a trailing slash, which no rule takes"
        );
        // A run of any length becomes one slash.
        assert_eq!(
            route("/static////css/main.css", true),
            Routed::Redirect {
                path: "/static/css/main.css".into()
            }
        );
    }

    #[test]
    fn leading_slashes_count_as_one() {
        assert_eq!(found("//offline.html").0, Endpoint::Offline);
        assert_eq!(found("////static/css/main.css").0, Endpoint::Css);
        assert_eq!(found("//").0, Endpoint::Index);
    }

    #[test]
    fn a_method_without_a_rule_is_not_allowed() {
        assert_eq!(route("/offline.html", false), Routed::MethodNotAllowed);
        assert_eq!(
            route("/static/css/main.css", false),
            Routed::MethodNotAllowed
        );
        assert_eq!(route("/static/x", false), Routed::MethodNotAllowed);
        assert_eq!(route("/", false), Routed::MethodNotAllowed);
        assert_eq!(route("/nowhere", false), Routed::NotFound);
        // The merged path would match, but the method does not, so there is no redirect.
        assert_eq!(
            route("/static//css/main.css", false),
            Routed::MethodNotAllowed
        );
    }

    #[test]
    fn a_run_of_slashes_merges_into_one() {
        assert_eq!(merge_slashes("/a//b"), "/a/b");
        assert_eq!(merge_slashes("/a///b"), "/a/b");
        assert_eq!(merge_slashes("/a////b///c"), "/a/b/c");
        assert_eq!(merge_slashes("//"), "/");
        assert_eq!(merge_slashes("/a//"), "/a/");
        assert_eq!(merge_slashes("/a"), "/a");
    }

    #[test]
    fn quoting_matches_urllib() {
        assert_eq!(quote("/a b/c", "/"), "/a%20b/c");
        assert_eq!(quote("噔", ""), "%E5%99%94");
        assert_eq!(quote("100%", ""), "100%25");
        assert_eq!(quote("100%", "%"), "100%");
        assert_eq!(quote("a_b.c-d~e", ""), "a_b.c-d~e");
        assert_eq!(quote("a'b", "'"), "a'b");
        assert_eq!(quote("a'b", ""), "a%27b");
    }

    #[test]
    fn unquoting_decodes_utf8_with_replacement() {
        assert_eq!(unquote("/a%2Fb"), "/a/b");
        assert_eq!(unquote("/%E5%99%94"), "/噔");
        assert_eq!(unquote("/%FF"), "/\u{fffd}");
        assert_eq!(unquote("/%zz"), "/%zz");
    }

    #[test]
    fn the_development_server_puts_a_leading_host_back() {
        assert_eq!(path_info("/static/css/main.css"), "/static/css/main.css");
        assert_eq!(path_info("//static/css/main.css"), "/static/css/main.css");
        assert_eq!(path_info("//static"), "/static");
        assert_eq!(path_info("///static/x"), "/static/x");
        assert_eq!(path_info("////static/x"), "//static/x");
        assert_eq!(path_info("//"), "");
        assert_eq!(path_info("/"), "/");
        assert_eq!(path_info("/%73tatic/x"), "/static/x");
        assert_eq!(path_info("//%73tatic/x"), "/static/x");
    }

    #[test]
    fn the_redirect_location_follows_werkzeug() {
        let (url, header) =
            redirect_location(Some("Example.COM:80"), "x", "/static/css/main.css", "v=1");
        assert_eq!(url, "http://example.com/static/css/main.css?v=1");
        assert_eq!(header, url);
        let (url, header) = redirect_location(None, "127.0.0.1:8080", "/a b/噔", "x=\"1\"");
        assert_eq!(url, "http://127.0.0.1:8080/a%20b/%E5%99%94?x=\"1\"");
        assert_eq!(header, "http://127.0.0.1:8080/a%20b/%E5%99%94?x=%221%22");
    }

    #[test]
    fn the_redirect_page_escapes_the_location() {
        let page = redirect_page("http://h/a?x='1'&y=\"2\"");
        assert!(page.contains("href=\"http://h/a?x=&#39;1&#39;&amp;y=&#34;2&#34;\""));
        assert!(page.starts_with("<!doctype html>\n<html lang=en>\n<title>Redirecting...</title>"));
        assert!(page.ends_with("If not, click the link.\n"));
    }
}
