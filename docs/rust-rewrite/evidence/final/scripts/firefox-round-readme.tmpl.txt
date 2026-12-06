# Firefox round

The plan asked for a smoke pass in Firefox (row K-06 of `docs/rust-rewrite/frontend/parity-checklist.md`). This round ran more. It ran every browser script and the K matrix in Firefox, on the joined page, the way they run in Chromium and WebKit. It changed no page code.

The round has two parts. The first ran the scripts in Firefox and read the console noise of the Rust page as zero. Two reviewers (GLM 5.3 and Muse Wonder 1.0) then read it and found holes in the guard and in the allowances (`docs/rust-rewrite/evidence/reviews/round10-firefox-glm.md` and `round10-firefox-muse.md`). The second part closed the holes and ran every script again. One Firefox run of that part also showed a cut event stream. The section "Network change" explains it.

## What ran

- Firefox 157.0 from Playwright 1.64.0, headless, viewport 1280 by 900. It lives in a browser folder of its own (`PLAYWRIGHT_BROWSERS_PATH=/private/tmp/aiia-pw-browsers`), so the shared cache of the Mac was not touched. Every Firefox of the tests starts through `loadPlaywright()`, which adds one preference: `network.http.network-changed.timeout` 600 (section "Network change").
- The scripts of `tools/browser/` and `tools/ui-dev/` as committed in `{{SCRIPTS_COMMIT}}`. The commit that holds this folder changes no file under `tools/`. The page and the Rust server are the release build of Mac round 9 (`3772a2e8`, 20,378,816 bytes). No Rust source, lock file or packaging file changed since Mac round 8, and `files-since-round9.txt` lists what did change: browser scripts, one test and docs.
- Each script has a final log in each engine, and `freshness.txt` shows that no script, `tools/ui-dev/lib.mjs`, `run-all.sh`, matrix file, page build file or Rust binary changed after its final log was written. `final-logs.txt` names the work folder and the time of each final log.
- The commands are in the README of `tools/browser/`, section "Firefox".
- `superseded/` keeps the logs of runs that a later fix replaced, because the audit cites them: the first full Firefox run (`A-10` of `s1_foundation` at 156 ms), the Chromium run of `s10_theme` before the copy canvas (`willReadFrequently` warnings), the Chromium run of `s11_story` before the pause between loads (status 429), the Firefox run of `s1_foundation` that a network change of the host cut (`A-04`), the first final Firefox run of `s2_live` (`H-04` and `H-07`), the first final WebKit run of `s1_foundation` (`S1-diff`, the editor button) and the first final WebKit run of `g_page_b` (K-02, the limit of the activation route), the first rerun of `s2_live` in Firefox (K-02, the 401 at the start of the pages) and the first Firefox run of `s5_composer` in the second pass (`D-30`, the focus of a dialog). The last five are in section "Checks that got steadier". The log of a sixth, the first Chromium rerun of `s6_images` after the focus fix (`D-09`, the spinner of a big picture), is `steadier/d09-strip/natural-failure-chromium.log`. `first-firefox-run-summary.txt` is the summary of the first full run: 2,599 of 2,600 checks.

## Result

{{RESULT}}

## What the scripts do for Firefox

The scripts allow for the differences of the engine in ten places. The table is in the README of `tools/browser/`, section "Firefox". Each one is a difference of Firefox or of Playwright that the old page shows as well as the Rust page. No page code changed for it. Most rows have a probe in `probes/`: a short script that shows the difference alone, with its output. Each probe file starts with the line that says how to run it from a checkout of this branch.

| Probe | What it shows | Result in Firefox 157.0 |
| --- | --- | --- |
| `errtext` | The console text of a line with an Error argument | The text carries the class name only (`Play sound failed: Error`). Chromium prints the stack, WebKit prints `Error: boom message`. |
| `autoplay` | The line for a sound that is blocked | `play()` rejects with `NotAllowedError` in all three engines. Only Firefox writes the warning line. |
{{AUDIOWARN_ROW}}
{{PARITY_ROW}}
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
| `netchange` | What Firefox does to an event stream when the host reports a network change (a page with an `EventSource`, Firefox alone, the notification sent through Marionette) | {{NETCHANGE_ROW}} |
| `netchange-harness` | The same with the Firefox of the harness, the real Rust server and the K-02 check | {{HARNESS_ROW}} |
| `streams-many` | 20 or 30 Rust pages that hold an event stream for 22 to 30 minutes, with a network change of the host in the window | {{STREAMS_ROW}} |

## K-02

K-02 counts the console errors, console warnings and page errors of the Rust pages that no check allowed. It reads zero in the three engines, in each of the 16 scripts that open a Rust app page (the Result section names the 17th).

A script names each line that it provokes on purpose, in the narrowest of three ways. `allowNoise(pattern, reason)` covers every Rust page of the script, `allowNoiseIn(logs, pattern, reason)` covers one page, and `explainNoise(reason, explain)` covers the lines that a count in the test names (the 429 answers of a limited route in `s10_theme.mjs`). The scripts hold {{ALLOW_COUNTS}}. The line that Chromium and WebKit write for a failed request is matched as `<text> @ <route>`, so a pattern names the status and the route that the test makes fail, and the same failure of another route stays a finding. Each log lists what every allowance covered (`K-02 allowed xN (reason): line`), so a reader sees what it hid. A guard test reads every call. It refuses a call that is not plain, a reason of fewer than 20 characters and a pattern that is loose.

A page counts when a script opens it with `openPage`, or opens it with `context.newPage()` and hands it to `trackPage` (the offline page of `s1b_server.mjs` and the `?lang=` pages of `s9_settings.mjs`).

Firefox adds two lines that no page owns. `lib.mjs` leaves them out of the logs under a bound that a page which caused them would break, and each run prints how many lines it left out and on which pages (`K-02 left out in firefox`).

- The AudioContext warning: one line for each load of a page, from the old page and from the Rust page alike. The bound is parity. A Rust page may print as many of them on one page as the most that one other page printed in the run (one, when the run has no other page), and K-02 counts a Rust page that prints more.
- The layout that the Juggler of the harness forces: at most 3 lines in a run. A page that forced a layout at every load would print it dozens of times, and a line beyond the bound counts.

The warning that Firefox writes for a sound that it blocks (`autoplay`) comes from the page, so `s2_live.mjs` names it with `allowNoise` and a reason.

## Network change

One Firefox run of `s1_foundation` failed `A-04`, and K-02 read one error: `The connection to <url>/api/events was interrupted while the page was loading.` The same script passed in the runs before and after it. The cause is the host, and one setting of the test bench removes it. The page is not at fault.

**What happens.** The operating system reports a network change. On this Mac, `configd` logs `network changed: v4(en0:...)` when the link of `en0` becomes active again and the system publishes the IP configuration again. {{HOST_EVENTS}}

Firefox listens for it (`nsNetworkLinkService.mm`). Its HTTP code then stamps each active connection that is not HTTP/2 (`VerifyTraffic`). When `network.http.network-changed.timeout` has passed (5 s by default, 600 s at most), it closes each stamped connection that saw no traffic since, with the status `NS_ERROR_ABORT` (`PruneNoTraffic` in `nsHttpHandler.cpp` and `nsHttpConnectionMgr.cpp`). Loopback is not exempt. The event stream of a page is quiet for up to 25 s between two heartbeats of the server, so it often has no traffic in those 5 s. `EventSource` does not list `NS_ERROR_ABORT` among the failures that it expects. It writes the line above, fires `error` with `readyState` 2 (`CLOSED`) and does not reconnect.

The Rust page recovers by itself. `stream_failed` in `crates/aiia-ui-core/src/live.rs` closes the source, polls, and opens a new stream after a backoff. In the harness probe the pill goes from `connected` to `reconnecting` and back in 1.1 s, and a task that is made afterwards shows. So the finding is about the test bench (the K-02 count and a check that watches the console), and a user whose network changes sees the same line and a page that recovers.

**Evidence.**

- `netchange-host-log.txt` holds the host events. The run of `s1_foundation` that failed ran from 23:29:59 to 23:31:40 (`superseded/s1_foundation-firefox-network-change.log`), and the log has an event at 23:30:25.
- `exposure-before-fix.txt` lists 89 script runs from before the preference, and the host events inside each. Firefox had 37 runs, 6 with an event inside, and 1 was cut (the run above). Chromium had 26 runs and 3 with an event inside, WebKit 26 and 2, and none was cut. Six Firefox runs with an event inside is too few to say how likely a cut is for a script. It is enough to say that a cut can come at any script.
- `probes/netchange.out.txt`: {{NETCHANGE_EVIDENCE}}
- `probes/netchange-harness.out.txt`: {{HARNESS_EVIDENCE}}
- `probes/streams-many-firefox-default.out.txt`: 30 Rust pages in Firefox, each with an event stream through the test proxy, for 30 minutes and with the default timeout. At 1,184.5 s, 5 s after the event of 00:33:03, 18 pages wrote the line, and the proxy shows 18 streams that the browser ended after 1,173.8 to 1,178.1 s. The 18 pages opened a new stream each (49 streams in all).
- `probes/streams-many-firefox.out.txt`, `streams-many-chromium.out.txt` and `streams-many-webkit.out.txt`: 20 Rust pages in each engine for 22 minutes, with the event of 01:04:22 in the window. Firefox ran with the preference of the harness. In all three engines 20 of 20 streams were still open at the end, the proxy saw no stream end, and no page wrote an interruption line. The 41 lines of Chromium and the 12 lines of WebKit are status 429 answers of the old server to the first loads (the probe opens its pages in a few seconds). They are not about streams, and the Firefox run printed none.
{{STREAMS_CONTROL}}- The names in the account of what happens (`VerifyTraffic`, `PruneNoTraffic`, `NS_ERROR_ABORT`, the observer of the link topic) come from the sources of Mozilla that I read: `ConnectionEntry.cpp`, `nsHttpConnectionMgr.cpp`, `nsHttpHandler.cpp`, `nsNetworkLinkService.mm` and `EventSource.cpp`. I did not keep the copies, and I did not check that they are the sources of build 157.0. The probes do not depend on them. In the 157.0 binary the cut comes after the timeout that the preference sets (5 s and 12 s in `netchange`), and it does not come with 600 s.

**The fix.** `loadPlaywright()` makes every Firefox of the tests start with `network.http.network-changed.timeout` 600 (`FIREFOX_PREFS` in `tools/ui-dev/lib.mjs`). A stream that carries a heartbeat is never quiet for 600 s, so the connection is never pruned. Marionette reads the preference back from a Firefox that the harness started (`netchange-harness`: `the preference of the browser (600)`).

Two other fixes were weighed and not taken. `network.notify.changed=false` stops the `changed` notification, but the link service sends `up` and `down` as well, and they reach the same code. A pattern in `allowNoise` for the line would hide the same cut on a page that is broken, and the stream would still drop.

A guard test (`tests/test_browser_scripts_firefox.py`) pins the preference, the wrapper, the rule that every script gets Playwright through `loadPlaywright()`, and the rule that no script sets a Firefox preference of its own (`mutation-proof.txt`).

**What this does not cover.** A stream that is quiet for 600 s after an event would still be pruned. The server sends a heartbeat every 25 s, so the stream of a test is not quiet for that long. Chromium and WebKit are not known to be exposed. I did not read their sources. For both the evidence is the runs and the probe above: no cut in the earlier runs, and none in 20 streams of each engine across the event of 01:04:22.

**The runs of this round.** `exposure-final.txt` lists the host events that fell inside each final run. {{EXPOSURE_FINAL}}

## Checks that got stricter

The probes and the cross-engine diff showed three checks that were lax where they did not need to be. Each now asserts more, in the engines that bear it.

- `D-25` of `s5_composer.mjs` (the list of slash commands). On a Mac, Home and End do not move the caret in WebKit and Firefox (`probes/home.out.txt`), so those keys compared two pages that did nothing. The keys that move the caret go in as well (Cmd+Left and Cmd+Right, Ctrl+Left and Ctrl+Right elsewhere).
- `G-01` of `s9_settings.mjs` and `GPA-07` of `g_page_a.mjs` (the focus never leaves an open dialog). They asserted it in Chromium only, because WebKit does not Tab to buttons. Firefox does (`probes/tabs.out.txt`), and its traces already showed the focus inside. The checks now assert it in Chromium and Firefox, and WebKit keeps the comparison of the two pages. The WebKit traces are the natural control: the same measure gives a non-empty list there (`outside: ["10:body", ...]` in `g_page_a.mjs`, `[10, 21, ...]` in `s9_settings.mjs`).

## Checks that got steadier

{{STEADIER}}

## Flagged lines of the cross-engine diff

{{FLAGGED}}

## Controls

A check that cannot fail proves nothing, so each change of a test has a control that makes it fail.

{{CONTROLS}}

## Limits

- Firefox is not in the CI legs and not in the default set of `run-all.sh` or of the matrix. A run needs Firefox in the browser folder of Playwright.
- One version (157.0), headless only. A real Firefox has no color scheme override, and its paste prompt belongs to a person.
- A real paste of a picture gives this Firefox no file (`realpaste3`), so the picture checks in Firefox paste with an event of their own. Whether the Firefox of a user hands over a screenshot is not checked.
- `s6_images.mjs` draws its picture fixtures in Chromium, so a Firefox-only browser folder is not enough for it.
- The title flash of `s8_notify.mjs` (F-02) is a test of timing. Its last snapshot sits near a tick of the flash, so that scenario cuts the flash prefix from the title. F-04 and F-11 test the flash.
- The scripts need a machine that has spare CPU. In the second pass `I-04` of `s10_theme.mjs` failed in Chromium at a load average of {{LOAD_S10}} (1 minute) on this 16-core Mac, and a cell of the K matrix failed in Firefox in three tries at {{LOAD_CELL}} (`pass-b/load-windows.txt`). Section "Checks that got steadier" has the same finding for `D-30` and `D-09`. The failed runs passed when they were run again. Run the scripts on a machine that has no other work.
- `H-05` of `s8_notify.mjs` is a test of timing too. Its bounds are 1,400 ms and 2,500 ms for the old page and the Rust page, and they hold in the three engines on a Mac that has other work.
- WebKit does not Tab to buttons and checkboxes (`tabs`), so `G-01` and `GPA-07` compare the walks of the two pages there and assert the trap in Chromium and Firefox.
- The input method scenarios use the DevTools protocol and run in Chromium only.
- The preference of the network change is a setting of the test bench. It says nothing about how a Firefox that a person uses reacts to a network change, apart from the probes above.
- Nothing here ran on Windows or on a real phone.
