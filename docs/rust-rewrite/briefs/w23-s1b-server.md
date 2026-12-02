# Brief W23: serve the Rust page from the Rust server (slice S1b)

Slice name: `s1b-server`. Branch: `rust-rewrite-s1b-server`. Read `worker-guide.md` first, then `docs/rust-rewrite/frontend/s1-integration.md` (part 1 is your spec), then `tools/ui-dev/README.md`.

## Goal

Today the Rust page (`crates/aiia-ui`, built to WebAssembly by `cargo xtask build-ui`) runs only behind the test proxy of `tools/ui-dev/`. The Rust server must serve it itself, behind a switch, so that the page slices test against the real server. With the switch off, every byte that the server sends today stays the same.

## What to do

Follow part 1 of `s1-integration.md` step by step.

1. **The template.** Apply the switch with `tools/golden/ui_template_switch.py apply <template>` to `src/ai_intervention_agent/templates/web_ui.html`. The Python baseline renders the same file, so its output must not change: run the script's `check` and keep its result in the evidence file. Do not retype the change by hand. The main checkout has uncommitted edits of the same file. Do not touch that checkout. Keep your change to what the script does, so that the lead can redo it there.
2. **The flag.** `wasm_ui` is on when `AIIA_WASM_UI` is `1`, `true`, `yes` or `on` in any case. Read it once at start, through the `Env` trait of the config slice or the settings loader of the web core, so that tests can set it without touching the process environment. Put the flag and the build version in `AppState` (one field, one constructor line).
3. **The assets.** Embed `crates/ai-intervention-agent/assets/wasm/` (`boot.js`, `app.js`, `app_bg.wasm`, the `.br` and `.gz` copies and `manifest.json`) the way the other assets are embedded. The folder is untracked build output: the crate must compile without the files (`.gitkeep`), and a server that starts with the flag on and no `manifest.json` stops at start with the message `run cargo xtask build-ui`. Check how `build.rs` or `rust-embed` handles a folder that changes between builds, and make a rebuild of the binary pick up a new build of the page.
4. **The route.** `GET /static/js/wasm/{name}` for the three names of the manifest. Any other name is a 404 with the same body as an unknown static file. Register it before the generic static route. Headers, caching, compression and `?v=` rules are in section 1.5 and 1.6. `app_bg.wasm` is `application/wasm`. The path stays public (the token wall already exempts `/static/js/`): add a scenario that proves it.
5. **The CSP.** With the flag on, the `script-src` prefix gains `'wasm-unsafe-eval'`. With it off, the header is the old one byte for byte.
6. **The page.** `render_index` passes `wasm_ui` and `wasm_version` to the template. With the flag off the page must equal the old page byte for byte (the contract scenarios for `GET /` prove it). With it on, the page has one loader tag with the nonce, none of the project scripts that section 1.3 removes, and the inline globals.
7. **The service worker.** No change, as section 1.7 says. Add a test that reads `notification-service-worker.js` and shows that the three files fall under its cache-first rule.
8. **The dev helper.** Add `startRust({ work, binary, env })` to `tools/ui-dev/lib.mjs`. It starts the Rust binary (`web --host 127.0.0.1 --port <free>`, `AIIA_WASM_UI=1`, an isolated `HOME`, a config file written from `config.toml.default`) and waits for `/api/health`. It returns the same shape as `startOracle` where that makes sense. Add `tools/browser/s1b_server.mjs`: start the Rust binary, open the page in Chromium and WebKit, check that it starts (`[aiia] started`), that the console has no error, that the three files come with the same `?v=` and the right `Content-Type`, and that the page shows the same text as the page behind the proxy of `tools/ui-dev/` in each of the three languages. Update the README of `tools/ui-dev/`.

## Rules for this slice

- Do not edit anything under `crates/aiia-ui*`, `crates/aiia-types` or `crates/aiia-contract/src/mcp`. Other workers own them.
- Do not edit `src/web/routes/{events,sse_stats}.rs`, `src/web/sse/`, `src/web/routes/tasks/`, `src/web/uploads/`, `src/mcp/` or `main.rs` beyond one line that reads the flag, if you need it. Other workers port those at the same time. A change in `web/state.rs` stays at one field and one constructor line.
- New scenarios are named `s1b_<case>`. They run against both servers with the flag off (they must match) and against the Rust server with the flag on (the Python baseline has no flag: put the expected values in a unit or integration test, not in a golden file).
- Never commit build output (`assets/wasm/`).

## Tests you must write

1. The three template renderings of section 1.3 through the Rust template engine: flag unset, false and true. With the flag off the bytes equal the baseline page of the same configuration.
2. Header tests for the route: types, caching with and without `?v=`, `.br` and `.gz` choice by `Accept-Encoding`, `Vary`, 304 on a matching validator if the static route does it, `HEAD`, a range request if the static route answers ranges.
3. The CSP test with the flag on and off.
4. The start failure without a manifest.
5. The browser script of step 8, in both engines.
6. One mutation check per rule that the tests protect (wrong MIME type, missing token exemption, CSP token missing).

## Hand back

`docs/rust-rewrite/api/s1b-server.md` (what changed, where), `decisions/s1b-server.tsv`, `frontend/evidence/s1b-server.md` (the commands and their results), and the final report.
