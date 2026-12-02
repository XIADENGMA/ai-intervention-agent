# Pages slice: API map

This page maps the Python static routes, the two page templates and the server-side message catalogs to their Rust port. Callers in other slices port from it.

- Python: `web_ui_routes/static.py`, `i18n.py`, and the pieces of `web_ui.py` that build the two pages: `index`, `_get_template_context`, `_compute_file_version`, `_read_inline_locale_json`, `_RTL_LANG_PREFIXES`, `_get_minified_file`, `get_project_version`, `GITHUB_URL` and the `COMPRESS_*` settings. Also the templates `web_ui.html` and `offline.html` and the files under `static/`, `icons/` and `sounds/`.
- Rust: `ai_intervention_agent::assets` in `crates/ai-intervention-agent/src/assets/`, `ai_intervention_agent::i18n` in `crates/ai-intervention-agent/src/i18n/`, and the route modules `web/routes/pages.rs` and `web/routes/static_files.rs`.
- Out of scope: the sign-in page, the 404 and 405 pages (web core), the SSE stream, the `/api/` routes and the startup banner (`remote_environment.py`).

## Wiring

```rust
// crates/ai-intervention-agent/src/web/routes/mod.rs
Router::new()
    .merge(pages::routes())         // "/" and "/offline.html"
    .merge(static_files::routes())  // favicon, manifest, service worker, fonts, icons, sounds, static
```

Both `routes()` return a `Router<AppState>`. `/` follows the default rate limit. Every other route is exempt, as in Python. A handler reads four things:

- `state.config.snapshot().web_ui`: `language` and `ios_a2hs_hint_dismissed`, for the main page.
- `state.host` and `state.port`: the fallback for the `Host` header in a redirect.
- The `Nonce` request extension (`web::headers::Nonce`): the CSP nonce of the request.
- The request headers, read once into `assets::serve::Ask::from_request`.

Other slices call the page and catalog functions directly:

```rust
use ai_intervention_agent::assets::template::{self, Index};
use ai_intervention_agent::i18n;

let html = template::render_index(&Index { nonce: &nonce, language: &web_ui.language, ios_a2hs_dismissed })?;
let offline = template::render_offline(&nonce)?;

let lang = i18n::detect_request_lang(accept_language, &web_ui.language); // inside a request
let lang = i18n::resolve_lang(Some(&web_ui.language));                   // no request, for a push title
let text = i18n::get_locale_message("some.key", lang, &[("name", "value")]);
```

## What changes for a caller

1. Settings are arguments. No i18n function reads the Flask request or the config file. The caller passes the `Accept-Language` value and `web_ui.language`. Three functions read the host: `detect_system_lang`, `resolve_lang` (when the setting is `auto`) and `macos_languages`. The `_with` forms (`detect_system_lang_with`, `resolve_lang_with`) take the platform, the environment and the home directory as arguments.
2. `get_locale_message` always takes the language. Python let `lang` be `None` and asked the request. Call `detect_request_lang` first.
3. Files are embedded. The routes do not read a folder or call `stat`. A file changed in the repository is served after the next build.
4. Version numbers come from the build. The digits in `?v=`, `&r=` and `data-version=` are the last eight digits of the modification time that the file had when the binary was built. A fresh checkout gives other digits than the Python host. The contract scenarios rewrite all three.
5. Answers are values. A file route builds an `assets::serve::Sent`. The cache hook and the compress hook change that value, and `Sent::into_response` does the last steps of the WSGI layer: no body for HEAD, no entity headers for a 304.
6. Errors are bare until the web core is in front. A missing file is an empty 404, and a wrong method is an empty 405 with an `Allow` header. The web core owns the error pages, the trusted host check and the decoding of the request path. See "Wiring after the web core merge".

## `static.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` and the three `Favicon请求` debug lines | dropped | Debug output about the icon path. No test or client reads it. |
| `_FONT_MIME_TYPES`, `_register_font_mime_types` | `assets::mime` | The two font types are in the table, so the host's `mime.types` plays no part. |
| `mimetypes.guess_type` as `send_from_directory` calls it | `mime::guess_type` | A fixed table of what the Python 3.13 oracle answered for every extension the shipped files use. `.ico` is `image/x-icon`. |
| `_parse_accept_encoding` | `assets::http::parse_accept_encoding` | It takes the header text. It drops `q=0` codings and does not rank. |
| `_client_accepts_gzip`, `_client_accepts_brotli` | the set from `parse_accept_encoding`, tested inside `negotiate::send_with_optional_gzip` | No other caller. |
| `COPY_MTIME_SLACK_SECONDS` | `negotiate::COPY_MTIME_SLACK_SECONDS` | 10 seconds. |
| `copy_is_stale` | `negotiate::copy_is_stale` | Same comparison on `f64` seconds. |
| `_send_with_optional_gzip`, `_compressed_is_fresh` | `negotiate::send_with_optional_gzip` | The `.br` copy first, then `.gz`, else the file. Freshness uses build-time mtimes in whole seconds. |
| `_get_minified_file` (here only a type stub) | `negotiate::get_minified_file` | See `web_ui.py` below. |
| `StaticRoutesMixin._setup_static_routes` | `web::routes::static_files::routes` | Ten axum patterns reach one dispatcher. `routing::route` then decides, as the Flask URL map does. |
| `_close_file_when_response_ends` | dropped | The files are in memory. There is no handle to close. |
| `serve_fonts` | private `fonts` | The route lets six font extensions through and then looks in `fonts/`. The package has no such folder, so every answer is a 404. |
| `serve_icons`, `serve_sounds` | private `icons`, `sounds` | Extension whitelist, then `send_named`. The cache hook gives seven days, except for `.ico` files. |
| `serve_webmanifest` | private `manifest` | `application/manifest+json`, `public, max-age=3600`. |
| `serve_offline_html` | `pages::offline` | `render_offline`, with `public, max-age=600` on a 200. Exempt from the rate limit. |
| `serve_css`, `serve_js` | private `css`, `js` | The `.min` file when it is fresh, then a `.br` or `.gz` copy. A year with `?v=`, else a day. |
| `serve_locales` | private `locales` | Only `.json`. Same lifetime as css and js. |
| `serve_lottie` | private `lottie` | Only `.json`. The cache hook sets 30 days. |
| `serve_notification_service_worker` | private `service_worker` | Never cached, and `Service-Worker-Allowed: /`. |
| `favicon` | private `favicon` | `image/x-icon`, never cached. |
| Flask's builtin `static` endpoint (`/static/<path:filename>`) | private `builtin_static`, `routing::Endpoint::Static` | It takes what the routes above leave. The `send_from_directory` rules apply. |

## `i18n.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `_UNRESOLVED`, `_flask_request`, `_request_proxy` | dropped | The lazy import of the Flask `request`. Handlers pass the header value. |
| `logger` | dropped | The module never logged. |
| `SUPPORTED_LANGS`, `DEFAULT_LANG` | `i18n::SUPPORTED_LANGS`, `i18n::DEFAULT_LANG` | |
| `_MESSAGES` | `i18n::catalog_table`, `i18n::catalog_lookup` | One table per language, in the order of `i18n.py`. |
| `normalize_lang` | `i18n::normalize_lang` | Returns `&'static str`. |
| `_preferred_request_lang` | `i18n::preferred_request_lang` | Same quality rules, including the odd ones. |
| `detect_request_lang()` | `i18n::detect_request_lang(accept_language, configured)` | The caller reads the header and `web_ui.language`. |
| `_POSIX_LANG_VARS` | private `POSIX_LANG_VARS` | |
| `_supported_lang` | `i18n::supported_lang` | |
| `_macos_languages(home)` | `i18n::macos_languages(home)` | A hand-written plist reader (`i18n/plist.rs`) replaces `plistlib`. |
| `_windows_ui_langid` | private `windows_ui_langid` | Always `None`. Reading it needs `unsafe`. See `decisions/pages.tsv`. |
| `_lang_from_windows_langid` | `i18n::lang_from_windows_langid` | Tested for all 65536 ids. |
| `detect_system_lang(...)` | `i18n::detect_system_lang_with(platform, var, home)` and `i18n::detect_system_lang()` | The second reads this process. |
| `resolve_lang(configured)` | `i18n::resolve_lang(Option<&str>)` and `i18n::resolve_lang_with` | The `_with` form takes the system lookup as a closure. It runs only when needed. |
| `get_locale_message(key, lang=None, **kwargs)` | `i18n::get_locale_message(key, lang, &[(name, value)])` | `lang` is required. Placeholders fill only when `kwargs` is not empty. A missing placeholder leaves the text as it is. |
| `msg` | dropped | An alias. Call `get_locale_message`. |

## `web_ui.py`, the page pieces

| Python | Rust | Notes |
| --- | --- | --- |
| `GITHUB_URL` | `template::GITHUB_URL` | |
| `get_project_version`, `_version_from_unparsable_pyproject` | `env!("CARGO_PKG_VERSION")` in `template::index_context` | The workspace version is the package version (1.9.2). The metadata and `pyproject.toml` lookups are dropped. |
| `MAX_TEXT_FIELD_BYTES` (`_request_body.py`) and `app.config["MAX_FORM_MEMORY_SIZE"]` | `template::MAX_TEXT_FIELD_BYTES` | 500000. The page prints it as `feedback_text_max_bytes`. The web core has the same constant in `web/body.rs`. |
| `_read_inline_locale_json` | `template::inline_locale_json` | Compact JSON of `en`, `zh-CN` or `zh-TW`, built once. Any other language gives `None`. |
| `_RTL_LANG_PREFIXES` | private `RTL_LANG_PREFIXES` | Twelve subtags. |
| `_compute_file_version`, `_get_file_version` | `template::file_version(root, path)` | Last eight digits of the whole-second mtime, or `1` for a missing file. |
| `_get_module_static_dir`, `_static_dir` | dropped | The files are embedded. |
| `_get_template_context` | private `template::index_context`, called by `render_index` and `render_index_with` | `render_index_with` takes the version lookup as an argument, so a test can pin the numbers. 31 file versions and 4 locale versions. |
| `_get_csp_nonce` | the `Nonce` request extension | The value goes into `Index::nonce`. |
| `index()` | `pages::index` | Reads `web_ui.language` and `web_ui.ios_a2hs_hint_dismissed` from the config snapshot. A template error is a 500. |
| `render_template("web_ui.html")` and `("offline.html")` | `template::render_index`, `template::render_offline` | minijinja, set up like Flask's Jinja: markupsafe entities, Flask's `tojson`, `str.replace`. The output is byte for byte the Python page. |
| the context processor with `csp_nonce` for `offline.html` | the `nonce` argument of `render_offline` | |
| `_get_minified_file` | `negotiate::get_minified_file` | The `.min` name when that file exists and is not stale, else the given name. A name that already has `.min` is never guessed. |
| `_stale_minified_warned` and the stale-copy WARN log | dropped | The fallback to the source file stays. Only the log line is gone. |
| `COMPRESS_MIMETYPES`, `COMPRESS_MIN_SIZE`, `COMPRESS_LEVEL`, `Compress(self.app)` | `compress::MIMETYPES`, `compress::MIN_SIZE`, `compress::after_request` | Level 6 is gzip. flask-compress defaults give brotli quality 4, a 4 MiB window, and the lists `ENABLED` and `STREAMING`. |
| `remote_environment.py` | not ported | Only the `run()` banner uses it. The banner belongs to the server start, not to a page. |

## Templates and files

| Python | Rust | Notes |
| --- | --- | --- |
| `templates/web_ui.html`, `templates/offline.html` | `assets::embedded::Root::Templates` | Embedded from `src/ai_intervention_agent/templates/`. |
| `static/**` | `Root::Static` | Includes the `.min`, `.br` and `.gz` copies. |
| `icons/**`, `sounds/**` | `Root::Icons`, `Root::Sounds` | |
| `fonts/` | none | Python routes it and the package has no such folder. |

Python and Rust serve the same bytes, because the folders stay where they are. A test compares every embedded file with the disk.

## Tests and vectors

| What | Where | Oracle |
| --- | --- | --- |
| Dates, entity tags, ranges, conditional checks, `Accept-Encoding`, the flask-compress choice, `Content-Disposition`, MIME types, path cleaning, URL map | `tests/vectors_assets_http.rs`, `contract/vectors/assets_http.json.gz` | Werkzeug, Flask, CPython |
| Every shipped file under several `Accept-Encoding` values | `tests/static_routes.rs`, `contract/vectors/assets_files.json.gz` | the Python server |
| The embedded bytes equal the files on disk | `tests/static_routes.rs` | the package folders |
| One rule at a time: errors, methods, redirects, cache lifetime, conditional requests, ranges, compression | `tests/static_routes.rs` | the same rules as the goldens |
| Both pages, byte for byte, for many settings | `tests/vectors_pages_templates.rs`, `contract/vectors/pages_templates.json.gz` | Jinja2 |
| Catalogs, language choice, plist reader, Windows ids | `tests/vectors_i18n.rs`, `contract/vectors/i18n.json.gz` | `i18n.py` |
| The six config-driven page scenarios, in process, with a `Config` | `tests/pages_config.rs` | the goldens |
| 28 HTTP scenarios (`pages_*`, `static_*`) | `contract/scenarios/`, `contract/golden/`, `cargo xtask contract verify pages_ static_` | the Python server |
| Pending ratchet | `contract/pending.txt` | A listed scenario that passes fails the suite. |

## Adding to the slice

- A new file under `static/`, `icons/` or `sounds/` needs no code. The folder is embedded as it is. A file in `static/js/` that sits in a subfolder is served by the builtin `static` endpoint, because the `js` route takes one segment. That endpoint does no `.min` or `.br` negotiation.
- A new file type needs a line in `mime::type_of`, with the type that `mimetypes.guess_type` gives. `.wasm` is `application/wasm`. `COMPRESS_MIMETYPES` does not list it, so the compress hook leaves it alone, as in Python.
- A new variable of `web_ui.html` goes into `template::index_context`. Add a field to `Index` when it depends on the request or on a setting. Re-record `contract/vectors/pages_templates.json.gz` with `tools/golden/vectors/pages_templates.py`, because the recorder renders the real template with Jinja2.
- A new `?v=` file goes into `FILE_VERSIONS` as a template variable and a path.
- A new URL prefix needs a pattern in `static_files::PATTERNS`, a variant of `routing::Endpoint`, a rule in the URL map of `routing.rs` and an arm in `endpoint_answer`. The cache lifetime of a prefix is a line in `cache::policy`. The CSP is not in this slice.

## Wiring after the web core merge

The web core (`rust-rewrite-webcore`) puts `web/pipeline.rs` in front of every route. It decodes the path, checks the host, merges slashes, builds the 404 and 405 pages, answers `OPTIONS` and adds the security headers. A trial merge in a scratch clone needed the changes below. It merged commit `181802a7`. The later commit `6fc853f1` adds scenarios and one test file and no server code. Afterwards 27 of the 28 scenarios passed, which unlists 13 of the 14 pending ones.

1. `file_route` becomes `limited(axum_get(dispatch), policy)`. The pipeline probes a route with `OPTIONS` and reads the allowed methods from the `MethodRouter`. A route that also takes `OPTIONS` hides `GET`, and every page then answers 405.
2. `PATTERNS` loses the three empty-name patterns (`/fonts/`, `/icons/`, `/sounds/`). The pipeline answers a miss.
3. `respond` takes `Nonce` from the request extensions. It turns `NotFound`, `MethodNotAllowed` and `SendError::NotFound` into `errors::not_found(&path, accept, nonce)`. It keeps the `Redirect` arm, because axum's `{*rest}` also matches `//`.
4. `finish` only runs `compress::after_request`. The pipeline sets the cache lifetime.
5. `redirect` builds its headers by hand (content type, location, length), because `bare` is gone from `pages.rs`.
6. `template::MAX_TEXT_FIELD_BYTES` should re-export `web::body::MAX_TEXT_FIELD_BYTES`.
7. `web/routes/mod.rs` merges `auth::routes()`, `health::routes()`, `pages::routes()` and `static_files::routes()`.
8. Remove the entries of `contract/pending.txt` that now pass. The ratchet names them.

Open points for the lead:

- Nobody applies the global flask-compress hook to API JSON and the error pages yet. Only the file and page routes call `compress::after_request`. The web core only adds `Vary: Accept-Encoding`. A global hook must see the whole body of a HEAD answer before axum drops it. Flask compresses the body first and drops it later, so the `Content-Length` of a HEAD answer is the compressed length.
- Two copies of the cache lifetime table exist after the merge: `assets::cache::policy` and `cache_policy` in `web/headers.rs`. They agree. Keep one.
- `static_redirects`, step `options-css`: `OPTIONS` on a doubled-slash path under a catch-all rule. Python answers 308 and the pipeline answers 200. The scenario stays pending unless the pipeline changes.
- The harness conflicts with the web core branch in `crates/aiia-contract/src/compare.rs` and `exec.rs`. This slice added `normalize_text` and `decode` to the scenarios. The web core added raw steps and fuzzy headers. Both sets must stay.
- The Windows display language is not read, because reading it needs `unsafe` code.
- The freshness of a precompressed copy uses build-time mtimes. Another checkout can judge a copy differently within the 10 second slack.
