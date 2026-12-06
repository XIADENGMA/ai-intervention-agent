# Firefox round

The plan asked for a smoke pass in Firefox (row K-06 of `docs/rust-rewrite/frontend/parity-checklist.md`). This round ran more. It ran every browser script and the K matrix in Firefox, on the joined page, the way they run in Chromium and WebKit. It changed no page code.

The round has two parts. The first ran the scripts in Firefox and read the console noise of the Rust page as zero. Two reviewers (GLM 5.3 and Muse Wonder 1.0) then read it and found holes in the guard and in the allowances (`docs/rust-rewrite/evidence/reviews/round10-firefox-glm.md` and `round10-firefox-muse.md`). The second part closed the holes and ran every script again. One Firefox run of that part also showed a cut event stream. The section "Network change" explains it. Three more reviews followed, and each section below says what it found and what changed ("Round 11", "Round 12" and "Round 13").

## What ran

- Firefox 157.0 from Playwright 1.64.0, headless, viewport 1280 by 900. It lives in a browser folder of its own (`PLAYWRIGHT_BROWSERS_PATH=/private/tmp/aiia-pw-browsers`), so the shared cache of the Mac was not touched. Every Firefox of the tests starts through `loadPlaywright()`, which adds one preference: `network.http.network-changed.timeout` 600 (section "Network change").
- The scripts of `tools/browser/` and `tools/ui-dev/` as committed in `5402a2f0`. The commit that holds this folder changes no file under `tools/`. The page and the Rust server are the release build of Mac round 9 (`3772a2e8`, 20,378,816 bytes). No Rust source, lock file or packaging file changed since Mac round 8, and `files-since-round9.txt` lists what did change: browser scripts, one test and docs.
- Each script has a final log in each engine, and `freshness.txt` shows that no script, `tools/ui-dev/lib.mjs`, `run-all.sh`, matrix file, page build file or Rust binary changed after its final log was written. `final-logs.txt` names the work folder and the time of each final log.
- The commands are in the README of `tools/browser/`, section "Firefox".
- `superseded/` keeps the logs of runs that a later fix replaced, because the audit cites them: the first full Firefox run (`A-10` of `s1_foundation` at 156 ms), the Chromium run of `s10_theme` before the copy canvas (`willReadFrequently` warnings), the Chromium run of `s11_story` before the pause between loads (status 429), the Firefox run of `s1_foundation` that a network change of the host cut (`A-04`), the first final Firefox run of `s2_live` (`H-04` and `H-07`), the first final WebKit run of `s1_foundation` (`S1-diff`, the editor button) and the first final WebKit run of `g_page_b` (K-02, the limit of the activation route), the first rerun of `s2_live` in Firefox (K-02, the 401 at the start of the pages) and the first Firefox run of `s5_composer` in the second pass (`D-30`, the focus of a dialog). The last five are in section "Checks that got steadier". The log of a sixth, the first Chromium rerun of `s6_images` after the focus fix (`D-09`, the spinner of a big picture), is `steadier/d09-strip/natural-failure-chromium.log`. `first-firefox-run-summary.txt` is the summary of the first full run: 2,599 of 2,600 checks.

## Result

A script took its row from the last run of it, and `final-logs.txt` names the work folder and the time of each. `freshness.txt` shows that no script or shared file changed after the log of its run.

| Script | Chromium | WebKit | Firefox |
| --- | --- | --- | --- |
| `s1_foundation` | 67/67 | 67/67 | 67/67 |
| `s1b_server` | 85/85 | 85/85 | 85/85 |
| `s2_live` | 45/45 | 45/45 | 45/45 |
| `s3_tabs` | 32/32 | 32/32 | 32/32 |
| `s4_submit` | 168/168 | 164/164 | 164/164 |
| `s5_composer` | 385/385 | 380/380 | 380/380 |
| `s6_images` | 183/183 | 184/184 | 183/183 |
| `s7_render` | 98/98 | 98/98 | 98/98 |
| `s8_notify` | 372/372 | 372/372 | 372/372 |
| `s9_settings` | 345/345 | 344/344 | 344/344 |
| `s10_theme` | 178/178 | 178/178 | 178/178 |
| `s11_story` | 77/77 | 77/77 | 77/77 |
| `s12_pages` | 153/153 | 153/153 | 153/153 |
| `s13_a11y` | 24/24 | 24/24 | 24/24 |
| `g_page_a` | 231/231 | 231/231 | 231/231 |
| `g_page_b` | 104/104 | 104/104 | 104/104 |
| `g_page_c` | 66/66 | 66/66 | 66/66 |
| total | 2613/2613 | 2604/2604 | 2603/2603 |

The K matrix has 108 cells in each engine. Chromium passes 109 of 109 checks (the 108 cells and K-03, the load time, which only Chromium measures), WebKit 108 of 108 and Firefox 108 of 108. The matrix opens no page through `openPage`, so it prints no K-02 line.

K-02 reads `0 errors, 0 warnings and 0 page errors that no check allowed` in the 48 final logs of 16 scripts (3 engines). The script that wrote this folder stops when a log says otherwise. The 17th script, `s12_pages.mjs`, opens no Rust app page through `openPage`: its pages are the offline page, the sign-in page and the not-found page, which the server sends itself, so its logs have no K-02 line (the summaries say `K-02 no Rust page was opened through openPage`). A check of its own compares the console lines of those pages with the lines of the old page.

**A second pass.** The scripts passed once, and a check that fails on timing passes in some runs. So the 17 scripts ran once more in each engine, and the K matrix too, after the last change to a script. The summaries, `freshness.txt` and `final-logs.txt` of that pass are in `pass-b/`, and the logs are in `pass-b/logs/<engine>/` (51 script logs and 3 matrix logs). The rows above are from the first pass. In the second pass all 51 script runs and all 3 matrix runs pass every check after two reruns (below): 2,613 checks in Chromium, 2,604 in WebKit and 2,603 in Firefox, and the matrix has 109, 108 and 108 checks. Every script has the same number of checks in both passes. K-02 reads zero in 48 logs, and no log has the interruption line. `pass-b/freshness.txt` checks the logs against the files that the runs read, as `freshness.txt` does for the first pass.

**Two results of the second pass failed while the machine was loaded, and were run again.**

- `s10_theme` in Chromium ran from 15:02:20 to 15:04:41 and failed `I-04` in the dark theme (`58 frames in the Rust page, 57 in the old page, 56 equal`; `pass-b/failed-under-load/chromium-s10_theme.log`). The loop has 59 frames, and the light theme of the same run saw all 59 in each page, so the sampler missed 1 frame in the Rust page and 2 in the old page.
- The K matrix in Firefox ran from 15:30:54 to 15:43:55 and failed the cell `desktop dark zh-TW closed` in each of its three tries: `the Rust page did not log [aiia] started` within 20 s (`pass-b/failed-under-load/firefox-k_matrix.log`).

`pass-b/load-windows.txt` has the load of the machine in those windows, from the record of `top` (`pass-b/load-record.txt`, one sample about every 20 s):

- s10_theme in Chromium, first try: 7 samples between 15:02:20 and 15:04:41; load average (1 min) lowest 8.6, median 9.7, highest 24.1; lowest idle share of the CPU 39%
- the K matrix in Firefox, first try: 38 samples between 15:30:54 and 15:43:55; load average (1 min) lowest 10.6, median 20.8, highest 138.3; lowest idle share of the CPU 22%
- the failed cell, its three tries: 4 samples between 15:41:43 and 15:43:12; load average (1 min) lowest 128.9, median 136.4, highest 138.3; lowest idle share of the CPU 22%
- the whole second pass: 579 samples between 12:27:52 and 15:43:37; load average (1 min) lowest 2.9, median 7.2, highest 138.3; lowest idle share of the CPU 22%

The record does not say which program caused the load, and nothing of the second pass was running besides the script that failed. After the second failure the author looked at the machine (`pass-b/other-load-observed.txt`). Three minutes after it `uptime` read a load average of 131.97 with many short node processes of another project on the machine, and at 16:02 a script of another job (`/tmp/cm-hogs.sh 48 480`) ran 48 busy loops. That is what the author saw afterwards. It is not a record of what loaded the machine during the failed runs.

Both checks depend on the pace of the browser. `I-04` compares the sets of frames that two pages drew while a sampler read the canvas on each frame, and a page that gets fewer than about 24 frames a second can skip a frame in either page (`tools/browser/README.md`, section Frames in Chromium; the comment above `launchOptions` in `s10_theme.mjs`). The matrix waits 20 s for the Rust page to start (`openSide` in `tools/browser/k_matrix/harness.mjs`).

Both runs passed in the first pass. Both ran again on the same files into the same folders, after the load had gone down, and passed (`pass-b/rerun-load-record.txt`, `pass-b/rerun-load-windows.txt`):

- `s10_theme` in Chromium: 178 of 178 checks, at a load average (1 min) of 6.0 to 6.9.
- The K matrix in Firefox: 108 of 108 checks, at a load average of 4.1 to 6.2.

The summaries of `pass-b/` keep every row in the order of the runs, because a rerun appends its row. `pass-b/chromium-summary.txt` has `s10_theme chromium 177/178` (the failed run) and, further down, `s10_theme chromium 178/178`, and `pass-b/k-matrix-firefox-summary.txt` has `k_matrix firefox 107/108` and then `k_matrix firefox 108/108`. The totals in this README count the last row of each script. The logs of the two failed runs are in `pass-b/failed-under-load/`, and the summaries as they were before the reruns are there too. So not every run of the second pass passed at the first try: 50 of 51 script runs and 2 of 3 matrix runs did.

## What the scripts do for Firefox

The scripts allow for the differences of the engine in ten places. The table is in the README of `tools/browser/`, section "Firefox". Each one is a difference of Firefox or of Playwright that the old page shows as well as the Rust page. No page code changed for it. Most rows have a probe in `probes/`: a short script that shows the difference alone, with its output. Each probe file starts with the line that says how to run it from a checkout of this branch.

| Probe | What it shows | Result in Firefox 157.0 |
| --- | --- | --- |
| `errtext` | The console text of a line with an Error argument | The text carries the class name only (`Play sound failed: Error`). Chromium prints the stack, WebKit prints `Error: boom message`. |
| `autoplay` | The line for a sound that is blocked | `play()` rejects with `NotAllowedError` in all three engines. Only Firefox writes the warning line. |
| `audiowarn` | Which line makes Firefox write the AudioContext warning, and how many lines a page prints | Each page prints one warning when it loads and one more for each reload: 1, 2 and 3 lines after three loads, in the Rust page and in the old page. The line is `static/js/wasm/app.js` line 1015 in the Rust page (317 ms after the start) and `static/js/notification-manager.js` line 112 in the old page (147 ms). The first load of the Rust page writes 3 console lines in all, the first load of the old page 34. |
| `parity` | Whether K-02 bounds the AudioContext line that it leaves out in Firefox | A page that K-02 counts as a Rust page may print as many of these lines as the most that one other page printed, and one line when there is no other page or the other page printed none. A Rust page with 1 line and no other page, with 3 lines against 3 on the other page, and with 1 line against none gives a K-02 line of zero. A Rust page with 2 lines and no other page, and a Rust page with 3 lines against 2 on the other page, give one warning that no check allowed, and the line says how many were printed and how many were allowed. |
| `coop` | `Cross-Origin-Opener-Policy` and the color scheme of the context | With `same-origin` or `same-origin-allow-popups` the first script of the page reads light when the context asks for dark. After `emulateMedia` and a reload it reads dark. A page without the header keeps the scheme. |
| `theme2` | The same with the real pages | The old page reads light in its first script. So does a text file that the old server serves, so it is the header and not the page. The Rust page as the test proxy serves it, `about:blank` and a data URL read dark. The proxy sends no `Cross-Origin-Opener-Policy` header, and the real Rust server does (`probes/csp-headers.out.txt`), so the row does not show how the page of the real server reads in its first script. |
| `zstd` | `route.fetch()` | The browser sends `gzip, deflate, br, zstd`, the old page answers `/` in zstd (`28b52ffd`), and `route.fetch()` returns the compressed bytes. With `accept-encoding: gzip` the body reads as text in all three engines. |
| `paste` | `new ClipboardEvent("paste", { clipboardData })` | Firefox gives the event no types and no files. Chromium and WebKit keep the text and the file. |
| `clip` | The paste prompt | The read of the first page waits for the prompt. The read of the second page rejects at once with `NotAllowedError`. |
| `png`, `png2`, `png3`, `png4` | The PNG that `toDataURL()` makes | A page made with `setContent` gets no extra chunk (`png`, `png3`). A page from an http address gets a `deBG` chunk of 16 characters in every canvas (`png3`). The characters hold for one page, also two seconds apart (`png4`), and they differ between the old page and the Rust page (`png2`). |
| `offline2` | `setOffline(true)` and a service worker | Chromium and WebKit reach the offline page on a reload. Firefox does not: the page fetch fails with `NS_ERROR_OFFLINE`, but the reload reaches the server (one hit) and the page that comes back is the online one. A closed door in front of the server (the way `s8_notify.mjs` goes offline in Firefox) reaches the offline page in all three. |
| `revoke2` | A revoked blob address | Firefox loads the plain address again when the page loaded it before, and fails with a new fragment. Chromium and WebKit fail both. |
| `home` | The Home key in a textarea on a Mac | Chromium moves the caret to the start. Firefox and WebKit do not. Cmd+Left moves it in all three. |
| `realpaste3` | A real paste of a picture (Cmd+V after `navigator.clipboard.write`) | Firefox hands the page a file item whose `getAsFile()` is null. Chromium hands it `image.png`, 112 bytes. |
| `tabs` | Which elements the Tab key reaches | Chromium and Firefox reach the link, the button, the text box and the checkbox. WebKit reaches the text boxes only. |
| `drag` | A synthetic drop event with a file | The file survives in all three engines, unlike the file of a synthetic paste event. |
| `csp`, `csp-headers`, `csp-real` | The page CSP and WebAssembly | `eval` and `new Function` are blocked in every case. WebAssembly is blocked without `'wasm-unsafe-eval'` and allowed with it, in all three engines. The Rust page sends it, the old page does not. |
| `netchange` | What Firefox does to an event stream when the host reports a network change (a page with an `EventSource`, Firefox alone, the notification sent through Marionette) | With the default timeout a quiet stream is closed 5.3 s after the notification. A stream that carries a comment every 2 s stays open. With the timeout set to 12 s the quiet stream is closed 13.5 s after the notification, and with 600 s it stays open. With no notification nothing closes. |
| `netchange-harness` | The same with the Firefox of the harness, the real Rust server and the K-02 check | Before (the call asks for the default 5 s): the browser closes the stream 5.1 s after the notification, the console has the line once as an error (K-02 counts 1), the pill goes from `connected` to `reconnecting` and back 1.1 s later, and a task made afterwards shows within 320 ms. After (the harness as it is, 600 s): the stream stays, the console has no such line, the pill never leaves `connected`. `netchange-harness-long.out.txt` watches for 630 s, past the 600 s: the stream stays (26 chunks, the longest quiet time 25.0 s). |
| `streams-many` | 20 or 30 Rust pages that hold an event stream for 30 to 35 minutes, with a network change of the host in the window | Firefox with the default timeout, 30 pages, 30 min: 18 pages wrote the line after the event of 00:33:03, and the proxy saw 18 streams that the browser ended after 1174 to 1178 s (one more stream ended at the start of the run, after 0.0 s). Firefox with the preference of the harness, Chromium and WebKit, 20 pages each, 35 min, started together at 18:18:01 (round 11): the event of 18:38:32 fell 1,231 s into each run, 20 of 20 streams stayed open in each engine to the end, all 15 samples after the event show 20 open and 0 ended, and no page wrote the line (`probes/streams-many-windows.txt`). |

## K-02

K-02 counts the console errors, console warnings and page errors of the Rust pages that no check allowed. It reads zero in the three engines, in each of the 16 scripts that open a Rust app page (the Result section names the 17th).

A script names each line that it provokes on purpose, in the narrowest of three ways. `allowNoise(pattern, reason)` covers every Rust page of the script, `allowNoiseIn(logs, pattern, reason)` covers one page, and `explainNoise(reason, explain)` covers the lines that a count in the test names (the 429 answers of a limited route in `s10_theme.mjs`). The scripts hold 48 calls: 40 `allowNoise` (38 in `tools/browser/`, 2 in `tools/ui-dev/lib.mjs`), 7 `allowNoiseIn` and 1 `explainNoise`. The line that Chromium and WebKit write for a failed request is matched as `<text> @ <route>`, so a pattern names the status and the route that the test makes fail, and the same failure of another route stays a finding. Each log lists what every allowance covered (`K-02 allowed xN (reason): line`), so a reader sees what it hid. A guard test reads every call. It refuses a call that is not plain, a reason of fewer than 20 characters and a pattern that is loose.

A page counts when a script opens it with `openPage`, or opens it with `context.newPage()` and hands it to `trackPage` (the offline page of `s1b_server.mjs` and the `?lang=` pages of `s9_settings.mjs`).

Firefox adds two lines that no page owns. `lib.mjs` leaves them out of the logs under a bound that a page which caused them would break, and each run prints how many lines it left out and on which pages (`K-02 left out in firefox`).

- The AudioContext warning: one line for each load of a page, from the old page and from the Rust page alike. The bound is parity. A Rust page may print as many of them on one page as the most that one other page printed in the run (one, when the run has no other page), and K-02 counts a Rust page that prints more.
- The layout that the Juggler of the harness forces: at most 3 lines in a run. A page that forced a layout at every load would print it dozens of times, and a line beyond the bound counts.

The warning that Firefox writes for a sound that it blocks (`autoplay`) comes from the page, so `s2_live.mjs` names it with `allowNoise` and a reason.

**What K-02 does not see.** Round 11 asked three questions of this section, and the answers are limits that stay.

- *Which pages count.* A tracked page is a Rust page when it has `rust: true` or when it has printed a line that starts with `[aiia]` (the exit handler in `tools/ui-dev/lib.mjs`). `openPage` waits for `[aiia] started` and fails without it. A page that a script opens with `waitStarted: false` and without `rust: true` (the held page of `s1_foundation.mjs:821`, the fresh page of `g_page_b.mjs:226`) and the page of `trackPage(other)` in `s9_settings.mjs:1302` count only through that line, so one that failed to start and printed no `[aiia]` line would be outside K-02. Other checks of such a page would fail first, but K-02 would not say so. The last K-02 line of each log ends with the number of Rust pages that it counted. That number is the same in the three engines for 15 of the 16 scripts that print the line (`logs/<engine>/<script>.log`). `s4_submit` counts 21 in Chromium and 20 in the other two, because its IME section opens one more Rust page and runs in Chromium only (`s4_submit.mjs:625`). No test pins a number of pages, and a page that all three engines failed to count would not show.
- *How wide an allowance is.* `allowNoise` covers every Rust page of its script, and some patterns are wider than the section that needs them. `s2_live.mjs` allows a 502 for any `/api/...` route in all its sections, and `g_page_a.mjs`, `g_page_b.mjs` and `s6_images.mjs` allow `Notification prompting can only be done from a user gesture.` for any Rust page. The check of a section of `s6_images.mjs` lets that line pass only when the old page printed it too, and the K-02 allowance of the same script does not ask for that. A Rust page that alone asked for the permission at a wrong moment would stay out of K-02 in all three scripts. Each log lists how often each allowance fired (`K-02 allowed xN (reason): line`), so a count that jumps shows in the log, and no test pins it.
- *How exact a prefix is.* `FAULT_LINES` of `s9_settings.mjs` ends each pattern at the colon that follows the wording of the page (`^Load settings failed; using defaults: `), so any text after it is allowed on the page of a fault flow. The allowance is for that page only, and the list of lines that no pattern names still counts as a finding.

I did not change these. A change to `tools/` makes all 51 final logs stale, and each of the three is a limit of a check that is page- or section-bound and named in its log. They are recorded here so a later change can take them on.

## Network change

One Firefox run of `s1_foundation` failed `A-04`, and K-02 read one error: `The connection to <url>/api/events was interrupted while the page was loading.` The same script passed in the runs before and after it. The cause is the host, and one setting of the test bench removes it. The page is not at fault.

**What happens.** The operating system reports a network change. On this Mac, `configd` logs `network changed: v4(en0:...)` when the link of `en0` becomes active again and the system publishes the IP configuration again. The log holds 25 such events between 16:38 on Dec 5 and 04:38 on Dec 6. 22 of the 24 gaps between two events are 29 to 32 minutes. The shortest gap is 18.6 minutes and the longest 31.3.

Firefox listens for it (`nsNetworkLinkService.mm`). Its HTTP code then stamps each active connection that is not HTTP/2 (`VerifyTraffic`). When `network.http.network-changed.timeout` has passed (5 s by default, 600 s at most), it closes each stamped connection that saw no traffic since, with the status `NS_ERROR_ABORT` (`PruneNoTraffic` in `nsHttpHandler.cpp` and `nsHttpConnectionMgr.cpp`). Loopback is not exempt. The event stream of a page is quiet for up to 25 s between two heartbeats of the server, so it often has no traffic in those 5 s. `EventSource` does not list `NS_ERROR_ABORT` among the failures that it expects. It writes the line above, fires `error` with `readyState` 2 (`CLOSED`) and does not reconnect.

The Rust page recovers by itself. `stream_failed` in `crates/aiia-ui-core/src/live.rs` closes the source, polls, and opens a new stream after a backoff. In the harness probe the pill goes from `connected` to `reconnecting` and back in 1.1 s, and a task that is made afterwards shows. So the finding is about the test bench (the K-02 count and a check that watches the console), and a user whose network changes sees the same line and a page that recovers.

**Evidence.**

- `netchange-host-log.txt` holds the host events. The run of `s1_foundation` that failed ran from 23:29:59 to 23:31:40 (`superseded/s1_foundation-firefox-network-change.log`), and the log has an event at 23:30:25.
- `exposure-before-fix.txt` lists 89 script runs from before the preference, and the host events inside each. Firefox had 37 runs, 6 with an event inside, and 1 was cut (the run above). Chromium had 26 runs and 3 with an event inside, WebKit 26 and 2, and none was cut. Six Firefox runs with an event inside is too few to say how likely a cut is for a script. It is enough to say that a cut can come at any script.
- `probes/netchange.out.txt`: five cases in Firefox alone, each with a page that holds an `EventSource` and the notification sent through Marionette (`Services.obs.notifyObservers(null, "network:link-status-changed", "changed")`). `quiet` (default timeout, no traffic): closed 5.3 s after the notification. `busy` (a comment every 2 s): open after 15 s. `timeout12` (timeout 12 s, no traffic): closed 13.5 s after it. `long` (timeout 600 s, no traffic): open after 15 s. `control` (no notification): open after 15 s. In each closed case the page logged `error:readyState=2` once and the server saw one connection.
- `probes/netchange-harness.out.txt`: `before` and `after` as in the row above, with PASS lines for each expectation. `netchange-harness-long.out.txt` is the `after` case with a watch of 630 s. The server sent 26 chunks in that time and the longest quiet time was 25.0 s, so the stream was never quiet for 600 s. The preference that the harness gives Firefox reads 600 through Marionette (`getPref`).
- `probes/streams-many-firefox-default.out.txt`: 30 Rust pages in Firefox, each with an event stream through the test proxy, for 30 minutes and with the default timeout. At 1,184.5 s, 5 s after the event of 00:33:03, 18 pages wrote the line, and the proxy shows 18 streams that the browser ended after 1,173.8 to 1,178.1 s. The 18 pages opened a new stream each (49 streams in all).
- `probes/streams-many-firefox.out.txt`, `streams-many-chromium.out.txt` and `streams-many-webkit.out.txt`: 20 Rust pages in each engine for 35 minutes, started together at 18:18:01 and ended at 18:53:06 to 18:53:11. Firefox ran with the preference of the harness. `probes/streams-many-host-events.txt` is the record of `log stream` on `configd` for the same time: one network change of the host at 18:38:32, 1,231 s after the start of each run. `probes/streams-many-windows.txt` lists the windows and the samples around the event. In all three engines 20 of 20 streams were open at the end, each of the 15 samples after the event shows 20 open and 0 ended, the proxy saw no stream end, and no page wrote an interruption line. The 44 lines of Chromium and the 14 lines of WebKit are status 429 answers of the old server to the first loads (the probe opens its pages in a few seconds). They are not about streams, and the Firefox run printed none. The first runs of this kind (22 minutes, `superseded/streams-many-<engine>-noclock.out.txt`) printed no clock time, so their outputs do not show that an event fell inside the window. They said 20 of 20 streams stayed open, and the text that cited them said that the event of 01:04:22 was inside. The runs were repeated with clocks after the review of round 11 (`decisions.tsv:210`), and the commit of round 12 holds the repeat.
- The names in the account of what happens (`VerifyTraffic`, `PruneNoTraffic`, `NS_ERROR_ABORT`, the observer of the link topic) come from the sources of Mozilla that I read: `ConnectionEntry.cpp`, `nsHttpConnectionMgr.cpp`, `nsHttpHandler.cpp`, `nsNetworkLinkService.mm` and `EventSource.cpp`. I did not keep the copies, and I did not check that they are the sources of build 157.0. The probes do not depend on them. In the 157.0 binary the cut comes after the timeout that the preference sets (5 s and 12 s in `netchange`), and it does not come with 600 s.

**The fix.** `loadPlaywright()` makes every Firefox that a script starts with `launch()` start with `network.http.network-changed.timeout` 600 (`FIREFOX_PREFS` in `tools/ui-dev/lib.mjs`). A stream that carries a heartbeat is never quiet for 600 s, so the connection is never pruned. Marionette reads the preference back from a Firefox that the harness started (`netchange-harness`: `the preference of the browser (600)`). The loader wraps `launch()` only. The other ways to start or reach a browser (`launchPersistentContext`, `launchServer`, `connect`, `connectOverCDP`) give a Firefox without the preference, so the guard test below forbids them in every script. No script uses them.

Two other fixes were weighed and not taken. `network.notify.changed=false` stops the `changed` notification, but the link service sends `up` and `down` as well, and they reach the same code. A pattern in `allowNoise` for the line would hide the same cut on a page that is broken, and the stream would still drop.

A guard test (`tests/test_browser_scripts_firefox.py`) pins the preference, the wrapper, the rule that every script gets Playwright through `loadPlaywright()`, and the rule that no script sets a Firefox preference of its own (`mutation-proof.txt`).

**What this does not cover.** A stream that is quiet for 600 s after an event would still be pruned. The server sends a heartbeat every 25 s, so the stream of a test is not quiet for that long. Chromium and WebKit are not known to be exposed. I did not read their sources. For both the evidence is the runs and the probe above: no cut in the earlier runs, and none in 20 streams of each engine across the event of 18:38:32 (the runs of round 11, which have clock times).

**The runs of this round.** `exposure-final.txt` lists the host events that fell inside each final run. Firefox ran 18 scripts (the 17 scripts and the matrix), and none of them had a network change of the host inside. WebKit ran 18 with 1 inside, and Chromium 18 with 3 inside. So no final Firefox run crossed a host event: the final Firefox logs do not show the preference at work, and only the probes do (`probes/netchange.out.txt`, `probes/netchange-harness.out.txt`, and the `streams-many` probes below). No final log of any engine has the interruption line, and no script printed a K-02 count above zero.

## Checks that got stricter

The probes and the cross-engine diff showed three checks that were lax where they did not need to be. Each now asserts more, in the engines that bear it.

- `D-25` of `s5_composer.mjs` (the list of slash commands). On a Mac, Home and End do not move the caret in WebKit and Firefox (`probes/home.out.txt`), so those keys compared two pages that did nothing. The keys that move the caret go in as well (Cmd+Left and Cmd+Right, Ctrl+Left and Ctrl+Right elsewhere).
- `G-01` of `s9_settings.mjs` and `GPA-07` of `g_page_a.mjs` (the focus never leaves an open dialog). They asserted it in Chromium only, because WebKit does not Tab to buttons. Firefox does (`probes/tabs.out.txt`), and its traces already showed the focus inside. The checks now assert it in Chromium and Firefox, and WebKit keeps the comparison of the two pages. The WebKit traces are the natural control: the same measure gives a non-empty list there (`outside: ["10:body", ...]` in `g_page_a.mjs`, `[10, 21, ...]` in `s9_settings.mjs`).

## Checks that got steadier

Seven checks failed in the final queue and in its reruns, on timing and not on the product. Each has a cause, a change, and runs that were made to show both. The logs are in `steadier/`. The copies of the scripts that printed the timelines are in `../scripts/`, and `steadier/instrumentation-*.diff` shows what each copy adds to the real script. A copy only prints more. It changes no check.

**`S1-diff` of `s1_foundation.mjs`: the editor title in WebKit.** WebKit failed `S1-diff` on `boot auto?lang=zh-CN`. The slot `title:settings.openConfigInIde#0` held `用 cursor 打开`, and the judge expected the plain text of the table (`superseded/s1_foundation-webkit-editor-title-first-run.log`). The Rust page writes the name of the editor into that title when its info request answers. The old page does the same, at its own moment. Which page had finished when the snapshot was taken is a race. The judge now accepts the plain text, the English text, or the sentence of the language (`settings.openConfigInIdeReady`) with a name that is not empty and has no braces. If both pages hold the sentence, the names must be equal. `steadier/s1/s1-editor-form-unit.out.txt` runs the judge on 15 cases, cut out of the real script: 7 forms that it accepts and 8 faults (a template with the name not filled in, an empty name, another editor in the old page, the text of another row, the key, a sentence of another language). All 15 are right. `s9_settings.mjs` still compares the sentence of the two pages against answers that the test controls.

**`H-04` of `s2_live.mjs`: a good list read follows the return of the server.** The check looked once for the answer to the list read, right after its poll saw the badge turn to connected. The page asks for the list when the stream opens, so the answer and the badge come within a few tens of milliseconds of each other, and the poll steps by 50 ms. Firefox failed the check once in the final queue (`none` in `superseded/s2_live-firefox-H04-H07-first-run.log`). The check now waits up to 5 s for the answer. `steadier/h04/` has 14 runs of the `offline` section. The table gives the time of the check that saw the badge and the time of the answer, both counted from the start of the server.

| Engine | Runs | Badge seen after (ms) | Answer after (ms) | Answer later than the badge | Failures of the shipped check |
| --- | --- | --- | --- | --- | --- |
| firefox | 5 | 1810 to 2005 | 1764 to 1969 | 0 runs | 0 |
| firefox, busy machine | 5 | 1671 to 2154 | 1664 to 2242 | 1 run, by up to 88 ms | 0 |
| webkit | 2 | 1797 to 1821 | 1753 to 1777 | 0 runs | 0 |
| chromium | 2 | 1841 to 1844 | 1804 to 1807 | 0 runs | 0 |

In 12 of 14 runs the answer was in before the poll saw the badge, by 2 to 68 ms. In 1 run both came in the same millisecond. In 1 run the answer came after the badge, by 88 ms (firefox, busy machine). The old check fails in that last case, and it failed once in the final queue. So the margin of the old check was a few milliseconds in some runs and negative in one. The shipped check passed in 14 of 14.

**`H-07` of `s2_live.mjs`: each page reads the list a few times after the replay.** Both pages read the list when the stream opens and when the gap warning comes, and once more after the replay, through one timer of 80 ms that each event starts again. How the 63 replayed events reach a page differs from run to run, so the number of reads of a page differs too. The check also required the two counts to be within 1 of each other. Firefox failed it once in the final queue (`{"fresh":3,"old":1}`). A difference of 2 is not a defect, because both pages use the same timer and only the arrival of the events differs. The check now asks only that each page reads 1 to 4 times, which is what it asked before for each page alone. `steadier/h07-normal/` has 24 runs of the `evicted` section against the real oracle.

| Engine | Runs | Reads of the Rust page | Reads of the old page | Runs that differ by 2 | Failures of the old rule | Failures of the shipped rule |
| --- | --- | --- | --- | --- | --- | --- |
| firefox | 8 | 1 to 2 | 1 to 3 | 0 | 0 | 0 |
| firefox, busy machine | 8 | 1 to 3 | 1 to 3 | 2 | 2 | 0 |
| webkit | 4 | 1 to 2 | 1 | 0 | 0 | 0 |
| chromium | 4 | 1 | 1 to 2 | 0 | 0 | 0 |

Each page read between 1 and 3 times. The counts differ by 2 in 2 of these runs, and in 2 of them the old page read more. In the run of the final queue that failed, the Rust page read 3 times and the old page 1. So the difference goes both ways. The old rule failed in 2 of 24 runs and the shipped rule in 0.

A check that cannot fail proves nothing, so there is a control for the part that stays. The copy of the script in `steadier/h07-slow-replay/` makes the proxy hand out each event of the stream 100 ms after the one before, so that the timer of 80 ms cannot join them and a page reads about once for each event that asks for a read.

| Control | Run | Reads of the Rust page | Reads of the old page | Shipped rule |
| --- | --- | --- | --- | --- |
| window of 2 s (as shipped) | 1 | 3 | 4 | passes |
| window of 2 s (as shipped) | 2 | 6 | 6 | fails |
| window of 2 s (as shipped) | 3 | 8 | 14 | fails |
| window of 2 s (as shipped) | 4 | 9 | 10 | fails |
| window of 2 s (as shipped) | 5 | 12 | 9 | fails |
| window of 2 s (as shipped) | 6 | 10 | 4 | fails |
| window of 9 s | 1 | 34 | 36 | fails |
| window of 9 s | 2 | 40 | 31 | fails |

With the window of the shipped check (2 s) the control fails in 5 of 6 runs. The run that passes read 3 and 4 times. That window holds only the first 2 s of a replay that takes about 6 s, so a count in it is a lower bound. With a window of 9 s the control fails in 2 of 2 runs, with at least 31 reads in each page. So the count follows the reads, and a page that reads at each event fails the check.

**`g_page_b.mjs`: the limit of the route that activates a task.** WebKit counted 3 errors in K-02 for `g_page_b.mjs` in the final queue: a 429 on `/api/tasks/gb-sub-rust/activate`, `Activate task failed: rate_limit_exceeded`, and a 500 on `/api/tasks/gb-one/submit` (`superseded/g_page_b-webkit-activation-limit-first-run.log`). Both pages post an activation at each click on a tab, also on the tab that is already active. The `tabs` section clicks 6 times for each page and cell, which makes 60 clicks for its 5 cells and 2 pages, and the oracle lets that route answer 60 calls in a wall-clock minute. `submit` followed in the same minute. So the calls after the 60th got 429, the Rust page stayed on the task that it had, and its send went to a task of the other section. Whether a run crossed the limit depended on the second at which `tabs` began, so many runs passed. The earlier broad allowances had hidden the lines, and the narrower ones of round 10 showed them.

To show the cause without luck, a copy of the script waits for the start of a window of the oracle and then runs `tabs` and `submit` (`steadier/g_page_b/`). The original script made 62 activations in one minute, 2 were answered 429, 39 of 39 checks passed, and K-02 counted 3 errors. The fixed script made 62 activations over two windows, 0 were answered 429, 40 of 40 checks passed, and K-02 counted 0 errors. The change has three parts. `submit` runs on a server of its own, so it has its own counters. `tabs` reads `x-ratelimit-remaining` and `x-ratelimit-reset` from the answers and waits for the next window when the calls left would not cover the next page and cell. A new check (`r734`) states that each page shows a task of its own section before the send, so the section cannot pass on a task that it did not mean to use. `tools/browser/README.md` tells the author of another script to count the clicks the same way.

**`H-11` and K-02 in the `sign-in` section of `s2_live.mjs`: the 401 that comes while the pages start.** The first rerun of `s2_live.mjs` in Firefox, made after the changes above, passed 45 of 45 checks. K-02 counted 2 warnings in it: `Load feedback config failed: NetworkError when attempting to fetch resource.` and `Sprout animation data failed to load: the answer of /static/lottie/sprout.json could not be read: The operation was aborted.` (`superseded/s2_live-firefox-K02-sign-in-first-run.log`). The same script had passed K-02 in the earlier queue, so this was a race again, and the hunt below shows where it sits.

The `sign-in` section answers each read of the list with 401 from the first request of the pages on, and a page reloads on its first 401. So the reload comes while the other requests of the start of the page are still in flight: the config, the prompts, the animation data and the two reads of the settings info. The engine cancels them. Firefox reports a cancelled request to the page, and the page logs it from its own `catch`, which is the warning above. The old page does the same, with the error as an object (`Failed to fetch task list: JSHandle@object`), and K-02 does not count its lines. `steadier/h11-signin/before-firefox/` has 12 runs of the section alone with a copy of the script that prints, for each page, the console lines, the requests that fail with the reason of the engine, and the navigations with their times. In run 4 of the first series the page loaded its document 1.8 s after it began, and the warning came at 3.5 s. The request for `/api/get-feedback-prompts` was still in flight, and Firefox failed it with `NS_BINDING_ABORTED` 16 ms after the warning.

The same runs show a second flaw. The first check of H-11 (`a 401 reloads once, keeps the time in sessionStorage and then shows the notice`) counted `load` events, and the notice shows before the `load` event of the new document. A page that had reloaded was then counted once. The check failed in 7 of 12 runs of the section alone in Firefox. In the final queue the browser and the oracle are warm, and the check had passed there. So the check held in the queue and failed in a cold run. The hunts did not measure the order of the two events in a warm run.

**The first change did not hold.** It counted committed documents of the main frame (`framenavigated`) instead of `load` events, and it allowed the two Firefox warnings for the one page that shows them (`allowNoiseIn`). Firefox passed: 8 runs of the real script, K-02 zero. WebKit logs the same warnings from the `catch` of the page (`network-base-url-status fetch failed: Load failed`), and the global allowance of the script covers them. It also reports `Fetch API cannot load http://127.0.0.1:<port>/api/tasks due to access control checks.` as a page error, for the Rust page and the old page alike. K-02 never allows a page error. An allowance is for console lines only, and a change to `tools/ui-dev/lib.mjs` would make all 51 final logs stale. WebKit logged such a page error in 7 of 10 cold runs of the hunting copy (`steadier/h11-signin/first-change-hunt-webkit/`) and in 1 of 3 cold runs of the real script (`steadier/h11-signin/first-change-real/`). The WebKit run of the final queue had been clean. A warm browser and a warm oracle answer the requests of the start sooner, so fewer are still in flight when the 401 arrives. The hunts did not measure that. The first change stays in the record as `steadier/h11-signin/s2_live.first-change.mjs.txt`.

**The change that holds.** The section no longer causes the cancelled requests. It opens both pages while the list route answers normally and waits until both are connected and no request except the event stream is in flight for 400 ms. Only then does it end the session: the route starts to answer 401, and a task is created, which makes both pages read the list again. The 401 now answers the one read that is in flight, the page reloads, and no other request is cancelled. The allowance of the first change is gone, and the first check counts committed documents. The check names are the same. The table gives all the runs. Each run starts a cold browser and a cold oracle.

| Script | Engine | Runs | First check of H-11 failed | Runs with K-02 lines that no check allowed | Page errors in these lines |
| --- | --- | --- | --- | --- | --- |
| final queue (sign-in of `HEAD`), hunting copy | Firefox | 12 | 7 | 3 | 0 |
| first change, hunting copy | WebKit | 10 | 0 | 7 | 7 |
| first change, real script | Firefox | 8 | 0 | 0 | 0 |
| first change, real script | WebKit | 3 | 0 | 1 | 1 |
| first change, real script | Chromium | 3 | 0 | 0 | 0 |
| final design, hunting copy | Firefox | 6 | 0 | 0 | 0 |
| final design, hunting copy | WebKit | 8 | 0 | 0 | 0 |
| final design, hunting copy | Chromium | 4 | 0 | 0 | 0 |
| final design, real script | Firefox | 6 | 0 | 0 | 0 |
| final design, real script | WebKit | 6 | 0 | 0 | 0 |
| final design, real script | Chromium | 3 | 0 | 0 | 0 |

The final design passed in all 33 cold runs, with 3 of 3 checks and zero lines for K-02. That holds for 18 runs of the hunting copy (`steadier/h11-signin/final-hunt/`) and 15 runs of the real script (`steadier/h11-signin/final-real/`). The first change failed K-02 in 1 of 14 runs of the real script, all of them in WebKit. The hunting copies still list a cancelled read of `/api/tasks` in 12 of 18 runs, 2 of them on the Rust page. That is the read that the 401 answered, cut by the reload that follows it, and none of them reached the console or a page error. `steadier/instrumentation-s2_live-signin.diff` shows what the final copy adds to the real script, and `steadier/instrumentation-s2_live-signin-first.diff` the same for the first change.

**`D-30` of `s5_composer.mjs`: the focus of a dialog moves after the call that causes it.** Firefox failed `D-30` (`a text that arrives after the dialog closed is dropped`) in an earlier second pass over the scripts, which ran before the changes below and was stopped after this failure (`superseded/s5_composer-firefox-D30-focus-pass-b-first-run.log`; the second pass on the final files is in `pass-b/`). The old page still had the focus in the textarea of the dialog (`active:#code-paste-textarea`, `inside:true`) with the dialog closed, and the Rust page had `body`. The machine was busy: a reading right after the failure gave a load average of 63 on 16 cores, from programs that are not part of this work. The same script had passed in the final queue (380 of 380).

Both pages close the dialog by giving the focus back to the element that had it when the dialog opened. In this check that element is the page body, and `body.focus()` does nothing. So the focus stays in the textarea of the closed dialog, until the engine moves it on its next frame (the focus fixup of HTML). `steadier/d30-focus/probe/` has 480 rounds that open and close the dialog of the old page with its own functions. In every round the focus was still in the closed dialog in the turn of the close, in Firefox, Chromium and WebKit, also in the 240 rounds that made a layout read in that turn. A layout read does not bring the move forward. The Rust page does the same: its `focus_without_scroll(body)` returns true and moves nothing, and in 4 runs of the control below it was the Rust page that held the focus.

| Engine | Rounds | Focus still in the closed dialog in the turn of the close | The same, with a layout read in that turn | Lag median (ms) | p90 | p99 | Max |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Firefox, 200 rounds, quiet machine | 200 | 200 of 200 | 100 of 100 | 8 | 31 | 112 | 205 |
| Firefox, 200 rounds, 48 busy loops | 200 | 200 of 200 | 100 of 100 | 52 | 219 | 482 | 653 |
| Chromium, 40 rounds, quiet machine | 40 | 40 of 40 | 20 of 20 | 1 | 1 | 2 | 2 |
| WebKit, 40 rounds, quiet machine | 40 | 40 of 40 | 20 of 20 | 1 | 3 | 15 | 15 |

On a quiet machine the focus left the dialog 8 ms after the close at the median and 205 ms at the most in Firefox (2 ms in Chromium and 15 ms in WebKit, in 40 rounds each). With 48 busy loops on the 16 cores it took 52 ms at the median and 653 ms at the most. (A busy loop is `yes > /dev/null` at normal priority. The runs below that name busy loops use the same.) The check read 180 ms or more after the Escape key. The focus took 180 ms or more to leave the dialog in 1 of 200 rounds on a quiet machine and in 27 of 200 rounds with 48 busy loops in Firefox, and in none of the 40 rounds of Chromium or of WebKit. So that margin is no bound, and `tools/browser/README.md` says to run the scripts on a machine that is not busy.

The natural failure did not come back at the waits of the script: 4 runs on a quiet machine and 4 runs with 32 busy loops passed all 95 checks, and the copy that re-reads a stale snapshot found none in 440 snapshots (`steadier/d30-focus/own-waits/`). So the controls make the read come sooner. In the copies of `steadier/d30-focus/reads-at-once/` the reads that follow the close of the dialog wait 0 ms where the script waits 100 ms and 80 ms, and the reads that follow the open wait 0 ms where the script waits 200 ms. Each copy is made from one script by a generator (`../scripts/mk-s5-short.py.txt`), so that two copies of one kind differ only by the change. The table counts the runs.

| Reads at once after | Condition | Engine | Script | Runs | Runs with a failed D-30 check | Failed checks | What differed |
| --- | --- | --- | --- | --- | --- | --- | --- |
| the close of the dialog | quiet machine | Firefox | original | 3 | 0 | 0 | none |
| the close of the dialog | quiet machine | Firefox | first change | 3 | 0 | 0 | none |
| the close of the dialog | quiet machine | Firefox | final | 3 | 0 | 0 | none |
| the close of the dialog | quiet machine | Chromium | original | 2 | 0 | 0 | none |
| the close of the dialog | quiet machine | Chromium | first change | 2 | 0 | 0 | none |
| the close of the dialog | quiet machine | Chromium | final | 2 | 0 | 0 | none |
| the close of the dialog | quiet machine | WebKit | original | 2 | 1 | 1 | the focus of the Rust page was still in the closed dialog |
| the close of the dialog | quiet machine | WebKit | first change | 2 | 0 | 0 | none |
| the close of the dialog | quiet machine | WebKit | final | 2 | 0 | 0 | none |
| the close of the dialog | 48 busy loops | Firefox | original | 9 | 4 | 7 | the focus of the Rust page was still in the closed dialog; the focus of the old page was still in the closed dialog |
| the close of the dialog | 48 busy loops | Firefox | first change | 9 | 1 | 2 | the Rust page had not yet put the focus in the open dialog |
| the close of the dialog | 48 busy loops | Firefox | final | 9 | 0 | 0 | none |
| the open of the dialog | quiet machine | Firefox | original | 3 | 3 | 5 | the Rust page had not yet put the focus in the open dialog; the old page had not yet put the focus in the open dialog |
| the open of the dialog | quiet machine | Firefox | final | 3 | 0 | 0 | none |
| the open of the dialog | quiet machine | Chromium | original | 2 | 2 | 19 | the Rust page had not yet put the focus in the open dialog; the old page had not yet put the focus in the open dialog |
| the open of the dialog | quiet machine | Chromium | final | 2 | 0 | 0 | none |
| the open of the dialog | quiet machine | WebKit | original | 2 | 0 | 0 | none |
| the open of the dialog | quiet machine | WebKit | final | 2 | 0 | 0 | none |

**The first change did not hold.** It re-read a snapshot while a page showed a closed dialog with the focus inside it. That is the cause above, and it held: in the runs that wait 0 ms after the close, the original read failed in 4 of 9 runs with 48 busy loops, and each failure has the signature of the failure in that earlier second pass (the same check, `active:#code-paste-textarea` and `inside:true` in one page against `body` and `false` in the other). The first change failed in 1 of 9 of the same runs, and not on the close. It failed on a check of the open path (`navigator.clipboard has no readText: the dialog opens with status.clipboardDefault` and the check of its focus): the Rust page had not yet run the timer of 0 ms that focuses the text area of an open dialog, 200 ms after the key, because its process had been given no time. That is a second race of the same kind, and a fixed wait does not cover it either. The first change stays in the record as `steadier/s5_composer.first-change.mjs.txt`.

**The change that holds.** `snapshots` of `s5_composer.mjs` waits, after its own wait and before each read, until each page has run the timers that it had set and has made two frames after them (`quiesce`, with a limit of 1.5 s for a page that makes no frames). It then reads again, 25 ms apart and for 3 s at most, while a page shows a closed dialog with the focus inside it. A read that finds the focus out of the dialog waits for nothing more. A page that never moves the focus shows that state for the 3 s, and the compare then reports the difference. The final read passed all 14 runs on a quiet machine (reads at once after the close and after the open, three engines) and all 9 runs with 48 busy loops. The original read failed in 5 of 7 runs of the open path on a quiet machine. `steadier/instrumentation-s5_composer-reads-at-once.diff` shows what the final change adds to the copy of the original, and `steadier/instrumentation-s5_composer-probe.diff` what the probe copy adds to the script of `HEAD`.

**`g_page_a.mjs` and `s6_images.mjs`: the same race at other reads.** The cause of `D-30` is general. A page that closes a dialog and gives the focus to nothing keeps it in the closed dialog until the next frame, and a page that opens a dialog focuses its control from a timer. Two more scripts read the focus after a fixed wait. To see which of their reads depend on the wait, the experiments take the waits out, as for `D-30`. Each copy is made from one script by a generator (`../scripts/mk-gpa-short.py.txt`, `../scripts/mk-gpa-short2.py.txt`, `../scripts/mk-gpa-first.py.txt`, `../scripts/mk-s6-short.py.txt`), so that two copies differ only by the change.

*`g_page_a.mjs`.* A first run of the five reads of the focus after a close, at once, in the sections `ime` and `focus` (`steadier/d30-focus/g_page_a/five-reads-at-once/`), failed one check in 1 of 3 engines (Chromium): `GPA-03`, `image: the opener is gone, so the focus goes where the old page puts it`. The opener is gone, so the page gives the focus to nothing, and the focus stayed on the close button of the closed image view in one page when the other page had `body`. No other of the five reads failed in these runs.

The fuller experiment takes out seven waits and nothing else: the 350 ms after the open of a dialog (`openDialog` and `openByScript`), and the five waits of 300 ms and 350 ms before the reads of the focus after a close (the control key of `GPA-02` and the four reads of `GPA-03`). It runs the sections `ime`, `focus` and `trap`. The logs are in `steadier/d30-focus/g_page_a/reads-at-once/`.

| Script | Engine | Runs | Checks per run | Runs with a failed check | Failed checks per run | Rows |
| --- | --- | --- | --- | --- | --- | --- |
| original | Firefox | 1 | 99 | 1 | 10 | GPA-02, GPA-07 |
| original | Chromium | 2 | 99 | 2 | 16 | GPA-02, GPA-07 |
| original | WebKit | 1 | 99 | 1 | 14 | GPA-02, GPA-07 |
| first change | Firefox | 2 | 99 | 2 | 6 | GPA-02 |
| first change | Chromium | 2 | 99 | 2 | 1 to 4 | GPA-02 |
| first change | WebKit | 2 | 99 | 2 | 8 to 9 | GPA-02 |
| final | Firefox | 3 | 99 | 0 | 0 | none |
| final | Chromium | 2 | 99 | 0 | 0 | none |
| final | WebKit | 2 | 99 | 0 | 0 | none |

The original script failed in every run: 10 checks of 99 in Firefox, 16 in Chromium and 14 in WebKit. All the failed checks are on the open of a dialog (rows GPA-02, GPA-07): the settings dialog focuses its control from a timer of 50 ms and the code dialog from a timer of 0 ms, and a page that had not yet run its timer showed another element in focus, so the key or the Tab walk of the check started from it. The reads after a close failed only in the run of the five reads at once above.

**The first change did not hold.** It read the focus through `afterFrames` (the timers that the page had set and two frames) and `activeLabel` (that, and then again while a closed dialog holds the focus), and it waited for the frames after each open. That covered the close. It did not cover the open of the settings dialog. That dialog focuses its first control from a timer of 50 ms, in the old page (`setTimeout(..., 50)` in `settings-manager.js`) and in the Rust page (`FOCUS_DELAY_MS` in `crates/aiia-ui/src/settings/manager.rs`), and two frames of a quiet engine can be done in less than 50 ms. The first change failed in 6 of 6 runs (2 of 2 in Firefox, 2 of 2 in Chromium, 2 of 2 in WebKit), and every failed check belongs to the settings dialog (rows GPA-02): the page that had not yet moved the focus into the dialog showed `body` where the other showed `#settings-close-btn`. The first change stays in the record as `steadier/d30-focus/g_page_a/first-change.mjs.txt`.

**The change that holds.** `dialogTookFocus` waits after each open, for up to 3 s and 25 ms apart, until the dialog holds the focus, and then for the frames. A page that never puts the focus into its dialog costs the 3 s, and the checks that follow report it. The final script passed all runs in all engines with the same seven waits taken out (7 runs, K-02 zero). `steadier/instrumentation-g_page_a-reads-at-once.diff` shows what the final script adds to the copy of the original.

*`s6_images.mjs`.* The modal section (`D-14`) reads the focus of both pages 300 ms after each of three closes of the image view (Escape, a click on the backdrop, a click on the close button). A tile is not a control, so the page body had the focus when the view opened, and the close gives the focus to nothing, the same case as `D-30`. The copies take out those three waits. The logs are in `steadier/d30-focus/s6_images/reads-at-once/`.

| Condition | Script | Engine | Runs | Checks per run | Runs with a failed check | Failed checks per run | Rows |
| --- | --- | --- | --- | --- | --- | --- | --- |
| quiet machine | original | Firefox | 6 | 13 | 1 | 0 to 1 | D-14 |
| quiet machine | original | Chromium | 2 | 13 | 0 | 0 | none |
| quiet machine | original | WebKit | 2 | 13 | 0 | 0 | none |
| quiet machine | final | Firefox | 8 | 13 | 0 | 0 | none |
| quiet machine | final | Chromium | 2 | 13 | 0 | 0 | none |
| quiet machine | final | WebKit | 2 | 13 | 0 | 0 | none |
| 48 busy loops | original | Firefox | 6 | 13 | 2 | 0 to 1 | D-14 |
| 48 busy loops | final | Firefox | 6 | 13 | 0 | 0 | none |

The original read failed in 1 of 10 runs on a quiet machine, and in 2 of 6 runs with 48 busy loops. Every failure is a check of the form `modal: after... is the same`, on the focus of the closed view. The final read, which waits for the frames and then while the closed view holds the focus, passed all runs in both conditions. The `state` of the section does it before each of its reads. `steadier/instrumentation-s6_images-reads-at-once.diff` shows the change.

The other scripts that read the focus were read one by one and left as they are. `s9_settings.mjs` and `s10_theme.mjs` put an element in focus themselves before they open a dialog, so the close gives the focus back to that control at once. `s3_tabs.mjs` asserts the focus that the page sets by itself. `s13_a11y.mjs` and `k_matrix.mjs` read the focus after a Tab key. `s7_render.mjs` and `g_page_b.mjs` read it inside the page. The one read that follows a fixed wait which is not much longer than the timer it waits for is in `s9_settings.mjs`: it waits 200 ms for the timer of 50 ms of the settings dialog (`the focus is on the close button after 50 ms`). It held in every run of the queue. A busy machine can break it, as it can the waits that `tools/browser/README.md` names, so the scripts run on a machine that is not busy.

**`D-09` of `s6_images.mjs`: the spinner of a big picture.** Chromium failed `D-09` (`while a big picture shrinks its tile shows the spinner, then the thumbnail`) in the rerun of the final queue after the focus fix, 182 of 183 checks (`steadier/d09-strip/natural-failure-chromium.log`). The check picks `noise-6mb.jpg`, waits 120 ms, reads the strip, and expects the spinner in the tile of both pages. It found the spinner in the old page and none in the Rust page (`old spinner true, new false`). Both pages draw the tile of a picture on the next frame (`requestAnimationFrame`: `renderImagePreview` in the old script, `schedule_draw` in `crates/aiia-ui/src/images/strip.rs`), so a read at a fixed time races with the frame of the engine.

*When the frame comes.* A copy of the script (`../scripts/mk-s6-strip-probe.py.txt`) puts a `MutationObserver` on the strip and prints, for each page, the time of the `change` event, of the first spinner and of the first thumbnail, and the time at which the check read the strip. It leaves the checks as they are. The copy of the fixed script (`../scripts/mk-s6-strip-probe-fixed.py.txt`) prints the same line, so the table counts the runs of both. The logs are in `steadier/d09-strip/original-check/` and `steadier/d09-strip/fixed-check/`.

| Engine | Condition | Runs | Old page: first spinner after the choice (ms) | Rust page: first spinner after the choice (ms) | Reads of the probe at about 120 ms that found no spinner (old page / Rust page) |
| --- | --- | --- | --- | --- | --- |
| Chromium | quiet machine | 22 | 1 to 2 | 10 to 138 | 0 / 2 |
| Chromium | 32 busy loops | 14 | 2 to 24 | 5 to 148 | 0 / 0 |
| WebKit | quiet machine | 16 | 8 to 11 | 37 to 41 | 0 / 0 |
| WebKit | 32 busy loops | 10 | 8 to 9 | 37 to 40 | 0 / 0 |
| Firefox | quiet machine | 16 | 0 to 1 | 0 to 3 | 0 / 0 |
| Firefox | 32 busy loops | 10 | 1 to 5 | 0 to 2 | 0 / 0 |

In Chromium the old page had its spinner 1 to 2 ms after the choice on a quiet machine, and the Rust page 10 to 138 ms after it. The read of the check comes about 120 ms after the choice, so it misses the spinner when the frame is later than that, which happened in 2 of 22 quiet runs of these copies. With 32 busy loops the Rust page drew up to 148 ms after the choice, and the read came later too (126 to 226 ms after the choice), so none of 14 runs missed. In WebKit the old page had its spinner 8 to 11 ms after the choice and the Rust page 37 to 41 ms after it, and 8 to 9 ms and 37 to 40 ms with 32 busy loops. In Firefox both pages drew within 5 ms.

*How often the original check failed.* The table counts the runs of the original check in the experiments of this section, and the failure of the final queue. The copies print more and change no check. Every failed run failed `D-09` and nothing else, with the message above.

| Runs of the original check | Chromium | WebKit | Firefox |
| --- | --- | --- | --- |
| the timing probe | 1 of 10 | 0 of 10 | 0 of 10 |
| the trace of the first frame | 1 of 6 | 0 of 4 | 0 of 3 |
| the probe of running animations | 1 of 3 | 0 of 2 | 0 of 2 |
| the trace with the pages swapped | 0 of 6 | 0 of 3 | none |
| the chain of tasks | 0 of 6 | 0 of 3 | 0 of 2 |
| the rerun of the final queue | 1 of 1 | none | none |
| **all runs on a quiet machine** | **4 of 32** | **0 of 22** | **0 of 17** |
| the timing probe, 32 busy loops | 0 of 6 | 0 of 6 | 0 of 6 |

On a quiet machine the original check failed in 4 of 32 runs in Chromium, in none of 22 in WebKit and in none of 17 in Firefox. With 32 busy loops it failed in none of 6 runs: the machine delayed the read as much as it delayed the frame.

*What the late frame is not.* The old page gets its first frame at once in Chromium and the Rust page does not, so the experiments look for the reason. `steadier/d09-strip/first-frame-trace/` and `steadier/d09-strip/pages-swapped/` come from a copy (`../scripts/mk-s6-raf-trace.py.txt`) that wraps `requestAnimationFrame` of each page before the choice and prints, for the first calls after the `change` event, when the page asked for a frame and when the callback ran.

| Engine | Page that ran first | Runs | Old page: asked / ran (ms after the event) | Rust page: asked / ran |
| --- | --- | --- | --- | --- |
| Chromium | old page | 6 | 0.4 to 0.9 / 0.7 to 1.5 | 0.9 to 1.1 / 9.4 to 127.9 |
| WebKit | old page | 4 | 0 to 1 / 9 to 10 | 0 to 1 / 37 to 39 |
| Firefox | old page | 3 | 0 to 1 / 0 to 1 | 0 / 0 to 1 |
| Chromium | Rust page | 6 | 0.5 to 0.6 / 0.8 to 1.1 | 0.9 to 1.4 / 2 to 44.9 |
| WebKit | Rust page | 3 | 1 / 8 to 9 | 0 to 1 / 4 to 40 |

In Chromium both pages ask for their first frame 0.4 to 0.9 ms (old page) and 0.9 to 1.1 ms (Rust page) after the event. The callback of the old page runs 0.7 to 1.5 ms after the event, the one of the Rust page 9.4 to 127.9 ms after it. In WebKit it is 9 to 10 ms and 37 to 39 ms, and in Firefox 0 to 1 ms and 0 to 1 ms. Three explanations were tested.

- *The order of the pages.* The script runs the old page first and the Rust page second (`onBoth`). A copy (`../scripts/mk-s6-swap.py.txt`) runs the Rust page first. In Chromium the old page still had its callback 0.8 to 1.1 ms after the event and the Rust page 2 to 44.9 ms after it (6 runs). The late frame follows the Rust page, and its size is smaller when it runs first. In WebKit the Rust page ran its callback 30 ms or more after the event in 2 of 3 runs (4 to 40 ms), and the old page 8 to 9 ms after it.
- *A loop or an animation that keeps the engine making frames.* A copy (`../scripts/mk-s6-anim-probe.py.txt`) wraps `requestAnimationFrame` before the choice, waits 700 ms and prints the calls and `document.getAnimations()`. In 7 runs in the three engines neither page made a call and neither had an animation, and both pages were visible and had the focus (`steadier/d09-strip/running-animations/`).
- *A blocked main thread.* A copy (`../scripts/mk-s6-beat.py.txt`) runs a chain of tasks in the page (each `message` of a `MessageChannel` posts the next) and prints each gap of more than 5 ms. In 6 runs in Chromium no gap starts in the Rust page before its first frame (the frame ran 4.7 to 71 ms after the event, and the first gap started 33.7 to 71 ms after it), so the main thread was free and the frame did not come. In WebKit the chain does not separate the pages: its tasks wait 305 to 336 ms (old page) and 364 to 365 ms (Rust page) behind other work after the choice, and both pages then got their first callback at 37 to 43 ms (`steadier/d09-strip/chain-of-tasks/`).

So the cause of the late frame is not known. The check must not depend on it, and the change below does not.

**The change that holds.** The strip section keeps a `MutationObserver` on `#image-previews` from before the choice. It records the kind of each node that is added (the spinner or the thumbnail), and `D-09` requires the same order in both pages and the order `spinner,thumbnail` in the Rust page. The observer keeps a node that was added and replaced within one frame, so the check does not depend on the frame. The node itself is tested and not its subtree, because the tile is added first and is filled when the frame comes. `steadier/instrumentation-s6_images-strip-fix.diff` is the change.

A check that cannot fail proves nothing, and a check that passes only by luck proves nothing either. So the late frame is made certain. The copies of `../scripts/mk-s6-strip-late.py.txt` replace `requestAnimationFrame` of the Rust page, and of no other page, right before the choice by a function that holds every callback for 450 ms and then runs them in the order they were asked for, so the page still draws its spinner first and its thumbnail after it. They put the original function back after the section has waited for the shrink. A read at 120 ms must fail, and a check that records what was added must pass. A third copy has a selector that cannot match, to show that the fixed check still fails when the spinner is not there.

| Check | Engine | Runs | Runs with a failed `D-09` | Other failed checks | Checks that passed per run |
| --- | --- | --- | --- | --- | --- |
| original | Chromium | 3 | 3 | 0 | 8 of 9 |
| original | WebKit | 3 | 3 | 0 | 8 of 9 |
| original | Firefox | 3 | 3 | 0 | 8 of 9 |
| fixed | Chromium | 3 | 0 | 0 | 9 of 9 |
| fixed | WebKit | 3 | 0 | 0 | 9 of 9 |
| fixed | Firefox | 3 | 0 | 0 | 9 of 9 |
| fixed, with a selector that cannot match | Chromium | 1 | 1 | 0 | 8 of 9 |
| fixed, with a selector that cannot match | WebKit | 1 | 1 | 0 | 8 of 9 |
| fixed, with a selector that cannot match | Firefox | 1 | 1 | 0 | 8 of 9 |

The original check failed in every late run, with the message of the natural failure. The fixed check passed in every late run. The control failed on `D-09` and on nothing else. The copies are in `steadier/d09-strip/late-frame/`, and the diffs of `steadier/instrumentation-s6_images-strip-late*.diff` and `steadier/instrumentation-s6_images-strip-control.diff` show what each adds.

The natural runs of the fixed check, with the probe that prints the timeline (`steadier/d09-strip/fixed-check/`), are in the second table above and in this one:

| Engine | Condition | Runs | Runs that passed every check | Runs in which the spinner of the Rust page came after the read of the probe | Latest first spinner of the Rust page (ms) |
| --- | --- | --- | --- | --- | --- |
| Chromium | quiet machine | 12 | 12 | 1 | 138 |
| WebKit | quiet machine | 6 | 6 | 0 | 41 |
| Firefox | quiet machine | 6 | 6 | 0 | 3 |
| Chromium | 32 busy loops | 8 | 8 | 0 | 148 |
| WebKit | 32 busy loops | 4 | 4 | 0 | 39 |
| Firefox | 32 busy loops | 4 | 4 | 0 | 2 |

The fixed check passed in every natural run. In 1 quiet run in Chromium the Rust page drew its spinner after the read of the probe (the latest first spinner of the Rust page was 138 ms after the choice), which is a run that the original read fails. The real script of the commit passed 6 runs of the section on a quiet machine and 4 runs with 32 busy loops in Chromium, 9 of 9 checks each (`steadier/d09-strip/real-script/`).

The other reads of the strip do not depend on the frame. The removal and the clear run at once in both pages (`removeImage` and `clearAllImages` of the old script, `remove_image` and `clear_all_images` in `crates/aiia-ui/src/images/mod.rs`, with no scheduler call). The `sample` of the drop section waits for three frames of the page. `idle` waits 400 ms after the last shrink for the second draw, which comes when the picture of the tile has loaded.

## Flagged lines of the cross-engine diff

`cross-engine-diff.txt` compares the check lines of the final Chromium log and the final Firefox log of each script, with `xdiff.py` (`scripts/firefox-round-xdiff2.py.txt`). A line is keyed by its row and name. The tool flags a check that passes in one engine and fails in the other, a check that exists in one log only, and a detail that differs in a way that could hide an empty comparison. It flagged 50 lines in 17 groups. Each flagged line has to match a rule of the tool, and the rule reads the facts that its reason relies on in the two logs and in the script. A line without a rule ends the run, so no flagged line is unexplained. The kinds: ONLY-A lines exist in Chromium only, ONLY-B lines in Firefox only, ZERO, BOOL and EMPTYB lines are details that differ between the engines. The tool cannot see a check that does nothing in all three engines.

| Script | Lines | Kind | Why both engines are right |
| --- | --- | --- | --- |
| `g_page_a` | 3 | BOOL x3 | The reachable lists hold one more element in Firefox, the `path` of the icon in #notification-permission-status, and the ids of the countdown carry the time of the run. The check asks for no inert mark, which both lists lack. |
| `s10_theme` | 2 | ONLY-A x2 | The number in the name is the number of paints that the engine reports. Chromium reports first-paint and first-contentful-paint, Firefox first-contentful-paint only. The line `both pages report the same paints` of each log lists them. |
| `s12_pages` | 3 | EMPTYB x3 | Chromium writes a console error for each 404 answer, on the old page and on the Rust page alike, and Firefox writes none, so its two lists are empty. The two pages agree in each engine. |
| `s13_a11y` | 1 | ONLY-A x1 | Firefox makes one more Tab stop in the dialog, a scroller that is named by its text (README of tools/browser, Firefox, smaller things). The old page and the Rust page agree on the count in each engine. |
| `s13_a11y` | 3 | ONLY-A x3 | The Tab walk leaves the page in Chromium and comes back to the page in Firefox. The check compares the old page with the Rust page in the same engine, and both pages end in the same place. |
| `s1_foundation` | 3 | ONLY-A x3 | The slots that the old scripts rewrite after a switch are the fixed set of the script (REWRITTEN_LATER and WRITTEN_AT_START). Whether the title of the config button is rewritten at the moment of the snapshot depends on when the answer of the editor detection arrives, so the count of identical slots is 183 or 184 in any language, in any engine. |
| `s2_live` | 1 | ZERO x1 | The values are the milliseconds between the open of the event stream and the read of the list. 0 is the same millisecond. The check bounds each value between -20 and 900 ms. |
| `s4_submit` | 4 | ONLY-A x4 | The IME scenario uses the DevTools protocol, so the script runs it in Chromium only. |
| `s5_composer` | 1 | ZERO x1 | Home does not move the caret of a box on a Mac in Firefox (probe: home), so the list stays open and the caret stays at the end. The old page and the Rust page agree in each engine. |
| `s5_composer` | 1 | BOOL x1 | The detail lists the `input` events of the page. Chromium writes more identical neighbours for the same actions. Folded, the lists are the same. |
| `s5_composer` | 5 | ONLY-A x5 | The scenario needs a Chromium call (Input.imeSetComposition, or a clipboard permission that only Chromium grants), so the script runs it in Chromium only. |
| `s6_images` | 1 | BOOL x1 | A page keeps the original file when the encoded one is not smaller. The encoders of the engines give different sizes, so the original goes up in one engine and the encoded file in the other. Both pages agree in each engine. |
| `s6_images` | 3 | ONLY-B x3 | Chromium skips the capture for a file that is backed by the disk and logs the skip. Firefox does not get such a file and runs the check. |
| `s6_images` | 6 | BOOL x6 | The caption of the picture view holds the size of the encoded file in KB, which differs between the engines. Both pages agree in each engine. |
| `s6_images` | 10 | ONLY-A x10 | The name holds the size of the file that goes up. The encoder of the engine decides the size, and both pages encode the same picture in the same engine, so both sizes in a name are equal. |
| `s8_notify` | 2 | ONLY-A x2 | The name holds the milliseconds until the page came back, which differ between the engines. |
| `s9_settings` | 1 | ONLY-A x1 | The script leaves the JSON null case out in Firefox and WebKit, since the text of the TypeError is the engine's own. |

## Controls

A check that cannot fail proves nothing, so each change of a test has a control that makes it fail.

- `A-10` of `s1_foundation.mjs`. A copy of the script that shows the status 300 ms late (`controls/s1-control.diff`) fails A-10 (`controls/s1-control-chromium.log`). The real script reads the style change at 4 ms in Chromium, 4 ms in WebKit and 4 ms in Firefox, against a bound of 150 ms.
- `I-04` of `s10_theme.mjs`. A run in which the Rust page gets a `sprout.json` with another red channel (`controls/s10-control.diff`) fails I-04 in both themes and three checks of I-06, because they route the same file (`controls/s10-control-chromium.log`).
- The K matrix in Firefox with `--control`. All 108 cells fail: `0 of 108 checks pass` (`k-matrix-control-firefox.txt`).
- The guard test `tests/test_browser_scripts_firefox.py` (40 tests). Each rule turns the test red when the form that it forbids is put back, and each restore is exact: 390 mutants in `mutation-proof.txt`, made by `../scripts/mutate14.py.txt` on a copy of the tree. The first run of that script left no mutant green: 390 of 390 red. The proofs before it are `superseded/mutation-proof-round12.txt` (356 mutants, made by `../scripts/mutate13.py.txt`; its first and second runs are `superseded/mutation-proof-round12-first-run.txt` and `superseded/mutation-proof-round12-second-run.txt`), `superseded/mutation-proof-round11.txt` (185 mutants, made by `../scripts/mutate12.py.txt`, which does not apply to the committed test any more because a ruff rule rewrote a text that one of its swaps looks for) and `superseded/mutation-proof-round10b.txt` (93 mutants). `decisions.tsv:222`, `decisions.tsv:215`.
- The probes `netchange`, `netchange-harness` and `streams-many`. Each has a case that must show the cut (the default timeout) and a case that must not (the preference, no notification).
- `D-25` of `s5_composer.mjs`. With the new key the list closes and the caret goes to 0 in all three engines. The plain Home and End leave the caret at 3 in WebKit and Firefox, where the pages do nothing. The final logs say so:
  - chromium: Home with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - chromium: End with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - chromium: Meta+ArrowLeft with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - chromium: Meta+ArrowRight with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - webkit: Home with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - webkit: End with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - webkit: Meta+ArrowLeft with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - webkit: Meta+ArrowRight with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - firefox: Home with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - firefox: End with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - firefox: Meta+ArrowLeft with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - firefox: Meta+ArrowRight with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)

## Round 11: the second review

GLM 5.3 and Muse Wonder 1.0 read this folder at commit `5c323cc7` (`docs/rust-rewrite/evidence/reviews/round11-firefox-glm.md` and `round11-firefox-muse.md`). They found 11 problems (6 from GLM, 5 from Muse) and gave 4 guesses. None was rejected, and no product defect was among them. The table says what each problem was and what changed.

| Finding | What was wrong | What changed |
| --- | --- | --- |
| Muse F1 (P1) | The guard took a line for a comment when it began with `/*`, `//` or `*`. Code after a block comment, code after a `//` inside a string, `newPage( )`, a bracket or destructured `newPage` and an aliased `new CE2()` stayed green. | The test has a comment stripper (`strip_comments`). It blanks each character of a comment and keeps every other character and every line break. It knows strings, template literals (and the `${ }` inside them) and regular expressions, so a `//` inside one starts no comment, and code after `*/` is code. The rules read what is left. They ask for a name where they can: any `console` string that is not the event of `waitForEvent`, any mention of `newPage`, any mention of `ClipboardEvent`, any specifier that starts with `playwright`. |
| Muse F4 (P1), GLM F2 and F3 (P2), Muse F5 (P3) | Logs that this README names were on my disk and in no commit. `.gitignore` skips `*.log` and `logs/`, and `git add -A` leaves an ignored file out. Every check that I ran looked at the disk. | 467 files, added with `git add -f` (`7c51ab19`). `tests/test_rust_rewrite_evidence_is_tracked.py` fails when git ignores a file under `docs/rust-rewrite/`. `tracked-check.txt` checks every file that the audit and this README name and that exists on the disk, and says whether git tracks it. |
| GLM F1 (P2) | A sentence said that 0 of 18 Firefox runs had 0 network changes inside. It read as the opposite of `exposure-final.txt`. | The sentence says that none of the final Firefox runs had a network change inside, so the final Firefox logs do not show the preference at work and only the probes do. |
| Muse F2 (P2) | The README said that a later row replaces an earlier one in the summaries of pass B. The summaries keep both rows. | The README says that a rerun appends its row and that the totals count the last row of each script. |
| Muse F3 (P2), GLM F4 (P3) | `loadPlaywright()` wraps `launch()` only. `launchPersistentContext`, `launchServer` and `connect` give a Firefox without the preference, and no rule forbade them. | The claim names `launch()`. A rule of the guard test refuses `launchPersistentContext`, `launchServer`, `connectOverCDP` and a `connect(` that is not on `net`. No script uses them. |
| GLM F5 and F6 (P3), two guesses of Muse | Three limits of K-02: which pages count, how wide a global allowance is, how exact a prefix is. | Recorded in "What K-02 does not see". No script changed. |
| Muse guess | The upper bound of `H-05` would let a timer of 2.0 s pass. | Recorded in "Limits", with the reason for the bound. |
| GLM guess | The README said that each 20-page `streams-many` run had the event of 01:04:22 in its window, and the outputs hold no clock time. | The old outputs cannot confirm it. The runs were repeated with clock times and the record of the host events (`probes/streams-many-windows.txt`): the event of 18:38:32 fell 1,231 s into each run, and 20 of 20 streams stayed open in each engine. |

Three changes came from my own reading of the stripper and not from a reviewer. A `/` after the `)` that ends the head of an `if`, `while`, `for` or `with` starts a regular expression. The first version read it as a division, so `if (ready) /a\/\//.test(line); run();` made the code after the regular expression look like a comment. A keyword that follows a dot or `?.` is a property name, and `x.return / 2` divides. A `//` comment ends at a carriage return, at U+2028 and at U+2029 too. The test has samples of each form, and the proof has a mutant for each.

The stripper is compared with a parser in three places. A test runs acorn over the 108 scripts of `tools/` and over each sample of the test, and the stripper must blank the characters that acorn reads as comments (the samples that acorn cannot parse are named in the test). `lexer-corpus.txt` has the same comparison on 2,426 other files: the 252 tracked JavaScript files of the repository and 2,174 files of `node_modules`. It found no difference. Acorn 8.17 has one gap that the test names: it reads a regular expression after `x?.typeof`, where V8 divides, and the stripper follows V8.

## Round 12: the third review

GLM 5.3 and Muse Wonder 1.0 read the work of round 11 at commit `41c8b05c` (`docs/rust-rewrite/evidence/reviews/round12-firefox-glm.md` and `round12-firefox-muse.md`). They found 14 problems (6 from GLM, 8 from Muse) and gave 4 guesses. GLM would sign off with notes. Muse would not sign off until three holes were closed (a `connect` taken as a value, a regular expression after `export default`, and a record file that a commit can still leave out). None was rejected, and no product defect was among them. The table says what each problem was and what changed (`decisions.tsv:213`).

| Finding | What was wrong | What changed |
| --- | --- | --- |
| GLM S1 (P2), Muse F-strip-2 (P2) | The stripper read every `/` after a `}` as the start of a regular expression. After the `}` of an object literal, a function expression or a class expression the engine divides, and a `//` or `/*` in the text up to the next slash stayed code. A name `of` that divides had the same fault. | `strip_comments` keeps a stack of its `{` and knows whether each held an expression or a block. A `/` after the `}` of an expression divides. `of` is a keyword only after what a `for` head iterates over. |
| GLM S2 (P2) | Two unary operators (`x + +/a/`) were taken for a postfix `++`. | `++` and `--` are one token only when the two characters touch. A regular expression right after a prefix `++` is a limit (`STRIPPER_LIMITS`). |
| Muse F-strip-1 (P2) | A regular expression after `export default` was read as a division. | `default` starts an expression. |
| GLM M1 (P3) | The branch that reads regular expression flags was pinned by no sample and no mutant. | The branch was dead and is gone: the flags are read as a name, and a `/` divides after a name. |
| Muse F-rule-1 (P2), GLM R1 (P3) | A `connect` taken as a value (`.bind`, `.call`, an alias, a destructure) stayed green. | Any `.connect` or `["connect"]` whose receiver is not `net`, and any destructured `connect`, is a finding. A variable that is called `net` and holds a browser type is a limit. |
| Muse F-rule-2 (P2) | `import { allowNoise as quiet }` handed out the allowance under a name that no rule read. | A rule refuses a renamed import of `allowNoise`, `allowNoiseIn` or `explainNoise`. |
| Muse F-rule-3 (P3), GLM R2 (P3) | A `\u` escape writes a name that no pattern matches. | Every escape in a script (`\u`, `\x`, a backslash before a line break) is listed by file in `ESCAPES`: 5 escapes in 3 scripts, none inside a name that a rule reads. A new one needs a line. (Round 13 made the table hold the line of each escape and not a count.) |
| Muse F-rule-4 (P3) | The claim 'any specifier that starts with `playwright`' was wider than its pattern, which needed a `-` or a `/` after the name. | The pattern takes any name that starts with `playwright` or `@playwright`. |
| Muse F-tracked-1 (P2), GLM T1 (P3) | An untracked file under `docs/rust-rewrite/` passed the test. A path that a text names and that exists nowhere was only informational. | A second test fails on an untracked file. `tracked-check.py` fails on a named path that matches no tracked path, unless the path is on its list of names that are no files (each with its reason), and it fails on a listed name that no text names. |
| Muse F-tracked-2 (P3) | The check did not look in the folder above the Firefox folder, so `scripts/firefox-round-xdiff2.py.txt` was never in its count. | The folder `evidence/final` is a candidate. |
| Muse guess | The clipboard rule did not check the order: a shadow that follows `dispatchEvent` might pass. | True. The shadow must come before the first `dispatchEvent`. |
| Muse guess | The audit said that the output of the first mutation run of round 11 was kept, and the reviewer found only the final one. | True. The report file of that run was overwritten. The audit says so now. All three runs of round 12 are kept. |
| GLM guesses | A corner of the stripper could blank code and not only keep a comment. How likely a script is to use a form that gets past a rule. | The first is true: Muse F-strip-1 is such a case (the `//` inside a regular expression after `export default` blanked the code after it). It is fixed, and the fuzz found no other. The second cannot be shown. It is a limit ("Limits"). |

Two classes of stripper error did not come from a reviewer. A regular expression after the `/` that divides (`b / /'/.source`) and a regular expression after the head of `for await (...)` were read wrongly by the stripper of `41c8b05c`. A fuzz found them (`superseded/fuzz-round12.txt`, `decisions.tsv:214`). Round 13 replaced `fuzz.txt` and `mutation-proof.txt`; the round-12 versions are in `superseded/`.

The stripper is compared with a parser in four places. A test runs acorn over the 108 scripts of `tools/` and over each of the 228 samples of the test, and the stripper must blank the characters that acorn reads as comments. `lexer-corpus.txt` has the same comparison on 2,426 other files: the 252 tracked JavaScript files of the repository and 2,174 files of `node_modules` (acorn cannot parse 7 of them). It found no difference. `superseded/fuzz-round12.txt` has 500,000 generated programs of 10 seeds, of which 79,201 were taken by both acorn and V8: no difference. The same fuzz on the stripper of `41c8b05c` finds 111 different programs of 3,140, and 56 of the 228 samples fail on it, so the comparison can fail. Acorn and V8 disagree on a few forms (`x?.typeof / 2`, a name `of` after a line break). There the stripper follows V8, 7 samples that acorn cannot parse run through V8 only, and the fuzz drops a program that either parser rejects. The first run of the fuzz had one difference of that kind (seed 53), which is why V8 is a second reference in it.

The mutation proof was rebuilt (`decisions.tsv:215`). `mutate12.py.txt` of round 11 does not apply to the committed test, because a ruff rule rewrote a text that one of its swaps looks for. `mutate13.py.txt` has 356 mutants. The first run left 7 of 359 green. Three of them were guards that no input can reach, and they are gone from the code. Four needed a sample. The second run left 1 green: the mutant "the stripper reads a property that is called `of` as a keyword". The sample that I had added for it (a property called `of`) could not tell the code from the mutant, because another guard (`before != "."`) hides the difference for `of`. The branch is live for `class` only, so two samples (`x.class` and `x?.class`) were added and the mutant was renamed. The third run is the proof (`superseded/mutation-proof-round12.txt`): 356 of 356 red, each restore exact, 38 tests before and after.

The soak test of the server is in `../soak/README.md` (`decisions.tsv:211`, `decisions.tsv:212`). It is not about Firefox. It is here because the streams runs above hold streams for 35 minutes and read no memory of the server, and the soak does.

## Round 13: the fourth review

GLM 5.3, Muse Wonder 1.0 and DeepSeek V4.1 Flash read the work of round 12 at commit `22c5dd7c` (`docs/rust-rewrite/evidence/reviews/round13-firefox-glm.md`, `round13-firefox-muse.md` and `round13-firefox-deepseek-partial.md`). They found 18 problems (4 from GLM, 6 from Muse, 8 from DeepSeek) and gave 4 guesses. DeepSeek S1 is Muse F1, so 17 of the problems differ. GLM would sign off with two small conditions. Muse would not sign off yet. The job of DeepSeek ended on its timeout of 30 minutes (exit 4), and the findings file that it wrote is its report, so it has no verdict. None of the 18 was rejected, and no product defect was among them. The table says what each problem was and what changed (`decisions.tsv:216` to `decisions.tsv:224`).

| Finding | What was wrong | What changed |
| --- | --- | --- |
| GLM F1 (P2) | After `break`, `continue` or `debugger` a line break ends the statement, so a `/` on the next line starts a regular expression. The stripper read a division, took the `'` of `/'/` for a string, and kept the `// c` after it as code. | The three words start a regular expression after them. As a property name a `/` still divides (`x.break / 2`). 7 new samples. Three forms stay wrong on purpose and are pinned in `STRIPPER_LIMITS`: `break label` and `continue label`, the end of an `import` or an `export ... from`, and a prefix `++` or `--`. |
| GLM F2 (P2) | The grammar of the fuzz never wrote those words, so its "0 differences" did not reach them. The 228 samples had none. | The grammar writes them. On the new grammar the stripper of `22c5dd7c` differs on 208 of 3,415 programs (seed 51) and reads 4 of the 235 samples wrongly. The final stripper differs on 0 of 500,000. |
| GLM F3 (P2) | `const { fetch } = route;` passed the fetch rule. Round 12 had closed the same form for `connect` only. | A destructured `fetch` is a finding (plain, renamed, nested one level, an assignment, a default value, a parameter, over lines), unless its source is `window`, `globalThis` or `self`, the fetch of the page itself. The source must be that name: `selfish` is a finding. |
| GLM F4 (P3) | The rule for a destructured `connect` read one level of braces: `const { firefox: { connect } } = playwright;` passed. | One helper reads the name at its own level and in one nested pattern, and counts the braces of a default value. `fetch` and `connect` use it. A pattern nested two levels deep is a pinned limit. |
| Muse F1 (P2), DeepSeek S1 (P1) | The dip table of the soak README printed the dip value in its column "RSS before" (24,384 to 24,384 to 32,496, where the RSS before the first dip was 32,304 KB). | The generator had read the file of the rise. It reads the file of the fall, and it stops unless the value is more than 7,000 KB above the RSS in the dip. All 7 rows are right, and the README says that the first version was wrong. |
| Muse F2 (P2), DeepSeek S2 (P2) | The check read two texts, so a missing path named in the README of the soak stayed green (Muse). A record that was deleted, or only added with `git add -N`, passed all tests (DeepSeek). | The check reads the audit and every README. Two new tests fail on a deleted record (`git ls-files --deleted`) and on an intent to add (`git diff --diff-filter=A`). An edited record that is not staged still passes. That is a limit ("Limits"). |
| Muse F3 (P2) | A bare name with an ending that was not on the closed list (a png, a csv or a gz file) was skipped. | The list has 43 endings. On the day it was written it held the ending of every file under `docs/rust-rewrite`, and no test keeps it so. A bare name with another ending is still skipped, and the script says so. |
| Muse F4 (P2) | `ESCAPES` counted the escapes of each file. An escape that moved into a name that a rule reads kept the count. | The table holds the line of each escape. A test builds Muse's attack (the listed emoji written as a character, and `conso\u006ce` added) and shows that the lines change though the count stays. |
| Muse F5 (P3) | The thread rule is worded as "those of the start", and the driver allows 2 more. Each run ended with 1 more (18 to 19). | The README says what the rule allows and what the runs showed. The names of the rules stay as the driver wrote them. |
| Muse F6 (P2) | The paste rule searched the four lines below the constructor. A dispatch on the line of the constructor made a later shadow too late, and the rule did not see it. | The window starts at the rest of the line of the constructor. |
| DeepSeek S3 (P3), S4 (P3) | "Run 1 ended its load, and run 2 ended its cool-down, in different states" is wrong: both ended high. The counts of samples in the low state took in the warm-up. | The README compares the two ends of the cool-down and counts dips after the first two minutes: 1 (1 sample of 120), 17 (20 of 357) and 1 (1 of 180). |
| DeepSeek S5 (P3), two guesses of Muse | Run 2 has no clock inside its files, and the first writing of the prediction of run 3 has none either. The order of a prediction and its run rested on times that only the README and a generator held. | `../soak/file-times.txt` lists the birth and modification times from the file system. The launch time that `vmmap` printed for the server of run 3 (20:00:28.208) agrees with the folder of run 3. Run 2 has no other clock. |
| DeepSeek S6 (P3) | The three clocked streams runs were called round 11 here and were listed under round 12 in the audit. | A neutral label: made after the review of round 11, kept with the record of round 12. |
| DeepSeek S7 (P3) | `net?.connect(port)` was a finding, and `net.connect(port)` and `net . connect (port)` passed. | `net?.connect`, `net ?. connect` and `net?.["connect"]` pass like the others. A name that only ends in `net` (`mynet?.connect`) is a finding. |
| DeepSeek S8 (P3) | This README named the green mutant of the second run of round 12 wrongly. | It uses the name from the report. |
| GLM guesses | The error of the stripper always gives a false finding and never hides a call. `Reflect.get(route, "fetch")` and `Object.entries` forms pass. | The first is argued from the direction of the error and not shown for every rule. The second is true and stands next to the run-time limit that is recorded. |

The fuzz with the new grammar finds one class of error in the stripper of `22c5dd7c`: the class that GLM named (208 of 3,415 programs, each with `break`, `continue` or `debugger`). It finds no class that no reviewer named. The comparison of the stripper with a parser is now these four places. A test runs acorn over the 108 scripts of `tools/` and over each of the 235 samples (7 that acorn cannot parse run through V8 only). `lexer-corpus.txt` compares 2,426 other files (252 tracked JavaScript files and 2,174 files of `node_modules`; acorn cannot parse 7): 0 different. `fuzz.txt` has 500,000 generated programs of 10 seeds, of which 89,415 were taken by both acorn and V8: 0 different. The same fuzz on the stripper of `41c8b05c` finds 302 different programs of 3,545 (seed 11), and 60 of the 235 samples fail on it. The fuzz does not write the forms that `STRIPPER_LIMITS` pins.

The mutation proof was rebuilt (`decisions.tsv:222`). `mutate13.py.txt` does not apply to the committed test after these fixes, because 15 of its mutants look for text that changed. `mutate14.py.txt` has 390 mutants: 356 of round 12 and 34 new ones for the three words, the three limits, the destructuring rules at each level, the destructured reads in comments, the fetch finder and its exemption, the socket receiver, the paste window and the escape table. 390 of 390 are red on the final text, each restore is exact, and the test has 40 tests before and after. Two mutants that I wrote did not test what I meant, and I replaced them: a paste window counted from the start of the line (it cannot change a result, because the holder must start the line) and a mutant that was to read two nested levels (it changed the flat part of the pattern only).

The tracked check has 11 controls in `tracked-test-control.txt`. Controls 1 to 8 and 10 make a check fail on purpose and show the pass after the file is moved away: 7 is a tracked record that is gone, 8 is a record that is only an intent to add, and 10 is a README of another folder that names a missing path. Control 9 shows that a text given as a relative path works now. The first version of my check crashed on it when the script started in another folder. Control 11 shows that a name that ends in the list is read and that a name with another ending is not, which is the limit. On the tree of the commit that holds this file the check names 487 paths that exist: 0 are not tracked, 0 match no tracked path and are not listed, and 0 listed names are stale (36 names are listed as no files, each with its reason).

The whole Python test run on the tree of this commit is `pytest-whole-r13.txt`: 6,418 passed, 3 skipped, 1,340 subtests passed, and no line of the log holds a warning or an error. The first whole run of the round had one failure (`superseded/pytest-whole-r13-first-run.txt`): the row for Muse F3 in this section named two file endings as examples, csv and png written with a dot in front. The tracked check reads such a name as a file name, found no tracked file of that name, and the test failed, as it is made to. The text was at fault, so the endings are written in words now, and everything ran again.

The soak folder has the fixes of its records (`../soak/README.md`, `decisions.tsv:220`). No run was repeated and no rule was changed.

## Limits

- Firefox is not in the CI legs and not in the default set of `run-all.sh` or of the matrix. A run needs Firefox in the browser folder of Playwright.
- One version (157.0), headless only. A real Firefox has no color scheme override, and its paste prompt belongs to a person.
- A real paste of a picture gives this Firefox no file (`realpaste3`), so the picture checks in Firefox paste with an event of their own. Whether the Firefox of a user hands over a screenshot is not checked.
- `s6_images.mjs` draws its picture fixtures in Chromium, so a Firefox-only browser folder is not enough for it.
- The title flash of `s8_notify.mjs` (F-02) is a test of timing. Its last snapshot sits near a tick of the flash, so that scenario cuts the flash prefix from the title. F-04 and F-11 test the flash.
- The scripts need a machine that has spare CPU. In the second pass `I-04` of `s10_theme.mjs` failed in Chromium at a load average of 8.6 to 24.1 (1 minute) on this 16-core Mac, and a cell of the K matrix failed in Firefox in three tries at 128.9 to 138.3 (`pass-b/load-windows.txt`). Section "Checks that got steadier" has the same finding for `D-30` and `D-09`. The failed runs passed when they were run again. Run the scripts on a machine that has no other work.
- `H-05` of `s8_notify.mjs` is a test of timing too. Its bounds are 1,400 ms and 2,500 ms for the old page and the Rust page, and they hold in the three engines on a Mac that has other work.
- WebKit does not Tab to buttons and checkboxes (`tabs`), so `G-01` and `GPA-07` compare the walks of the two pages there and assert the trap in Chromium and Firefox.
- The input method scenarios use the DevTools protocol and run in Chromium only.
- The preference of the network change is a setting of the test bench. It says nothing about how a Firefox that a person uses reacts to a network change, apart from the probes above.
- The guard test is static. A form that a script builds at run time (a name put together from parts, `eval`, `Reflect.get(route, "fetch")`, `Object.entries(engine)`) or binds out of a destructuring pattern that nests two levels deep (`const { a: { b: { fetch } } } = x`) is outside its rules. It checks what a change is likely to bring in by accident, and it does not stop a person who means to get around it. A variable that is called `net` and holds a browser type passes the launch rule. The stripper reads a regular expression as a division in three forms that `STRIPPER_LIMITS` pins: right after a prefix `++` or `--`, on the line after `break label` or `continue label`, and on the line after the string that ends an `import` or an `export ... from`. The error shows as text that stays code, so a rule can see a form that stands in a comment (a false finding) and cannot miss a call. That is an argument from the direction of the error, and it is not shown for every rule. Where acorn and V8 differ (`x?.typeof / 2`, a name `of` after a line break) the stripper follows V8. The comparison of the stripper with acorn needs `node` and the `node_modules` of an `npm ci`, and the test skips without them. The samples still run then. The fuzz and the corpus comparison are evidence of the round and no part of the test.
- The tests of the tracked records look at which files git knows and not at what is in them. A record that was edited on the disk and not staged passes, and so does a staged record whose content differs from the commit. The check reads the audit and every `README.md` and `README.txt` under `docs/rust-rewrite`, and no other text: `PLAN.md`, the notes in `api/`, the briefs, the reports of the reviewers and `decisions.tsv` are not read. A name without a `/` is read as a file name only when it ends in one of 43 endings.
- Firefox runs in the scripts of `tools/browser/` and `tools/ui-dev/` only. The other Playwright tools (`tools/vscode-connect/`, `tools/lottie-parity/`) start Chromium and WebKit, and `rg -i firefox tools --glob '!tools/browser/**' --glob '!tools/ui-dev/**'` finds one user agent string in a golden test and nothing else. The guard reads the scripts of `tools/browser/`, `tools/browser/k_matrix/` and `tools/ui-dev/`.
- `H-05` of `s8_notify.mjs` passes a timer that changed from 1.5 s to 2.0 s, since both bounds (1,400 to 2,500 ms) hold for it. The upper bound is 2,500 ms because a run at a load average of 10 read 2,057 ms at the right constant (`decisions.tsv:202`). A tighter bound would fail on a busy machine.
- Nothing here ran on Windows or on a real phone.
