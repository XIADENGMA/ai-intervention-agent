# Brief W26-c: the VS Code extension against the Rust server (second run)

Slice name: `vscode-connect`. Branch: `rust-rewrite-vscode-connect`. Read `docs/rust-rewrite/worker-guide.md` first.

## Where the last run ended

The first run ended on its 150-minute limit and committed nothing. The WIP commit holds all of it: the harness in `tools/vscode-connect/` (`run.sh`, `host.mjs`, `page.mjs`, `cors.mjs`, `ext.mjs`, `lib.mjs`, `panel.mjs`, `proxy.mjs`, `report.mjs`, `host/` for the real VS Code run) and the page `docs/rust-rewrite/api/vscode-connect.md` (208 lines). The page says "no product code changed" and lists three differences under Findings, but the last run did not show a full run of `run.sh` on both columns. Treat every number in the page as unproven until you have run it.

## What to do now

1. `cargo build -p ai-intervention-agent`, then `AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python tools/vscode-connect/run.sh` (Playwright is in `/private/tmp/aiia-pw`; Chromium and WebKit are installed there). Read the totals. Every check must be `pass` in both columns, `same` between them, or a difference that you explain in the page (a difference that is a bug of the Rust server: fix it in the owner's module with a small change and a test; a difference that is a bug of the harness: fix the harness).
2. Run the whole thing three times in a row. A check that changes between runs is a flake: find its cause and fix it.
3. `node tools/vscode-connect/host/run.mjs --dry-run`. Run the real VS Code (`/Applications/Visual Studio Code.app` is installed; use `--vscode-path` so that nothing is downloaded) if the dry run is clean and one run takes under ten minutes; if VS Code cannot start in this environment, say why in the page and mark that check as skipped. Do not install anything outside `/private/tmp`.
4. Lint what the repository lints: the hooks run on `tools/**/*.mjs` (check `.pre-commit-config.yaml`). Commit after each step. Never commit with `--no-verify`.
5. Put the final table of checks and the three runs in the page, with the date and the commit. Add the decision rows to `docs/rust-rewrite/decisions.tsv`.

The rules, the scope and the report of the first brief stay. Its text follows.

---


Slice name: `vscode-connect`. Branch: `rust-rewrite-vscode-connect`. Read `docs/rust-rewrite/worker-guide.md` first, then `tools/ui-dev/README.md` (Playwright, the oracle, the build of the page).

## Goal

Prove the second half of completion criterion 10 of `docs/rust-rewrite/PLAN.md`: the VS Code extension connects to the Rust server and works. The extension stays as it is. You do not edit anything under `packages/vscode/`. If the extension needs a change to work, the Rust server is wrong. Fix the server (small change, with a test) or write it under Open questions.

The extension has two parts. The host (`extension.ts`, `webview.ts`, `sse-parser.ts`, `net-utils.ts`, `server-url.ts`) runs in VS Code. It polls `/api/tasks`, reads the stream `/api/events` and reads `/api/config` and `/api/get-notification-config`. The page of the panel (`webview-ui.js`, `webview-settings-ui.js`, `webview-helpers.js`, `webview-notify-core.js`, `webview-state.js`, `slash-commands.js`, `i18n.js`) runs in a webview. It calls `/api/tasks`, `/api/tasks/<id>/...`, `/api/submit`, `/api/config`, `/api/events`, `/api/get-feedback-prompts`, `/api/update-feedback-config`, `/api/update-notification-config`, `/api/test-bark` and `/api/system/network-base-url-status`.

## What exists

- The host tests in `packages/vscode/test/*.test.js` run in a real VS Code through `scripts/run_vscode_host_tests.mjs`. They use a fake Web UI (see `host-sse-hardening.test.js`). They never touch the Python backend, so they must pass unchanged.
- The contract scenarios and vectors hold the answers of every route that the extension uses, against the Python server. `contract/routes.json` lists the routes.
- `tools/ui-dev/lib.mjs` and the scripts in `tools/browser/` start the Rust server (`startRust`), the oracle (`startOracle`) and Playwright 1.64.0 (Chromium and WebKit; `tools/ui-dev/README.md` has the setup). Reuse these helpers. `/Applications/Visual Studio Code.app` is installed. Do not start it in this slice (see Out of scope).
- `node_modules` of the main checkout holds the toolchain of the extension. Do not edit or delete anything in the main checkout. In your worktree, run `npm ci` in `packages/vscode` only if a step needs it, and say so.

## What to build

1. `tools/vscode-connect/`: a harness that starts the Rust binary as a Web UI on a free port with its own state directory and config, and a small static server for the files of the extension.
2. Host level, in Node, with no VS Code. Import the real `sse-parser.ts`, `net-utils.ts` and `server-url.ts` (compile them with the tool that the extension already uses to build). Read `/api/events` of the Rust server with the real parser, create tasks over HTTP, and check the events in order: the first event, the task events, the `config_changed` event after an edit of `config.toml`, the heartbeat, and the reconnect with `Last-Event-ID`. Poll `/api/tasks` with the real helper and compare the answer with the shape that the host code reads (`extension.ts`). Then run the same with the Python oracle and compare the events and the shapes. A difference is a finding.
3. Page level, in real browsers (Chromium and WebKit). Build the page of the panel the way the host does. Call `_getHtmlContent` of `webview.ts` with a small stub of `vscode.Webview` (`asWebviewUri` maps to your static server, `cspSource` is the origin of that server), and serve the result. Put a stub `acquireVsCodeApi` in an init script: `postMessage` records every message, and the harness sends the messages that the host sends (`serverUrl`, language, settings). Then check against the Rust server:
   - the panel shows the tasks that the test created over HTTP, with the text, the options and the images;
   - a task that is created after the page opened shows without a reload (the stream works), and a task that another client answers goes away;
   - an answer sent from the page (text, an option, an image) reaches the server, and `GET /api/tasks/<id>` shows it;
   - the settings of the panel load and save (`/api/get-notification-config`, `/api/update-notification-config`, `/api/get-feedback-prompts`, `/api/update-feedback-config`) and the Bark test route answers as in the oracle;
   - the page works when the page origin is not the origin of the server. The webview has the origin `vscode-webview://<id>`. Send that `Origin` on the requests (a Playwright route, or a direct fetch with the header) and check the preflight and the answers for every route above, with the exact headers of the oracle. If the oracle allows a set of origins, the Rust server must allow the same set;
   - the messages that the page sends to the host (`log`, `notify`, `keepImages`, `langDetected`, `requestClipboardText`) are the same as with the oracle for the same story.
4. Run the three steps against the oracle too (`AIIA_ORACLE_PYTHON`). The report lists every check with `rust` and `oracle` side by side.
5. `tools/vscode-connect/run.sh`: runs steps 2 to 4 and prints one line per check. Write `docs/rust-rewrite/api/vscode-connect.md` in the form of the other maps, with the command to run it by hand.
6. A host test for real VS Code: `tools/vscode-connect/host/rust-server.test.js`, with a runner that starts the Rust binary, sets `serverUrl`, opens the panel, creates a task over HTTP and answers it from the page. Write it and check that it loads (a syntax check and a dry run of the runner without VS Code). Do not run it in VS Code in this slice.

## Rules

- Every check owns its state directory, home, temp directory and ports. A wait has a deadline and a message that shows the logs of every process. No `sleep` stands in for an event.
- Do not edit the Python baseline and do not edit `packages/vscode/`. Do not weaken a test that exists.
- A check that cannot run here (no Playwright, no oracle Python) says so and is marked skipped. A skipped check is not a pass, and the report says how many were skipped.
- Probe edits of product code are allowed only to see a check fail. Undo each one with `git checkout -- <file>` in the same shell command, and read `git diff --stat` before every commit.
- Every difference between the Rust server and the oracle that a check shows goes into `docs/rust-rewrite/decisions/vscode-connect.tsv` with the evidence, and then it is either fixed in Rust or listed under Open questions.

## Out of scope

Starting the real VS Code (the author of this brief decides when). Packaging the `.vsix`. Changes to the extension. The new Rust page (its own scripts cover it).

## Report

List each check with the test that holds it, the engine, and the result for Rust and for the oracle. Name each difference. Say which parts of the extension no check reaches.
