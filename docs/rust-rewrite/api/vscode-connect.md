# VS Code connect slice: API map

This page maps what the unchanged VS Code extension asks of the Web UI server to the checks that prove the Rust server answers it as the Python oracle does. Read it before you change a route, a header or an event that `packages/vscode` reads.

- Extension: `packages/vscode`. Host side: `extension.ts`, `webview.ts`, `sse-parser.ts`, `net-utils.ts`, `server-url.ts`. Page side: `webview-ui.js`, `webview-settings-ui.js`, `slash-commands.js`, `webview-notify-core.js`. This slice edits none of it.
- Harness: `tools/vscode-connect/`. `tools/vscode-connect/run.sh` runs the checks that need no VS Code. `tools/vscode-connect/host/run.mjs` runs a suite in a real VS Code.
- Rust: no product code changed. No check found an extension that needs a change in the server. Two differences from the oracle remain. They show in three checks and are listed under Findings.
- Result: see The last run. On 2026-12-03, commit `23c87685`, all 116 checks pass on both servers (113 the same, 3 known differences, 0 skipped), and the suite in a real VS Code 1.148.0 passes 3 of 3 tests on both servers.
- Out of scope: packaging a `.vsix`, edits of the extension, the new Rust page (`AIIA_WASM_UI`).

## By hand

```sh
export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
cargo build -p ai-intervention-agent
export AIIA_ORACLE_PYTHON=/path/to/the/oracle/.venv/bin/python
tools/vscode-connect/run.sh
```

`run.sh` compiles the extension once with its own `tsc -p .` into a folder outside the repository. It then runs the host, page and CORS steps side by side and prints one line for each check:

```
H03  node     rust=pass oracle=pass same  task events arrive in order with new_status and stats, as extension.ts reads them
P03  chromium rust=pass oracle=pass same  a click on a waiting task tab activates it on the server
```

A difference adds up to six lines below its check, `path: rust X | oracle Y`. A skipped check is listed with its reason (`skipped N: reason`) and is never counted as a pass. The last line holds the totals. The exit code is 0 only when no check failed, no difference lacks a reason in `tools/vscode-connect/known.json`, and no step died without a result.

One step, one engine, one check, several runs, or the table of a run:

```sh
tools/vscode-connect/run.sh --only host
tools/vscode-connect/run.sh --only page --engine webkit
tools/vscode-connect/run.sh --only cors --out /private/tmp/aiia-vscode-connect/cors-only
tools/vscode-connect/run.sh --runs 3
node tools/vscode-connect/host.mjs --target rust --only restart --out /private/tmp/h.ndjson
node tools/vscode-connect/cors.mjs --only C34 --only C62 --out /private/tmp/c.ndjson
node tools/vscode-connect/report.mjs /private/tmp/h.ndjson /private/tmp/c.ndjson
node tools/vscode-connect/report.mjs --markdown DIR
node --test tools/vscode-connect/selftest.mjs
```

`--runs N` runs the whole set N times in a row, each run in its own folder with its own state and ports. The report then names every row that changed from one run to the next. Such a row is a flake and the exit code is 1. `report.mjs --markdown DIR` prints the rows of one run folder as the table of The last run. `DIR` is the folder that `run.sh` names in its `out:` line. `selftest.mjs` tests the parts of the harness that decide what a run reports.

The real VS Code (nothing in `run.sh` starts one):

```sh
node tools/vscode-connect/host/run.mjs --dry-run --vscode-path "/Applications/Visual Studio Code.app/Contents/MacOS/Code"
node tools/vscode-connect/host/run.mjs --vscode-path "/Applications/Visual Studio Code.app/Contents/MacOS/Code"
node tools/vscode-connect/host/run.mjs --vscode-path "/Applications/Visual Studio Code.app/Contents/MacOS/Code" --target oracle
node tools/vscode-connect/host/run.mjs
```

The dry run builds every piece, loads the test file, checks the server and makes the lookup that `test-cli` makes for `@vscode/test-electron`. It starts no VS Code and downloads nothing. The second command runs `host/rust-server.test.js` in the installed VS Code against the Rust server. It took 19 s in The last run. The third runs the same suite against the Python server. The fourth has no `--vscode-path`. It downloads VS Code 1.110.0 once, into `AIIA_VSC_CACHE`, and runs the suite in it. That command was not run in this slice. The program of VS Code 1.148.0 is `Contents/MacOS/Code`, and older builds name it `Electron`. `--direct` leaves the recording proxy out, and `--version V` names another version for the download. Run the commands one after the other. Each run writes the same Mocha configuration file in `AIIA_VSC_CACHE`.

### Needs

| Need | For | Without it |
| --- | --- | --- |
| Node 20 or newer | everything | nothing runs |
| the Rust binary (`cargo build -p ai-intervention-agent`) | every Rust column | `run.sh` stops and says how to build it |
| `AIIA_ORACLE_PYTHON`, a Python that imports the baseline | every oracle column | the oracle checks are skipped and counted |
| Playwright with Chromium and WebKit in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`) | the page step | the page checks are skipped and counted |
| `tsc` from `npm ci` in `packages/vscode` | compiling the extension | the error says to run `npm ci` there |
| `@vscode/test-cli` and `@vscode/test-electron` from the same `npm ci` | `host/run.mjs` | the dry run says to run `npm ci` |
| an installed VS Code (`--vscode-path`), or the network for a download | `host/run.mjs` | `test-cli` tries to download 1.110.0 |

### Variables

| Variable | Meaning |
| --- | --- |
| `AIIA_ORACLE_PYTHON` | The Python of the oracle. `tools/golden/serve.py` runs with it. |
| `CARGO_TARGET_DIR`, `AIIA_RUST_BINARY` | Where the Rust binary is. `run.sh` warns when a `crates/**/*.rs` file is newer than it. |
| `AIIA_VSC_WORK` | The parent of the run folders. Default `/private/tmp/aiia-vscode-connect`. Nothing in it is deleted. |
| `AIIA_VSC_BUILD` | A finished `tsc` output to use, so that a step does not compile the extension again. `run.sh` sets it. |
| `AIIA_VSC_TIME_SCALE` | Stretches every deadline, for a busy machine. Default 1. |
| `PLAYWRIGHT_DIR` | The folder with `playwright` installed. |
| `AIIA_VSC_CACHE` | The VS Code download and the generated test configuration of `host/run.mjs`. |
| `AIIA_VSCODE_PATH` | An installed VS Code for `host/run.mjs`. |

## Files

| File | Role |
| --- | --- |
| `run.sh` | The host, page and CORS steps and the report, in one command. |
| `lib.mjs` | `Story`, `startServer`, `api`, `Results`, the fake Bark server, the normalizers. |
| `ext.mjs` | Compiles the extension. Runs the real `extension.js` and `webview.js` under a fake `vscode`. |
| `proxy.mjs` | The static server for the extension files and the webview-origin proxy. `host/run.mjs` uses the proxy as its recording proxy. |
| `panel.mjs` | A real panel in a browser: the real `WebviewProvider`, the real page, a stub of `acquireVsCodeApi`. |
| `host.mjs` | Checks H01 to H25. |
| `page.mjs` | Checks P01 to P16, in Chromium and WebKit. |
| `cors.mjs` | Checks C01 to C65. |
| `report.mjs` | Reads the rows and prints one line for each check, `rust` and `oracle` side by side. `--compare DIR...` sets several runs side by side. `--markdown DIR` prints one run as a table. |
| `known.json` | Differences that are known, each with a reason. |
| `selftest.mjs` | 13 tests of the harness: the record of the proxy, the summary of P15, the comparison of runs, the table. |
| `host/rust-server.test.js`, `host/run.mjs` | The suite and the runner for a real VS Code. |

## How a check is built

- A story is the unit of isolation. Each story owns its state dir, home, temp dir and ports, and starts the servers it needs. No two stories share a file or a port.
- A wait is `story.waitFor(what, probe, { ms, every })`. It has a deadline. On a timeout it names what it waited for and prints the log of every process of the story. No check sleeps in place of an event.
- A check that talks to a route with a rate limit waits on the event (an answer that the proxy recorded) and then reads once. A probe that polls such a route every few milliseconds would be refused with 429.
- Every check runs against the Rust server and the oracle with the same steps. A check records a set of facts. The report compares the two sets after the normalizers.
- The normalizers remove what no two runs can share: the port, the CSP nonce, clock values, the rate limit counters, the order of the tokens of `Allow`, the time in an export file name.

### The host level

The real `sse-parser.js`, `net-utils.js` and `server-url.js` read the streams and the answers. The real `extension.js` and `webview.js` run under a fake `vscode` module and a fake `child_process`. The fake records the status bar, the notifications and the native notifier calls. The extension is never edited. The `extension.js` that runs is what `tsc -p .` makes of `extension.ts`.

### The page level

`WebviewProvider.resolveWebviewView` builds the panel HTML, as VS Code asks it to. A static server plays the part of VS Code for the extension files (`asWebviewUri`, `cspSource`). The page reaches the Web UI server through a proxy. A real panel has the origin `vscode-webview://<id>` and a browser cannot open that scheme. The proxy rewrites the request so that the server sees the panel:

- `Origin` becomes `vscode-webview://<id>`.
- `Sec-Fetch-Site` becomes `cross-site`. `Referer` is dropped.
- `Access-Control-Allow-Origin` in the answer becomes the page origin, so the browser accepts the answer exactly when the server allowed the panel.

The proxy records every exchange with the answer of the server. A stub of `acquireVsCodeApi` records what the page posts and lets the harness send host messages. The server URL reaches the page through `<meta id="aiia-config" data-server-url>` and the CSP `connect-src`, not through a message.

### The CORS level

`cors.mjs` sends requests with `fetch`. For each of the 60 route-method pairs of `contract/routes.json` it sends a preflight and the request for five origins: a panel, the page itself on `127.0.0.1`, `localhost`, a stranger and `null`. It also sends a preflight for an upper-case panel origin and for a text that only looks like one. A request that would act on the host is not sent for an allowed origin: `POST /api/system/open-config-file` and `POST /api/system/notifications/test`. `POST /api/close` and `POST /api/system/rotate-api-token` each get their own server, because they end or change it. The extras C61 to C65 cover compression, 23 spellings of an origin, the write guard, answers that are not a success, and the rate limit.

## What the extension asks of the server

Host side:

| Call | Read by | What the extension needs | Rust | Checks |
| --- | --- | --- | --- | --- |
| `GET /api/events`, with `Accept: text/event-stream`, `Last-Event-ID` and `?last_event_id=` | `extension.ts` `_connectSSE` | The first frame `: connected`. `task_changed` with `task_id`, `old_status`, `new_status` and `stats`. `config_changed`. `heartbeat` after 25 s of quiet. A replay after a last id. No gap warning after a restart. | `web/routes/events.rs`, `web/sse/`, `web/config_sync.rs` | H01 to H07, H20 to H25, C05 |
| `GET /api/tasks` | the status poll | `success`, `tasks[]` with `task_id`, `status`, `prompt`, and `stats.active` and `stats.pending` as numbers | `web/routes/tasks/list.rs` | H08, H09, H20 to H25, C31 |
| `GET /api/config` | `syncServerLanguage` | `language` as a string | `web/routes/config_api.rs` | H10, H21, C04 |
| `GET /api/get-notification-config` | the notification dispatch of `webview.ts` | `status: "success"` and `config` | `web/routes/notify/config_get.rs` | H11, H22, C08 |

Page side:

| Call | Used for | Rust | Checks |
| --- | --- | --- | --- |
| `GET /api/events` | live tasks | `web/routes/events.rs` | P01, P04, P05, C05 |
| `GET /api/tasks`, `GET /api/tasks/<id>` | the tabs and the task on screen | `web/routes/tasks/list.rs`, `detail.rs` | P02, P04, P05, C31, C33 |
| `GET /api/tasks/<id>/images/<n>` | the image of a prompt | `web/routes/tasks/image.rs` | P02, C38 |
| `POST /api/tasks/<id>/activate` | a click on a waiting tab | `web/routes/tasks/activate.rs` | P03, C34 |
| `POST /api/tasks/<id>/submit` | an answer: text, options, images | `web/routes/tasks/submit.rs` | P06, P07, P08, C39 |
| `GET /api/config` | the language of the page | `web/routes/config_api.rs` | P01, C04 |
| `GET` and `POST` of the notification config | the settings | `web/routes/notify/config_get.rs`, `config_update.rs` | P09, P10, C08, C46 |
| `GET /api/get-feedback-prompts`, `POST /api/update-feedback-config` | the prompt settings | `web/routes/notify/feedback_prompts.rs`, `feedback_config.rs` | P11, C07, C44 |
| `POST /api/test-bark` | the Bark test button | `web/routes/notify/bark_test.rs` | P12, C41 |
| `GET /api/skills` | the slash menu | `web/routes/skills.rs` | P13, C16 |
| `GET /api/system/network-base-url-status` | the settings | `web/routes/system/network_url.rs` | P15, C24 |
| the CORS list and headers | every request of the panel | `web/cors.rs` | P15, C01 to C65 |
| the write guard | every `POST` of the panel | `web/origin.rs`, `web/guard.rs` | P03, P06 to P08, P10 to P12, C62, C63 |

The extension sends no `Authorization` header and no token. The routes for the API token are in the CORS matrix only.

## The checks

Host (`host.mjs`, Node, no browser):

| Id | Proves |
| --- | --- |
| H01 | The stream opens with 200 and `text/event-stream`. |
| H02 | The first frame is `: connected` and the real parser sees no event in it. |
| H03 | Task events arrive in order with `new_status` and `stats`, as `extension.ts` reads them. |
| H04 | `config_changed` arrives after `config.toml` is edited. |
| H05 | A reconnect with `Last-Event-ID` replays the events after it, in order, once. |
| H06 | After a replay the stream goes on live with the next id. |
| H07 | A quiet stream gets a heartbeat. |
| H08 | `GET /api/tasks` has the shape that `extension.ts` reads. |
| H09 | After an answer the poll shows the next task active. |
| H10 | `GET /api/config` answers what `syncServerLanguage` reads. |
| H11 | `GET /api/get-notification-config` answers what the notification code reads. |
| H12 | `normalizeServerUrl` keeps the origin of the server. |
| H13 | `discardResponseBody` lets the connection go. |
| H20 | `activate` connects: the stream opens, a poll succeeds, the status bar shows 0. |
| H21 | The host takes the language of the server for its own texts. |
| H22 | A new task over HTTP: `sse.task_changed`, status bar 1, one notification with the prompt. |
| H23 | A task answered over HTTP leaves the count at 0. |
| H24 | A change of `serverUrl` moves the host to the new server. |
| H25 | The host finds its way back to a server that stopped and started again. |

Page (`page.mjs`, each check in Chromium and WebKit): P01 the panel loads, says ready and shows the server as connected. P02 the tasks are shown: tabs, text, options and the image. P03 a click on a waiting tab activates it. P04 a task created over HTTP shows up without a reload. P05 a task answered elsewhere leaves the panel. P06 an answer with an option and text reaches the server. P07 an answer with an image arrives with the same bytes. P08 an answer with an option only. P09 the settings show the notification config. P10 a changed setting is saved. P11 the feedback prompts show and save. P12 the Bark test reaches the server and the server pushes to Bark. P13 the slash menu asks for the skills. P14 the code button asks the host for the clipboard. P15 every request of the panel got the CORS answer that the oracle gives (summary of the proxy record). P16 the messages that the page posted to the host (summary).

CORS (`cors.mjs`): C01 to C60 are one row for each route-method pair of `contract/routes.json`, in the order of the file. C61 the headers for a client that accepts gzip. C62 the allowed-origin set, 23 spellings of an origin, with a preflight and a write for each. C63 the write guard for each `Origin` with each `Sec-Fetch-Site` a browser can send. C64 the answers that are not a success (404, 405, 400) still carry the CORS headers. C65 a 429 still carries them.

## The last run

| What | Value |
| --- | --- |
| Date | 2026-12-03, 12:31 to 12:33 UTC |
| Tree | commit `23c87685`. The commit that adds this section changes only documentation. |
| Binary | `cargo build -p ai-intervention-agent` of that tree, debug profile |
| Commands | `tools/vscode-connect/run.sh --out /private/tmp/aiia-vscode-connect/final-d4`, then `node tools/vscode-connect/report.mjs --markdown /private/tmp/aiia-vscode-connect/final-d4` |
| Machine | macOS 27.2.1 on Apple silicon, load average about 25 (other builds ran) |
| Tools | Node 24.22.1, Playwright 1.64.0 with Chromium 156.0.8078.4 and WebKit 27.2 |
| Time | 1 min 49 s, exit code 0 |

Totals, as `report.mjs` prints them:

```
checks 116: rust pass 116 fail 0 skip 0; oracle pass 116 fail 0 skip 0; same 113 DIFF 0 known 3
```

| Count | Value |
| --- | --- |
| Checks (one for each id and engine) | 116: 65 CORS, 32 page (16 in each of two engines), 19 host |
| Pass | 116 on Rust, 116 on the oracle |
| Fail | 0 on Rust, 0 on the oracle |
| Skipped | 0 on Rust, 0 on the oracle |
| Same facts on both servers | 113 |
| Known differences | 3: C50, C61, C64 |
| Differences without a reason | 0 |

Nothing was skipped. A skip would be listed with its reason, for example that `AIIA_ORACLE_PYTHON` is not set or that Playwright is missing. It would not count as a pass.

Three more runs in a row on the same binary (`run.sh --runs 3`, 12:35 to 12:41 UTC, 5 min 29 s) each printed the totals above. The comparison read 232 rows (116 checks on two servers): stable 232, flaky 0. P15 in WebKit, which failed once in an earlier series of three runs, passed in all three.

The real VS Code suite ran on the same tree. Its results are under The real VS Code suite.

The table is the output of `report.mjs --markdown` for the first run. `Result` is `same` when both servers passed and recorded equal facts. It is `known` when the facts differ and `known.json` gives the reason. `&lt;` and `&gt;` stand for `<` and `>`.

| Check | Engine | Rust | Oracle | Result | What it proves |
| --- | --- | --- | --- | --- | --- |
| C01 | node | pass | pass | same | GET /: preflight and answer for the origins of a panel, the page itself and strangers |
| C02 | node | pass | pass | same | GET /api/capabilities: preflight and answer for the origins of a panel, the page itself and strangers |
| C03 | node | pass | pass | same | POST /api/close: preflight and answer for the origins of a panel, the page itself and strangers |
| C04 | node | pass | pass | same | GET /api/config: preflight and answer for the origins of a panel, the page itself and strangers |
| C05 | node | pass | pass | same | GET /api/events: preflight and answer for the origins of a panel, the page itself and strangers |
| C06 | node | pass | pass | same | GET /api/feedback: preflight and answer for the origins of a panel, the page itself and strangers |
| C07 | node | pass | pass | same | GET /api/get-feedback-prompts: preflight and answer for the origins of a panel, the page itself and strangers |
| C08 | node | pass | pass | same | GET /api/get-notification-config: preflight and answer for the origins of a panel, the page itself and strangers |
| C09 | node | pass | pass | same | GET /api/health: preflight and answer for the origins of a panel, the page itself and strangers |
| C10 | node | pass | pass | same | POST /api/lease: preflight and answer for the origins of a panel, the page itself and strangers |
| C11 | node | pass | pass | same | POST /api/lease/release: preflight and answer for the origins of a panel, the page itself and strangers |
| C12 | node | pass | pass | same | GET /api/loops: preflight and answer for the origins of a panel, the page itself and strangers |
| C13 | node | pass | pass | same | POST /api/notify-new-tasks: preflight and answer for the origins of a panel, the page itself and strangers |
| C14 | node | pass | pass | same | POST /api/reset-feedback-config: preflight and answer for the origins of a panel, the page itself and strangers |
| C15 | node | pass | pass | same | POST /api/session: preflight and answer for the origins of a panel, the page itself and strangers |
| C16 | node | pass | pass | same | GET /api/skills: preflight and answer for the origins of a panel, the page itself and strangers |
| C17 | node | pass | pass | same | POST /api/submit: preflight and answer for the origins of a panel, the page itself and strangers |
| C18 | node | pass | pass | same | GET /api/system/api-token-info: preflight and answer for the origins of a panel, the page itself and strangers |
| C19 | node | pass | pass | same | GET /api/system/health: preflight and answer for the origins of a panel, the page itself and strangers |
| C20 | node | pass | pass | same | POST /api/system/ios-a2hs-dismiss: preflight and answer for the origins of a panel, the page itself and strangers |
| C21 | node | pass | pass | same | GET /api/system/log-level: preflight and answer for the origins of a panel, the page itself and strangers |
| C22 | node | pass | pass | same | POST /api/system/log-level: preflight and answer for the origins of a panel, the page itself and strangers |
| C23 | node | pass | pass | same | GET /api/system/metrics: preflight and answer for the origins of a panel, the page itself and strangers |
| C24 | node | pass | pass | same | GET /api/system/network-base-url-status: preflight and answer for the origins of a panel, the page itself and strangers |
| C25 | node | pass | pass | same | POST /api/system/notifications/test: preflight and answer for the origins of a panel, the page itself and strangers |
| C26 | node | pass | pass | same | POST /api/system/open-config-file: preflight and answer for the origins of a panel, the page itself and strangers |
| C27 | node | pass | pass | same | GET /api/system/open-config-file/info: preflight and answer for the origins of a panel, the page itself and strangers |
| C28 | node | pass | pass | same | GET /api/system/recent-logs: preflight and answer for the origins of a panel, the page itself and strangers |
| C29 | node | pass | pass | same | POST /api/system/rotate-api-token: preflight and answer for the origins of a panel, the page itself and strangers |
| C30 | node | pass | pass | same | GET /api/system/sse-stats: preflight and answer for the origins of a panel, the page itself and strangers |
| C31 | node | pass | pass | same | GET /api/tasks: preflight and answer for the origins of a panel, the page itself and strangers |
| C32 | node | pass | pass | same | POST /api/tasks: preflight and answer for the origins of a panel, the page itself and strangers |
| C33 | node | pass | pass | same | GET /api/tasks/&lt;task_id&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C34 | node | pass | pass | same | POST /api/tasks/&lt;task_id&gt;/activate: preflight and answer for the origins of a panel, the page itself and strangers |
| C35 | node | pass | pass | same | POST /api/tasks/&lt;task_id&gt;/close: preflight and answer for the origins of a panel, the page itself and strangers |
| C36 | node | pass | pass | same | POST /api/tasks/&lt;task_id&gt;/extend: preflight and answer for the origins of a panel, the page itself and strangers |
| C37 | node | pass | pass | same | POST /api/tasks/&lt;task_id&gt;/freeze: preflight and answer for the origins of a panel, the page itself and strangers |
| C38 | node | pass | pass | same | GET /api/tasks/&lt;task_id&gt;/images/&lt;int:index&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C39 | node | pass | pass | same | POST /api/tasks/&lt;task_id&gt;/submit: preflight and answer for the origins of a panel, the page itself and strangers |
| C40 | node | pass | pass | same | GET /api/tasks/export: preflight and answer for the origins of a panel, the page itself and strangers |
| C41 | node | pass | pass | same | POST /api/test-bark: preflight and answer for the origins of a panel, the page itself and strangers |
| C42 | node | pass | pass | same | GET /api/time: preflight and answer for the origins of a panel, the page itself and strangers |
| C43 | node | pass | pass | same | POST /api/update: preflight and answer for the origins of a panel, the page itself and strangers |
| C44 | node | pass | pass | same | POST /api/update-feedback-config: preflight and answer for the origins of a panel, the page itself and strangers |
| C45 | node | pass | pass | same | POST /api/update-language: preflight and answer for the origins of a panel, the page itself and strangers |
| C46 | node | pass | pass | same | POST /api/update-notification-config: preflight and answer for the origins of a panel, the page itself and strangers |
| C47 | node | pass | pass | same | GET /apidocs: preflight and answer for the origins of a panel, the page itself and strangers |
| C48 | node | pass | pass | same | GET /apidocs/: preflight and answer for the origins of a panel, the page itself and strangers |
| C49 | node | pass | pass | same | GET /favicon.ico: preflight and answer for the origins of a panel, the page itself and strangers |
| C50 | node | pass | pass | known | GET /fonts/&lt;filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C51 | node | pass | pass | same | GET /icons/&lt;filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C52 | node | pass | pass | same | GET /manifest.webmanifest: preflight and answer for the origins of a panel, the page itself and strangers |
| C53 | node | pass | pass | same | GET /notification-service-worker.js: preflight and answer for the origins of a panel, the page itself and strangers |
| C54 | node | pass | pass | same | GET /offline.html: preflight and answer for the origins of a panel, the page itself and strangers |
| C55 | node | pass | pass | same | GET /sounds/&lt;filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C56 | node | pass | pass | same | GET /static/&lt;path:filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C57 | node | pass | pass | same | GET /static/css/&lt;filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C58 | node | pass | pass | same | GET /static/js/&lt;filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C59 | node | pass | pass | same | GET /static/locales/&lt;filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C60 | node | pass | pass | same | GET /static/lottie/&lt;filename&gt;: preflight and answer for the origins of a panel, the page itself and strangers |
| C61 | node | pass | pass | known | a client that accepts gzip: Content-Encoding and Vary of the answers |
| C62 | node | pass | pass | same | the allowed-origin set: 23 spellings of an origin, preflight and a write for each |
| C63 | node | pass | pass | same | the write guard for each Origin with each Sec-Fetch-Site a browser can send |
| C64 | node | pass | pass | known | answers that are not a success (404, 405, 400) still carry the CORS headers |
| C65 | node | pass | pass | same | a request that the rate limiter refuses (429) still carries the CORS headers |
| H01 | node | pass | pass | same | the stream opens with 200 and text/event-stream |
| H02 | node | pass | pass | same | the first frame is the comment `: connected` and the real parser sees no event in it |
| H03 | node | pass | pass | same | task events arrive in order with new_status and stats, as extension.ts reads them |
| H04 | node | pass | pass | same | config_changed arrives after config.toml is edited |
| H05 | node | pass | pass | same | a reconnect with Last-Event-ID replays the events after it, in order, once |
| H06 | node | pass | pass | same | after a replay the stream goes on live with the next id |
| H07 | node | pass | pass | same | a quiet stream gets a heartbeat event |
| H08 | node | pass | pass | same | GET /api/tasks has the shape that extension.ts reads |
| H09 | node | pass | pass | same | after an answer the poll shows the next task active |
| H10 | node | pass | pass | same | GET /api/config answers what syncServerLanguage reads |
| H11 | node | pass | pass | same | GET /api/get-notification-config answers what the notification code reads |
| H12 | node | pass | pass | same | normalizeServerUrl accepts the URL of the server and keeps its origin |
| H13 | node | pass | pass | same | discardResponseBody lets the connection go |
| H20 | node | pass | pass | same | activate connects: sse.connected, a poll with ok=true, the status bar shows 0 |
| H21 | node | pass | pass | same | the host takes the language of the server (zh-CN) for its own texts |
| H22 | node | pass | pass | same | a new task over HTTP: sse.task_changed, status bar 1, one notification with the prompt |
| H23 | node | pass | pass | same | a task answered over HTTP leaves the count at 0 |
| H24 | node | pass | pass | same | a change of serverUrl moves the host to the new server |
| H25 | node | pass | pass | same | the host finds its way back to a server that stopped and started again |
| P01 | chromium | pass | pass | same | the panel loads, says ready and shows the server as connected |
| P01 | webkit | pass | pass | same | the panel loads, says ready and shows the server as connected |
| P02 | chromium | pass | pass | same | the tasks are shown: tabs, text, options and the image of the prompt |
| P02 | webkit | pass | pass | same | the tasks are shown: tabs, text, options and the image of the prompt |
| P03 | chromium | pass | pass | same | a click on a waiting task tab activates it on the server |
| P03 | webkit | pass | pass | same | a click on a waiting task tab activates it on the server |
| P04 | chromium | pass | pass | same | a task created over HTTP shows up without a reload |
| P04 | webkit | pass | pass | same | a task created over HTTP shows up without a reload |
| P05 | chromium | pass | pass | same | a task answered elsewhere leaves the panel |
| P05 | webkit | pass | pass | same | a task answered elsewhere leaves the panel |
| P06 | chromium | pass | pass | same | an answer with an option and text reaches the server |
| P06 | webkit | pass | pass | same | an answer with an option and text reaches the server |
| P07 | chromium | pass | pass | same | an answer with an image reaches the server with the same bytes |
| P07 | webkit | pass | pass | same | an answer with an image reaches the server with the same bytes |
| P08 | chromium | pass | pass | same | an answer with an option only reaches the server |
| P08 | webkit | pass | pass | same | an answer with an option only reaches the server |
| P09 | chromium | pass | pass | same | the settings show what the server has (notification config) |
| P09 | webkit | pass | pass | same | the settings show what the server has (notification config) |
| P10 | chromium | pass | pass | same | a changed notification setting is saved on the server |
| P10 | webkit | pass | pass | same | a changed notification setting is saved on the server |
| P11 | chromium | pass | pass | same | the settings show and save the feedback prompts |
| P11 | webkit | pass | pass | same | the settings show and save the feedback prompts |
| P12 | chromium | pass | pass | same | the Bark test reaches the server and the server pushes to Bark |
| P12 | webkit | pass | pass | same | the Bark test reaches the server and the server pushes to Bark |
| P13 | chromium | pass | pass | same | the slash menu asks for the skills |
| P13 | webkit | pass | pass | same | the slash menu asks for the skills |
| P14 | chromium | pass | pass | same | the code button asks the host for the clipboard and inserts it |
| P14 | webkit | pass | pass | same | the code button asks the host for the clipboard and inserts it |
| P15 | chromium | pass | pass | same | every request with the panel origin got the same CORS answer as the oracle gives (summary) |
| P15 | webkit | pass | pass | same | every request with the panel origin got the same CORS answer as the oracle gives (summary) |
| P16 | chromium | pass | pass | same | the messages that the page posted to the host (summary) |
| P16 | webkit | pass | pass | same | the messages that the page posted to the host (summary) |

## Findings

No check showed an extension that needs a change in the Rust server. The unchanged host and page work against it. The answers equal the oracle's except for two differences, which show in three checks. Neither changes what the extension does. `known.json` lists the three checks with their reasons, and the decision rows `compress-not-ported` and `vary-order` in `docs/rust-rewrite/decisions/vscode-connect.tsv` record the two differences.

| Check | Difference | Why | Effect on the extension |
| --- | --- | --- | --- |
| C61 | The oracle compresses a body when the client sends `Accept-Encoding` (`Content-Encoding: br` on `/api/get-notification-config` and `/api/system/health` for `gzip, deflate, br`). Rust sends it plain. | The decision `webcore.tsv` (line 21): Flask-Compress is not ported. Both servers send `Vary: Accept-Encoding`. | None. `fetch` decodes either. |
| C50, C64 | `Vary` reads `Origin, Accept-Encoding` in the oracle and `Accept-Encoding, Origin` in Rust. It shows for the allowed origins (a panel, the page itself, `localhost`) on the answers that Flask builds in an error handler: the 404 of a font that is not there (C50), the 404 of a path that no route owns and the 405 of a wrong method (C64). | Flask-CORS wraps the handlers of exceptions, so its `Vary: Origin` is set before Flask-Compress adds its own. A 404 for an unknown task and a 400 for bad JSON come from the routes, and they read `Accept-Encoding, Origin` in both servers. | None. A cache treats the two orders alike, and the contract harness compares `Vary` as a set. |

The code that would change for the `Vary` order is `Pipeline::handle` in `web/pipeline.rs`. It calls `add_vary_accept_encoding` and then `add_cors_headers` for every answer. An answer from an error handler would need the two in the other order. That file belongs to the webcore slice, so this slice only reports the difference.

## What no check reaches

- The host messages `refresh`, `force-repaint`, `switchToTask` and `visibility-benchmark-probe`. The page messages `error`, `openExternal`, `openConfigFile` and `visibilityBenchmarkResult`.
- The extend button (`POST /api/tasks/<id>/extend`) and the old `POST /api/submit` path of the page. The CORS matrix sends both, but no page check clicks them.
- The command `ai-intervention-agent.openSettings`, `deactivate`, the setting `webview.retainContextWhenHidden`, and the fallback poll of a host without a stream. The command `ai-intervention-agent.openPanel` is run only by the real VS Code suite.
- Math, Prism and Lottie rendering, the image viewer, and a language switch of the page.
- Real VS Code, what is reached: the host holds a stream on the server, the command `openPanel` opens a page that connects from the origin `vscode-webview://<id>`, and that page posts an answer that the write guard accepts. The requests of the page got through the CSP of the panel. That is all the suite checks. Test 2 alone shows only that the page sends requests, as the run that fails (below, in the section on the real VS Code suite) shows.
- Real VS Code, what is not reached: native notifications of the host (the suite does not read them, and the run turns off the desktop notification of the server), a click on the status bar (the test runs the command), a person who clicks or types in the webview (the page answers by its own countdown), a hidden panel, and what the panel looks like on screen. No test makes a request that the CSP should block, so the run does not show that the CSP is enforced.
- Real VS Code, other versions: the suite ran in VS Code 1.148.0 only. The extension asks for `^1.105.0`. The download of 1.110.0, the default of the runner, was not run.
- `POST /api/close`, `POST /api/system/open-config-file` and `POST /api/system/notifications/test` are sent with allowed origins by no check, because they end the server or act on the machine. The CORS matrix sends them with a stranger and a `null` origin, and sends the preflights.
- The Rust page. The panel here is the extension's own page.

## Quirks of the harness

- WebKit asks the page origin for a prompt image once, before the page gives the image its full address. That request is for `/api/...` on the wrong origin and is not about a file. P01 ignores it.
- The oracle notices a closed stream only when it next writes to it, up to one heartbeat of 25 s later. Rust notices at once. H24 waits up to 45 s for the old server to drop its subscriber.
- The logger of the host drops an identical debug line within 2.5 s. A check that waits for `sse.connected` twice reads the subscriber count of the server instead.
- The page hands its images to the host from a debounced timer. P07 waits for that message, so that every run tells the same story.
- A binary that is older than the sources fails checks that nothing in the server is wrong with (no `config_changed`, no `/api/lease`). `run.sh` warns about it.
- P15 reads the record of the proxy. A poll of the page can still be on its way when the summary starts, and a request without an answer looks like an answer without CORS headers. This failed P15 once in three runs, in WebKit against the Rust server, at a load above 100. The summary now waits, with a deadline and the name of the open request, until every request has an answer. The proxy marks a request that the browser drops as `abandoned`, so that it neither fails the check nor turns into an error when the proxy cuts the upstream request. `selftest.mjs` holds tests of both.

Three problems of the runner `host/run.mjs` showed only when VS Code ran for the first time:

- `@vscode/test-cli` looks for `@vscode/test-electron` from the folder of its configuration and walks up from there, as Node does. That folder is below `/private/tmp`, where no `node_modules` exists, so the run stopped before it started VS Code. The runner now links the `node_modules` of the repository into that folder, and the dry run makes the same lookup, so that it names the problem first.
- A window that starts in the background counts as hidden, and Chromium slows the timers of a hidden page. With no flag the extension host started after 437 s, the panel needed 12 s to say it was ready, and the countdown of 10 s in test 3 did not end in 2 minutes. The runner passes `--disable-renderer-backgrounding`, `--disable-background-timer-throttling` and `--disable-backgrounding-occluded-windows`. VS Code hands unknown `--disable-...` options on to Chromium and prints a warning for each. With the flags the three tests pass in 12 to 18 s.
- A failed run said only that a wait timed out. VS Code now talks to a recording proxy that changes nothing, and the runner prints each kind of request after the run, with the status and the CORS answer. Test 3 names the last state of its task when it times out. `--direct` leaves the proxy out.

## The real VS Code suite

`host/rust-server.test.js` runs in the extension host of a real VS Code. It sets `serverUrl`, activates the extension, and runs three tests:

1. The host reads `serverUrl` and holds a stream on the server.
2. The command `ai-intervention-agent.openPanel` opens the panel. Its page opens a stream of its own, from the origin `vscode-webview://<id>`.
3. A task made over HTTP is answered by the page.

A test in the extension host cannot reach into a webview, so test 3 relies on the auto resubmit of the page. The task has `auto_resubmit_timeout: 10`. When the time is up, the page posts the resubmit prompt of the server to `/api/tasks/<id>/submit`. The answer on the server proves that the page showed the task and that the write passed the guard with the origin of a real webview. Every wait has a deadline and prints the end of the server log when it runs out.

`host/run.mjs` prepares the run:

1. It starts the Rust binary (`--target oracle`: the Python server) with its own state dir, home, temp dir and port, and a config that turns off the desktop notification.
2. It copies the files of the `.vsix` and the `dist` that `tsc -p .` makes into a folder below `/private/tmp`. `packages/vscode` is never written.
3. It writes the settings of a fresh VS Code profile. `serverUrl` names a recording proxy in front of the server. Telemetry, the update check, the welcome page and the trust prompt are off. The profile has a short path, because the IPC socket of VS Code lives in it and macOS allows 104 bytes for a socket path.
4. It writes the Mocha configuration for `@vscode/test-cli`: the test file, the extension folder, an empty workspace folder, the profile, the three Chromium flags and the two variables that the suite reads, `AIIA_VSC_SERVER_URL` and `AIIA_VSC_SERVER_LOG`.
5. It starts `@vscode/test-cli` through `runFiltered` of `scripts/run_vscode_host_tests.mjs`, which hides the lines that the host tests of the extension hide too.
6. After the run it prints each kind of request that VS Code made.

Nothing is deleted. The folders of a run stay below `/private/tmp`.

### Results

The suite ran in VS Code 1.148.0, the installed build, started with `--vscode-path "/Applications/Visual Studio Code.app/Contents/MacOS/Code"`. All three tests passed in every run:

| Server | The six runs recorded in commit `9a97aba5` | The run on commit `23c87685`, 2026-12-03 |
| --- | --- | --- |
| Rust | 3 of 3 tests, three times (16, 15 and 17 s) | 3 of 3 tests (12 s), exit code 0 |
| Oracle | 3 of 3 tests, three times (16, 15 and 15 s) | 3 of 3 tests (12 s), exit code 0 |

The time is the one that Mocha prints for the tests. The whole command took 19 s for Rust and 18 s for the oracle in the last run. The machine had a load average of about 25.

The runner listed the same 15 kinds of request in all eight runs, and the list is the same for both servers. In the last run VS Code made 46 requests on each server, and every answer had the status 200:

| Asked by | Request | `Access-Control-Allow-Origin` of the answer |
| --- | --- | --- |
| host | `GET /api/config` | `http://127.0.0.1:<port>` |
| host | `GET /api/get-feedback-prompts` | `http://127.0.0.1:<port>` |
| host | `GET /api/health` | `http://127.0.0.1:<port>` |
| host | `GET /api/system/sse-stats` | `http://127.0.0.1:<port>` |
| host | `GET /api/tasks` | `http://127.0.0.1:<port>` |
| host | `GET /api/tasks/<id>` | `http://127.0.0.1:<port>` |
| host | `POST /api/tasks` | `http://127.0.0.1:<port>` |
| host | `GET /api/events` (stream) | `http://127.0.0.1:<port>` |
| panel | `GET /api/config` | `vscode-webview://<id>` |
| panel | `GET /api/get-feedback-prompts` | `vscode-webview://<id>` |
| panel | `GET /api/get-notification-config` | `vscode-webview://<id>` |
| panel | `GET /api/tasks` | `vscode-webview://<id>` |
| panel | `GET /api/tasks/<id>` | `vscode-webview://<id>` |
| panel | `POST /api/tasks/<id>/submit` | `vscode-webview://<id>` |
| panel | `GET /api/events` (stream) | `vscode-webview://<id>` |

`host` is the extension host process. It sends no `Origin`. The calls of the test file itself (`health`, `sse-stats`, `get-feedback-prompts`, `POST /api/tasks` and `GET /api/tasks/<id>`) come from that process too. `panel` is the page in the webview, with the `Origin` that a real webview sends. On both servers the real webview got the status 200 and its own origin back, for the stream, the polls and the write.

### A run that fails

A suite that has only passed proves less than one that also fails when it should. A probe changed one line of `crates/ai-intervention-agent/src/web/cors.rs`. The pattern for the origin of a webview, `\Avscode-webview://`, became `\Avscode-webview-x://`, so the server no longer allows the panel. The runner started the probe build once in VS Code 1.148.0 with the same command as above. The change was undone with `git checkout` in the shell command that ran the probe, and the commit of this page holds no product code.

The run ended with exit code 1 after 2 min 10 s:

| Test | Result |
| --- | --- |
| 1. The host reads `serverUrl` and holds a stream | passed |
| 2. The panel opens and its page connects | passed (1.1 s) |
| 3. A task made over HTTP is answered by the page | failed after 120 s: `timed out after 120000 ms waiting for the page to answer the task` |

At the last look the task was `active` with `remaining_time` 0. Its time was up and the page had not answered. The list of requests names the cause. It held 214 requests in 12 kinds. The panel made 49 polls of `/api/tasks` and 26 tries of the stream. The server answered each with the status 200, and no answer to the panel had `Access-Control-Allow-Origin` (`acao -` in the list), while the answers to the host kept their origin. The browser refused every answer, so the page never read the task.

Test 2 passes in this run because the server counts a subscriber when the request of the stream arrives, before the browser decides whether the page may read the answer. Test 2 shows that the page sends requests with the origin of a webview. Only test 3 shows that the page can read the answers. A fault in the CORS answer for the origin of a webview therefore shows after 2 minutes, in test 3, and the list of requests names it.

An earlier probe changed the same line and ran the matrix and the page checks. 62 checks of the matrix showed `DIFF`, and P01 to P08 failed on Rust in Chromium. So the matrix, the page checks and the real VS Code suite each see this fault.
