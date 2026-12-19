//! The file routes and the two pages, served from the embedded copy.
//!
//! The first two tests sweep every shipped file. One replays the answers that the Python server
//! gave for each file under several `Accept-Encoding` headers
//! (`contract/vectors/assets_files.json.gz`). The other compares the bytes with the files on disk.
//! The rest check one rule each: errors, methods, redirects, conditional requests and ranges.
//!
//! The vector was recorded before the cutover took the page scripts out of the package. It stays
//! as it was recorded. The replay skips the files that are gone and does not ask for the bytes of
//! `mathjax-loader`, which the cutover cut down to its config and its typeset hook, or of the
//! service worker, which keeps the animation of the offline page since 2.0.1. The animation is a
//! file that the vector has never seen, so `the_animation_of_the_offline_page_is_served_like_the_other_animations`
//! asks about it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::PathBuf;

use ai_intervention_agent::assets::embedded::Root;
use ai_intervention_agent::assets::routing;
use ai_intervention_agent::config::Config;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::vectors;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

mod page_build;

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    /// The tokens of every `Vary` header, sorted.
    fn vary(&self) -> Vec<String> {
        let mut tokens: Vec<String> = self
            .headers
            .get_all("vary")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(|token| token.trim().to_owned())
            .filter(|token| !token.is_empty())
            .collect();
        tokens.sort();
        tokens
    }

    /// The body with its `Content-Encoding` undone.
    fn decoded(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let body = self.body.as_slice();
        match self.header("content-encoding") {
            Some("gzip") => {
                flate2::read::GzDecoder::new(body)
                    .read_to_end(&mut out)
                    .expect("gzip");
            }
            Some("deflate") => {
                flate2::read::ZlibDecoder::new(body)
                    .read_to_end(&mut out)
                    .expect("deflate");
            }
            Some("br") => {
                brotli::Decompressor::new(body, 4096)
                    .read_to_end(&mut out)
                    .expect("br");
            }
            Some("zstd") => {
                ruzstd::decoding::StreamingDecoder::new(body)
                    .expect("zstd header")
                    .read_to_end(&mut out)
                    .expect("zstd");
            }
            Some(other) => panic!("unknown content encoding {other}"),
            None => out.extend_from_slice(body),
        }
        out
    }
}

fn app() -> Router {
    // The main page needs a build of the WebAssembly page, so the server gets the small one.
    let settings = WebSettings {
        wasm_ui: page_build::ui(),
        ..WebSettings::default()
    };
    let state = AppState::for_tests_with_settings("127.0.0.1", 18765, Config::default(), settings);
    web::app(state)
}

async fn send(app: &Router, method: &str, target: &str, headers: &[(&str, &str)]) -> Reply {
    let mut request = Request::builder().method(method).uri(target);
    if !headers.iter().any(|(name, _)| *name == "host") {
        request = request.header("host", "127.0.0.1:18765");
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let (parts, body) = response.into_parts();
    Reply {
        status: parts.status,
        headers: parts.headers,
        body: to_bytes(body, usize::MAX).await.expect("body").to_vec(),
    }
}

async fn get(app: &Router, target: &str) -> Reply {
    send(app, "GET", target, &[]).await
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

/// The headers that the recorder stores by value.
const RECORDED_HEADERS: [&str; 8] = [
    "content-type",
    "content-encoding",
    "content-disposition",
    "cache-control",
    "accept-ranges",
    "service-worker-allowed",
    "pragma",
    "expires",
];

/// The scripts that the cutover removed from the package. The vector has what Python answered for
/// each of them, in every spelling (`.js`, `.min.js`, and the `.br` and `.gz` copies).
const REMOVED_SCRIPTS: [&str; 17] = [
    "app",
    "multi_task",
    "settings-manager",
    "image-upload",
    "notification-manager",
    "i18n",
    "theme",
    "keyboard-shortcuts",
    "dom-security",
    "validation-utils",
    "feedback_textarea_height",
    "feedback_options_dock",
    "feedback_char_counter",
    "feedback_drafts",
    "ios_a2hs_hint",
    "feedback_submit_mode",
    "keyboard_shortcut_help",
];

/// The scripts whose text the cutover cut. The vector has the length and checksum of the whole
/// file, so only the headers are compared for these.
const CUT_SCRIPTS: [&str; 1] = ["mathjax-loader"];

/// The script whose text changed on purpose since the vector was recorded. The offline page has a
/// new look, and the worker keeps the animation of that page next to it (`OFFLINE_ASSET_URLS`)
/// under the cache name `aiia-offline-v11`. The vector has the size and the checksum of the oracle's
/// file, so the replay compares only the headers of the worker, in every spelling.
/// `the_compressed_copies_of_the_worker_decode_to_its_text` and
/// `the_offline_page_the_worker_and_the_files_name_the_same_animation` look at what the files hold.
const CHANGED_WORKER: &str = "notification-service-worker";
const CACHE_NAME: &str = "aiia-offline-v11";
const OFFLINE_ANIMATION: &str = "/static/lottie/overview.json";

/// The files that the package gained after the vector was recorded: the animation of the offline
/// page and its two compressed copies. The vector has no answer for them. The `.json` file is
/// served like any animation; the compressed copies are not routes of their own.
const ADDED_FILES: [&str; 3] = [
    "/static/lottie/overview.json",
    "/static/lottie/overview.json.br",
    "/static/lottie/overview.json.gz",
];

/// The part of the file name before its first dot, for a URL that names a file right below
/// `/static/js/`.
fn script_stem(url: &str) -> Option<&str> {
    let name = url.strip_prefix("/static/js/")?;
    if name.contains('/') {
        return None;
    }
    name.split('.').next()
}

#[tokio::test]
async fn every_shipped_file_answers_as_python_does() {
    let data = vectors::load("assets_files").expect("load vectors");
    let app = app();
    let mut failures = Vec::new();
    let cases = data["cases"].as_array().expect("cases");
    assert!(cases.len() > 3000, "{} cases", cases.len());
    let mut skipped = 0;
    for case in cases {
        let url = case[0].as_str().expect("url");
        let stem = script_stem(url);
        if stem.is_some_and(|stem| REMOVED_SCRIPTS.contains(&stem)) {
            skipped += 1;
            continue;
        }
        // The vector has the bytes of the oracle's worker, in every spelling, and the worker is a
        // new text. Only its headers are compared here, and
        // `the_compressed_copies_of_the_worker_decode_to_its_text` looks at what the files hold.
        let path = url.split('?').next().unwrap_or(url);
        let is_worker = stem == Some(CHANGED_WORKER) || path == "/notification-service-worker.js";
        let bytes_changed = is_worker || stem.is_some_and(|stem| CUT_SCRIPTS.contains(&stem));
        let accept = case[1].as_str().expect("accept");
        let headers: Vec<(&str, &str)> = if accept.is_empty() {
            Vec::new()
        } else {
            vec![("accept-encoding", accept)]
        };
        let reply = send(&app, "GET", url, &headers).await;
        let mut wrong = Vec::new();
        if i64::from(reply.status.as_u16()) != case[2].as_i64().expect("status") {
            wrong.push(format!("status {}", reply.status));
        }
        let recorded = case[3].as_object().expect("headers");
        if reply.status == StatusCode::NOT_FOUND {
            // The page of a 404 belongs to the web core. The cache header of the prefix is checked.
            let want = recorded.get("cache-control").and_then(Value::as_str);
            if reply.header("cache-control") != want {
                wrong.push(format!("cache-control {:?}", reply.header("cache-control")));
            }
            if !wrong.is_empty() {
                failures.push(format!("{url} [{accept}]: {}", wrong.join(", ")));
            }
            continue;
        }
        for name in RECORDED_HEADERS {
            let want = recorded.get(name).and_then(Value::as_str);
            if reply.header(name) != want {
                wrong.push(format!("{name}: {:?} not {want:?}", reply.header(name)));
            }
        }
        let want_vary: Vec<String> = case[4]
            .as_array()
            .expect("vary")
            .iter()
            .filter_map(|token| token.as_str().map(str::to_owned))
            .collect();
        if reply.vary() != want_vary {
            wrong.push(format!("vary {:?} not {want_vary:?}", reply.vary()));
        }
        if reply.headers.contains_key("etag") != case[5].as_bool().expect("etag") {
            wrong.push("etag presence".to_owned());
        }
        if reply.headers.contains_key("last-modified") != case[6].as_bool().expect("modified") {
            wrong.push("last-modified presence".to_owned());
        }
        let body = reply.decoded();
        if bytes_changed {
            // Only the length and the checksum differ. The cut file and the worker have a test of
            // their own.
        } else if body.len() as u64 != case[7].as_u64().expect("size") {
            wrong.push(format!("decoded size {}", body.len()));
        } else if u64::from(crc32(&body)) != case[8].as_u64().expect("crc") {
            wrong.push("decoded bytes".to_owned());
        }
        if !wrong.is_empty() {
            failures.push(format!("{url} [{accept}]: {}", wrong.join(", ")));
        }
    }
    assert!(
        skipped > 1000 && cases.len() - skipped > 2000,
        "{skipped} of {} cases skipped",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "{} of {} answers differ from Python. First ones:\n{}",
        failures.len(),
        cases.len(),
        failures
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The URL prefix of a directory.
fn prefix(root: Root) -> &'static str {
    match root {
        Root::Static => "/static/",
        Root::Icons => "/icons/",
        Root::Sounds => "/sounds/",
        Root::Templates => unreachable!("no route serves the templates"),
    }
}

fn package() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src/ai_intervention_agent")
}

/// The file whose bytes a request for `path` returns. The CSS and JavaScript routes send the
/// `.min` file when there is one.
fn served_from_disk(root: Root, path: &str) -> PathBuf {
    let base = package().join(root.dir());
    if root == Root::Static {
        for (directory, extension) in [("css/", ".css"), ("js/", ".js")] {
            if let Some(name) = path.strip_prefix(directory)
                && !name.contains('/')
                && !name.contains(&format!(".min{extension}"))
            {
                let minified = format!("{}.min{extension}", name.replace(extension, ""));
                let candidate = base.join(directory).join(&minified);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    base.join(path)
}

#[tokio::test]
async fn every_shipped_file_is_served_with_the_bytes_on_disk() {
    let data = vectors::load("assets_files").expect("load vectors");
    let recorded: BTreeSet<&str> = data["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .filter(|case| case[1].as_str() == Some(""))
        .filter_map(|case| case[0].as_str())
        .collect();
    let app = app();
    let mut checked = 0;
    for root in [Root::Static, Root::Icons, Root::Sounds] {
        for path in root.paths() {
            let url = format!("{}{}", prefix(root), routing::quote(&path, "/"));
            let added = ADDED_FILES.contains(&url.as_str());
            assert!(
                added || recorded.contains(url.as_str()),
                "{url} is not in the vectors"
            );
            let reply = get(&app, &url).await;
            let recorded_status = if added {
                // Like the other animations: the route serves `.json` and nothing else.
                Some(if url.ends_with(".json") { 200 } else { 404 })
            } else {
                data["cases"]
                    .as_array()
                    .expect("cases")
                    .iter()
                    .find(|case| case[0] == url.as_str() && case[1] == "")
                    .map(|case| case[2].as_u64().expect("status"))
            };
            if recorded_status == Some(404) {
                // The locale and animation routes only serve `.json`.
                assert_eq!(reply.status, StatusCode::NOT_FOUND, "{url}");
                assert!(
                    path.starts_with("locales/") || path.starts_with("lottie/"),
                    "{url}"
                );
                continue;
            }
            assert_eq!(reply.status, StatusCode::OK, "{url}");
            let on_disk = std::fs::read(served_from_disk(root, &path)).expect("read file");
            assert!(reply.body == on_disk, "{url} differs from the file on disk");
            checked += 1;
        }
    }
    assert!(checked > 200, "{checked} files checked");
}

/// The text of a script without any white space, so that the readable file and its minified copy
/// can be asked the same question.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

/// What is left of `mathjax-loader.js`: the MathJax configuration and the typeset hook, which the
/// WebAssembly page leaves to JavaScript. The helpers that wrapped formulas and loaded MathJax
/// (`protectMathDelimiters`, `loadMathJaxIfNeeded` and the rest) moved into the page.
#[tokio::test]
async fn the_cut_loader_keeps_the_config_and_the_typeset_hook() {
    let readable = Root::Static
        .get("js/mathjax-loader.js")
        .expect("the readable script is embedded");
    let readable = readable.text().expect("the script is UTF-8");
    assert_eq!(readable.lines().count(), 68);
    let app = app();
    let reply = get(&app, "/static/js/mathjax-loader.js").await;
    assert_eq!(reply.status, StatusCode::OK);
    let served = String::from_utf8(reply.decoded()).expect("the script is UTF-8");
    for (which, text) in [("readable", readable), ("served", served.as_str())] {
        let text = squeezed(text);
        for kept in [
            "window.MathJax={",
            "autoload:{html:[],bbox:[]}",
            "require:{allow:{html:false,bbox:false}}",
            "typeset:false",
            "window._mathJaxLoading=false",
            "window._mathJaxLoaded=false",
            "window._mathJaxPendingElements=[]",
            "window._mathJaxTypeset=function",
        ] {
            assert!(text.contains(kept), "the {which} loader lost `{kept}`");
        }
        for gone in [
            "protectMathDelimiters",
            "restoreMathDelimiters",
            "loadMathJaxIfNeeded",
        ] {
            assert!(!text.contains(gone), "the {which} loader still has {gone}");
        }
    }
}

/// The vector has the bytes of the oracle's worker, and the worker has changed since (it keeps the
/// animation of the offline page), so the replay compares only its headers. This test asks what the
/// vector cannot: the worker names the cache and the file, and each compressed copy decodes to the
/// file that it belongs to.
#[test]
fn the_compressed_copies_of_the_worker_decode_to_its_text() {
    for name in [
        "js/notification-service-worker",
        "js/notification-service-worker.min",
    ] {
        let plain = Root::Static
            .get(&format!("{name}.js"))
            .expect("the worker is embedded");
        let text = plain.text().expect("the worker is UTF-8");
        assert!(
            text.contains(CACHE_NAME),
            "{name}.js does not name {CACHE_NAME}"
        );
        assert!(
            text.contains(OFFLINE_ANIMATION),
            "{name}.js does not keep {OFFLINE_ANIMATION}"
        );
        let br = Root::Static
            .get(&format!("{name}.js.br"))
            .expect("the .br copy is embedded");
        let mut from_br = Vec::new();
        brotli::Decompressor::new(&br.data[..], 4096)
            .read_to_end(&mut from_br)
            .expect("br");
        assert!(
            from_br == plain.data.as_ref(),
            "{name}.js.br does not decode to {name}.js"
        );
        let gz = Root::Static
            .get(&format!("{name}.js.gz"))
            .expect("the .gz copy is embedded");
        let mut from_gz = Vec::new();
        flate2::read::GzDecoder::new(&gz.data[..])
            .read_to_end(&mut from_gz)
            .expect("gzip");
        assert!(
            from_gz == plain.data.as_ref(),
            "{name}.js.gz does not decode to {name}.js"
        );
    }
}

/// The animation of the offline page is one more file under `/static/lottie/`. The vector has no
/// answer for it, so it is held against an animation that the vector has: the same headers (the
/// cache lifetime of the prefix, the type, the encodings) and the bytes on disk in every encoding.
#[tokio::test]
async fn the_animation_of_the_offline_page_is_served_like_the_other_animations() {
    let app = app();
    let on_disk = std::fs::read(package().join("static/lottie/overview.json")).expect("the file");
    for (accept, encoding) in [("", None), ("gzip", Some("gzip")), ("br", Some("br"))] {
        let headers: Vec<(&str, &str)> = if accept.is_empty() {
            Vec::new()
        } else {
            vec![("accept-encoding", accept)]
        };
        let reply = send(&app, "GET", OFFLINE_ANIMATION, &headers).await;
        let other = send(&app, "GET", "/static/lottie/sprout.json", &headers).await;
        assert_eq!(reply.status, StatusCode::OK, "[{accept}]");
        assert_eq!(reply.header("content-encoding"), encoding, "[{accept}]");
        for name in [
            "content-type",
            "content-encoding",
            "cache-control",
            "accept-ranges",
        ] {
            assert_eq!(reply.header(name), other.header(name), "{name} [{accept}]");
        }
        assert_eq!(
            reply.header("cache-control"),
            Some("public, max-age=2592000, immutable")
        );
        assert_eq!(reply.vary(), other.vary(), "vary [{accept}]");
        assert!(reply.headers.contains_key("etag"), "etag [{accept}]");
        assert!(reply.decoded() == on_disk, "the bytes [{accept}]");
    }
    // The compressed copies are not routes of their own, as for the other animations.
    for url in ADDED_FILES.iter().filter(|url| !url.ends_with(".json")) {
        assert_eq!(get(&app, url).await.status, StatusCode::NOT_FOUND, "{url}");
    }
}

/// The page draws one file, the worker keeps that file next to the page, and the package ships it
/// with both compressed copies. The three have to name the same URL, or the page offline asks for
/// a file that nobody kept.
#[tokio::test]
async fn the_offline_page_the_worker_and_the_files_name_the_same_animation() {
    let app = app();
    let page = get(&app, "/offline.html").await;
    assert_eq!(page.status, StatusCode::OK);
    let page = String::from_utf8(page.decoded()).expect("the page is UTF-8");
    assert!(
        page.contains(&format!("var ART_URL = \"{OFFLINE_ANIMATION}\";")),
        "the page does not draw {OFFLINE_ANIMATION}"
    );
    let worker = get(&app, "/notification-service-worker.js").await;
    assert_eq!(worker.status, StatusCode::OK);
    let worker = squeezed(&String::from_utf8(worker.decoded()).expect("the worker is UTF-8"));
    assert!(
        worker.contains(&format!("OFFLINE_ASSET_URLS=['{OFFLINE_ANIMATION}']")),
        "the worker does not keep {OFFLINE_ANIMATION} and nothing else"
    );
    for url in ADDED_FILES {
        let path = url.strip_prefix("/static/").expect("under /static/");
        assert!(
            Root::Static.get(path).is_some_and(|file| !file.is_empty()),
            "{url} is not embedded"
        );
    }
}

/// The body of a 404 is the error page of the web core. These tests look at the status and at the
/// cache header, which a static prefix decides.
#[tokio::test]
async fn a_missing_file_is_a_404_that_is_never_cached() {
    let app = app();
    for url in [
        "/static/js/nope.js",
        "/static/css/nope.css",
        "/static/locales/nope.json",
        "/static/lottie/nope.json",
        "/static/other/nope.txt",
        "/icons/nope.png",
        "/sounds/nope.mp3",
        "/fonts/nope.woff2",
        "/fonts/anything",
        "/fonts/",
        "/icons/",
        "/sounds/",
    ] {
        let reply = get(&app, url).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{url}");
    }
    // An error is never cached, under a prefix that caches a file for a long time. That holds for a
    // folder name with nothing after it, which no rule matches.
    for url in [
        "/static/js/nope.js",
        "/static/css/nope.css?v=1",
        "/static/lottie/nope.json",
        "/fonts/nope.woff2",
        "/sounds/nope.mp3",
        "/icons/nope.png",
        "/fonts/",
        "/icons/",
        "/sounds/",
    ] {
        let reply = get(&app, url).await;
        assert_eq!(reply.header("cache-control"), Some("no-store"), "{url}");
    }
    let reply = get(&app, "/static/other/nope.txt").await;
    assert_eq!(reply.header("cache-control"), None);
}

#[tokio::test]
async fn a_path_that_leaves_the_directory_is_a_404() {
    let app = app();
    for url in [
        "/static/css/..%2f..%2fCargo.toml",
        "/static/..%2fweb_ui.py",
        "/static/%2e%2e%2fweb_ui.py",
        "/static/css/%2e%2e%2f%2e%2e%2f%2e%2e%2fCargo.toml",
        "/icons/..%2ftemplates%2fweb_ui.html",
        "/sounds/..%2fweb_ui.py",
        "/static/js/..%5c..%5cweb_ui.py",
    ] {
        let reply = get(&app, url).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{url}");
    }
    // An absolute path decodes to a doubled slash. The server first redirects to the merged
    // path and then finds no such file.
    let reply = get(&app, "/static/%2Fetc%2Fpasswd").await;
    assert_eq!(reply.status, StatusCode::PERMANENT_REDIRECT);
    assert_eq!(
        reply.header("location"),
        Some("http://127.0.0.1:18765/static/etc/passwd")
    );
    assert_eq!(
        get(&app, "/static/etc/passwd").await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_directory_is_not_a_file() {
    let app = app();
    for url in [
        "/static/css",
        "/static/css/",
        "/static/js/input/",
        "/static/locales/_pseudo",
        "/static/",
        "/static",
        "/icons/",
        "/sounds/",
    ] {
        let reply = get(&app, url).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{url}");
    }
}

#[tokio::test]
async fn a_method_the_rule_does_not_take_gets_405() {
    let app = app();
    for url in [
        "/",
        "/offline.html",
        "/favicon.ico",
        "/manifest.webmanifest",
        "/static/css/main.css",
        "/static/js/code-highlight.js",
        "/static/locales/en.json",
        "/static/lottie/sprout.json",
        "/static/js/input/tex/extensions/boldsymbol.js",
        "/icons/icon.svg",
        "/sounds/deng.wav",
    ] {
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let reply = send(&app, method, url, &[]).await;
            assert_eq!(
                reply.status,
                StatusCode::METHOD_NOT_ALLOWED,
                "{method} {url}"
            );
            assert_eq!(reply.header("allow"), Some("GET, HEAD, OPTIONS"), "{url}");
        }
    }
    // Flask's own `static` rule has these paths, so the method is the problem.
    for url in ["/static/css/", "/static/nothing/here"] {
        let reply = send(&app, "POST", url, &[]).await;
        assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED, "{url}");
        assert_eq!(reply.header("allow"), Some("GET, HEAD, OPTIONS"), "{url}");
    }
    // No rule has these paths, so the method does not matter.
    for url in ["/static/", "/static", "/fonts/", "/nowhere"] {
        let reply = send(&app, "POST", url, &[]).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{url}");
    }
}

#[tokio::test]
async fn options_is_answered_by_the_rule() {
    let app = app();
    for url in [
        "/",
        "/offline.html",
        "/favicon.ico",
        "/static/css/main.css",
        "/static/js/input/tex/extensions/boldsymbol.js",
        "/icons/icon.svg",
        "/sounds/deng.wav",
    ] {
        let reply = send(&app, "OPTIONS", url, &[]).await;
        assert_eq!(reply.status, StatusCode::OK, "{url}");
        assert_eq!(reply.header("allow"), Some("GET, HEAD, OPTIONS"), "{url}");
        assert_eq!(
            reply.header("content-type"),
            Some("text/html; charset=utf-8")
        );
        assert!(reply.body.is_empty());
    }
}

#[tokio::test]
async fn head_has_the_headers_of_get_and_no_body() {
    let app = app();
    for url in [
        "/static/css/main.css",
        "/static/js/code-highlight.js",
        "/static/locales/en.json",
        "/static/js/input/tex/extensions/boldsymbol.js",
        "/favicon.ico",
        "/icons/icon.svg",
        "/sounds/deng.wav",
        "/offline.html",
    ] {
        let full = get(&app, url).await;
        let head = send(&app, "HEAD", url, &[]).await;
        assert_eq!(head.status, full.status, "{url}");
        assert!(head.body.is_empty(), "{url}");
        assert_eq!(
            head.header("content-length"),
            Some(full.body.len().to_string().as_str()),
            "{url}"
        );
        assert_eq!(head.header("content-type"), full.header("content-type"));
    }
}

#[tokio::test]
async fn doubled_slashes_redirect_to_the_merged_path() {
    let app = app();
    let reply = get(&app, "/static//css/main.css").await;
    assert_eq!(reply.status, StatusCode::PERMANENT_REDIRECT);
    assert_eq!(
        reply.header("location"),
        Some("http://127.0.0.1:18765/static/css/main.css")
    );
    assert_eq!(
        reply.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    let page = String::from_utf8(reply.body).expect("utf-8");
    assert!(page.starts_with("<!doctype html>\n<html lang=en>\n<title>Redirecting...</title>"));
    // The query string comes along, and the Host header decides the address.
    let reply = send(
        &app,
        "GET",
        "/icons//icon.svg?v=1&x=%E5%99%94",
        &[("host", "localhost:18765")],
    )
    .await;
    assert_eq!(reply.status, StatusCode::PERMANENT_REDIRECT);
    assert_eq!(
        reply.header("location"),
        Some("http://localhost:18765/icons/icon.svg?v=1&x=%E5%99%94")
    );
    // The builtin endpoint takes a doubled slash that is not at the front of the rest.
    let reply = get(&app, "/static/css//main.css").await;
    assert_eq!(reply.status, StatusCode::OK);
}

#[tokio::test]
async fn the_cache_lifetime_follows_the_prefix_and_the_version() {
    let app = app();
    for (url, want) in [
        ("/static/css/main.css", "public, max-age=86400"),
        (
            "/static/css/main.css?v=123",
            "public, max-age=31536000, immutable",
        ),
        ("/static/css/main.css?v=", "public, max-age=86400"),
        ("/static/js/code-highlight.js", "public, max-age=86400"),
        (
            "/static/js/code-highlight.js?v=1",
            "public, max-age=31536000, immutable",
        ),
        ("/static/locales/en.json", "public, max-age=86400"),
        (
            "/static/lottie/sprout.json",
            "public, max-age=2592000, immutable",
        ),
        (
            "/static/js/input/tex/extensions/boldsymbol.js",
            "public, max-age=86400",
        ),
        ("/sounds/deng.wav", "public, max-age=604800"),
        ("/icons/icon.svg", "public, max-age=604800"),
        ("/icons/icon.ico", "no-cache"),
        ("/manifest.webmanifest", "public, max-age=3600"),
        (
            "/notification-service-worker.js",
            "no-cache, no-store, must-revalidate",
        ),
        ("/favicon.ico", "no-cache, no-store, must-revalidate"),
        ("/offline.html", "public, max-age=600"),
    ] {
        let reply = get(&app, url).await;
        assert_eq!(reply.status, StatusCode::OK, "{url}");
        assert_eq!(reply.header("cache-control"), Some(want), "{url}");
    }
    let favicon = get(&app, "/favicon.ico").await;
    assert_eq!(favicon.header("content-type"), Some("image/x-icon"));
    assert_eq!(favicon.header("pragma"), Some("no-cache"));
    assert_eq!(favicon.header("expires"), Some("0"));
    let worker = get(&app, "/notification-service-worker.js").await;
    assert_eq!(worker.header("service-worker-allowed"), Some("/"));
    let manifest = get(&app, "/manifest.webmanifest").await;
    assert_eq!(
        manifest.header("content-type"),
        Some("application/manifest+json")
    );
}

#[tokio::test]
async fn a_conditional_request_gets_304_with_the_entity_headers_dropped() {
    let app = app();
    for url in [
        "/static/css/main.css",
        "/static/js/input/tex/extensions/boldsymbol.js",
        "/icons/icon.svg",
        "/sounds/deng.wav",
    ] {
        let first = get(&app, url).await;
        let etag = first.header("etag").expect("etag").to_owned();
        let modified = first
            .header("last-modified")
            .expect("last-modified")
            .to_owned();
        let reply = send(&app, "GET", url, &[("if-none-match", &etag)]).await;
        assert_eq!(reply.status, StatusCode::NOT_MODIFIED, "{url}");
        assert!(reply.body.is_empty());
        for name in ["content-type", "last-modified"] {
            assert!(!reply.headers.contains_key(name), "{url} keeps {name}");
        }
        // Werkzeug does not count these as entity headers.
        for name in ["content-disposition", "accept-ranges", "cache-control"] {
            assert!(reply.headers.contains_key(name), "{url} drops {name}");
        }
        // The server layer may add `Content-Length: 0` to an empty body. A real length is wrong.
        assert!(
            matches!(reply.header("content-length"), None | Some("0")),
            "{url} keeps its content length"
        );
        assert_eq!(reply.header("etag"), Some(etag.as_str()), "{url}");
        let reply = send(&app, "GET", url, &[("if-modified-since", &modified)]).await;
        assert_eq!(reply.status, StatusCode::NOT_MODIFIED, "{url}");
        let reply = send(&app, "GET", url, &[("if-none-match", "\"other\"")]).await;
        assert_eq!(reply.status, StatusCode::OK, "{url}");
        let reply = send(&app, "GET", url, &[("if-match", "\"other\"")]).await;
        assert_eq!(reply.status, StatusCode::PRECONDITION_FAILED, "{url}");
    }
}

#[tokio::test]
async fn a_range_gets_206_and_a_bad_range_gets_416() {
    let app = app();
    let url = "/sounds/deng.wav";
    let full = get(&app, url).await;
    let reply = send(&app, "GET", url, &[("range", "bytes=0-9")]).await;
    assert_eq!(reply.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(reply.body, full.body[..10]);
    assert_eq!(
        reply.header("content-range"),
        Some(format!("bytes 0-9/{}", full.body.len()).as_str())
    );
    let reply = send(&app, "GET", url, &[("range", "bytes=-4")]).await;
    assert_eq!(reply.body, full.body[full.body.len() - 4..]);
    let beyond = format!("bytes={}-", full.body.len() + 10);
    let reply = send(&app, "GET", url, &[("range", &beyond)]).await;
    assert_eq!(reply.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        reply.header("content-range"),
        Some(format!("bytes */{}", full.body.len()).as_str())
    );
    // Only bytes can be asked for. Another unit, or no unit, is a 416 as well.
    for header in ["items=0-9", "garbage", "bytes=a-b"] {
        let reply = send(&app, "GET", url, &[("range", header)]).await;
        assert_eq!(reply.status, StatusCode::RANGE_NOT_SATISFIABLE, "{header}");
    }
}

#[tokio::test]
async fn the_main_page_carries_the_nonce_of_its_csp_header() {
    let app = app();
    let reply = get(&app, "/").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    let csp = reply.header("content-security-policy").expect("csp");
    let nonce = csp
        .split("'nonce-")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
        .expect("nonce");
    let page = String::from_utf8(reply.body.clone()).expect("utf-8");
    assert!(page.starts_with("<!doctype html>\n<html lang=\"en\" dir=\"ltr\">"));
    assert!(page.contains(&format!("nonce=\"{nonce}\"")));
    assert!(reply.headers.contains_key("x-ratelimit-limit"));
    assert!(reply.vary().contains(&"Accept-Encoding".to_owned()));
    assert_eq!(reply.header("cache-control"), None);
    assert_eq!(reply.header("etag"), None);
}

#[tokio::test]
async fn pages_are_compressed_like_flask_compress_does() {
    let app = app();
    for (accept, encoding) in [
        ("gzip", Some("gzip")),
        ("br", Some("br")),
        ("zstd", Some("zstd")),
        ("deflate", Some("deflate")),
        ("gzip, br", Some("br")),
        ("gzip, br, zstd", Some("zstd")),
        ("identity", None),
        ("", None),
    ] {
        let headers: Vec<(&str, &str)> = if accept.is_empty() {
            Vec::new()
        } else {
            vec![("accept-encoding", accept)]
        };
        let reply = send(&app, "GET", "/offline.html", &headers).await;
        assert_eq!(reply.header("content-encoding"), encoding, "{accept:?}");
        let page = String::from_utf8(reply.decoded()).expect("utf-8");
        assert!(page.starts_with("<!doctype html>"), "{accept:?}");
        if encoding.is_some() {
            assert_eq!(
                reply.header("content-length"),
                Some(reply.body.len().to_string().as_str())
            );
        }
    }
    // A streamed file never gets gzip. A page does.
    let reply = send(
        &app,
        "GET",
        "/static/js/input/tex/extensions/boldsymbol.js",
        &[("accept-encoding", "gzip")],
    )
    .await;
    assert_eq!(reply.header("content-encoding"), None);
}

/// A generator with a fixed seed, so that a failing request can be replayed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        let limit = u64::try_from(limit).expect("a length fits in 64 bits");
        usize::try_from(self.next() % limit).expect("the remainder is below a length")
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// The value of a header: usually one of the odd values the route has to read, now and then
/// random bytes of the kind a client may send (visible ASCII and the bytes above it).
fn header_value(rng: &mut Rng, odd: &[&'static str]) -> HeaderValue {
    if rng.below(8) == 0 {
        let bytes: Vec<u8> = (0..=rng.below(40))
            .map(|_| {
                loop {
                    let byte = u8::try_from(rng.below(256)).expect("a remainder below 256");
                    if byte >= 0x20 && byte != 0x7F {
                        break byte;
                    }
                }
            })
            .collect();
        HeaderValue::from_bytes(&bytes).expect("bytes of this kind are a valid header value")
    } else {
        HeaderValue::from_static(rng.pick(odd))
    }
}

#[tokio::test]
async fn hostile_requests_never_panic_or_fail_with_a_5xx() {
    const PREFIXES: [&str; 14] = [
        "/",
        "",
        "/static/",
        "/static/css/",
        "/static/js/",
        "/static/locales/",
        "/static/lottie/",
        "/icons/",
        "/sounds/",
        "/fonts/",
        "/favicon.ico",
        "/manifest.webmanifest",
        "/offline.html",
        "/notification-service-worker.js",
    ];
    const PIECES: [&str; 28] = [
        "main.css",
        "main.min.css",
        "code-highlight.js",
        "en.json",
        "icon.svg",
        "..",
        "../",
        "%2e%2e",
        "%2e%2e%2f",
        "%2F",
        "%5C",
        "%00",
        "%",
        "%4",
        "%zz",
        "%C3%28",
        "%E5%99%94",
        "%20",
        "%0A",
        "//",
        "/",
        ";",
        ":",
        "*",
        "?v=1",
        "?v=",
        "?v&v=2",
        "#top",
    ];
    const SUFFIXES: [&str; 4] = [".br", ".gz", ".min", "~"];
    const METHODS: [&str; 10] = [
        "GET", "GET", "GET", "HEAD", "OPTIONS", "POST", "PUT", "DELETE", "PATCH", "PROPFIND",
    ];
    const RANGES: [&str; 15] = [
        "bytes=0-0",
        "bytes=99999-",
        "bytes=99999-100000",
        "bytes=1-2",
        "bytes=-1",
        "bytes=0-",
        "bytes=5-1",
        "bytes=0-0,5-9",
        "items=0-1",
        "bytes=",
        "bytes=-",
        "bytes=99999999999999999999-",
        "bytes=0-0, 0-0",
        "bytes=1-2-3",
        "garbage",
    ];
    const DATES: [&str; 8] = [
        "Wed, 21 Oct 2015 07:28:00 GMT",
        "Wed, 21 Oct 15 07:28:00 GMT",
        "Sun Nov  6 08:49:37 1994",
        "0",
        "",
        "Wed, 99 Oct 2015 99:99:99 GMT",
        "Thu, 01 Jan 1970 00:00:00 +9999",
        "99999999999999999999",
    ];
    const TAGS: [&str; 9] = [
        "*",
        "\"x\"",
        "W/\"x\"",
        "\"a\", \"b\"",
        "W/",
        "\"",
        "\"\"",
        ",",
        "garbage",
    ];
    const CODINGS: [&str; 12] = [
        "gzip",
        "br",
        "zstd",
        "deflate",
        "*",
        "identity",
        "br;q=0",
        "gzip;q=nan",
        ";;;",
        "br;q=1e400",
        "gzip;q=abc, br",
        "",
    ];
    const HOSTS: [&str; 6] = [
        "127.0.0.1:18765",
        "localhost",
        "LOCALHOST:80",
        "example.com:80",
        "[::1]:18765",
        "a:b:c",
    ];

    // Real files, so that the generated requests also reach the code that reads a file. The big
    // ones stay out, because compressing them in a debug build takes seconds.
    let mut real = Vec::new();
    for root in [Root::Static, Root::Icons, Root::Sounds] {
        for path in root.paths() {
            if root.get(&path).is_some_and(|file| file.len() <= 20_000) {
                real.push(format!("{}{path}", prefix(root)));
            }
        }
    }
    assert!(real.len() > 50, "the shipped files are found");

    let app = app();
    let mut rng = Rng(0x00C0_FFEE);
    let mut sent = 0;
    // How often each status came back. The loop must reach every kind of answer to mean anything.
    let mut seen = BTreeMap::new();
    for _ in 0..3000 {
        let mut target = if rng.below(3) == 0 {
            real[rng.below(real.len())].clone()
        } else {
            let mut target = rng.pick(&PREFIXES).to_owned();
            for _ in 0..=rng.below(3) {
                target.push_str(rng.pick(&PIECES));
            }
            target
        };
        if rng.below(4) == 0 {
            target.push_str(rng.pick(&SUFFIXES));
        }
        if rng.below(100) == 0 {
            target.push_str(&"a".repeat(5000));
        }
        let method = rng.pick(&METHODS);
        let mut request = Request::builder().method(method).uri(&target);
        request = request.header("host", HeaderValue::from_static(rng.pick(&HOSTS)));
        if rng.below(2) == 0 {
            request = request.header("range", header_value(&mut rng, &RANGES));
        }
        if rng.below(3) == 0 {
            request = request.header("if-range", header_value(&mut rng, &DATES));
        }
        if rng.below(3) == 0 {
            request = request.header("if-modified-since", header_value(&mut rng, &DATES));
        }
        if rng.below(3) == 0 {
            request = request.header("if-none-match", header_value(&mut rng, &TAGS));
        }
        if rng.below(3) == 0 {
            request = request.header("if-match", header_value(&mut rng, &TAGS));
        }
        if rng.below(2) == 0 {
            request = request.header("accept-encoding", header_value(&mut rng, &CODINGS));
        }
        // A target that is not a valid URI never reaches the server, so it is not a case.
        let Ok(request) = request.body(Body::empty()) else {
            continue;
        };
        let headers = request.headers().clone();
        let response = app.clone().oneshot(request).await.expect("response");
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, usize::MAX).await.expect("body");
        let case = format!("{method} {target} {headers:?}");
        sent += 1;
        *seen.entry(parts.status.as_u16()).or_insert(0usize) += 1;

        assert!(parts.status.as_u16() < 500, "{case} gave {}", parts.status);
        if method == "HEAD" || parts.status == StatusCode::NOT_MODIFIED {
            assert!(body.is_empty(), "{case} gave a body");
        }
        match parts.status {
            StatusCode::PARTIAL_CONTENT => {
                assert!(parts.headers.contains_key("content-range"), "{case}");
            }
            StatusCode::PERMANENT_REDIRECT => {
                assert!(parts.headers.contains_key("location"), "{case}");
            }
            StatusCode::METHOD_NOT_ALLOWED => {
                assert!(parts.headers.contains_key("allow"), "{case}");
            }
            _ => {}
        }
    }
    assert!(
        sent > 2000,
        "only {sent} of the generated requests were valid"
    );
    for status in [200, 206, 304, 308, 404, 405, 412, 416] {
        assert!(
            seen.contains_key(&status),
            "no generated request got a {status}: {seen:?}"
        );
    }
}
