# VS Code connect slice: API map

This page maps what the unchanged VS Code extension asks of the Web UI server to the checks that prove the Rust server answers it as the Python oracle does. Read it before you change a route, a header or an event that `packages/vscode` reads.

- Extension: `packages/vscode`. Host side: `extension.ts`, `webview.ts`, `sse-parser.ts`, `net-utils.ts`, `server-url.ts`. Page side: `webview-ui.js`, `webview-settings-ui.js`, `slash-commands.js`, `webview-notify-core.js`. This slice edits none of it.
- Harness: `tools/vscode-connect/`. One command runs it: `tools/vscode-connect/run.sh`.
- Rust: no product code changed. No check found an extension that needs a change in the server. Three differences from the oracle are listed under Findings.
- Out of scope: starting a real VS Code from `run.sh`, packaging a `.vsix`, edits of the extension, the new Rust page (`AIIA_WASM_UI`).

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

One step, one engine or one check:

```sh
tools/vscode-connect/run.sh --only host
tools/vscode-connect/run.sh --only page --engine webkit
tools/vscode-connect/run.sh --only cors --out /private/tmp/aiia-vscode-connect/cors-only
node tools/vscode-connect/host.mjs --target rust --only restart --out /private/tmp/h.ndjson
node tools/vscode-connect/cors.mjs --only C34 --only C62 --out /private/tmp/c.ndjson
node tools/vscode-connect/report.mjs /private/tmp/h.ndjson /private/tmp/c.ndjson
```

The real VS Code (nothing in `run.sh` starts one):

```sh
node tools/vscode-connect/host/run.mjs --dry-run
node tools/vscode-connect/host/run.mjs
node tools/vscode-connect/host/run.mjs --vscode-path "/Applications/Visual Studio Code.app/Contents/MacOS/Electron"
```

The dry run builds every piece, loads the test file and checks the server. It starts no VS Code and downloads nothing. The second command downloads VS Code 1.110.0 once, into `AIIA_VSC_CACHE`, and runs `host/rust-server.test.js` in it. The third uses an installed VS Code.

### Needs

| Need | For | Without it |
| --- | --- | --- |
| Node 20 or newer | everything | nothing runs |
| the Rust binary (`cargo build -p ai-intervention-agent`) | every Rust column | `run.sh` stops and says how to build it |
| `AIIA_ORACLE_PYTHON`, a Python that imports the baseline | every oracle column | the oracle checks are skipped and counted |
| Playwright with Chromium and WebKit in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`) | the page step | the page checks are skipped and counted |
| `tsc` from `npm ci` in `packages/vscode` | compiling the extension | the error says to run `npm ci` there |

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
| `run.sh` | Steps 2 to 4 in one command. |
| `lib.mjs` | `Story`, `startServer`, `api`, `Results`, the fake Bark server, the normalizers. |
| `ext.mjs` | Compiles the extension. Runs the real `extension.js` and `webview.js` under a fake `vscode`. |
| `proxy.mjs` | The static server for the extension files and the webview-origin proxy. |
| `panel.mjs` | A real panel in a browser: the real `WebviewProvider`, the real page, a stub of `acquireVsCodeApi`. |
| `host.mjs` | Checks H01 to H25. |
| `page.mjs` | Checks P01 to P16, in Chromium and WebKit. |
| `cors.mjs` | Checks C01 to C65. |
| `report.mjs` | Reads the rows and prints one line for each check, `rust` and `oracle` side by side. |
| `known.json` | Differences that are known, each with a reason. |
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

## Findings

No check showed an extension that needs a change in the Rust server. The unchanged host and page work against it, and the answers equal the oracle's except for three differences. None changes what the extension does.

| Check | Difference | Why | Effect on the extension |
| --- | --- | --- | --- |
| C61 | The oracle compresses a body with Brotli or gzip when the client accepts it (`Content-Encoding: br`). Rust sends it plain. | The decision `webcore.tsv` (line 21): Flask-Compress is not ported. Both servers send `Vary: Accept-Encoding`. | None. `fetch` decodes either. |
| C50, C64 | `Vary` reads `Origin, Accept-Encoding` in the oracle and `Accept-Encoding, Origin` in Rust, on answers that come from an exception handler (404, 405, a bad request). | Flask-CORS wraps the handlers of exceptions, so its `Vary: Origin` is set before Flask-Compress adds its own. Normal answers read `Accept-Encoding, Origin` in both servers. | None. A cache treats the two orders alike. |

The code that would change for the `Vary` order is `Pipeline::handle` in `web/pipeline.rs`. It calls `add_vary_accept_encoding` and then `add_cors_headers` for every answer. An answer from an error handler would need the two in the other order. That file belongs to the webcore slice, so this slice only reports the difference.

## What no check reaches

- The host messages `refresh`, `force-repaint`, `switchToTask` and `visibility-benchmark-probe`. The page messages `error`, `openExternal`, `openConfigFile` and `visibilityBenchmarkResult`.
- The extend button (`POST /api/tasks/<id>/extend`) and the old `POST /api/submit` path of the page. The CORS matrix sends both, but no page check clicks them.
- The commands `ai-intervention-agent.openPanel` and `openSettings`, `deactivate`, the setting `webview.retainContextWhenHidden`, and the fallback poll of a host without a stream.
- Math, Prism and Lottie rendering, the image viewer, and a language switch of the page.
- Real VS Code: its enforcement of the CSP, the `vscode-webview://` scheme itself, native notifications and a click on the status bar. Only `host/rust-server.test.js` reaches them, and it was written and dry-run but not run (no VS Code was started).
- `POST /api/close`, `POST /api/system/open-config-file` and `POST /api/system/notifications/test` are sent with allowed origins by no check, because they end the server or act on the machine. The CORS matrix sends them with a stranger and a `null` origin, and sends the preflights.
- The Rust page. The panel here is the extension's own page.

## Quirks of the harness

- WebKit asks the page origin for a prompt image once, before the page gives the image its full address. That request is for `/api/...` on the wrong origin and is not about a file. P01 ignores it.
- The oracle notices a closed stream only when it next writes to it, up to one heartbeat of 25 s later. Rust notices at once. H24 waits up to 45 s for the old server to drop its subscriber.
- The logger of the host drops an identical debug line within 2.5 s. A check that waits for `sse.connected` twice reads the subscriber count of the server instead.
- The page hands its images to the host from a debounced timer. P07 waits for that message, so that every run tells the same story.
- A binary that is older than the sources fails checks that nothing in the server is wrong with (no `config_changed`, no `/api/lease`). `run.sh` warns about it.

## The real VS Code suite

`host/rust-server.test.js` runs in the extension host of a real VS Code. It sets `serverUrl`, activates the extension, and checks three things: the host holds a stream on the server, the command `ai-intervention-agent.openPanel` makes the page open its own stream, and a task made over HTTP is answered by the page. A test in the extension host cannot reach into a webview, so the third check relies on the page's own auto resubmit. The task has `auto_resubmit_timeout: 10`, and the page posts the resubmit prompt of the server to `/api/tasks/<id>/submit` when the time is up.

`host/run.mjs` prepares the run. It starts the Rust binary with its own state dir and a config that turns off the desktop notification. It copies the files of the `.vsix` and the `dist` that `tsc -p .` makes into a folder below `/private/tmp`. It writes the profile settings and the configuration for `@vscode/test-cli`, and starts VS Code through `scripts/run_vscode_host_tests.mjs`.
