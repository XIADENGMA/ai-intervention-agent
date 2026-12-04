# S1 integration: patch note for the server, and what the other slices connect

Written by the `ui-foundation` worker for brief F5 (slice S1). The server is not edited here. Part 1 is for the lead and applies after the pages slice merges. Part 2 says what the lead connects when the other slices land. Part 3 lists quirks. Part 4 lists what S1 does not do yet.

## 1. The server patch

### 1.1 Build order

`cargo xtask build-ui` writes `crates/ai-intervention-agent/assets/wasm/`. It holds `boot.js`, `app.js`, `app_bg.wasm`, a `.br` and a `.gz` copy of each, and `manifest.json`. Git ignores everything in the folder except `.gitkeep`. Run the command before every build of a server that embeds the folder. `cargo xtask size-gate` fails when the three files together are over 430,000 bytes of brotli.

A server built without the command still compiles, because the folder exists. With the flag on and no `manifest.json`, the server must stop at start and say `run cargo xtask build-ui`.

### 1.2 The flag

`wasm_ui` is true when the environment variable `AIIA_WASM_UI` is `1`, `true`, `yes` or `on`, in any case. The server reads it once at start. The default is off. I chose an environment variable and no config key. The flag lives only until the JavaScript files go (`slices.md` section 5), and a config key would enter the contract of `config.toml`.

`wasm_version` is the `version` field of `manifest.json`: 12 hex digits of a sha256 over the three files. Pass both values to the context of `web_ui.html`.

### 1.3 The template

The switch uses only `if`, `not`, `else` and `endif`, with no whitespace control. It wraps three spans of the old template and puts the loader in the `else` side of the last one.

| Span | Lines in the old template | Flag on |
| --- | --- | --- |
| Preload links of `app.js`, `multi_task.js`, `i18n.js`, `state.js` | 89 to 108 | gone |
| Scripts from `validation-utils.js` to `i18n.js` | 2354 to 2401 | gone |
| Scripts from `notification-manager.js` to `tri-state-panel-bootstrap.js`, with `lottie.min.js`, the import map and the tri-state module loader | 2434 to 2526 | replaced by the loader |

The loader line is:

```html
<script type="module" src="/static/js/wasm/boot.js?v={{ wasm_version }}" nonce="{{ csp_nonce }}"></script>
```

The flag-on page keeps the inline scripts, because they carry the page globals (`AIIA_CONFIG_LANG`, `AIIA_LOCALE_VERSIONS`, the inline locale table). Their `DOMContentLoaded` block does nothing without `window.AIIA_I18N`. The page also keeps `mathjax-loader.js`, `marked.js`, `prism.min.js` and the Prism CSS. Slice S7 decides whether the Rust renderer needs them. Wrap them in the same way when it does not.

Do not retype the change. Run the script, which finds each span by its first and last line and stops when a line is missing or appears twice:

```text
PYTHONPATH=src python tools/golden/ui_template_switch.py apply PATH_TO_TEMPLATE
PYTHONPATH=src python tools/golden/ui_template_switch.py diff      # the change as a diff
PYTHONPATH=src python tools/golden/ui_template_switch.py check     # the proof below
```

`check` renders `GET /` four ways through the real Flask app: the old template, the cut template with `wasm_ui` unset, with it false, and with it true. It masks the nonce and nothing else. It fails unless the first three are equal byte for byte. For the flag on it requires one loader tag with a nonce, none of the project scripts, and the inline globals and libraries still present. The run on the baseline:

```text
             old:   100552 bytes
       old again:   100552 bytes
 cut, flag unset:   100552 bytes
 cut, flag false:   100552 bytes
  cut, flag true:    97437 bytes
ok: with the flag off the page is the old page, byte for byte
```

A Rust server with another template engine must keep this property. The check only proves it for Jinja. Compare the bytes of the flag-off page with the old page again after the port.

### 1.4 The CSP

The old prefix is `default-src 'self'; script-src 'self' 'nonce-`. With the flag on it is `default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'nonce-`. Nothing else in the header changes, and with the flag off the header is the old one byte for byte. The token allows `WebAssembly.compile` and does not allow `eval`. The browser test serves the page with exactly this policy in Chromium and WebKit.

### 1.5 MIME type and headers

| File | `Content-Type` |
| --- | --- |
| `app_bg.wasm` | `application/wasm`, with no parameter |
| `boot.js`, `app.js` | `application/javascript`, as `/static/js/<file>` |

Streaming compile rejects any other type for the module, and the glue then falls back to a slow path with a console warning. The other headers follow `/static/js/`: `X-Content-Type-Options: nosniff`, `Cache-Control: public, max-age=31536000, immutable` with `?v=` and `public, max-age=86400` without it. Compression follows `_send_with_optional_gzip`. Serve the `.br` copy when `Accept-Encoding` lists `br` or `*`, else the `.gz` copy when it lists `gzip` or `*`, else the plain file. `Content-Type` stays that of the plain file. Send `Vary: Accept-Encoding`. The copies are built with the plain files, so the 10 second freshness rule of the Python server is not needed when they are embedded together.

### 1.6 The route

Serve `GET /static/js/wasm/{name}` where `name` is one of the three files in `manifest.json`. Any other name is a 404. Register it before the generic `/static/js/{name}` route. The Flask route `<filename>` does not match a slash, so the old server never serves this path. The path is public, since the auth wall already exempts the prefix `/static/js/`.

All three files take one `?v=`. The template writes it for `boot.js`. The loader reads its own `?v=` and requests `app.js` and `app_bg.wasm` with the same value, so the glue and the module cannot come from two builds. A page that loads `boot.js` without `?v=` loads the other two without it.

### 1.7 The service worker

No change. `notification-service-worker.js` serves `/^\/static\/js\//` cache first, with the whole URL including `?v=` as the key. The three files fall under that rule. A new build has a new `?v=`, so the old entries stay unused until `trimCache` drops them at 200 entries. `STATIC_CACHE_NAME` stays `aiia-static-v2`. If the route ever moves out of `/static/js/`, add its prefix to `CACHE_FIRST_PATTERNS`.

### 1.8 Check after applying

1. The `check` command of 1.3 passes against the template of the Rust server.
2. `cargo xtask build-ui` and `cargo xtask size-gate` pass.
3. Start the server with `AIIA_WASM_UI=1`, open `/`, and read the console. It shows `[aiia] started: foundation` and nothing else.
4. Run `tools/browser/s1_foundation.mjs` (part 5). It tests the page in Chromium and WebKit.

## 2. What the page needs from the shell

`Els::bind()` looks up 137 ids at boot. The list is the table in `crates/aiia-ui-web/src/els.rs`, and a test compares it with the ids that the baseline serves (`contract/vectors/ui_shell_ids.json`). When one is missing or has another element type, the page shows a full-page error screen (dark red text on white) with the full list and starts nothing else. Five ids of the shell have no handle, each with a reason (`NOT_BOUND` in the same file): the four SVG parts of the logo and `content-skeleton`.

The Rust page reads these names from the inline scripts: `window.AIIA_CONFIG_LANG`, `window.AIIA_LOCALE_VERSIONS`, `window._AIIA_INLINE_LOCALE` and `window._AIIA_INLINE_LOCALE_LANG`. It reads `window.__AIIA_I18N_LANG`, `?lang=`, `localStorage['aiia_i18n_lang']` and `navigator.language` to detect a language, in that order after the query.

## 3. Connecting the other slices

**A slice joins the page with one line.** Add `Init { name: "...", run: some_slice::init }` to `INITS` in `crates/aiia-ui/src/registry.rs`, at the comment of the slice. `init(ctx: &AppCtx)` puts its seam implementation into `ctx.update_seams(|seams| ...)` and hands every guard (`Listener`, `Timeout`, `StatusLine`, a spawned loop) to `ctx.keep(guard)`. Teardown drops the kept guards, so a slice needs no cleanup code of its own.

**The seams are a first reading.** The traits are in `crates/aiia-ui/src/seams.rs` with one recording double each. Their signatures come from `slices.md` section 4. The owner of a seam may change the trait to fit the real code and must change the double in the same commit. S1 fills two slots: `status` and `translate`. The new slot `lang_hooks` is also S1's. The other slots hold doubles until their slice puts something in.

**Language and ui-composer.** The runtime asks a `Lookup` for tables and for keys. Since the join `ui-join-1`, `Lookup` is implemented for `aiia_ui_core::i18n::Translator` (`crates/aiia-ui/src/i18n.rs`), and `foundation.rs` makes it over `WebIntl` (`web_intl.rs`: `Intl.PluralRules` and `Intl.NumberFormat`). The old stopgap `FlatCatalog` is deleted. The four methods are `has`, `langs`, `register` and `get`. The fifth, `render(lang, raw, args)`, is the ICU and mustache pass. `t_args` calls it only when the caller passes arguments, as the old `t()` does. The rules `normalize_lang` and `detect_lang` of `aiia-ui-core::i18n` are the one copy. `Lang`, `lang::normalize` and `lang::detect` of `aiia-ui-core::lang` call them and give the typed answer.

**Language and settings (S9).** The second half of `_handleLanguageSelectChange` saves the choice on the server. It is S9's. Register it with `ctx.seams().lang_hooks.after_switch(Box::new(|event| ...))`. The hook runs once per switch that no newer switch overtook, and gets `event.value` (`auto` or a code) and `event.lang`. The old code saves the value of the select, so use `event.value`. The hooks go at teardown.

**Tasks and the SSE types (ui-live).** `crates/aiia-ui/src/state.rs` holds the state types of the page. `Task` is a `pub use` of the wire type `aiia_types::Task` since S2. `ConnState`, `CountdownRecord` and others stay here, and each says which slice owns it. No field of `AppCtx` changes.

## 4. What S1 does not do yet

The brief for F5 limits S1 to the frame, the status line, the toast and the language switch. These parts of the S1 ranges of `slices.md` are still open:

- `app.js:1023-1155`: `loadConfig`, `showNoContentPage`, `showContentPage`, `setElementDisplayById`, `enableSubmitButton`. The page types they read exist (`ConfigResponse`). The page switch needs the task list of S2.
- `app.js:2460-2534`: the body of `initializeApp`. The registry replaces the order of calls, and each slice adds its own start.
- `validation-utils.js`: the image rules go to `aiia-ui-core::image_rules` of ui-composer.
- `dom-security.js`: `clearContent` and the clipboard methods are in `aiia-ui-web::{dom, clipboard}`. `createNotification`, `createImagePreview`, `createCopyButton` and `trapTabFocus` go with the slices that use them (S8, S6, S5, S9).
- `i18n.js`: the ICU pass, the `Intl` helpers and the missing-key diagnostics go to ui-composer.

## 5. Quirks found

- `#content-skeleton` has no handle. It sits inside `#description[data-i18n="page.loading"]`, and the first translation pass replaces it. The old page does the same.
- The first translation pass writes plain table text into slots that old scripts rewrite later: the title of the theme toggle (S10), the title of the config file button (S9), `settings.detecting` rows (S8, S9), and `page.loading` in `#description` and in a value slot (S2, S7, S9). The browser test lists them and checks that the Rust page writes the plain text there.
- `showStatus` with kind `info` shows nowhere on the task page. `error` shows inline there. The waiting page shows both. The toast lasts 1800 ms, or 6000 ms for an error while a dialog is open.
- A language switch takes its number when it is called, before it waits for a file. A listener of `aiia:langchange` that starts a switch therefore overtakes the one that announced.
- `t()` asks for the English file only while another language is on screen, and only once, even after a failure. The old script does the same.
- The Rust page does not warn in the console when a key names a table node. The old page warns once per key. The visible result is the same: the key comes back.
- The Rust page sets `Accept-Language` on requests to its own `/api/` as `installRequestLanguage` does, through `WebHttp::with_language`.

## 6. Running the browser test

```text
cargo xtask build-ui
mkdir -p /private/tmp/aiia-pw && cd /private/tmp/aiia-pw && npm i playwright@1.64.0
cd REPO
PLAYWRIGHT_DIR=/private/tmp/aiia-pw AIIA_ORACLE_PYTHON=PATH_TO_PYTHON \
  node tools/browser/s1_foundation.mjs [--engine chromium|webkit] [--only boot,status,lang,teardown,broken,no-wasm,old]
```

The version 1.64.0 matches the browsers in `~/Library/Caches/ms-playwright` (`chromium-1248`, `webkit-2370`). A newer Playwright wants other builds. The script starts the oracle with `tools/golden/serve.py`, renders its shell four times, swaps the scripts for the loader, and serves the copy with the oracle CSP plus `'wasm-unsafe-eval'`. It prints one line per check and writes `report.json`. It runs 59 checks in each engine. A section that throws is one failed check, so the other sections still run.

The static copy can hold the answer for a path (`site.hold`) and rewrite the JSON of an answer (`site.state.patches`). Two checks use this: a switch that waits for its file when the page is torn down must write nothing, and `data-i18n-html` must write markup as markup. A locale file that is asked for with `?v=` is cached for a year, so those two checks run in a fresh browser context. In a context that has fetched the file already, the request never reaches the server and the hold or the patch does nothing.
