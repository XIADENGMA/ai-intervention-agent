# Dev server and browser test helpers for the Rust page

The Rust page (`crates/aiia-ui`, built to WebAssembly) reaches a browser in two ways:

- From the Rust server. It answers `/` with the loader of the page and serves the three files. This needs no Python.
- Through a proxy in front of the Python oracle. The oracle is the Python product at the tag `python-oracle-final`. It answers the API. A proxy serves the HTML of the current Rust page with the WebAssembly loader, the current static files of this checkout, and the manifest, icons, sounds and worker script of this checkout. The API goes through to the oracle. The old page stays on the oracle, with the old scripts and the frozen files.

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
    (cd /private/tmp/aiia-oracle && uv sync --frozen --no-install-project --no-dev)
    export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
    export AIIA_ORACLE_PYTHON=/private/tmp/aiia-oracle/.venv/bin/python
    ```

    The `uv sync` line puts the packages of the old product (Flask, FastMCP and others) in `/private/tmp/aiia-oracle/.venv`, and `AIIA_ORACLE_PYTHON` names the Python of that environment. Do not use the `.venv` of this checkout: its lock file holds the development tools only, so `uv sync` here removes the packages of the oracle. A script that needs the oracle and finds none prints `skipped:` with these steps and exits with status 0. `tools/browser/s11_story.mjs` needs no oracle.

    Keep the worktree as the tag has it. `startOracle` calls `assertOracleUnchanged`, which stops the start when a tracked file of the worktree has a change, and the message names the files. A copied-in page makes the comparisons untrue and the run does not say so: the old product answers 404 for a file that only the new page asks for, and a comparison of the old page with the new one sets the new page against itself. Files that git does not track (`.venv`, caches) do not count. A vector with a changed page is recorded in a second worktree (`tools/golden/README.md`).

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
| `loadPlaywright()`, `FIREFOX_PREFS` | The Playwright of `PLAYWRIGHT_DIR`. Its `firefox.launch()` adds `FIREFOX_PREFS` to the preferences of the call (a value in the call wins). The one preference is `network.http.network-changed.timeout`, 600 s: without it Firefox closes a quiet event stream five seconds after the host reports a network change. See `tools/browser/README.md`, "Firefox". A script gets Playwright through this function and sets no preference of its own. |
| `startFirefox({ prefs })`, `connectMarionette({ port })` (`marionette.mjs`) | A Firefox with Marionette, for what a Playwright script cannot do: run a script with chrome privileges. `startFirefox` starts a Firefox of its own. `connectMarionette` joins the Firefox that Playwright started with `args: ["-marionette", "-remote-allow-system-access"]` (port 2828, after a page is open). Both give `{ content(script), chrome(script), getPref(name), sendNetworkChange(kind), consoleLines(pattern) }`. `sendNetworkChange()` sends the notification that the network link service of macOS sends, so a test can make the cut that a real network change makes. |
| `oracleRoot()`, `oraclePython()` | The folder of the oracle (`AIIA_ORACLE_ROOT`) and its Python (`AIIA_ORACLE_PYTHON`). They throw `OracleMissing` with the steps of setup 3 when there is none. |
| `assertOracleUnchanged(root)` | Throws when a tracked file in the git worktree `root` has a change (the default is `oracleRoot()`). It does not look at this checkout, at a folder that is no git worktree, or at a copy of the tag inside another repository. `startOracle` calls it before it starts the process. See setup 3. |
| `oracleUnavailable()`, `skipWithoutOracle()` | The reason there is no oracle, or null. The second prints `skipped: <reason>` and exits with status 0. Every script that needs the oracle calls it first. |
| `startOracle({ work, prompt, options, env })` | Starts the Python Web UI on a free port with a fresh state directory. The process runs in the oracle folder with `PYTHONPATH` set to its `src`. Returns `{ port, base, state, configPath, render(lang), setLanguage(lang), stop() }`. `prompt` and `options` make the first task. When the Rust binary answers `--version`, the process also gets a record of the package that says the oracle is installed as that version (`installOracleVersion`), so both pages show one number. |
| `rustVersion(binary)`, `installOracleVersion(dir, version)` | The number that `binary --version` prints, or null. A `*.dist-info` folder in `dir` that tells `importlib.metadata` that the oracle is installed as `version`. `startOracle` uses both. The oracle reads its number from the installed package and, when there is none, from its own `pyproject.toml`, which holds 1.9.2. The Rust program says what its `Cargo.toml` says, and both pages show the number in the settings dialog. Without the record, a run on a later version fails every check that reads that text. |
| `makeShell(html, csp, version)` | The page of the oracle with the loader of the Rust page. Returns `{ html, csp }`. |
| `startProxy(backend, { serveWasm, serveProduct })` | The server in front. Returns `{ state, port, base, close, hold }`. `serveProduct` answers the current static files of this checkout, and the manifest, icons, sounds and worker script of this checkout, and `/offline.html` as a Rust server sends it (`currentOfflinePage()`, read once for each process; the oracle has the old page, and still answers where no Rust server starts). Leave it off for the old page. See below. |
| `startSite({ work, lang, prompt, options, env })` | The three above, ready for a page. Returns `{ oracle, site, version, stop() }`. |
| `openPage(context, url, { waitStarted, timeoutMs, rust })` | Opens a page and waits for the console line `[aiia] started`. Returns `{ page, logs }`. `logs` holds the console messages, the page errors and the failed requests. Pass `waitStarted: false` for a page that cannot start on purpose, and `rust: true` when the page is a Rust page that prints no `[aiia]` line. |
| `trackPage(page, { rust })` | Puts a page that a script opens with `context.newPage()` into K-02. `openPage` does it for its pages. A page counts for K-02 when it printed an `[aiia]` line, or when `rust: true` says that it is a Rust page. Returns the `logs` of the page. |
| `captureConsole(page, logs)`, `onConsole(page, handler)` | Collect the console messages of a page as `{ type, text }`. They cut the Firefox suffix ` {file: "..." line: N}` from a line and count the two Firefox warnings that no page owns (`LEFT_OUT` in `lib.mjs`, each with a bound that K-02 checks). A script uses them in place of `page.on("console", ...)`. |
| `consoleEntry(engine, message)`, `engineOf(page)` | The entry of one message for an engine, or null for a line that is left out. The name of the engine of a page. |
| `allowNoise(pattern, reason)`, `allowNoiseIn(logs, pattern, reason)`, `explainNoise(reason, explain)` | Name a console line that a test provokes. K-02 counts it as allowed and prints it, with its reason, in a `K-02 allowed` line. The first covers every page of the run. The second covers the one page that owns `logs`. The third takes a function `(logs) => Set` that returns the entries of a page that the test explains by what the page did (the oracle answered 429, for one). The line of a failed request (Chromium and WebKit write one, Firefox none) is matched together with its route, as `noiseText` makes it, so the pattern for it names the route that the test makes fail. The reason is at least 20 characters, and `tests/test_browser_scripts_firefox.py` rejects a pattern with fewer than 12 characters of text (8 for `allowNoiseIn`) and a pattern for a failed request that has no route. |
| `noiseText(entry)` | What K-02 matches an allowance against. It is the text of the entry. For the line of a failed request it goes on with ` @ ` and the path and query of the request, for example `Failed to load resource: the server responded with a status of 500 (Internal Server Error) @ /api/tasks/t1/submit`. The entry keeps its own text, so a check that compares two pages reads the same text. A function for `explainNoise` calls it to read the route. |
| `fetchReadable(route)` | `route.fetch()` that asks for gzip. Playwright 1.64 cannot decode the zstd that the oracle answers when the request allows it. |
| `holdColorScheme(page, scheme)` | In Firefox, loads the page again with `emulateMedia` when its first document does not see `scheme`. Gives true when it reloaded. Other engines return false. See `tools/browser/README.md`, "Firefox". |
| `wasmManifest()` | The build of the page: `{ version, ... }`. |
| `rustBinary()` | The path of the Rust binary: `AIIA_RUST_BINARY`, else the debug binary of `CARGO_TARGET_DIR` (default `target`). |
| `startRust({ work, binary, prompt, options, language, env })` | Starts the Rust Web UI. Returns `{ port, base, state, configPath, log(), stop() }`. See "The Rust server". |

The proxy:

- `site.state.log` lists every request that reached the proxy as `{ method, path, search }`.
- `site.state.streams` lists each event stream (`/api/events`) as `{ path, openedAt, endedAt, by }`. `by` says what ended it: `browser`, `backend end`, `backend close` or `backend cut`. A stream that the browser ended with no action of the page is a sign that the browser cut it (see "Network change" in `tools/browser/README.md`).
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
