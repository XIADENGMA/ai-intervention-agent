# Evidence: ui-s8-notify (slice S8)

Rows F-02 to F-11 and H-01 to H-05 of `parity-checklist.md`, checked in Chromium and WebKit
with `node tools/browser/s8_notify.mjs`.

The harness starts the Python oracle and the dev proxy of `tools/ui-dev/`. The install rows also
start the Rust server. It opens the old page (oracle, old scripts) and the Rust page (proxy, WASM build `a48af7dfabc4`) in
one browser context. A script that runs before the page replaces `Notification`, the worker's
`showNotification`, `navigator.vibrate`, Web Audio, `<audio>`, the visibility of the tab and the
sound and icon `fetch` with stubs that write one log. Both pages get the same stubs and the same
steps. The harness compares the logs, the cards, the title, the stored events and the answers.
Playwright 1.64.0, headless, viewport 1280 by 900, language `en`. The iOS rows use 390 by 844 and
an iPhone Safari user agent.

The page slices that call the manager (S3, S4, S9) have not landed. The Rust page is driven
through the exports of `aiia_ui::notifications::hooks` (`s8_*`). The old page gets the same calls
through `notificationManager`.

Result: 692 checks, 346 in each engine. None fails.

## Rows

| Row | What was compared | Checks per engine | Chromium | WebKit |
| --- | --- | --- | --- | --- |
| F-02 | Six permission set-ups: `default` answered granted, answered denied, prompt closed, `granted`, `denied`, and the automatic request switched off. Also a new task before any gesture. The first click asks once and none after. A closed prompt arms the listeners again. A page nobody has used yet defers the request to its first gesture, and the request is made inside that click. | 33 | pass | pass |
| F-03 | New task with the tab hidden and permission granted: one `showNotification` with the same title, options and tag. Three tasks give one notification that says three. A worker that drops the notification gives a page `Notification` and vibration. A tab without focus counts as away. `send` and the test button with permission granted. Notifications off, web off, sound muted. A page notification closes on its timeout. A click on it focuses the window and closes it. | 42 | pass | pass |
| F-04 | Permission denied, or `default` with no gesture, or `default` and then denied: the in-page card, the toast, the title flash, the stored event, and no notification. The same for `send` and for the test button, also on the waiting page. | 33 | pass | pass |
| F-05 | New task with the tab visible: the card of the page, one sound, no system notification. The old page has its own hint removed, which is what S3 will provide. | 7 | pass | pass |
| F-06 | The sound after the first click, with a locked context: it waits up to 300 ms for the unlock, plays once, and the click calls `resume()` once. After a click the sound plays at once. A page nobody has used gives the sound up and records `audio_locked`. Escape and an untrusted `touchend` try a `resume()` and change nothing. A trusted click unlocks, and no later click calls `resume()`. A context that Safari interrupts brings the unlock listeners back, and the next click unlocks it. A running context plays with no click. | 34 | pass | pass |
| F-07 | A custom sound under the limits is stored as a data URI and plays. A file over 700 KiB, a long file, a file at the limit, a text file, a file with no type, and a broken file give the old answers. Clearing removes it. | 13 | pass | pass |
| F-08 | A failing buffer source is retried twice, 500 ms apart, then the `<audio>` element plays. A failing source and a blocked element vibrate. | 10 | pass | pass |
| F-09 | A task for a hidden tab with no usable worker gives a page notification and vibrates with `200, 100, 200`. The log, the times and the answers are the same. | 5 | pass | pass |
| F-10 | The stored `ai-intervention-fallback-events` have the same type, data, timestamp type, URL and user agent after each scenario that writes one. | 9 | pass | pass |
| F-11 | The title shows the same texts and the same gaps in a hidden tab. | 5 | pass | pass |
| H-01 | The manifest, the icons, the sounds and the worker script answer 200 with the same status, headers, size and hash from the old page, from the Rust page behind the proxy and from the Rust server. The manifest JSON is equal. | 7 | pass | pass |
| H-02 | The worker script comes with `Service-Worker-Allowed: /`. The registration has scope `/` and the script `/notification-service-worker.js`. The caches are `aiia-static-v2` and `aiia-offline-v7`. The `register` call is the one of the old page. No console error. | 15 | pass | pass |
| H-03 | The network of the browser context goes off. Files that the page loaded (5 for the Rust page with its bundle, 8 for the old page) answer from the cache with the size they had online. A static file that was never loaded answers the empty 503 with `X-AIIA-SW-Offline: 1`. An API call and the probe fail. A reload shows the offline page, and the title and text are the same on both pages. The page probes with `HEAD /?_offline_ping=1` 5 s apart (two probes in 13 s). | 11 | pass | pass |
| H-04 | The network comes back. The page returns by itself within 8 s (0.8 to 1.0 s in the runs), and it is the app page. The offline page has left the mark `aiia:offline-recovered-at`, and the page that follows sees it. | 4 | pass | pass |
| H-05 | Seven set-ups: nothing stored, the template says dismissed, a dismissal stored, an entry that says not dismissed, a stored text that is not JSON, the home screen app, a desktop browser. The hint shows after 1.5 s with the same markup and `role="dialog"`. The fade-in class follows within a frame. A dismissal stores `{"dismissed":true,"dismissed_at":N,"schema_version":1}`, sets the window flag, removes the probe key and the banner, and posts to `/api/system/ios-a2hs-dismiss` once with `keepalive`. After a reload the hint stays away. | 37 | pass | pass |
| S8-init | Two checks for each of the 33 scenarios. Both inits finish. The start of the manager logs the same: `sw-register`, the sound `fetch` and decode, the audio context. | 66 | pass | pass |
| S8-i18n | One line for each of the 7 scenarios where the Rust page holds the raw template of a table entry. See the accepted differences. | 7 | pass | pass |
| S8-teardown | After `teardown()` no listener and no timer of the page is left, the card is gone, the exports refuse, and nothing happens for 7.5 s. The same for the iOS hint before and while it shows. | 8 | pass | pass |

The table lists 346 checks per engine. Each check is a line of the report with the engine, the row
and the detail.

## What the rows do not prove

- The audio lock is emulated. Headless Chromium and WebKit never lock audio and report every page
  as used from the start (`navigator.userActivation.hasBeenActive` is true). WebKit starts a
  context in `suspended` and flips it at a time of its own. The stub therefore owns the state of
  every context and the notion of a fresh page. It lets a context run only in a trusted `click`,
  `keydown` (not Escape) or `touchend` handler. The rules that the Rust page follows are the rules
  of the old page, so the comparison is sound. The lock of a real browser, and a real touch, need a
  run on a device.
- F-01 needs the settings dialog (S9). The harness compares the data that the dialog will show:
  `supported`, `permission`, `serviceWorkerRegistered` and the state of the audio context.
- F-03: the banner of the operating system and the `notificationclick` handler of the worker are
  not seen. The worker is the old script, unchanged. The harness sees the call to
  `showNotification` and the page notification with its click.
- F-08 and F-09: the stubs force the failures, and the harness sees the calls to
  `navigator.vibrate` and to `HTMLMediaElement.play`. No motor vibrates and no speaker plays.
- F-12 (Bark) belongs to S9.
- H-03 and H-04 switch the network of the browser context off and on with `context.setOffline`.
  They do not stop the server. The worker and the page see a `fetch` that rejects, as they do
  when the connection is refused, but the refused connection itself is not tested.
- The title that the page writes at load belongs to S1. The harness leaves it out of the start log.

## Differences found

The Rust page needed no change. Every failure of the first runs was a fault of the test:

| Where | Difference | Cause | State |
| --- | --- | --- | --- |
| F-04 `send`, denied | The old card had a transform of 0.36 px, the Rust card 0. | The snapshot came during the 300 ms slide-in. | The snapshot waits for the transitions of the cards. |
| S8-teardown | One `statechange` listener was left. | It was the stub's own listener, added through the patched `addEventListener`. | The stub uses the native function. |
| WebKit, every scenario with sound | The old page logged a `resume` and a state change that the Rust page did not. | The engine flipped the context of one page to `running` before the other. | The stub owns the state (see above). |
| F-02 prompt closed | The Rust page made a third request. | The key press came before the old page armed its listeners again. | The step waits 150 ms. |
| F-03 page notification | The check expected two closes. | The old and the Rust page both close the second notification twice, on the click and on the timer. | The check expects three closes. |
| H-05 delay | The old page showed the hint 1,471 ms after DOMContentLoaded. | The bound was 1,480 ms. The timer starts at the script, and the script can run just before the event. | The bounds are 1.4 and 2.0 s. |
| H-05 WebKit | The old page showed no hint, and its POST was not routed. | A worker that controls a page sends its POST around Playwright's routes. The server stored the dismissal in its config and rendered every later page as dismissed. | The hint section blocks workers. The old page's flag is set in every variant. The run clears a stored flag. |
| F-07 WebKit | The entries differed by 358 ms. | Decoding a file takes as long as the engine wants. | The tolerance of the two sound scenarios is 800 ms. |
| S8-teardown WebKit | The iOS hint did not show after 2.4 s. | A loaded machine starts the page late. | The step waits for the banner, up to 8 s. |
| H-04 old page | The page had come back, and the check said it had not. | The old script declares `notificationManager` with `const`, so the name is global and no property of `window`. | The check reads the global name. |
| H-03 WebKit | The second probe came 6.3 s after the first, and the bound was 6.0 s. | The page waits 5 s after a probe has failed, and the failure took 1.3 s on a busy machine. | The window is 13 s and the bound for a gap is 7.5 s. |

## Accepted differences

None fails a row. These are in the decision log (`decisions/ui-s8-notify.tsv`) and in the report.

| What | Old page | Rust page |
| --- | --- | --- |
| Texts with `{{name}}` or ICU | Rendered. | The raw template, because the lookup of S1 is a stopgap (`FlatCatalog`). The check counts every such text and accepts it only when the old text is a rendering of it. The `S8-i18n` line says how many. |
| Title of a new-task notification | Uses `event.title` when set. | Always `AI Intervention Agent`. No sender sets a title. |
| A stored `null` as the iOS dismissal | The function answers `null`. | `false`. The only caller tests for truth. |
| `saveCustomSoundFromFile` with no file | Answers `no_file`. | None. A file always exists. |
| `window.notificationManager`, `window.NotificationManager`, `window.__iosA2hsInternal` | Globals. | None. Other code uses the seam. |
| Console `debug` lines of the manager | Several. | None. |

## What the next slices need

- S3 gives `NewTaskHint::visual(count) -> bool` and calls `notifier.dispatch` for new tasks.
- S9 applies the stored settings with `update_config`, then calls `notifier.init()`. It reads
  `status()` for the four rows, calls `request_permission`, the custom sound methods,
  `play_sound` and `run_test`, and listens to `notification-permission-changed`.
- S1 replaces `FlatCatalog`. After that the `S8-i18n` lines must show no template text.
- When S3, S4 and S9 call the manager, delete `notifications::hooks` and change `call` in the
  test.
- The unfinished work of the owner changes the manager. The next section lists what the Rust page
  must do when it lands.

## Unfinished work of the owner (not ported)

The patch in the WIP pack changes `notification-manager.js`, `settings-manager.js`, `web_ui.html`,
`main.css` and the locale files. The old scripts are the oracle, and they do not have it. The
brief says to list it. The Rust page must also do this when the work lands on `main`:

1. `syncPermissionState()` announces a change of the permission with the window event
   `notification-permission-changed` (`detail.permission`), unless a request is open. The
   settings dialog (S9) calls it before it reads the permission row.
2. `watchPermission()` reads the permission again on window focus, when the page becomes visible
   and on the `change` event of `navigator.permissions.query({ name: "notifications" })`. Each
   read arms the listeners of the automatic request again. `init` calls it after it binds them.
3. The permission bar `#notif-permission-bar` (hidden at first, `role="status"`) in `web_ui.html`,
   with its text, an allow button and a dismiss button. `permissionHintKind` picks `enable`,
   `blocked` or `none`. The bar is drawn at the end of `init`, on a config update and on the
   permission event. A dismissal lasts until the page loads again. It needs the CSS of `main.css`
   and the keys `notify.permissionBar.enable`, `enableButton`, `blocked` and `dismiss` in the
   locale files.
4. Every notification goes out under a new tag, `group#time-count` (`stampNotificationTag`), so
   that the system shows a banner for each one. A page notification closes the one of its group
   that is still open (`replacePageNotification`). The default group is `ai-intervention-agent`.
5. The worker path no longer asks `registration.getNotifications`. It returns `{ close() {} }`
   after `showNotification`, and the fallback to a page notification for a dropped worker
   notification is gone. A worker that throws still falls back.
6. `summarizeNewTask` takes the Markdown out first (`stripMarkdown`: fenced and inline code and
   escapes are held aside, then line markers, links, HTML and emphasis go in a fixed order). The
   ellipsis for a prompt that the task list cut is judged on the prompt as it came.

The cases are in `test_notification_electron_webview_fallback_r714.py`,
`test_notification_permission_bar_r1126.py`, `test_notification_permission_change_seen_r1126.py`
and `test_notification_text_has_no_markdown_r1127.py` of the pack. Replay them as vectors then.
The no-task animations of R1124 and R1125 belong to other slices.

## Size

The slice adds 60,085 bytes of brotli. The bundle is 215,522 bytes against the budget of 430,000.

| File | Without S8 | With S8 | Added |
| --- | ---: | ---: | ---: |
| `boot.js` | 323 | 323 | 0 |
| `app.js` | 8,181 | 10,202 | 2,021 |
| `app_bg.wasm` | 146,933 | 204,997 | 58,064 |
| Total | 155,437 | 215,522 | 60,085 |

"With S8" is the output of `cargo xtask build-ui` (version `a48af7dfabc4`) at the last commit.
`cargo xtask size-gate` passes on it. "Without S8" comes from a scratch copy of the same commit
that drops the `notifications` entry from `registry.rs` and the `#[wasm_bindgen]` marks of
`notifications/hooks.rs`. The linker then removes the manager, the wrappers and the iOS hint.
Code that other slices call stays in the base, so the added bytes may undercount a little. The
`s8_*` hooks are part of the added bytes. They leave with the hooks.

## Run it again

```sh
cargo xtask build-ui
node tools/browser/s8_notify.mjs                       # both engines, every section
node tools/browser/s8_notify.mjs --engine webkit --only F-06|ios
```

Run two engines at once only with two work directories (`AIIA_BROWSER_WORK`). The report is
`$AIIA_BROWSER_WORK/report.json` (default `/private/tmp/aiia-ui-s8-browser`), or the path of
`--out`. Each entry has the engine, the row, the name of the check, pass or fail, and the detail.
The harness needs Playwright 1.64.0 in `/private/tmp/aiia-pw` and `AIIA_ORACLE_PYTHON`.
