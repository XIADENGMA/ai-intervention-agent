# S1b server slice: API map

This page maps the switch that lets the Rust server serve the WebAssembly page. Page slices and the lead read it. Python has no such switch, so most rows have no Python name.

- Python: nothing is ported. The slice keeps the output of `templates/web_ui.html`, of the static routes in `web_ui_routes/static.py` and of the CSP hook in `web_ui_security.py` byte for byte when the switch is off. The template changes only through `tools/golden/ui_template_switch.py`.
- Rust: `web/wasm_ui.rs`, `assets/wasm.rs` and `web/routes/wasm.rs` are new. Small edits went into `web/headers.rs`, `web/pipeline.rs`, `web/state.rs`, `assets/template.rs`, `web/routes/pages.rs`, `web/routes/static_files.rs`, `build.rs` and one line of `main.rs`. All paths are below `crates/ai-intervention-agent/`.
- Out of scope: the page itself (`crates/aiia-ui*`), the build of the page (`cargo xtask build-ui`) and the service worker, which does not change.

## How a page reaches the browser

1. `cargo xtask build-ui` writes `crates/ai-intervention-agent/assets/wasm/`: `boot.js`, `app.js`, `app_bg.wasm`, a `.br` and a `.gz` copy of each, and `manifest.json`. Git keeps only `.gitkeep`.
2. `cargo build` embeds the folder. `build.rs` names it, so a new build of the page reaches the binary.
3. The server starts with `AIIA_WASM_UI=1`. It reads the manifest once and checks the three files and their copies against it. A folder that is not a whole build stops the start.
4. `GET /` renders `web_ui.html` with `wasm_ui` and `wasm_version`. The page has one loader tag, `boot.js?v=<version>`.
5. The browser asks for the three files at `/static/js/wasm/<name>`. The loader passes its own `?v=` on to the other two.

## Wiring

```rust
// src/main.rs, inside the WebSettings literal of run_web
wasm_ui: ai_intervention_agent::web::wasm_ui::WasmUi::from_process_env()?,

// src/web/routes/mod.rs
Router::new()
    .merge(auth::routes())
    .merge(health::routes())
    .merge(pages::routes())
    .merge(wasm::routes())          // "/static/js/wasm/{*name}", before the generic static route
    .merge(static_files::routes())
```

A handler reads the switch through the state:

```rust
state.settings.wasm_ui.is_on();   // bool
state.settings.wasm_ui.version(); // Option<&str>, the version of manifest.json
state.settings.wasm_ui.build();   // Option<&Build>
```

A test builds a server with the page on from files that it writes itself, so it needs no `cargo xtask build-ui`:

```rust
use ai_intervention_agent::assets::wasm::{Blob, Build};
use ai_intervention_agent::web::{state::WebSettings, wasm_ui::WasmUi};

// files: manifest.json, boot.js, boot.js.br, ... as the test wrote them
let build = Build::load(&|name| {
    let data = files.get(name)?.clone();
    Some(Blob { data: data.into(), modified: 1_700_000_000 })
})?;
let settings = WebSettings { wasm_ui: WasmUi::with_build(build), ..WebSettings::default() };
```

`Build::load` takes any lookup from a file name (`manifest.json`, `boot.js`, `boot.js.br`) to bytes. `Build::embedded` uses the folder that the binary holds.

## Public items

None of these has a Python name. Paths are below `ai_intervention_agent::`.

| Item | What it is |
| --- | --- |
| `web::wasm_ui::ENV_WASM_UI` | The name of the variable, `AIIA_WASM_UI`. |
| `web::wasm_ui::flag_is_on(&dyn Env)` | The word rule. `1`, `true`, `yes` or `on`, with blanks cut off and case ignored. |
| `web::wasm_ui::WasmUi` | The switch and the build. `off()`, `with_build(Build)`, `from_process_env()`, `from_env(&dyn Env)`, `from_env_with(&dyn Env, load)`, `is_on()`, `build()`, `version()`. The `from_` forms return `StartError` when the flag is on and the build is bad. |
| `web::wasm_ui::StartError` | The error that stops the start. Its text is the line printed above. |
| `web::state::WebSettings::wasm_ui` | The field that holds a `WasmUi`. |
| `assets::wasm::SERVED` | The three names with their types. The route serves exactly these. |
| `assets::wasm::Build` | One build checked against its manifest. `embedded()`, `load(&dyn Fn(&str) -> Option<Blob>)`, `version()`, `send(name, &Ask)`. `send` gives `None` for a name that is not served. |
| `assets::wasm::Blob`, `assets::wasm::BuildError` | The bytes of one file with its time, and the reasons a folder is refused: no manifest, a bad manifest, a file that does not fit it. |
| `web::headers::csp_for(nonce, wasm_ui)` | The header for both settings. `csp(nonce)` is the same with the switch off. |
| `web::headers::add_security_headers_for(response, nonce, view, wasm_ui)` | The hook that the pipeline calls. `add_security_headers` is the same with the switch off. |
| `assets::template::Index::wasm_version` | `Some(version)` renders the page with the loader. `None` renders the old page. |
| `GET /static/js/wasm/{*name}` | The route, in the private module `web::routes::wasm`. |
| `wasm_ui`, `wasm_version` | The two variables of `web_ui.html`. `wasm_version` is an empty string when the switch is off. |
| `startRust`, `rustBinary` | The helpers of `tools/ui-dev/lib.mjs` that start the binary for a browser test. |

## What the switch changes

| Surface | Switch off | Switch on |
| --- | --- | --- |
| `GET /` | The old page, byte for byte. | One loader tag with the nonce. The project scripts that section 1.3 of `frontend/s1-integration.md` lists are gone. The inline globals stay. |
| `Content-Security-Policy` | The old header. | `'wasm-unsafe-eval'` after `'self'` in `script-src`. Nothing else changes. `'unsafe-eval'` is never set. |
| `/static/js/wasm/{boot.js,app.js,app_bg.wasm}` | 404, the page of any unknown static file. | The file. |
| Any other name below `/static/js/wasm/` | 404. | The same 404. |
| Start | No build is read. | A build that fails its manifest stops the process with exit code 1. |

The switch is the environment variable `AIIA_WASM_UI`: `1`, `true`, `yes` or `on`, in any case, with blanks around the word cut off. Any other value and no value mean off. The server reads it once, after it binds the port. There is no config key, because a key would enter the format of `config.toml` and the switch lives only until the old scripts go.

When the switch is on and the build is bad, the server prints one line to stderr and exits:

```text
web ui failed: AIIA_WASM_UI asks for the WebAssembly page, but the folder assets/wasm has no manifest.json: run cargo xtask build-ui and build the server again
```

The other causes (an unreadable manifest, a missing file, a wrong size or hash, a copy that the manifest lists and the folder lacks) end in the same sentence.

## The three files

| File | `Content-Type` | Compressed copy |
| --- | --- | --- |
| `boot.js`, `app.js` | `application/javascript; charset=utf-8`, as for `/static/js/<file>` | `.br` for `br` or `*`, else `.gz` for `gzip` or `*`, else the file |
| `app_bg.wasm` | `application/wasm`, with no parameter | the same rule |

Every answer follows the static scripts:

- `Cache-Control: public, max-age=31536000, immutable` with a non-empty `?v=`, else `public, max-age=86400`. The request pipeline sets it, as for every path below `/static/js/`.
- `X-Content-Type-Options: nosniff`, `Vary: Accept-Encoding`, `Accept-Ranges: bytes`, `Content-Encoding` for a copy.
- `ETag` and `Last-Modified` belong to the file that was sent, so a copy has its own. A matching `If-None-Match` or `If-Modified-Since` gives 304. A `Range` is answered from the chosen copy. `HEAD` has the headers of `GET`.
- The path is public. `/static/js/` is in the prefixes that the token wall lets through, and the route is exempt from the rate limit like every static route.

## What the route copies from Python

- `Content-Disposition: inline; filename=<name of the file that was sent>`, so a `br` copy says `app_bg.wasm.br`. `_send_with_optional_gzip` does the same.
- A client that takes neither `br` nor `gzip` but `deflate` or `zstd` gets `boot.js` and `app.js` compressed on the fly by the compression hook, as any static script. `app_bg.wasm` is never compressed on the fly, because the hook does not list `application/wasm`.
- The decoded path decides the name. `%62oot.js` is `boot.js`. A path that leaves the folder (`..%2Fapp.js`) is not one of the three names, so the static routes answer it as they do with the switch off.
- Names of copies (`boot.js.br`, `app.js.gz`), `manifest.json`, other cases (`BOOT.JS`), subfolders and the folder itself are 404.
- A POST, a DELETE or an OPTIONS has the answer of the static routes.

## What the route does not copy

`_send_with_optional_gzip` serves a copy only when it is not older than its source by more than ten seconds. The route has no such test. The manifest vouches for the copies, and a copy that the manifest does not list is never sent.

## What a caller needs to know

1. The state holds the switch and the build together in `WasmUi`. A server cannot have the flag on without a build.
2. `WebSettings` has one new field, `wasm_ui`, and `WebSettings::default()` has it off. A literal that does not end in `..WebSettings::default()` must name the field. `main.rs` is the only such literal in the tree.
3. `add_security_headers(response, nonce, view)` keeps its signature and means off. The pipeline calls `add_security_headers_for(response, nonce, view, wasm_ui)`. `csp(nonce)` and `csp_for(nonce, wasm_ui)` follow the same rule.
4. `template::Index` has a new field, `wasm_version: Option<&str>`. `None` renders the old page. A caller that builds an `Index` writes `wasm_version: None`. The template variable `wasm_ui` is true exactly when the version is set.
5. The version in `?v=` is the `version` of the manifest, 12 hex digits, not the modification time of a file.
6. The binary does not reload the folder. A new build of the page needs `cargo build` again.
7. The server prints no line about which page it serves.
8. A browser test starts the binary with `startRust` of `tools/ui-dev/lib.mjs`. `tools/ui-dev/README.md` says how.

## Tests and vectors

| What | Where | Oracle |
| --- | --- | --- |
| The page for the switch on and off, 22 settings each, byte for byte | `tests/vectors_s1b_template.rs`, `contract/vectors/s1b_template.json.gz` | Jinja2, with the real template |
| Types, caching, copies, validators, ranges, `HEAD`, the CSP, the 404 of other names, the wall, the rate limit, the wrong methods | `tests/s1b_wasm_route.rs` (17 tests) | the rules of section 1.4 to 1.6 and the recorded static answers |
| The manifest checks, the choice of a copy, the flag words | unit tests in `assets/wasm.rs` and `web/wasm_ui.rs` | the same rules |
| The CSP text for both settings | unit tests in `web/headers.rs` | the header of the Python server, written out in full |
| The template variables | unit tests in `assets/template.rs` | Jinja2 |
| Start with and without a build | `tests/s1b_wasm_start.rs` (the real binary) | the message of this slice |
| The service worker caches the three files | `tests/s1b_service_worker.rs` | `notification-service-worker.js` |
| The switch off sends what Python sends | `contract/scenarios/s1b_wasm_routes_off.json`, `s1b_wasm_wall.json`, `cargo xtask contract verify s1b_` | the Python server |
| The page in two browsers | `tools/browser/s1b_server.mjs` | the proxy page of `tools/ui-dev/` |

The switch on has no golden file, because Python has no such route.

## Adding to the slice

- A new file in the page (a second module, say) needs a line in `assets::wasm::SERVED` with its type, and a name in the manifest that `cargo xtask build-ui` writes. The route serves what `SERVED` lists.
- A new variable for the loader goes into `template::index_context` and, when it depends on the build, into `WasmUi`.
- When the old scripts go, the switch goes with them. Take the `{% if wasm_ui %}` spans out of the template, the `CSP_PREFIX` branch out of `web/headers.rs`, and `flag_is_on` and the line in `main.rs` out of the start, so that the page is always the Rust page. Keep `Build::load`, because the manifest check still stops a mixed build.
