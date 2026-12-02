# Brief W3: assets, pages and i18n

Slice name: `pages`. Branch: `rust-rewrite-pages`.

## Goal

Make the Rust server serve every static file and two of the four HTML pages exactly as the Python server does, and port the server-side translation catalog. After your slice, a browser can load the page (`/`) from the Rust server and get the same HTML, the same headers, and the same files. The page's JavaScript is still the old JavaScript at this point. It keeps working because you serve the old files unchanged.

## Python files to port (read every one in full)

- `web_ui_routes/static.py` (all static routes, MIME rules, `br` and `gzip` copy negotiation, freshness of precompressed copies, cache and conditional headers)
- `i18n.py` (the catalogs for `en`, `zh-CN`, `zh-TW`, language detection from `Accept-Language`, from the system on macOS and Windows, `resolve_lang`)
- From `web_ui.py`: the route `GET /` and everything it needs: `_get_template_context`, `_compute_file_version` (the last eight digits of the file's integer mtime), `_read_inline_locale_json`, the static directory lookup. Read the whole file to know what else touches the page.
- `templates/web_ui.html` and `templates/offline.html`. The other two templates (`sign_in.html`, `not_found.html`) belong to the web core worker.
- `remote_environment.py` if `web_ui.py` uses it for the page.
- The static files themselves: `src/ai_intervention_agent/static/`, `icons/`, `sounds/`. Keep them where they are. Embed them into the binary with `rust-embed` (a path relative to the crate, `../../src/ai_intervention_agent/...`). Serve all variants, including the `.br` and `.gz` copies and the `.min.js` files.
- The routes: `/static/css/<f>`, `/static/js/<f>`, `/static/locales/<f>`, `/static/lottie/<f>`, `/static/<path>` if present in `contract/routes.json`, `/fonts/<f>`, `/icons/<f>`, `/sounds/<f>`, `/manifest.webmanifest`, `/offline.html`, `/notification-service-worker.js`, `/favicon.ico`, and `/`. Use `contract/routes.json` as the checklist.
- Read the tests under `tests/` that name these modules.

Already done, use them: `web/` (router, `AppState`, limiter `Policy`, headers and CSP nonce in `web/headers.rs`, request extension `Nonce`), `pycompat.rs`, `config::ConfigHandle` (read `web_ui.language` and `web_ui.ios_a2hs_hint_dismissed` from the typed `WebUiConfig`).

## Rust modules you own

`crates/ai-intervention-agent/src/assets/`, `src/i18n/`, `src/web/routes/pages.rs` and `src/web/routes/static_files.rs` (new), plus a template module for the two templates. Register your routers in `src/web/routes/mod.rs` with a single `merge` line each.

## Details that need care

- Templates: use `minijinja`. The templates use only variables, `{% if %}`, and the filters `tojson`, `safe` and `.replace`. Flask escapes HTML in `{{ }}` for `.html` templates and its `tojson` filter escapes `<`, `>`, `&` and `'` as `\u003c` and so on, and sorts keys. Match this exactly. The rendered `/` page is compared byte for byte.
- The file version numbers (`?v=12345678`) come from the file mtime in Python. In Rust, use the modification time that `rust-embed` records. The two differ between checkouts. Add a text normalizer to the contract harness (`crates/aiia-contract`: a scenario field `normalize_text` with regex and replacement, applied to text bodies of both runs) so that goldens do not depend on mtimes.
- Compressed responses: the harness cannot read a `Content-Encoding` body now, so it compares the digest of the encoded bytes. For precompressed copies that is right, the bytes are the files. Extend the harness so that a scenario can ask for decoding (`gzip`, `br`) before comparison. The web core worker needs this too, but you build it. Use `flate2` and `brotli` in `aiia-contract`.
- Conditional requests: ETag values differ between implementations, so goldens only check that the header exists. Scenarios capture an ETag from one response and send it back in `If-None-Match`, which tests the 304 path.
- Language: `i18n.py` has two kinds of logic, a message catalog and detection. Vector-test both. Detection reads the process environment and OS settings, so inject them.
- The `web_ui.html` page embeds the locale JSON inline for `en`, `zh-CN`, `zh-TW`. Reproduce this, including the `<` replacement.

## Tests you must write

1. Vectors for `i18n.py`: every message key in every language with format arguments, `normalize_lang`, `detect_request_lang` over many `Accept-Language` values (include odd q-values, malformed headers, wildcards, region subtags), `resolve_lang`.
2. Golden scenarios (prefix `pages_` and `static_`): every static route with and without `Accept-Encoding: br`, `gzip`, `identity`, with `If-None-Match` and `If-Modified-Since`, with `Range` if Flask answers it, a missing file, a path traversal attempt, a directory name, a wrong method, HEAD. The `/` page for each language setting, with and without the iOS banner dismissed. `offline.html`.
3. A test that every file under the three asset directories is served with the right type and the same bytes as on disk.

## Out of scope

The sign-in page and the 404 page (web core), SSE, any `/api/` route, minification and precompression tooling (`scripts/` stays as it is).
