# Parity checklist for the Web UI port

Status. Research for brief W7. No production code was written. The last section says which rows I ran. The other rows come from reading the code and are written so that the lead can run them.

Goal. Compare the old page (Python baseline) with the new page (Rust and WASM) in a real browser. Each row takes at most 3 minutes by hand. Rows marked `A` can be scripted.

Sections A to J follow `features.md`. Section K covers cross-cutting checks. Each row names the feature (F-nnn) in `features.md` and the slice (S1 to S10) in `slices.md` that owns it.

## 1. Setup

Two servers, same data.

```text
# old page, isolated HOME, private port
PYTHONPATH=src python -m ai_intervention_agent.web_ui \
  --prompt "# Hello" --predefined-options "A|||B" --port 18931 --auto-resubmit-timeout 120
# new page, same options, another port (once the Rust server exists)
# create the same task on either server
curl -s -X POST http://127.0.0.1:PORT/api/tasks -H 'Content-Type: application/json' \
  -d '{"task_id":"t1","prompt":"# One","predefined_options":["A","B"],"predefined_options_defaults":[true,false],"auto_resubmit_timeout":120,"header_label":"One"}'
# answer a task from outside the page
curl -s -X POST http://127.0.0.1:PORT/api/tasks/t1/submit -F feedback_text=done -F 'selected_options=[]'
```

Browsers. Chromium desktop 1280 by 900 and mobile 390 by 844. WebKit desktop. Firefox on request: the scripts and the matrix run in it (K-06).

Automation notes.

- Playwright needs `executablePath` set to the cached Chromium headless shell. The bundled launch path fails on this machine.
- Start background servers with the shell tool's background mode. A plain `nohup … &` dies with the shell.
- Grant `clipboard-read`, `clipboard-write` and `notifications` with `context.grantPermissions` where a row needs them.

Debug URLs.

| URL | Effect | Feature |
|---|---|---|
| `/?lang=en`, `zh-CN`, `zh-TW` | Forces the language | F-037 |
| `/?task_id=ID` (also `taskId`, `tid`) | Opens that task | F-006 |
| `/?aiia_test=1` | Shows the Bark test toast | F-006 |
| `/?aiia_tri_state=skeleton`, `loading`, `empty`, `error`, `ready` | Shows the tri-state panel | F-043 |
| `&aiia_tri_state_error=network`, `server_500`, `timeout`, `unknown` | Error variant | F-043 |
| `&aiia_tri_state_empty=default`, `filtered` | Empty variant | F-043 |

Compare methods.

| Code | Method |
|---|---|
| DOM | `document.documentElement.outerHTML`, normalized. Attributes sorted, whitespace collapsed, nonce and `?v=` values removed. |
| Net | Request list. Method, path, status, body field names, `Accept-Language`. |
| Store | `localStorage` and `sessionStorage` dumps. |
| Shot | Screenshot at a fixed viewport, light and dark. Pass when at most 0.1 percent of pixels differ by more than 48 in any channel. This threshold is my proposal. It is the metric of the Lottie test in `architecture.md` section 8. |
| Log | Console messages and page errors. |

Column `How`. `A` can be scripted. `M` needs a person or a device.

Platform key. Cmd on macOS and Ctrl elsewhere (`features.md`, "How to read"). Drive it with `Meta` on a Mac user agent and `Control` elsewhere. Playwright on macOS reports `MacIntel`, so `Meta+Enter` submits and `Control+Enter` does nothing.

## A. Page shell (S1, S4, S7)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| A-01 | Load with no task, once per `?lang=` value | Waiting card visible, content hidden, same text (F-002) | DOM, Shot | A |
| A-02 | List every `[id]` after load | Same 145 ids. None missing (F-001) | DOM | A |
| A-03 | Record requests during load | Same endpoint set, same `Accept-Language` on `/api/` calls. Duplicate reads may merge (`api-usage.md`, "First-load sequence") | Net | A |
| A-04 | Load in Chromium and WebKit | No console error or warning | Log | A |
| A-05 | Open `http://0.0.0.0:PORT/` | Address becomes `127.0.0.1` (F-001) | none | M |
| A-06 | Set `theme-preference` to `dark`, reload, capture at DOMContentLoaded | Dark from first paint, no light flash (F-001, F-036) | Shot | A |
| A-07 | Create a task by API | Waiting card replaced within 2 s, no reload. Prompt, options, composer show (F-002) | Shot, DOM | A |
| A-08 | Answer the only task, reload | Waiting card again | DOM | A |
| A-09 | Copy a task id | Pill "copied" at the top for about 2 s with `role="status"` (F-003) | DOM | A |
| A-10 | Trigger success, warning, error, once on the waiting page and once on the task page | Inline messages hide after 3 s, 5 s, 10 s. On the task page success and warning are toasts that hide after 1.8 s, and info shows nowhere (F-003) | DOM | A |
| A-11 | Open the settings dialog, trigger a status | Shows as a toast while the dialog is open. Success hides after 1.8 s and error after 6 s (F-003) | DOM | A |
| A-12 | Click `#close-btn` | One `POST /api/close`. Check mark and "service stopped" card (F-004) | Net, Shot | A |
| A-13 | After A-12 create a task | Card goes away after 5 s (F-004) | DOM | A |
| A-14 | Block `/api/close` with a 500, click close | Error status, reload after 2 s (F-004) | Net | A |

## B. Tasks and tabs (S2, S3)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| B-01 | Create three tasks with `header_label` of different lengths | Three tabs. Label cut at 16 code points after the server strips it, so a cut after a space leaves 15 characters (oracle: `A label that is`). Without label, the id rule of F-005 (oracle: `pb-three-lo... abcdef`, `pc 30`) | DOM | A |
| B-02 | Task with an `iteration_label` | Badge on the tab (F-005) | DOM | A |
| B-03 | Answer one task | Its tab fades out, others stay, active tab moves (F-005) | DOM | A |
| B-04 | Change one task, then three at once | Up to two changes animate in place. More rebuild the bar (F-005) | DOM | A |
| B-05 | Eight tabs in a narrow window | Overflow hint shows (F-005) | Shot | A |
| B-06 | Read tab roles and `aria-selected` | `role=tab`, `aria-selected` true or false, `tabindex` 0 on the active tab and -1 on the others. Equal focus order | DOM | A |
| B-07 | Double-click a tab, then Shift plus double-click | Clipboard holds the id, then a link with `?task_id=` (F-006) | none | A |
| B-08 | Open the link, then `taskId` and `tid` forms, then an id over 200 characters | Task opens. Long id is ignored (F-006). Activate another task first. Opening a link activates the task on the server, so an ignored link then shows the task opened last | Net | A |
| B-09 | Open `/?aiia_test=1` | Bark test toast (F-006) | DOM | A |
| B-10 | Deny clipboard permission, copy an id | Copy still works through the fallback (F-006) | none | A |
| B-11 | Click between two tabs fast | One `activate` and one details request per switch. Cached prompt shows first (F-007) | Net | A |
| B-12 | Fail `activate` with a 500 | Inline error "Could not switch. Try again." (`status.switchFailed`) and one `GET /api/tasks` (F-007) | Net, DOM | A |
| B-13 | Listen on `window` for `taskSwitchStart`, `taskSwitchComplete` | Fire in order. Listeners on `document` see nothing, because the events are dispatched on `window` (F-007) | Log | A |
| B-14 | Create a task while the page is visible | Hint "Received 1 new question" for 3 s. Two within 150 ms show one hint with 2 (F-008) | DOM | A |
| B-15 | Create a task while the tab is hidden | No in-page hint. Notification path of F-029 (F-008) | none | M |
| B-16 | Reload with tasks present | No announcement. After offline recovery only unseen tasks announce (F-008) | Store | A |
| B-17 | Type text, then answer the task from outside | Unsent bar with preview cut at 80 characters. Restore appends after a blank line (F-009) | DOM | A |
| B-18 | Two closed tasks with unsent text | The task on screen wins (F-009) | DOM | A |
| B-19 | Type, tick an option and add an image in A, switch to B and back | All three return. After submit the saved state is gone (F-010) | DOM | A |

## C. Countdown (S4)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| C-01 | Set the countdown to 30 s | Ring drains, number falls each second. Active ring white, others orange (F-011) | DOM | A |
| C-02 | Task with `auto_resubmit_timeout` 0 | No ring (F-011) | DOM | A |
| C-03 | Hide the tab for 20 s, return | Number catches up to the deadline (F-011) | DOM | A |
| C-04 | Let a 10 s countdown end with an empty box and a resubmit prompt | One submit with `feedback_text` set to the prompt (oracle default `请立即调用 interactive_feedback 工具`), `selected_options` `[]` and `auto_resubmit=1`. Without a prompt, no request (F-012) | Net | A |
| C-05 | Same, with typed text | One `extend` with `seconds: 60, reason: "typing"` right away, because 10 s is under the 15 s trigger. The submit then comes about 70 s after the load. It carries the typed text and no `auto_resubmit` field (F-012, F-013) | Net | A |
| C-06 | Same, with a failing submit | One retry at most per 30 s (F-012) | Net | A |
| C-07 | Let a background task reach zero | It is answered from its saved state (F-012) | Net | A |
| C-08 | Set 20 s, keep typing | `extend` with `seconds: 60, reason: "typing"` at 15 s left or less, at least 6 s apart. Idle for 10 s stops it (F-013) | Net | A |
| C-09 | Exhaust the extend limit | `422 extends_limit_reached`, no more extends, countdown submits typed text (F-013) | Net | A |
| C-10 | Type in task A near its end | Task B is not extended (F-013) | Net | A |
| C-11 | Hide the page, show it | No DOM writes while hidden, ring redrawn on return (F-011) | DOM | A |

## D. Composer (S3, S4, S5, S6)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| D-01 | Type, wait 1 s, reload | Text returns. `aiia.feedbackDrafts.v1` has the envelope of F-014. Empty text removes the entry | Store | A |
| D-02 | Seed 51 drafts and one 8 days old, then type | Newest 50 within 7 days remain (F-014) | Store | A |
| D-03 | Type, hide the page at once | Draft is flushed (F-014) | Store | A |
| D-04 | Pin and unpin the dock, drag, use arrows (24 px), Page keys (96 px), Home, End, double-click | Same heights and keys, only "unpinned" stored (F-015) | Store | A |
| D-05 | Shrink the window with a tall dock | Dock is capped at 70 percent of the window. CSS variables set (F-015) | DOM | A |
| D-06 | Create a task with defaults `[true,false]` | First option ticked. Submit body lists it in `selected_options` (F-015) | Net | A |
| D-07 | Drag the textarea grip, reload | Same height. Stored between 100 and 800 px (F-016) | Store | A |
| D-08 | Type CRLF text and non-ASCII text | Byte counter equals the oracle. Shows "used / limit" past 80 percent (F-017) | DOM | A |
| D-09 | Add an image by picker, paste and drop | Spinner, then thumbnail. `#image-count` updates. Drop shows the overlay (F-018) | DOM | A |
| D-10 | Paste an image with the box not focused | Ignored (F-018) | DOM | A |
| D-11 | Add 11 images, a 12 MiB file, an unsupported type, a duplicate, a GIF | Same refusals and messages. GIF untouched (F-019) | DOM | A |
| D-12 | Add a 6 MB JPEG | Recompressed to a similar size class (F-019) | Net | A |
| D-13 | Paste text `data:image/png;base64,…` | Becomes an image up to 15 MiB (F-018) | DOM | A |
| D-14 | Click a thumbnail, press Tab, press Esc | Modal opens, Tab stays inside, Esc closes and focus returns (F-020) | DOM | A |
| D-15 | Remove one image, press Delete with no field focused | One removed, then all cleared (F-020, F-022) | DOM | A |
| D-16 | Submit with text only, options only, images only, nothing | Same enabled state and messages. The button stays enabled when empty. An empty submit shows "Type a reply, pick an option, or add an image" and sends nothing (F-021) | Net, DOM | A |
| D-17 | Press the platform key plus Enter, then the other key | One request for the platform key and none for the other key. The oracle binds the shortcut twice and the second call stops at the disabled button, so the port can bind it once (F-021) | Net | A |
| D-18 | Set mode `enter`, press Enter, Shift plus Enter | Enter submits, Shift plus Enter adds a line (F-021) | Net | A |
| D-19 | In `enter` mode, open a composition, press Enter, commit the text, press Enter. In Chromium use `Input.imeSetComposition` and `Input.insertText` | No request while the composition is open. The keydown has `isComposing` true. After the commit, Enter sends the text once and clears the box (F-021). Key code 229 and Safari stay manual (R-04) | Net | A |
| D-20 | Read the submit request | Multipart fields `feedback_text`, `selected_options`, images. `Accept-Language` set (F-021) | Net | A |
| D-21 | Fail submit with network error, 404, 409, 500 | Same messages per class (F-021) | DOM | A |
| D-22 | Press `T`, the platform key plus `,`, the platform key plus `/`, `?`, `[`, `]` outside fields, and inside the box | Same effects. Inside the box only submit and help work (F-022) | DOM | A |
| D-23 | Press the platform key plus U | File picker opens (F-022) | none | A |
| D-24 | Open help with `?` | `role="dialog"`, siblings inert, Tab trapped, Esc closes (F-023) | DOM | A |
| D-25 | Type `/` | Skill list from `/api/skills`. Filter, arrows, Enter or Tab insert, Esc closes (F-024) | DOM | A |
| D-26 | With `/api/skills` mocked, open a composition that starts with `/`. Then type `/`, compose `de` after it and press Enter. In Chromium use `Input.imeSetComposition` | The menu opens for the composition and filters on `/de`, because the input handler has no composition check. Enter during the composition inserts no item (F-024). Real input methods stay manual | DOM | A |
| D-27 | Press the platform key plus Enter with the menu open | Menu closes and the answer submits. Either Ctrl or Cmd closes the menu, but only the platform key submits (F-024) | Net | A |
| D-28 | Mobile emulation, open the menu with the keyboard up | Menu follows the visual viewport (F-024) | Shot | A |
| D-29 | Copy code, press Alt plus C | A fenced block is inserted. A fence of backticks grows for code with backticks (F-025) | DOM | A |
| D-30 | Deny clipboard, press Alt plus C | Code-paste dialog. Esc closes, focus returns, Tab trapped (F-025) | DOM | A |

## E. Rendering (S7)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| E-01 | Render the 115 corpus prompts (`architecture.md` section 7.1) | Same `#description-content` DOM, except the listed differences | DOM | A |
| E-02 | Prompt `<img src=x onerror=alert(1)>`, `<script>`, `<br>` | Text, text, a line break. No script runs (F-026, F-045) | DOM | A |
| E-03 | Links with http, https, mailto, tel, `#`, `javascript:`, `data:` | First five kept, last two plain text. External links open in a new tab with `noopener noreferrer` (F-026) | DOM | A |
| E-04 | Images with `data:image/`, same-origin, http, `ftp:` | First three kept, last dropped with alt text (F-026) | DOM | A |
| E-05 | Click and press Enter on a prompt image | Zoom opens (F-026) | DOM | A |
| E-06 | CJK emphasis, `~~strike~~`, tables, task lists, bare URLs, hard breaks | Equal DOM (F-026) | DOM | A |
| E-07 | Prompt of 250,000 characters | Same plain-text block as the oracle (F-026) | DOM | A |
| E-08 | Python block | `prism-python.min.js` loads once. Same token classes. Copy button shows copied for 2 s (F-027) | Net, DOM | A |
| E-09 | Block with an unknown language | Same fallback (F-027) | DOM | A |
| E-10 | Prompt with `$E=mc^2$`, `\(x\)`, `$$x$$`, `\[x\]` | `tex-mml-chtml.js` loads once. Same typeset output (F-028) | Net, Shot | A |
| E-11 | Prompt without math | MathJax never loads (F-028) | Net | A |
| E-12 | Prompt with "costs $5 and $6" | Same result as the oracle (F-028) | DOM | A |

## F. Notifications (S8)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| F-01 | Open settings with permission `default`, `granted`, `denied` | Four status rows with equal text (F-032) | DOM | A |
| F-02 | First click with permission `default` | One permission request, none on later clicks (F-032) | Log | A |
| F-03 | Create a task while the tab is hidden, permission granted | One system notification through the service worker. Click focuses the tab (F-029) | none | M |
| F-04 | Same with permission denied | In-page fallback and logged event (F-029) | Store | A |
| F-05 | Create a task while visible | In-page hint and one sound (F-029, F-030) | DOM | A |
| F-06 | Play the default sound before any click | Waits for unlock, plays after the first click (F-030) | Log | A |
| F-07 | Upload a custom sound under 700 KiB and 30 s, then one over | First stored as a data URI, second refused (F-030) | Store | A |
| F-08 | Fail audio playback | Retries twice, then `Audio` fallback (F-030) | Log | M |
| F-09 | Phone with vibration on, receive a task | Vibration `200, 100, 200` (F-031) | none | M |
| F-10 | Read `ai-intervention-fallback-events` after F-04 | Same event shape (F-029) | Store | A |
| F-11 | Hidden tab, new task | Title flashes (F-029) | DOM | A |
| F-12 | Enable Bark, enter a fake key, press test | Fields show and hide as in F-033. Server message shows as a toast | Net, DOM | A |

## G. Settings, theme, language (S1, S9, S10)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| G-01 | Open the dialog by button and by the platform key plus `,` | `role="dialog"` with `aria-modal`, five page blocks inert, Tab and Shift plus Tab trapped, Esc closes, focus moves to the close button and returns to the opener (F-034) | DOM | A |
| G-02 | Change each notification setting | `update-notification-config` body has the same 25 camelCase keys, from `enabled` to `barkRetract`. `ai-intervention-agent-settings` equal after reload (F-034) | Net, Store | A |
| G-03 | Press reset | Defaults return, same requests (F-034) | Net | A |
| G-04 | Change countdown, resubmit mode, prompt lists, suffix presets | One `update-feedback-config` after 800 ms (oracle 822 ms) with only the changed field, for example `{"frontend_countdown":90}`. A value of 5000 is clamped to 3600 in the field and in the body (F-035) | Net | A |
| G-05 | Press reply reset | `reset-feedback-config`, then reread (F-035) | Net | A |
| G-06 | Change a setting, then change one from another client | No toast for the first within 5 s. Toast for the second (F-040) | DOM | A |
| G-07 | Press `T`, open a second tab | Both flip. `theme-preference` stored (F-036) | Store | A |
| G-08 | Set mode `auto`, emulate `prefers-color-scheme` | Follows the system. Meta `theme-color` updates (F-036) | DOM | A |
| G-09 | Change the language select through auto, en, zh-CN, zh-TW | All text changes with no reload. `<html lang dir>` updates (F-037) | DOM | A |
| G-10 | Read the language request | `POST /api/update-language` with `{"language":"zh-CN"}`. A stale switch is ignored (F-037) | Net | A |
| G-11 | Check `aiia:langchange` | Fires once per switch (F-037) | Log | A |
| G-12 | Show `page.noContent.newTasks` with 1 and 2 | Same plural text in all three languages (F-037) | DOM | A |
| G-13 | Load with `?lang=` and a stored language | Detection order as in F-037 | DOM | A |

## H. Offline, install, connection (S2, S8)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| H-01 | Fetch `/manifest.webmanifest` and the icons | Same JSON and headers | Net | A |
| H-02 | Read the service worker state, and fetch `/notification-service-worker.js` | Scope `/`, header `Service-Worker-Allowed: /` on `/notification-service-worker.js`, cache names `aiia-static-v2` and the cache of the offline page that the worker names: `aiia-offline-v7` in the oracle, `aiia-offline-v11` since 2.0.1, when the page got a new look and an animation. The worker script is a new text since 2.0.1: it keeps the animation next to the page (`OFFLINE_ASSET_URLS`). Its status and headers are the same, and the kept copy is the file that the server sends (F-038) | Store | A |
| H-03 | Reload offline | Offline page, probes every 5 s. Static assets still load from cache, others return the empty 503 with `X-AIIA-SW-Offline: 1` (F-038). Since 2.0.1 the page also draws its animation from the copy that the worker kept, and shows a still picture when there is no copy | Net | A |
| H-04 | Stop the server, reload, start it | Page returns (F-038) | DOM | A |
| H-05 | Spoof an iPhone Safari user agent | Hint 1.5 s after DOMContentLoaded (oracle 1.79 s from navigation) with `role="dialog"`. Dismiss stores `{"dismissed":true,"dismissed_at":…,"schema_version":1}` in `aiia.iosA2hsDismissed.v1` and posts `ios-a2hs-dismiss`. The server also stores the dismissal in its config (`web_ui.ios_a2hs_hint_dismissed`), so reset the config between runs (F-039) | Store, Net | A |
| H-06 | Restart the server with the page open | Badge goes to reconnecting, then connected. Delay 1 s doubling to 5 s (F-040) | DOM, Net | A |
| H-07 | Send `task_changed`, `gap_warning`, `config_changed` | List read after 80 ms. Full read. Toast (F-040) | Net | A |
| H-08 | Open two tabs | One `events` request across both. Closing the leader hands over (F-041) | Net | A |
| H-09 | Read `BroadcastChannel("aiia:sse:v1")` | Same message kinds (F-041) | Log | A |
| H-10 | Block `/api/events` | `/api/tasks` every 2 s, growing by 1.7 with jitter to 30 s. Hidden tab does not poll (F-042) | Net | A |
| H-11 | Return a 401 from `/api/tasks` | Reload logic with the 30 s gap and `aiia.signInReloadAt` (F-042) | Net, Store | A |
| H-12 | Restart the server so event numbers restart | Full list read after each `open` (F-040) | Net | A |

## I. Panels and animation (S10)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| I-01 | Load with no override | Tri-state panel is hidden (F-043) | DOM | A |
| I-02 | Load each `aiia_tri_state` value and each variant | Panel visible with `data-state`, `data-error-mode` and `data-empty-mode` set as in the URL (default `unknown` and `default`). Equal DOM and screenshot (F-043) | DOM, Shot | A |
| I-03 | Open the waiting page | Sprout canvas animates at 12 fps and loops (F-044) | Shot | A |
| I-04 | Compare frames 0, 17, 35, 71 | Pixel match within the threshold, light and dark (F-044) | Shot | A |
| I-05 | Hide the page, blur the window | Animation pauses and resumes (F-044) | DOM | A |
| I-06 | Block `sprout.json` | Fallback SVG shows (F-044) | DOM | A |
| I-07 | Flip the theme on the waiting page | Palette changes, frame kept (F-044) | Shot | A |

## J. Standalone pages (server slice)

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| J-01 | Open `/offline.html` | Same words (title, heading, button) and the same language rule: it follows `aiia-page-language`. The markup is not the same since 2.0.1: the page has a new look and an animation (F-046) | DOM | A |
| J-02 | Open the token wall, send a wrong token, then repeat until the limit | Wrong-token text, then the wait text from `Retry-After` on a 429 (F-046) | Net | A |
| J-03 | Open an unknown path | Same not-found page (F-046) | DOM | A |

## K. Cross-cutting

| ID | Do | Both pages must show | Method | How |
|---|---|---|---|---|
| K-01 | Capture waiting page, one task, three tasks with options, settings sections, help, image modal, toast, closed card. Light and dark, desktop and mobile | Shots within the threshold | Shot | A |
| K-02 | Run every row above | No console error and no page error | Log | A |
| K-03 | Measure first-load bytes and DOMContentLoaded | At most 430 KB brotli for WASM plus glue. DOMContentLoaded at most 2 times the oracle's 217 ms. The 2 times limit is my proposal (`architecture.md` section 12) | Net | A |
| K-04 | Run sections A to I in WebKit | Same results as Chromium. Known gaps go to the report | all | A |
| K-05 | Walk Tab order and read `aria-*` | Equal order and attributes | DOM | A |
| K-06 | Run in Firefox | Boot, A-01, B-11, D-17 pass. Report the rest. Every script and the matrix ran in Firefox 157.0: `../evidence/final/firefox/README.md` | all | A |

## Evidence

| Item | Status |
|---|---|
| Debug URLs, ids, constants | Read from the code and cite-checked in `features.md` |
| 145 ids, request set, wire bytes, 217 ms DOMContentLoaded | Run. Probe of the oracle in Chromium 156 (`architecture.md` section 2) |
| Markdown corpus rows (E-01) | Run for the engines in `architecture.md` section 7.1 |
| Sprout rows (I-03, I-04) | Run for the PoC in `architecture.md` section 8 at 5 canvas setups |
| A-04, A-06 to A-08, A-10, A-11, B-01, B-03, B-06, B-08, B-12 to B-14, C-01, C-02, C-04, C-05, D-01, D-02, D-06, D-16 (empty case), D-17, D-18, D-19 (Chromium only), D-20, D-24, D-26 (Chromium only, `/api/skills` mocked), E-02 to E-04, E-07, E-08, E-12, G-01, G-02, G-04, G-09, G-10, H-01, H-02, H-05, I-01 to I-03, I-06, J-01, J-03 | Run against the oracle in Chromium 156 with a macOS user agent. The expected result in each row is what the oracle did. G-09 covered the three fixed languages and not `auto`. H-02 covered the registration and the cache names. J-01 and J-03 covered status and title. H-05 used a spoofed iPhone user agent in Chromium, not a device |
| G-08 | Run only for the `T` toggle. Meta `theme-color` went from `#f8fafc` to `#1a1a1f` and the stored preference became `dark`. The `auto` mode and `prefers-color-scheme` were not run |
| All other rows | Not run. They are the plan for the port |

The run found rows that needed a correction. A-10 (toast times differ from inline times), B-01 (label cut then strip), B-08 (an ignored link shows the task opened last), B-13 (events fire on `window`), C-05 (typing delays the submit by 60 s) and D-17 (platform key). It also showed that `features.md` was loose about the shortcut keys. That file now has a platform key note. The scripts are throwaway files under `/private/tmp/aiia-frontend-research/wexp/h/` (`run_parity_sample.js` to `run_parity_sample7.js`, `run_ime.js` and `run_slash_ime.js`). They are not committed.
