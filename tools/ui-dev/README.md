# Dev server and browser test helpers for the Rust page

The Rust page (`crates/aiia-ui`, built to WebAssembly) reaches a browser in two ways:

- From the Rust server. It answers `/` with the loader of the page and serves the three files. This needs no Python.
- Through a proxy in front of the Python oracle. The oracle is the Python product at the tag `python-oracle-final`. It answers the API. A proxy serves a copy of the oracle's HTML shell with the WebAssembly loader in place of the old scripts. Everything else goes through to the oracle.

With the proxy you get two addresses that show the same server:

- the Rust page, from the proxy;
- the old page, from the oracle itself, with the old scripts.

Open both and compare what a row of `docs/rust-rewrite/frontend/parity-checklist.md` names.

## Setup

1. `cargo xtask build-ui` writes `crates/ai-intervention-agent/assets/wasm/`. Run it after every change of the page code. `cargo xtask size-gate` checks the size budget. `cargo xtask size-report` builds the page once more with the name section kept, in a folder of the target directory, and prints where the bytes go: the sections (code, data, imports), the code by crate and by module, the biggest functions and the biggest data segments. It writes none of the files of `build-ui` and checks no budget. `--module FILE` reads a module that has its names, so a `wasm-opt` experiment needs no build.
2. Install Playwright once, outside the repository: `mkdir -p /private/tmp/aiia-pw && cd /private/tmp/aiia-pw && npm i playwright@1.64.0`. Version 1.64.0 matches the browsers in `~/Library/Caches/ms-playwright` (`chromium-1248`, `webkit-2370`). A newer Playwright wants other builds.
3. Only for the scripts that need the oracle: make a worktree of the tag and name it.

    ```text
    git worktree add /private/tmp/aiia-oracle python-oracle-final
    export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
    export AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python
    ```

    `AIIA_ORACLE_PYTHON` is a Python that has the packages of the oracle. A worktree of the tag has no `.venv`, so use the one of the main checkout. A script that needs the oracle and finds none prints `skipped:` with these steps and exits with status 0. `tools/browser/s11_story.mjs` needs no oracle.

## Commands

```text
node tools/ui-dev/serve.mjs [--lang auto|en|zh-CN|zh-TW] [--work DIR] [--prompt TEXT] [--options "A|||B"]
node tools/ui-dev/example.mjs [--engine chromium|webkit|chromium,webkit]
node tools/browser/s1b_server.mjs [--engine chromium|webkit|chromium,webkit] [--binary PATH] [--out FILE]
```

`serve.mjs` keeps running until Ctrl-C. Use it to look at the page by hand, or to point `ego-browser` at it. `example.mjs` is a model for a slice test: copy it to `tools/browser/<slice>.mjs` and replace the body of `main`. `tools/browser/s1_foundation.mjs` is a large real one. `tools/browser/s1b_server.mjs` tests the Rust server that sends the page: it needs the binary (see "The Rust server" below).

## What `lib.mjs` gives you

| Name | What it is |
| --- | --- |
| `REPO`, `WASM_DIR`, `FIXED_NONCE` | Paths and the nonce of the shell copy. |
| `loadPlaywright()` | The Playwright of `PLAYWRIGHT_DIR`. |
| `oracleRoot()`, `oraclePython()` | The folder of the oracle (`AIIA_ORACLE_ROOT`) and its Python (`AIIA_ORACLE_PYTHON`). They throw `OracleMissing` with the steps of setup 3 when there is none. |
| `oracleUnavailable()`, `skipWithoutOracle()` | The reason there is no oracle, or null. The second prints `skipped: <reason>` and exits with status 0. Every script that needs the oracle calls it first. |
| `startOracle({ work, prompt, options, env })` | Starts the Python Web UI on a free port with a fresh state directory. The process runs in the oracle folder with `PYTHONPATH` set to its `src`. Returns `{ port, base, state, configPath, render(lang), setLanguage(lang), stop() }`. `prompt` and `options` make the first task. |
| `makeShell(html, csp, version)` | The page of the oracle with the loader of the Rust page. Returns `{ html, csp }`. |
| `startProxy(backend, { serveWasm })` | The server in front. Returns `{ state, port, base, close, hold }`. See below. |
| `startSite({ work, lang, prompt, options, env })` | The three above, ready for a page. Returns `{ oracle, site, version, stop() }`. |
| `openPage(context, url, { waitStarted, timeoutMs })` | Opens a page and waits for the console line `[aiia] started`. Returns `{ page, logs }`. `logs` holds the console messages, the page errors and the failed requests. |
| `captureConsole(page, logs)`, `onConsole(page, handler)` | Collect the console messages of a page as `{ type, text }`. They cut the Firefox suffix ` {file: "..." line: N}` from a line and count the two Firefox warnings that no page owns (`LEFT_OUT` in `lib.mjs`). A script uses them in place of `page.on("console", ...)`. |
| `consoleEntry(engine, message)`, `engineOf(page)` | The entry of one message for an engine, or null for a line that is left out. The name of the engine of a page. |
| `allowNoise(pattern, reason)` | Name a console line that a test provokes. K-02 counts it as allowed. |
| `fetchReadable(route)` | `route.fetch()` that asks for gzip. Playwright 1.64 cannot decode the zstd that the oracle answers when the request allows it. |
| `holdColorScheme(page, scheme)` | In Firefox, loads the page again with `emulateMedia` when its first document does not see `scheme`. Gives true when it reloaded. Other engines return false. See `tools/browser/README.md`, "Firefox". |
| `wasmManifest()` | The build of the page: `{ version, ... }`. |
| `rustBinary()` | The path of the Rust binary: `AIIA_RUST_BINARY`, else the debug binary of `CARGO_TARGET_DIR` (default `target`). |
| `startRust({ work, binary, prompt, options, language, env })` | Starts the Rust Web UI. Returns `{ port, base, state, configPath, log(), stop() }`. See "The Rust server". |

The proxy:

- `site.state.log` lists every request that reached the proxy as `{ method, path, search }`.
- `site.state.shells` maps a name to `{ html, csp }`. `site.state.variant` names the one that `GET /` returns. Put a changed shell in a new name to test a page the code cannot bind.
- `site.hold(path)` holds the answers for `path` until you call the function it returns. The request reaches the proxy and waits, as a slow network makes it wait.
- `site.state.patches.set(path, (json) => json)` rewrites the JSON of the oracle's answer for `path`. Use it to make a state that the oracle does not produce by itself.

## Things to know

- The oracle answers `429` when a client asks too fast. A test that loads many pages waits and asks again, as `oracle.render` does.
- The oracle keeps its config in `oracle.configPath`. It reads the file again within a second or two.
- Locale files come with `?v=` and the browser caches them for a year. A hold or a patch on one of them works only in a fresh browser context.
- The oracle runs with an isolated `HOME`. It never reads your real config or tasks.
- Create more tasks through the API of the oracle (`POST /api/tasks`). Read `docs/rust-rewrite/frontend/api-usage.md` for the shape of every request.

## The Rust server

The binary embeds the folder `crates/ai-intervention-agent/assets/wasm/` when it is built, so a new build of the page needs a new build of the binary:

```text
cargo xtask build-ui
cargo build -p ai-intervention-agent
```

`startRust({ work })` then starts `web --host 127.0.0.1 --port <free>`. The process gets a clean environment, an isolated `HOME` and a config file that is a copy of `config.toml.default`, so it never reads yours. `language` writes `web_ui.language` into that file before the start. `env` adds variables. The call waits for `/api/health` and fails with the log of the server if the process stops. A binary that holds no build still starts. It answers `/` with a plain page that says to run `cargo xtask build-ui`.

It returns `{ port, base, state, configPath, log(), stop() }`. `log()` is the text that the server printed. There is no `render(lang)` as for the oracle: the Rust server reads the config file once, when it starts, so a test that needs another language starts another server.

To hold or patch an answer in front of the Rust server, pass it to the proxy and let the proxy leave the files alone:

```js
const rust = await startRust({ work });
const proxy = await startProxy(rust, { serveWasm: false });
```

The rate limit of the Rust server is the one of the Python server: one client may ask `/` ten times a second and 60 times a minute. The files of the page are exempt.
