# Performance

> Simplified Chinese: [`performance.zh-CN.md`](performance.zh-CN.md)

This page says how to measure the Rust server and its page, where each number comes from, and how
the server sends static files. The repo has no benchmark gate for the Rust server. The benchmark
scripts of the Python server are removed, so no check fails when startup time, memory, or an
answer time gets worse. Measure before and after a change that may affect them.

The numbers below come from one release build of this program on a Mac with an Apple M3 Max (16
cores) and macOS 27. The tree still said version 1.9.2 then, before the release as 2.0.0. Other
jobs kept the load average between 30 and 35 during the runs. Each number depends on the machine
and its load, so run the commands again on yours.

## Measure the server

### Build

The binary embeds the page files that `build-ui` writes. Build the page first, then the server in
the release profile.

```bash
cargo xtask build-ui
cargo build --release -p ai-intervention-agent
ls -l target/release/ai-intervention-agent
```

The binary is 24,655,520 bytes (version 2.0.1, Rust 1.100.1, macOS arm64). It needs no Python and no
Node.js at run time. Cargo strips the symbols with `rust-objcopy`. When that tool cannot start, cargo
prints `stripping debug info with rust-objcopy failed` and leaves them in. The same sources gave
27,763,096 bytes, with 19,820 symbols left in, when `rust-objcopy` could not find `libLLVM.dylib`
(`docs/rust-rewrite/evidence/rust-objcopy-env.txt` has the cause).

### Startup time

Start the server with an empty home folder, so that it reads none of your config, and time it from
the spawn to the first answer of `/api/health`.

```bash
HOME=$(mktemp -d) target/release/ai-intervention-agent web --port 18080 --prompt "" &
time until curl -sf -o /dev/null http://127.0.0.1:18080/api/health; do sleep 0.005; done
```

Ten runs gave a median of 21.5 ms, from 15 ms to 82 ms.

### Memory of an idle server

Read the resident set size three seconds after the first answer. `$!` is the process of the
background job.

```bash
sleep 3; ps -o rss= -p $!
```

Ten runs gave a median of 15,080 KiB, from 14,992 KiB to 15,120 KiB. After the 120 requests of the
next section (20 for each of the six routes in its table), the same server held 29,840 KiB. Stop
the server with `kill $!`.

### Answer time of a route

`curl` prints the time of each answer. The default limit is 10 requests a second and 60 a minute
for each client and each route, and the static routes are exempt. Space the requests, or you time
the `429` answers.

```bash
for i in $(seq 20); do
  curl -s -o /dev/null -H 'Accept-Encoding: br' -w '%{http_code} %{time_total}\n' \
    http://127.0.0.1:18080/api/health
  sleep 0.15
done
```

Change the path to time another route. The medians of 20 answers, all with status 200:

| Route | Bytes sent | Median | Range |
| --- | --- | --- | --- |
| `/api/health` | 34 | 0.83 ms | 0.56 to 1.6 ms |
| `/api/config` | 229 | 0.84 ms | 0.66 to 20 ms |
| `/api/tasks` | 126 | 0.74 ms | 0.57 to 1.9 ms |
| `/` | 15,942 | 3.1 ms | 1.8 to 9.3 ms |
| `/static/css/main.css` | 13,801 | 0.82 ms | 0.61 to 18 ms |
| `/static/locales/en.json` | 6,497 | 0.85 ms | 0.57 to 3.2 ms |

The page `/` is rendered from a template and compressed on each request, which is why it takes
longer than the other routes. The answers of the three API routes are under 500 bytes, so the
server does not compress them. The two static files are sent as their precompressed `.br` copies.

### Start of an MCP process

An MCP client starts the binary and talks over stdio. Time the spawn up to the end of an
`initialize` call:

```bash
time (printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"probe","version":"0"}}}' \
  | HOME=$(mktemp -d) target/release/ai-intervention-agent > /dev/null)
```

Ten runs gave a median of 20 ms, from 16 ms to 58 ms.

### Size of the page

The page is a WebAssembly module with two small scripts. `cargo xtask build-ui` writes the files
into `crates/ai-intervention-agent/assets/wasm/`, and `cargo xtask size-gate` prints their sizes
and fails when the Brotli total is above the budget of 430 KB, which is 430,000 bytes. The budget is
set in `xtask/src/ui.rs`.

```bash
cargo xtask size-gate
```

```text
file                raw        gzip      brotli
boot.js            1698         906         701
app.js           137195       20183       16606
app_bg.wasm     1291658      506012      402420
total           1430551      527101      419727
budget 430 KB = 430000 bytes brotli: ok
```

The total is 10,273 bytes under the budget. The numbers depend on the compiler and the platform:
the same commit gives 418,842 on Linux. `--budget-kb N` tries another budget, and `--dir DIR`
reads another folder.

`cargo xtask size-report` builds the page once more with its function names kept and prints where
the bytes go: code and data by section, code by crate and by module, the biggest functions, and the
biggest data segments. `-n N` sets how many rows each list shows. It writes none of the files of
`build-ui` and checks no budget.

## What has no gate

`cargo xtask size-gate` is the only gate on the speed or size of the Rust product. No check fails
on startup time, memory, or the answer time of a route. The VS Code extension has its own size
budgets: `tests/test_vscode_heavy_asset_budget_r452.py` for known heavy assets and
`tests/test_vscode_vsix_size_budget.py` for the packed VSIX.

## The page on first load

`/` answers with the page shell. The head preloads three libraries that the page keeps
(`prism.css`, `marked.js`, `prism.min.js`) and writes the same `?v=` on each preload and on the
tag that uses it. The page code loads through one module script,
`/static/js/wasm/boot.js?v=<12 hex digits>`. `boot.js` fetches `app.js` and `app_bg.wasm` with the
same `?v=`, so the three files cannot come from two builds.

The shell is 97,590 bytes. It is 15,942 bytes for a client that accepts Brotli. Measure it with
`curl -s -H 'Accept-Encoding: br' -o /dev/null -w '%{size_download}\n' http://127.0.0.1:18080/`.

When `[web_ui] language ∈ {'en', 'zh-CN', 'zh-TW'}` (anything except `'auto'`), the page inlines the
matching `static/locales/<lang>.json` as `window._AIIA_INLINE_LOCALE` (with `<` escaped as
`\u003c`). The default `'auto'` setting does not inline. The browser fetches the locale file
instead.

## How the server sends static files

### Minified copies

`scripts/minify_assets.py` writes `.min.js` and `.min.css` files next to the sources under
`src/ai_intervention_agent/static/js` and `static/css`. The server sends the `.min` file in place
of the source when it exists and is not stale. The script skips existing `.min.*` files, `prism-*`,
`tex-mml-*`, and `marked.js`.

```bash
uv run python scripts/minify_assets.py
uv run python scripts/minify_assets.py --check    # exit 1 if stale
uv run python scripts/minify_assets.py --force    # ignore mtime
```

The pre-commit hook `check-static-minified-fresh` runs `--check` on `static/css` and `static/js`.
A rewritten `.min` file is newer than its compressed copies, so run the precompress script after
`minify_assets.py --force`.

### Precompressed gzip and Brotli

`scripts/precompress_static.py` scans `static/css`, `static/js`, `static/locales`, and
`static/lottie`. It skips files under 500 bytes and compressed extensions (`.gz`, `.br`, images,
fonts, and so on). Gzip uses level 9 with `mtime=0`. Brotli uses quality 11 when the `brotli`
package is installed.

```bash
uv run python scripts/precompress_static.py
uv run python scripts/precompress_static.py --check
uv run python scripts/precompress_static.py --no-brotli
uv run python scripts/precompress_static.py --clean --dir /tmp/static-copy
```

`--clean` deletes every copy under the folders it scans, including the copies in git. Give it
`--dir` to clean one folder, or restore the copies with `git checkout -- src/ai_intervention_agent/static`.
The header of a `.gz` file records the operating system. A run with another Python build than the
one that wrote the committed copies can rewrite a `.gz` file whose source did not change. The
compressed data stays the same.

The server sends the `.br` copy when the client accepts Brotli and the copy is fresh, else the
`.gz` copy, else the file itself. A copy is fresh when it is at most 10 seconds older than its
source, judged by the modification times that the files had when the binary was built. Every answer
carries `Vary: Accept-Encoding`. `build-ui` writes the `.br` and `.gz` copies of the three page
files itself.

A page or a JSON answer of 500 bytes or more has no precompressed copy, so the server compresses it
on each request. It prefers `zstd`, then `br`, `gzip` and `deflate`, and it uses Brotli at quality 4.

The pre-commit hook `check-static-precompress-fresh` runs `--check` when a file under `static/css`,
`static/js`, or `static/locales` changes. A change under `static/lottie` does not start it, so run
`--check` by hand after one.

### Cache-Control and ETag

| Path | `Cache-Control` |
| --- | --- |
| `/static/js/`, `/static/css/`, `/static/locales/` with a `?v=` value | `public, max-age=31536000, immutable` |
| the same folders without `?v=` | `public, max-age=86400` |
| `/static/lottie/` | `public, max-age=2592000, immutable` |
| `/sounds/`, `/icons/` except `.ico` | `public, max-age=604800` |
| `/icons/*.ico` | `no-cache` |
| `/manifest.webmanifest` | `public, max-age=3600` |
| `/offline.html` | `public, max-age=600` |
| `/notification-service-worker.js` | `no-cache, no-store, must-revalidate`, with `service-worker-allowed: /` |
| `/favicon.ico` | `no-cache, no-store, must-revalidate` |

A static answer with a status of 400 or more carries `no-store`, so a browser does not keep an error
for a year. A file answer carries an `ETag`. A client can send `If-None-Match` and receive
`304 Not Modified`. `/offline.html` is rendered, so it has no `ETag`.

### Service worker caching

The page registers `/notification-service-worker.js` when `serviceWorker` exists and the page is a
secure context. The worker is the file `static/js/notification-service-worker.js`. Constants:

| Constant | Value |
| --- | --- |
| `STATIC_CACHE_NAME` | `aiia-static-v2` |
| `OFFLINE_CACHE_NAME` | `aiia-offline-v11` |
| `OFFLINE_FALLBACK_URL` | `/offline.html` |
| `OFFLINE_ASSET_URLS` | `/static/lottie/overview.json` |
| `MAX_ENTRIES` | 200 |

`CACHE_FIRST_PATTERNS` covers `/static/css/`, `/static/js/`, `/static/lottie/`,
`/static/locales/`, `/static/images/`, `/icons/`, `/sounds/`, `/fonts/`, and
`/manifest.webmanifest`. The three page files sit under `/static/js/wasm/`, so the worker caches
them like the other scripts.

Behavior:

- GET only, same origin only.
- Skips requests whose `Accept` contains `text/event-stream` (SSE).
- Whitelisted static assets use stale-while-revalidate (`tests/test_sw_static_cache_r21_2.py`).
- Navigation failures serve cached `/offline.html` from `OFFLINE_CACHE_NAME`.
- The install fetches `/offline.html` and each file of `OFFLINE_ASSET_URLS` into `OFFLINE_CACHE_NAME`. The
  offline page draws its animation from the file, so it must be there when the server is down. A request
  for such a file answers from this cache first. A file that the install could not fetch comes from the
  network and is kept for the next time.
- Bump `OFFLINE_CACHE_NAME` when the offline page or a file of `OFFLINE_ASSET_URLS` changes
  (`tests/test_empty_and_offline_pages_reach_aa_r995.py` holds a digest of each for every name).

The worker does not cache `/api/*` or HTML documents.

### Heavy assets and offline use

Large bundles stay in-tree for offline and air-gapped installs:

- `packages/vscode/mathjax` (MathJax) for VSIX math rendering.
- `packages/vscode/vendor/terminal-notifier` for the macOS notification banner.
- `src/ai_intervention_agent/static/js/tex-mml-chtml.js` (served compressed, loaded on demand).

The size budget of these files is in `tests/test_vscode_heavy_asset_budget_r452.py`. The size of the
packed VSIX is in `tests/test_vscode_vsix_size_budget.py`.

CDN offload is out of scope for the default offline contract.

### Related tests

| Area | Test file |
| --- | --- |
| Static routes, encodings, conditional requests | `crates/ai-intervention-agent/tests/static_routes.rs` |
| Page files route, `?v=` and the CSP | `crates/ai-intervention-agent/tests/s1b_wasm_route.rs` |
| Service worker and the page files | `crates/ai-intervention-agent/tests/s1b_service_worker.rs` |
| Static header rules against recorded answers | `crates/ai-intervention-agent/tests/vectors_assets_http.rs` |
| Service worker constants | `tests/test_sw_static_cache_r21_2.py` |
