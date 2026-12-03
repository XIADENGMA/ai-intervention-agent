# Evidence: ui-parity-b (the screenshot and DOM matrix)

Rows K-01, K-03, K-05 and A-02 of `parity-checklist.md`, checked in Chromium and WebKit with
`node tools/browser/k_matrix.mjs`. The matrix also reads the console of the new page in every cell,
which is the part of K-02 that it can see. Playwright 1.64.0, headless, Chromium 1248 and WebKit 2370.
The Rust page is WASM build `f2bded8ee3db`.

The tool is `tools/browser/k_matrix.mjs` and its modules in `tools/browser/k_matrix/`. It is an
optional group of `tools/browser/run-all.sh`: `tools/browser/run-all.sh --only k_matrix`. A run
without that name is the same as before.

Result of the full run after the fix: 216 cells, 216 pass, 0 fail. Chromium passes 108 of 108 and
needed no second run. WebKit passes 108 of 108, 8 of them on a second run (reasons below). A later
run of the four states that needed those retries (waiting, tabs, help, viewer, 48 cells) with the
final tool and no retries passed 48 of 48. K-03 is inside its limit. One real difference was found
and fixed. Nothing else needs a change in the Rust page.

## Method

A cell is one engine, one viewport, one theme, one language and one state. That is 2 x 2 x 2 x 3 x 9
= 216 cells, 108 in each engine.

- Engines: Chromium, WebKit.
- Viewports: desktop 1280 by 900, phone 390 by 844 (scale 2, touch, mobile).
- Themes: light, dark. The choice is stored as `theme-preference` before the page loads, and the
  context has the same `prefers-color-scheme`.
- Languages: `en`, `zh-CN`, `zh-TW`. The oracle reads its language from `config.toml`, so the file
  is written first with the text of `config.toml.default` and only the language changed.
- States: (1) the waiting page; (2) one task with a Markdown prompt (heading, list with inline code,
  link, emphasis and strike, a `js` code block, a table, one prompt picture), three options, the
  second ticked; (3) three tasks, the second active, with a countdown; (4) the composer with typed
  text, a pasted picture and the slash menu open; (5) the settings dialog, one picture of the top of
  each of its three sections, and more where a section is taller than the dialog; (6) the shortcut
  help; (7) the image viewer; (8) a toast and an inline status message together; (9) the closed card.

For each engine, language and state the tool starts the Python oracle (old page) and the Rust server
with `AIIA_WASM_UI=1` (new page) on fresh state folders. The same API calls go to both servers in
the same order. The tool records the calls of each and stops when the two lists differ, so a cell
never compares two different data sets. No proxy of `lib.mjs` was needed: both servers take every
step. The slash menu reads skill files from the home folder, so both homes get the same three files.

Both pages run the same steps at the same time in two contexts. The steps use only what both pages
have (ids, roles, the keyboard). What each cell records on both pages:

1. The DOM, reduced to tag, id, sorted class set, `role`, every `aria-*`, `hidden`, every `data-*`
   and the text of the element's own text nodes, with white space collapsed and the nonce and `?v=`
   removed. Hidden parts are marked once at their top. A second group (title, placeholder, tab
   index, `href`, `src`, the value of a field) is compared too. The list of ids and the Tab order
   (every reachable element, in the order Tab takes) are compared on each view. A live walk with the
   Tab key (up to 70 stops, with the `aria-*` of each stop) runs in the light theme for the task, the
   settings and the help. Children are aligned by their signature, so one missing element does not
   shift the rest.
2. Pictures of the viewport, and of the whole page for the states with a long page. The rule is the
   one of the brief: at most 0.1 percent of the pixels may differ by more than 48 in any channel. The
   PNG reader is in the tool (`png.mjs`, no new dependency). A picture is taken again until two in a
   row are the same bytes. A failed cell writes both pictures and a diff picture under the output
   folder (`/private/tmp/aiia-parity-b/` by default).
3. The console of the page: errors, warnings, page errors, failed requests and answers of 400 and
   above. Any such line on the new page fails the cell (K-02). A read that the page cancels itself
   is not a line.

What makes a cell steady: reduced motion (both pages honor it through `main.css`), UTC, a fixed
`Date` in the tabs state (the countdown reads it) with `/api/tasks` answers that carry the same
`remaining_time` and `deadline`, the sprout of the waiting page stopped on its first frame in both
pages, the toast timer of 1800 ms stretched where a toast must stay, fonts ready and two animation
frames before a picture. Normalized in the DOM: the timestamp in the id of a picture preview, the
UUID of a `blob:` URL, the host and port of the LAN URL and the path of the config file.

A cell that fails runs again, up to two more times, each time on fresh servers. The line says
`retried` and gives the reason of the failed run, and the pictures of that run are kept. The machine
was loaded all through the work (load average 20 to 40 from other workers).

A negative control proves that the matrix can fail. With `--control` the new page gets a class on
`body` and an 8 px border. The waiting and the task cell (desktop, light, `en`) fail in Chromium and
in WebKit, on the DOM and on the picture (2.2 and 2.9 percent of the pixels, and the task page is
8 px taller). `tools/browser/k_matrix/selftest.mjs` checks the tool itself in 15 checks: the PNG
reader with the five row filters, the edge of 48 and of one pixel in a thousand, the diff of trees,
the log filter, and the reduction of a small page in Chromium.

## Result

Full run after the fix. The tool at that time was commit `74703ea1` for Chromium and `65418074` for
WebKit. The later commit `c37843ae` only leaves cancelled reads out of the log check.

| State | Cells per engine | Picture pairs per engine (whole page) | Ids, old and new | Chromium | WebKit |
| --- | --- | --- | --- | --- | --- |
| waiting | 12 | 12 (0) | 141 and 141 | 12/12 | 12/12 |
| task | 12 | 24 (12) | 144 and 144 | 12/12 | 12/12 |
| tabs | 12 | 24 (12) | 145 and 145 | 12/12 | 12/12 |
| composer | 12 | 36 (12) | 149 and 149 | 12/12 | 12/12 |
| settings | 12 | 66 (0) | 143 and 143 | 12/12 | 12/12 |
| help | 12 | 12 (0) | 144 and 144 | 12/12 | 12/12 |
| viewer | 12 | 12 (0) | 144 and 144 | 12/12 | 12/12 |
| toast | 12 | 12 (0) | 143 and 143 | 12/12 | 12/12 |
| closed | 12 | 12 (0) | 141 and 141 | 12/12 | 12/12 |
| all | 108 | 210 (36) | | 108/108 | 108/108 |

Every pair of pictures is at 0.00 percent. No cell has an unstable picture. The Tab order and the
`aria-*` equal in every view. The live Tab walks visit 18 stops (task), 24 or 25 (settings) and 1
(help) in Chromium, and 6, 4 and 1 in WebKit, where the Tab key reaches form controls only. The
static Tab order of each view covers the rest in both engines.

Before the fix (the first full Chromium run, and the toast state alone in WebKit):

| Run | Cells | Pass | Fail |
| --- | --- | --- | --- |
| Chromium, first run | 108 | 96 | 12 (the toast state, all 12) |
| WebKit, toast state only | 12 | 0 | 12 |
| WebKit, other states (first run, after the fix) | 96 | 95 | 1 (a race of the old page, see 2) |

## Differences

| # | What differed | Class | Action |
| --- | --- | --- | --- |
| 1 | In the toast state (a task without options) the new page logged `Config load failed: ... invalid type: null, expected a sequence` and showed the load error. It also waited three seconds before it read the list, so three Chinese cells were taken while the page still said "loading" (4.6 percent of the pixels). The oracle and the Rust server both answer `"predefined_options": null` for a task made without options. The old page reads that as no options. 12 of 12 cells failed in each engine. | Real | `ConfigResponse` reads a null list as an empty list (`6605a409`, `aiia-types/src/page.rs`). Two tests fail without it. The page grows by 539 bytes of brotli (425,507 of 430,000). The pair of pictures is in `shots/`. |
| 2 | The old page showed a raw key (`page.taskTabCopyHint` in the tab tip, `page.imageEnlargeNamed` in the label of the prompt picture) when its task list answered before its i18n start. Once the title of the open-config-file button was the static text and not the one from the info read. The new page never did. 3 WebKit cells under load (the Chinese dark composer cell of the first run, which passed 3 of 3 alone, and two English viewer cells of the last run, which passed on a retry). | Fault of the comparison (a race inside the old page) | Retries. Listed as a quirk of the old page. Nothing to change in the Rust page. |
| 3 | `requestfailed: GET /api/tasks cancelled` on the new page in WebKit (6 cells under load). A page cancels a read when a newer one starts. The old page did the same once in Chromium (`net::ERR_ABORTED`). | Fault of the comparison | The log check leaves out `cancelled` and `net::ERR_ABORTED` (`c37843ae`). |
| 4 | With the clock of Playwright the new page logged `closure invoked recursively or after being dropped`. The ids of that clock start at 1e12 and the Rust timers keep a 32-bit handle, so `clearTimeout` cancelled nothing. | Fault of the comparison | No Playwright clock. A fixed `Date` and a stretched toast timer by init scripts. |
| 5 | Ids of picture previews (`preview-<ms>.<random>`), UUIDs of `blob:` URLs, the LAN URL and the path of the config file differ between two servers by construction. | Fault of the comparison | Normalized in the DOM. The config path is set to one text in both pages. |
| 6 | The toast must be there for its picture and gone for the others. On the closed card the server exits some time after the click. The old page notices it after 1.2 s and the new page after 2.8 s, and both flip a hidden badge to `reconnecting`. | Fault of the comparison | The timer of 1800 ms is stretched in the toast state. Pictures wait for the toast to come and go. The closed state waits for `reconnecting` in both pages. |
| 7 | A picture of the whole page with the slash menu open differed by 1.2 percent in two first runs. The menu places itself again on each resize, by the order in which `resize` and the visual viewport report. | Fault of the comparison | The whole page is taken before the menu opens. The menu is taken at the size of the viewport (`74703ea1`). |
| 8 | The old page sets 7 more `data-aiia-*-click-wired` marks than the new page (close, code-paste backdrop, close, cancel and insert, insert-code, submit). 12 marks against 5 on the waiting page. Both pages set `data-aiia-image-upload-wired` (3), `data-aiia-backdrop-wired`, `data-aiia-wired` and the two render caches. | Allowed, by my decision in `decisions/ui-parity-b.tsv` | The marks are counted and not compared. They are bookkeeping of the old scripts (a handler is bound once). See Open. |

## K-03

Ten cold loads of each page in Chromium, one fresh context per load, the two pages by turns, one
unmeasured load of each first. Bytes count the document and every resource until the network is
quiet, without the event stream. Two runs, because the machine was loaded:

| Run | Page | DOMContentLoaded median | Worst | Wire bytes | Body bytes | Requests |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | old | 215 ms | 306 ms | 318,131 | 304,631 | 45 |
| 1 | new | 199 ms | 316 ms | 594,253 | 587,053 | 24 |
| 2 | old | 191 ms | 324 ms | 318,134 | 304,634 | 45 |
| 2 | new | 166 ms | 222 ms | 594,257 | 587,057 | 24 |

The limit is 434 ms (2 x 217 ms). The new page is at 0.76 to 0.92 times the 217 ms of the oracle and at
0.87 to 0.93 times the old page of the same run. The worst load is under the limit in both runs.
The new page moves 276 KB more than the old page (mostly the WASM bundle), in 21 fewer requests.
WASM plus glue are 425,507 bytes of brotli (`cargo xtask size-gate`, `boot.js` 323, `app.js` 16,509,
`app_bg.wasm` 408,675) against 430,000. Nothing was tuned.

## Rows

| Row | State | Why |
| --- | --- | --- |
| A-02 | Closed | The id lists of the old and the new page are equal in all 216 cells. There are 145 ids in the three-task state and 141 to 149 in the others. No id is missing. |
| K-01 | Closed | Every picture the row names (the waiting page, one task, three tasks, settings sections, help, image viewer, toast, closed card) in light and dark, desktop and phone, three languages and two engines, and the composer besides. All 420 pairs are at 0.00 percent against a limit of 0.1 percent. |
| K-03 | Closed | 425,507 bytes of brotli against 430,000. DOMContentLoaded median 166 and 199 ms in two runs against a limit of 434 ms. |
| K-05 | Closed | The static Tab order and every `aria-*` are equal in each view of each cell. The live Tab walks are equal. |
| K-02 | Not mine | The matrix part is clean: no console message, no page error and no failed request (cancelled reads aside) on the new page in all 216 cells, after the fix. The row says "run every row above", which is for the lead. |

## Checks

Run on the last commit of the branch, with `CARGO_TARGET_DIR=/private/tmp/aiia-target-ui-parity-b`.

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test -p aiia-ui -p aiia-ui-core -p aiia-ui-web -p aiia-ui-render -p aiia-ui-lottie -p aiia-types --no-fail-fast` | 1,285 passed, 0 failed |
| `cargo test --workspace --no-fail-fast` | First run: 366 test programs, 3,931 passed, 0 failed (the log has no failure, its exit line was lost). A second run was cut at 10 minutes (229 programs) with one failure in `service_client`, see Open |
| `cargo xtask build-ui` and `cargo xtask size-gate` (after the fix) | 425,507 of 430,000 bytes of brotli |
| `cargo xtask contract mcp-verify` | 115 of 115 |
| `cargo xtask contract verify` | 277 of 278, see Open |
| `node tools/browser/k_matrix/selftest.mjs` | 15 of 15 |

## What the matrix does not prove

- Three languages and one fixture per state. Other languages, other prompts and other sizes of the
  task list are not compared. The Markdown renderer has its own evidence (`ui-s7-render.md`).
- Time. Pictures are taken after the page is steady. Animation is off, the sprout is on its first
  frame, the toast is held and the countdown is fixed. The live clock, the toast timing and the
  sprout loop are covered by S2 to S4 and S10.
- The settings values. Both servers run the default config. A changed setting is covered by S9.
- WebKit here is the Playwright build, not Safari. Its Tab key reaches form controls only.
- The pixel rule is loose on purpose (0.1 percent). Every cell was at 0.00 percent, so the two
  pages draw the same pixels in these states.

## Open

- The seven `data-aiia-*-click-wired` marks (row 8). If the lead wants the Rust page to set them,
  the matrix needs one line in `dom.mjs` (`MARK`) to compare them.
- The old page shows raw i18n keys under load (row 2). It is the old page, so it is a quirk to keep
  and not a defect to fix in Rust.
- `cargo xtask contract verify` fails one scenario of 278: `tasks_write_paths`, step
  `extend_x_after_all`, `$.new_remaining_time`: expected 3628, actual 3627. The last `align` step
  comes 31 steps before it, and the value counts whole seconds, so the replay has to finish those
  steps within about a second. On this loaded machine it does not always. The scenario failed in 2
  of 2 full runs. Alone it failed in 1 of 3 runs on the new binary and in 3 of 6 on the binary from
  before my change, which has the same server code. My branch changes no server code. The scenario
  belongs to the tasks-write slice. A fuzzy rule for that one field, or one more `align` step before
  it, would make it steady. I did not touch it.
- `crates/ai-intervention-agent/tests/service_client.rs` is flaky under load. In the second
  workspace run `the_health_check_wants_the_answer_of_this_service` failed ("a refused check names
  the status"). Alone, the program passed 3 of 4 times, and in the fourth run
  `a_listening_port_is_running_and_a_closed_one_is_not` failed. The file belongs to the service
  slice (`2314ca91`). My branch changes no server code. I did not touch it.
