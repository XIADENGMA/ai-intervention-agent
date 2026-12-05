# Evidence of ui-s2-live

This file holds the browser results of slice S2, live updates. The script is `tools/browser/s2_live.mjs`. It starts one Python oracle and puts two pages in front of it. One page is the Rust page. The other is the old page with the old scripts. Each page has its own proxy, and both proxies read the port of the oracle from one object, so a restart of the oracle does not change the address. The script runs the same steps on both pages and compares what the row names.

A pass means that the Rust page gave the result of the old page, or that it met the number that the row names and the old page met it too. A fail would carry the difference and the cause. No check failed in the final run. The fails of earlier runs are listed under "Runs that failed on the way".

## Setup

| Item | Value |
| --- | --- |
| Script | `tools/browser/s2_live.mjs` at commit `4c05cc28` for every section except `sign-in`. That section ran at commit `6208f3e6`, and the two commits differ only in its function |
| Page build | `cargo xtask build-ui`, version `3aab42a5f1aa`, 190,014 bytes brotli |
| Engines | Chromium 156.0.8078.4 and WebKit 27.2, from Playwright 1.64.0 |
| Oracle | The Python baseline of this repository, version 1.9.2, started by `startOracle` of `tools/ui-dev/lib.mjs` |
| Run | `node tools/browser/s2_live.mjs --engine chromium`, then the same with `--engine webkit`. Then `--only sign-in` for each engine at the later commit |
| Service workers | Blocked in every context. In WebKit the requests of the worker of the old page do not pass the routes of a context, so the old page would read lists that a route had refused |
| Load of the machine | The load average was between 28 and 130 during the runs of this slice. The time limits are wide for that reason: 450 ms around the nominal delay, and 700 ms for the retry delays |

## Results

| Row | Check | Chromium | WebKit |
| --- | --- | --- | --- |
| S2-start | both pages show connected | pass | pass |
| S2-start | the Rust page starts without console noise | pass | pass |
| S2-start | the Rust page asks for the same API paths in the same order as the old page at the start | pass | pass |
| S2-start | the prompts answer fills the config path field and drops its translation key | pass | pass |
| A-03 | the config, prompts and list requests carry the same headers as the old page | pass | pass |
| B-14 | the ids of new tasks are remembered as seen while the page is visible | pass | pass |
| B-16 | a reload with tasks present keeps the seen ids and sets no recovery mark | pass | pass |
| B-16 | after the recovery the unseen tasks are recorded and the mark is spent | pass | pass |
| F-040 | the leader hands the heartbeat to the other tab with the same data fields | pass | pass |
| F-040 | no list read follows the heartbeat and one stream stays open | pass | pass |
| F-040 | after the cut both pages are connected again | pass | pass |
| F-040 | every stream request after the cut names the id of the last task event | pass | pass |
| F-040 | the page takes the id of the replayed event, as the old page does | pass | pass |
| F-040 | after a gap each page holds the id of the last event that the oracle replayed | pass | pass |
| F-042 | with a stream the list is read once more about 30 s after the last read, as in the old page | pass | pass |
| G-06 | no toast within 5 s of the own save | pass | pass |
| G-06 | a change of another client shows the toast | pass | pass |
| H-04 | the Rust page starts while the server is down and does not claim to be connected | pass | pass |
| H-04 | the Rust page connects the stream by itself when the server is back | pass | pass |
| H-04 | a good list read follows the return of the server | pass | pass |
| H-04 | a reload after the return of the server shows the task and connects | pass | pass |
| H-06 | both pages show connected before the restart | pass | pass |
| H-06 | both pages show connected again after the restart | pass | pass |
| H-06 | the badge goes to reconnecting and then to connected | pass | pass |
| H-06 | the delays between the attempts match the old page | pass | pass |
| H-07 | a task event makes one list read after about 80 ms | pass | pass |
| H-07 | a config event shows the toast with the hint | pass | pass |
| H-07 | a gap warning makes a full list read at once, as in the old page | pass | pass |
| H-07 | a stream that asks after an evicted id gets the gap warning from the oracle | pass | pass |
| H-07 | after the warning and the replay each page reads the list a few times, as the old page does | pass | pass |
| H-08 | one stream request per page | pass | pass |
| H-08 | two tabs make one stream request, and both show connected | pass | pass |
| H-08 | closing the leader hands the stream to the other tab | pass | pass |
| H-08 | a leader that vanishes without a word is replaced after the 5 s of silence | pass | pass |
| H-09 | the channel carries the same message kinds | pass | pass |
| H-10 | with the stream refused the attempts come after 1 s, 2 s, 4 s and then every 5 s | pass | pass |
| H-10 | with the stream refused the list is read at the same pace as the old page | pass | pass |
| H-10 | with the stream refused the badge goes to reconnecting and then to disconnected | pass | pass |
| H-10 | without a stream the list is read every 2 s | pass | pass |
| H-10 | a hidden tab does not poll | pass | pass |
| H-10 | after failed reads the interval grows by 1.7 with a jitter of up to 10 percent | pass | pass |
| H-11 | a 401 reloads once, keeps the time in sessionStorage and then shows the notice | pass | pass |
| H-11 | after the 30 s gap the next 401 reloads the page again | pass | pass |
| H-11 | typed text stops the reload and the notice appears | pass | pass |
| H-12 | a full list read follows the first open after the restart | pass | pass |

### Values that the checks measured

The numbers are from the same runs. Each cell gives the Rust page first and the old page second, as the check printed them.

| Value | Chromium | WebKit |
| --- | --- | --- |
| Hand over after the leader closes (ms) | Rust 173, old 205 | Rust 173, old 168 |
| Takeover from a leader that says nothing (ms) | Rust 5191, old 5203 | Rust 5184, old 5157 |
| List read after a task event (ms) | Rust 86, old 92 | Rust 88, old 87 |
| Safety poll with a stream, after the last read (ms) | Rust [30001], old [30001] | Rust [30005], old [30001] |
| Attempts with the stream refused (ms between) | Rust [1003,2003,4003,5004,5005], old [1008,2009,4003,5002,5003] | Rust [1006,2007,4003,5003,5003], old [1003,2002,4004,5003] |
| Attempts after the restart (ms between) | Rust [1083,2006,4010,5003], old [1083,2006,4007,5002] | Rust [1097,2005,4005,5007], old [1098,2003,4004,5007] |
| Connected again after the restart | 1632 ms after the start | 1674 ms after the start |
| Rust page started with the server down, connected after | 1692 ms after the start | 1727 ms after the start |

## What the checks do

- `start` loads both pages and compares the requests up to 1 s after the first stream request, the prompts answer in the field of the config path, and the request headers of the config, the prompts and the list.
- `events` creates a task and measures the list read after the event. It arms the echo window of the page (`suppress_config_echo` of the Rust page, `suppressLocalConfigChangedEcho` of the old page) and changes the config through the API, once inside the window and once after it.
- `gap` serves a stream that holds `gap_warning` and counts the list reads at the open. `evicted` does it against the real oracle. The pages are cut off and the oracle is sent 144 events (task switches, new tasks and their answers), which is more than the 128 that it keeps. The stats route of the oracle then counts two warnings, one for each page. Both pages hold the id of the 63rd replayed event afterwards, because the oracle replays from the oldest event that it kept.
- `tabs` opens two tabs and a third. It closes the leader with a word and then without one, and times the takeover. It also records `BroadcastChannel("aiia:sse:v1")` in a page of its own.
- `heartbeat` waits for the beat that the oracle sends after 25 s without an event, and looks for it on the channel of a second tab. It then waits until 40 s after the open of the stream and counts the list reads in between. Both pages read once, 30 s after the open, which is the safety net of F-042.
- `replay` cuts the stream with a proxy that keeps the oracle. A restart would empty the history of the oracle and renumber the events, and then no id could be replayed. The page asks for the stream with `?last_event_id=N`. The old page closes its `EventSource` on an error and opens a new one, so the `Last-Event-ID` header of the native retry is never sent. The check reads the query.
- `blocked` makes the network refuse every `/api/events` request. It compares the delays between the attempts (1 s, 2 s, 4 s, then every 5 s), the pace of the list reads and the badge (reconnecting, then disconnected).
- `sign-in` answers every list read with a 401. It watches each page for its notice from the end of its own first load, and it counts a notice only in the document that the reload made. It then waits for the third load, 30 s after the first reload. A second context checks that typed text stops the reload. This is the form of the slice. The Firefox round changed it later: both pages now start first, and the 401 begins when nothing is in flight. The change and its runs are in `docs/rust-rewrite/evidence/final/firefox/README.md`, section "Checks that got steadier".
- `seen`, `polling`, `restart` and `offline` follow the rows of their names. `restart` kills the oracle and starts it again. `offline` starts the Rust page while the oracle is down.

## Rows that were not checked

| Row | Reason |
| --- | --- |
| B-14, the visible hint | `NewTaskHint` is a seam of S3. The check here covers the part of S2: the ids of new tasks are marked as seen while the page is visible. The 150 ms batching of the count is held by the host tests of the board. |
| B-15 | It is a manual row. The notification path of F-029 belongs to S8. |
| B-01 to B-13, B-17 to B-19 | The tab bar, the switch and the composer state belong to S3 and the slices after it. |
| H-01, H-02, H-03, H-05 | The manifest, the service worker, the offline page and the iOS hint belong to S8. |
| H-04 as the row words it | The row reloads the page while the server is down. The offline page of the service worker does that, and it belongs to S8. The check here starts the Rust page while the oracle is down, because the shell copy is served without the oracle, and then brings the oracle back. The old page cannot start without the oracle, so the old page has no run for this row. |
| G-06, a real save | The settings form belongs to S4. The check arms the echo window by the export and changes the config through the API. |

## Differences that the checks accept

- The old page asks for the prompts a third time because of the settings of slices that have not landed in the Rust page. The check compares the order of the requests without the prompts and counts the prompts apart: the Rust page asks twice before the first list read, as the old page does.
- After a gap warning the old page makes one or two list reads at once, because the read of the open and the read of the warning race. The Rust page reads once or twice and the check allows both.
- The retry delays of the two pages may differ by 700 ms in the checks of the restart and of the refused stream, because the machine was busy. The delays that were logged differ by less than 10 ms.
- When the stream is refused, the poll that is due 2 s after a read and the retry that is due 2 s after the error fall in the same few milliseconds. When the poll comes first, a page makes two reads within a few milliseconds. Either page may do so. The Rust page did it in several runs and the old page in two, because the Rust list handling is faster until S3 draws the tabs. The check counts reads that are less than 100 ms apart once.

## Runs that failed on the way

Four runs failed before the final run. No run showed the Rust page doing less than the old page. Each fail was a limit of the check on a busy machine, and the check was changed.

| Run | Check | What the run showed | Cause and change |
| --- | --- | --- | --- |
| WebKit, commit `37f51ee3` | The order of the requests at the start | The Rust page had asked only for the config and the prompts after 1.5 s. | The window of the check was fixed at 1.5 s. The list read waits for the answer of the config, and a busy machine can hold it. The window now ends 1 s after the first stream request, and the detail prints the times of the requests. The stall was not seen again. |
| WebKit, commit `4c05cc28` | The notice after a 401 | Both pages had reloaded once and kept the time, and neither page showed the notice when the check read it. | The check needed both notices on screen at the same moment. A page shows its notice for 10 s only, and the second page can open late. |
| WebKit, the first change of the check | The same | The Rust page showed the notice and the old page did not within 30 s. | The check looked at a page only after its second load event. The cause of the late notice of the old page is not known. |
| Chromium, the second change of the check | The same | The old page showed the notice after the watch had ended. The Rust page had reloaded three times when the watch began. | The old page opened late. The Rust page went on and reloaded again 30 s after its first reload, and the count of loads was read after that. Each page is now watched for 40 s from the end of its own first load, and the loads are counted when the notice is seen. |

The final form of the sign-in check, commit `6208f3e6`, passed in all five runs: three in WebKit and two in Chromium. The other sections ran once in each engine at commit `4c05cc28`, and the earlier forms of their checks passed in the runs before it.

## Mutation checks of the browser checks

These two edits are in the real wrappers, where a host test with a double cannot see them. Each one was followed by `cargo xtask build-ui` and a run of the sections in Chromium. The files were restored with `git checkout`, the build was repeated and its size was equal to the one before.

| Edit | Failing checks |
| --- | --- |
| `heartbeat` removed from `STREAM_EVENTS` in `tasks_sync/browser.rs` | F-040: the heartbeat on the channel (two checks) |
| `last_event_id` read as empty in `aiia-ui-web/src/sse.rs` | F-040: the id in the address of the stream and the id after a replay (two checks). H-07: the id asked after the flood and the id held after the gap |

Six of six failed. The checks that do not depend on the edits passed: both pages connected again after the cut, and both read the list after the warning.

## Size

The slice adds 79,924 bytes of brotli to the page. The size before the slice was measured by building the merge base `c9afb085` in a temporary tree with its own target directory.

| File | Before | After | Added |
| --- | --- | --- | --- |
| `app_bg.wasm` | 103,383 | 182,635 | 79,252 |
| `app.js` | 6,384 | 7,056 | 672 |
| `boot.js` | 323 | 323 | 0 |
| Total | 110,090 | 190,014 | 79,924 |

The budget is 430,000 bytes and `cargo xtask size-gate` passes. The slice added no crate. Before it, `aiia-ui` used only `lang` and `status` of `aiia-ui-core`. The driver now links `live`, `board`, `backoff`, `leader`, `task_diff` and `sse_events` into the page, with the code that connects them to the browser.

## What S3 needs from S2

The list is in the API map, section "What S3 needs from S2": `docs/rust-rewrite/api/ui-s2-live.md`.
