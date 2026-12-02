//! The route `GET /static/js/wasm/{name}`, the switch in the page and the CSP, end to end through
//! the request pipeline. The build is made by the test, so the tests do not need
//! `cargo xtask build-ui`.
//!
//! The Python server has no such route, so these expectations come from the rules of
//! `frontend/s1-integration.md` (sections 1.4 to 1.6) and from the answers of the static route
//! that the oracle recorded. `vectors_s1b_wasm_route.rs` replays the Python functions on the same
//! files.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Read;
use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::assets::wasm::{Blob, Build};
use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::wasm_ui::WasmUi;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use flate2::read::ZlibDecoder;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const VERSION: &str = "a1b2c3d4e5f6";
const TOKEN: &str = "0123456789abcdef-token";
const PORT: u16 = 8081;
const NAMES: [&str; 3] = ["boot.js", "app.js", "app_bg.wasm"];

/// The old header, as the Python server sends it.
const OLD_CSP: &str = "default-src 'self'; script-src 'self' 'nonce-NONCE'; style-src 'self' \
                       'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; \
                       connect-src 'self'; worker-src 'self'; frame-ancestors 'none'; \
                       base-uri 'self'; object-src 'none'";

/// The files of a build as a test writes them, with a marked copy of each for `br` and `gzip`.
fn folder() -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    for name in NAMES {
        let mut plain = if name.ends_with(".wasm") {
            b"\0asm\x01\0\0\0".to_vec()
        } else {
            b"export const marker = 1;\n".to_vec()
        };
        plain.extend(format!("// {name}\n").repeat(60).bytes());
        files.insert(format!("{name}.br"), [b"br:", &plain[..80]].concat());
        files.insert(format!("{name}.gz"), [b"gz:", &plain[..120]].concat());
        files.insert(name.to_owned(), plain);
    }
    files
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn manifest(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut listed = serde_json::Map::new();
    for name in NAMES {
        listed.insert(
            name.to_owned(),
            serde_json::json!({
                "bytes": files[name].len(),
                "sha256": hex(&Sha256::digest(&files[name])),
                "gzip": files[&format!("{name}.gz")].len(),
                "brotli": files[&format!("{name}.br")].len(),
            }),
        );
    }
    serde_json::to_vec(&serde_json::json!({"version": VERSION, "files": listed}))
        .expect("a manifest is JSON")
}

fn build(files: &BTreeMap<String, Vec<u8>>) -> Build {
    let manifest = manifest(files);
    Build::load(&|name| {
        let data = if name == "manifest.json" {
            manifest.clone()
        } else {
            files.get(name)?.clone()
        };
        Some(Blob {
            data: Cow::Owned(data),
            modified: 1_700_000_000,
        })
    })
    .expect("a whole build loads")
}

struct Reply {
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The nonce of the CSP header, and the text with that nonce replaced.
    fn masked(&self) -> String {
        let csp = self.header("content-security-policy");
        let nonce = csp
            .split("'nonce-")
            .nth(1)
            .and_then(|rest| rest.split('\'').next())
            .unwrap_or("");
        if nonce.is_empty() {
            self.text()
        } else {
            self.text().replace(nonce, "NONCE")
        }
    }
}

struct Rig {
    app: Router,
}

impl Rig {
    fn new(host: &str, wasm_ui: WasmUi, tweak: impl FnOnce(&mut Config)) -> Self {
        let mut config = Config::default();
        tweak(&mut config);
        let clock = Arc::new(ManualClock::new(1_700_000_000.5));
        let state = AppState::with_parts(
            host.to_owned(),
            PORT,
            Arc::new(ConfigHandle::new(config)),
            WebSettings {
                wasm_ui,
                ..WebSettings::default()
            },
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock,
                None,
            )),
        );
        Self {
            app: web::app(state),
        }
    }

    fn on() -> Self {
        Self::new("127.0.0.1", WasmUi::with_build(build(&folder())), |_| {})
    }

    fn off() -> Self {
        Self::new("127.0.0.1", WasmUi::off(), |_| {})
    }

    async fn send(
        &self,
        method: &str,
        target: &str,
        peer: &str,
        headers: &[(&str, &str)],
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(target);
        if !headers.iter().any(|(name, _)| *name == "host") {
            builder = builder.header("host", format!("127.0.0.1:{PORT}"));
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(Body::empty()).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            peer.parse().expect("peer address"),
            50_000,
        )));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 22).await.expect("body");
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: bytes.to_vec(),
        }
    }

    async fn get(&self, target: &str) -> Reply {
        self.send("GET", target, "127.0.0.1", &[]).await
    }

    async fn get_with(&self, target: &str, headers: &[(&str, &str)]) -> Reply {
        self.send("GET", target, "127.0.0.1", headers).await
    }
}

#[tokio::test]
async fn each_file_has_its_type_and_the_headers_of_a_static_script() {
    let files = folder();
    let rig = Rig::on();
    for (name, content_type) in [
        ("boot.js", "application/javascript; charset=utf-8"),
        ("app.js", "application/javascript; charset=utf-8"),
        ("app_bg.wasm", "application/wasm"),
    ] {
        let reply = rig.get(&format!("/static/js/wasm/{name}")).await;
        assert_eq!(reply.status, 200, "{name}");
        assert_eq!(reply.header("content-type"), content_type, "{name}");
        assert_eq!(reply.body, files[name], "{name}");
        assert_eq!(
            reply.header("content-length"),
            files[name].len().to_string()
        );
        assert_eq!(reply.header("x-content-type-options"), "nosniff", "{name}");
        assert_eq!(reply.header("vary"), "Accept-Encoding", "{name}");
        assert_eq!(reply.header("accept-ranges"), "bytes", "{name}");
        assert!(!reply.header("etag").is_empty(), "{name}");
        assert!(!reply.header("last-modified").is_empty(), "{name}");
        assert_eq!(
            reply.header("content-disposition"),
            format!("inline; filename={name}"),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_versioned_url_is_cached_for_a_year_and_a_plain_one_for_a_day() {
    let rig = Rig::on();
    for name in NAMES {
        let versioned = rig
            .get(&format!("/static/js/wasm/{name}?v={VERSION}"))
            .await;
        assert_eq!(versioned.status, 200, "{name}");
        assert_eq!(
            versioned.header("cache-control"),
            "public, max-age=31536000, immutable",
            "{name}"
        );
        let plain = rig.get(&format!("/static/js/wasm/{name}")).await;
        assert_eq!(
            plain.header("cache-control"),
            "public, max-age=86400",
            "{name}"
        );
        let empty = rig.get(&format!("/static/js/wasm/{name}?v=")).await;
        assert_eq!(
            empty.header("cache-control"),
            "public, max-age=86400",
            "{name}"
        );
        assert_eq!(
            versioned.body, plain.body,
            "the query does not change the file"
        );
    }
}

#[tokio::test]
async fn the_copy_follows_accept_encoding_and_the_type_stays_that_of_the_file() {
    let files = folder();
    let rig = Rig::on();
    for name in NAMES {
        let plain_type = rig
            .get(&format!("/static/js/wasm/{name}"))
            .await
            .header("content-type")
            .to_owned();
        for (accept, coding, copy) in [
            ("", "", ""),
            ("identity", "", ""),
            ("gzip", "gzip", ".gz"),
            ("br", "br", ".br"),
            ("gzip, br", "br", ".br"),
            ("br, gzip", "br", ".br"),
            ("*", "br", ".br"),
            ("br;q=0, gzip", "gzip", ".gz"),
        ] {
            let reply = rig
                .get_with(
                    &format!("/static/js/wasm/{name}?v={VERSION}"),
                    &[("accept-encoding", accept)],
                )
                .await;
            let label = format!("{name} with {accept:?}");
            assert_eq!(reply.status, 200, "{label}");
            assert_eq!(reply.header("content-encoding"), coding, "{label}");
            assert_eq!(reply.body, files[&format!("{name}{copy}")], "{label}");
            assert_eq!(reply.header("content-type"), plain_type, "{label}");
            assert_eq!(reply.header("vary"), "Accept-Encoding", "{label}");
            assert_eq!(
                reply.header("cache-control"),
                "public, max-age=31536000, immutable",
                "{label}"
            );
        }
    }
}

#[tokio::test]
async fn a_client_that_takes_only_deflate_gets_what_it_gets_for_any_static_script() {
    let files = folder();
    let rig = Rig::on();
    let url = format!("/static/js/wasm/boot.js?v={VERSION}");
    let reply = rig.get_with(&url, &[("accept-encoding", "deflate")]).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-encoding"), "deflate");
    assert_eq!(reply.header("vary"), "Accept-Encoding");
    let mut decoded = Vec::new();
    ZlibDecoder::new(&reply.body[..])
        .read_to_end(&mut decoded)
        .expect("a zlib stream");
    assert_eq!(decoded, files["boot.js"]);

    let module = rig
        .get_with(
            &format!("/static/js/wasm/app_bg.wasm?v={VERSION}"),
            &[("accept-encoding", "deflate")],
        )
        .await;
    assert_eq!(
        module.header("content-encoding"),
        "",
        "the module is not a text type"
    );
    assert_eq!(module.body, files["app_bg.wasm"]);
}

#[tokio::test]
async fn a_matching_validator_is_a_304_and_the_copy_has_its_own() {
    let rig = Rig::on();
    for name in NAMES {
        let url = format!("/static/js/wasm/{name}?v={VERSION}");
        let first = rig.get(&url).await;
        let tag = first.header("etag").to_owned();
        let second = rig.get_with(&url, &[("if-none-match", &tag)]).await;
        assert_eq!(second.status, 304, "{name}");
        assert!(second.body.is_empty(), "{name}");
        assert_eq!(second.header("etag"), tag, "{name}");
        assert_eq!(
            second.header("cache-control"),
            "public, max-age=31536000, immutable",
            "{name}"
        );

        let brotli = rig.get_with(&url, &[("accept-encoding", "br")]).await;
        assert_ne!(
            brotli.header("etag"),
            tag,
            "{name}: a copy is another entity"
        );
        let stale = rig
            .get_with(&url, &[("if-none-match", &tag), ("accept-encoding", "br")])
            .await;
        assert_eq!(
            stale.status, 200,
            "{name}: the tag of the file is not the copy's"
        );
        let fresh = rig
            .get_with(
                &url,
                &[
                    ("if-none-match", brotli.header("etag")),
                    ("accept-encoding", "br"),
                ],
            )
            .await;
        assert_eq!(fresh.status, 304, "{name}");

        let other = rig
            .get_with(&url, &[("if-none-match", "\"another\"")])
            .await;
        assert_eq!(other.status, 200, "{name}");
        let since = rig
            .get_with(
                &url,
                &[("if-modified-since", first.header("last-modified"))],
            )
            .await;
        assert_eq!(since.status, 304, "{name}");
    }
}

#[tokio::test]
async fn head_has_the_headers_of_get_and_no_body() {
    let rig = Rig::on();
    for name in NAMES {
        let url = format!("/static/js/wasm/{name}?v={VERSION}");
        for accept in ["", "br"] {
            let get = rig.get_with(&url, &[("accept-encoding", accept)]).await;
            let head = rig
                .send("HEAD", &url, "127.0.0.1", &[("accept-encoding", accept)])
                .await;
            assert_eq!(head.status, 200, "{name} {accept:?}");
            assert!(head.body.is_empty(), "{name} {accept:?}");
            for header in [
                "content-type",
                "content-length",
                "content-encoding",
                "etag",
                "vary",
                "cache-control",
            ] {
                assert_eq!(head.header(header), get.header(header), "{name} {header}");
            }
        }
    }
}

#[tokio::test]
async fn a_range_is_answered_from_the_file_that_was_chosen() {
    let files = folder();
    let rig = Rig::on();
    let url = format!("/static/js/wasm/app_bg.wasm?v={VERSION}");
    let part = rig.get_with(&url, &[("range", "bytes=0-7")]).await;
    assert_eq!(part.status, 206);
    assert_eq!(part.body, b"\0asm\x01\0\0\0");
    let length = files["app_bg.wasm"].len();
    assert_eq!(part.header("content-range"), format!("bytes 0-7/{length}"));
    assert_eq!(part.header("content-type"), "application/wasm");
    assert_eq!(part.header("vary"), "Accept-Encoding");

    let tail = rig.get_with(&url, &[("range", "bytes=-4")]).await;
    assert_eq!(tail.status, 206);
    assert_eq!(tail.body, files["app_bg.wasm"][length - 4..]);

    let beyond = rig
        .get_with(&url, &[("range", &format!("bytes={length}-"))])
        .await;
    assert_eq!(beyond.status, 416);
    assert_eq!(beyond.header("content-range"), format!("bytes */{length}"));
}

#[tokio::test]
async fn the_page_has_the_loader_and_the_csp_allows_the_module() {
    let rig = Rig::on();
    let page = rig.get("/").await;
    assert_eq!(page.status, 200);
    let csp = page.header("content-security-policy").to_owned();
    assert!(
        csp.starts_with("default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'nonce-"),
        "{csp}"
    );
    let nonce = csp
        .split("'nonce-")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
        .expect("a nonce");
    let html = page.text();
    let loader = format!(
        "<script type=\"module\" src=\"/static/js/wasm/boot.js?v={VERSION}\" nonce=\"{nonce}\"></script>"
    );
    assert_eq!(html.matches(&loader).count(), 1);
    assert_eq!(html.matches("/static/js/wasm/").count(), 1);
    for gone in [
        "/static/js/app.js",
        "/static/js/i18n.js",
        "/static/js/state.js",
        "/static/js/multi_task.js",
        "/static/js/settings-manager.js",
        "/static/js/slash-commands.js",
        "/static/js/tri-state-panel-loader.js",
        "/static/js/tri-state-panel-bootstrap.js",
        "@aiia/tri-state-panel",
    ] {
        assert!(!html.contains(gone), "{gone}");
    }
    for kept in [
        "/static/js/marked.js",
        "/static/js/prism.min.js",
        "/static/js/mathjax-loader.js",
        "window.AIIA_CONFIG_LANG",
        "window.AIIA_LOCALE_VERSIONS",
    ] {
        assert!(html.contains(kept), "{kept}");
    }
}

#[tokio::test]
async fn with_the_switch_off_the_page_and_the_csp_are_the_old_ones() {
    let rig = Rig::off();
    let page = rig.get("/").await;
    assert_eq!(page.status, 200);
    let csp = page.header("content-security-policy");
    let nonce = csp
        .split("'nonce-")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
        .expect("a nonce");
    assert_eq!(csp.replace(nonce, "NONCE"), OLD_CSP);
    let html = page.text();
    assert!(!html.contains("/static/js/wasm/"));
    assert!(html.contains("/static/js/app.js?v="));
    assert!(html.contains("/static/js/tri-state-panel-bootstrap.js?v="));
}

#[tokio::test]
async fn every_answer_of_a_server_with_the_switch_on_carries_the_token() {
    let rig = Rig::on();
    for target in [
        "/api/health",
        "/static/css/main.css",
        "/nope",
        "/static/js/wasm/nope.js",
    ] {
        let reply = rig.get(target).await;
        assert!(
            reply
                .header("content-security-policy")
                .starts_with("default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'nonce-"),
            "{target}"
        );
    }
}

#[tokio::test]
async fn a_name_that_is_not_one_of_the_three_is_the_404_of_an_unknown_static_file() {
    let on = Rig::on();
    let off = Rig::off();
    let missing = on.get("/static/js/missing-file.js").await;
    for target in [
        "/static/js/wasm/nope.js",
        "/static/js/wasm/manifest.json",
        "/static/js/wasm/boot.js.br",
        "/static/js/wasm/app.js.gz",
        "/static/js/wasm/BOOT.JS",
        "/static/js/wasm/boot.js/",
        "/static/js/wasm/",
        "/static/js/wasm",
        "/static/js/wasm/sub/boot.js",
        "/static/js/wasm/nope.js?v=1",
    ] {
        let got = on.get(target).await;
        let want = off.get(target).await;
        assert_eq!(got.status, 404, "{target}");
        assert_eq!(got.status, want.status, "{target}");
        assert_eq!(got.masked(), want.masked(), "{target}");
        for header in [
            "content-type",
            "cache-control",
            "vary",
            "x-content-type-options",
        ] {
            assert_eq!(got.header(header), want.header(header), "{target} {header}");
            assert_eq!(
                got.header(header),
                missing.header(header),
                "{target} {header}"
            );
        }
    }
}

#[tokio::test]
async fn a_path_that_leaves_the_folder_is_handled_as_with_the_switch_off() {
    let on = Rig::on();
    let off = Rig::off();
    for target in [
        "/static/js/wasm/..%2Fapp.js",
        "/static/js/wasm/%2e%2e/wasm/boot.js.map",
        "/static/js/wasm/..%2f..%2fcss%2fmain.css",
    ] {
        let got = on.get(target).await;
        let want = off.get(target).await;
        assert_eq!(got.status, want.status, "{target}");
        assert_eq!(got.masked(), want.masked(), "{target}");
        assert_eq!(
            got.header("content-type"),
            want.header("content-type"),
            "{target}"
        );
    }
}

#[tokio::test]
async fn with_the_switch_off_the_three_names_are_404_like_any_static_file() {
    let off = Rig::off();
    for name in NAMES {
        let reply = off
            .get(&format!("/static/js/wasm/{name}?v={VERSION}"))
            .await;
        assert_eq!(reply.status, 404, "{name}");
        assert_eq!(reply.header("cache-control"), "no-store", "{name}");
        assert!(reply.text().contains("404"), "{name}");
    }
}

#[tokio::test]
async fn the_decoded_path_decides_the_name() {
    let rig = Rig::on();
    let files = folder();
    let reply = rig.get("/static/js/wasm/%62oot.js").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, files["boot.js"]);
    let versioned = rig
        .get(&format!("/static/js/wasm/%61pp_bg%2Ewasm?v={VERSION}"))
        .await;
    assert_eq!(versioned.status, 200);
    assert_eq!(versioned.body, files["app_bg.wasm"]);
}

#[tokio::test]
async fn the_wrong_method_is_the_405_of_every_static_route() {
    let rig = Rig::on();
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let reply = rig
            .send(method, "/static/js/wasm/boot.js", "127.0.0.1", &[])
            .await;
        assert_eq!(reply.status, 405, "{method}");
        assert_eq!(reply.header("allow"), "GET, HEAD, OPTIONS", "{method}");
    }
    let options = rig
        .send("OPTIONS", "/static/js/wasm/boot.js", "127.0.0.1", &[])
        .await;
    assert_eq!(options.status, 200);
    assert_eq!(options.header("allow"), "GET, HEAD, OPTIONS");
}

/// A server on `0.0.0.0` with a token. A visitor from outside gets no answer from a route that is
/// not public, and a file below `/static/js/` is.
fn walled() -> impl FnOnce(&mut Config) {
    |config| config.network_security.api_token = TOKEN.to_owned()
}

#[tokio::test]
async fn the_files_are_public_and_the_token_wall_stays_up_for_the_rest() {
    let files = folder();
    let rig = Rig::new("0.0.0.0", WasmUi::with_build(build(&files)), walled());
    let outside = "10.0.0.9";
    for name in NAMES {
        let reply = rig
            .send(
                "GET",
                &format!("/static/js/wasm/{name}?v={VERSION}"),
                outside,
                &[],
            )
            .await;
        assert_eq!(reply.status, 200, "{name} without a token");
        assert_eq!(reply.body, files[name], "{name}");
    }
    let wall = rig.send("GET", "/api/capabilities", outside, &[]).await;
    assert_eq!(
        wall.status, 401,
        "a route that is not public asks for the token"
    );
    let unknown = rig
        .send("GET", "/static/js/wasm/nope.js", outside, &[])
        .await;
    assert_eq!(
        unknown.status, 404,
        "an unknown name is a 404 and not a 401"
    );
}

#[tokio::test]
async fn the_rate_limit_does_not_count_the_files() {
    let rig = Rig::on();
    for _ in 0..400 {
        let reply = rig.get("/static/js/wasm/app.js").await;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.header("x-ratelimit-limit"), "");
    }
}
