# API usage of the Web UI

This file lists every request the page and its standalone pages make. It records method, path, body, the response fields the page reads, how errors are handled and what is retried.

## Method

- I read each call site in `static/js/*.js` and `templates/*.html`. Cites use `file:line` of the line that holds the URL.
- I ran a throwaway session against the Python oracle (isolated `HOME`, port 18931) to capture status codes and bodies. The script lives in `/private/tmp` and is not committed.
- I cross-checked every path against `contract/routes.json`. It holds 60 method and path pairs. The page uses 34 of them. All 34 exist in the contract.
- Where a field is not read by the page I say so. The page ignores unknown fields.

## Conventions that apply to every request

| Rule | Where | Detail |
| --- | --- | --- |
| Same origin only | all files | Every URL is a path on the page origin. No CORS and no custom auth header. Cookies go along by default. |
| `Accept-Language` | `i18n.js:1056-1090` | `window.fetch` is wrapped. For same-origin `/api/` URLs without that header, it sets `Accept-Language` to the current page language (`en`, `zh-CN`, `zh-TW`, `pseudo`). |
| Timeout helper | `app.js:23-77` | `fetchWithTimeout(url, options, ms)` uses `AbortSignal.timeout` and `AbortSignal.any` when present. Otherwise it uses an `AbortController` and a timer. `ms <= 0` means no timeout. |
| Error to message | `app.js:1741-1785` | `_classifyFetchError` maps `AbortError` to `status.requestTimeout`, a `TypeError` with "failed to fetch" or "load failed" to `status.networkOffline`, `SyntaxError` to `status.serverResponseInvalid`, other `TypeError` to `status.uiRenderingError`, anything else to `status.networkError`. `_classifyHttpResponse` maps 401 and 403 to `status.unauthorized`, 502 to `status.badGateway`, 503 to `status.serviceOverloaded`, 504 to `status.gatewayTimeout`, other 5xx to `status.serviceUnavailable`, and everything else to none. |
| Rate limit | `multi_task.js:147` | The oracle answers 429 with `{"error":"rate_limit_exceeded"}` (probe). No code handles 429 as such. It is treated as any failed request. |
| JSON bodies | all `POST` calls except submit | `Content-Type: application/json`. |
| Submit bodies | `app.js:1882-1883`, `multi_task.js:3742` | `FormData`, no explicit content type, so the browser sets the multipart boundary. |

Server `error` strings from the task routes are fixed Chinese text in the oracle, whatever `Accept-Language` says (probe, `GET /api/tasks/nope` with `Accept-Language: en`). The page only logs them. The `message` field of a submit answer is shown to the user.

## Request table

Method and path first. Details follow in the sections after the table.

| # | Method and path | Caller | Timeout | Retry |
| ---: | --- | --- | --- | --- |
| 1 | `GET /api/config` | `app.js:1025` | 10 s | none |
| 2 | `GET /api/tasks` | `multi_task.js:1723` | 6 s | poll back-off, see below |
| 3 | `GET /api/events` (SSE) | `multi_task.js:1010-1015` | none | back-off 1 s to 5 s or 30 s |
| 4 | `GET /api/get-feedback-prompts` | `multi_task.js:811`, `settings-manager.js:1739` | 10 s, none | none |
| 5 | `POST /api/tasks/{id}/activate` | `multi_task.js:2776` | 10 s | none, list re-read on failure |
| 6 | `GET /api/tasks/{id}` | `multi_task.js:2894` | 10 s | none |
| 7 | `POST /api/tasks/{id}/submit` | `multi_task.js:3742`, `app.js:1882` | 30 s | none |
| 8 | `POST /api/submit` | `app.js:1883` | 30 s | none |
| 9 | `POST /api/tasks/{id}/extend` | `multi_task.js:3373` | none | gap of 6 s, stops on `extends_limit_reached` |
| 10 | `POST /api/close` | `app.js:2007` | 10 s | page reload after 2 s on failure |
| 11 | `GET /api/get-notification-config` | `settings-manager.js:501` | none | none |
| 12 | `POST /api/update-notification-config` | `settings-manager.js:646` | none | queue, last write wins |
| 13 | `POST /api/update-feedback-config` | `settings-manager.js:2352` | none | debounce 800 ms, queue |
| 14 | `POST /api/reset-feedback-config` | `settings-manager.js:2413` | none | none |
| 15 | `POST /api/update-language` | `settings-manager.js:2267` | none | queue, last write wins |
| 16 | `POST /api/test-bark` | `settings-manager.js:1702` | none | none |
| 17 | `GET /api/system/open-config-file/info` | `settings-manager.js:1195` | none | none |
| 18 | `POST /api/system/open-config-file` | `settings-manager.js:1279` | none | none |
| 19 | `GET /api/system/network-base-url-status` | `settings-manager.js:1342` | none | on button |
| 20 | `POST /api/system/ios-a2hs-dismiss` | `ios_a2hs_hint.js:41` | none | none, fire and forget |
| 21 | `GET /api/skills` | `slash-commands.js:159` | 5 s | 15 s back-off after failure, fresh for 60 s |
| 22 | `POST /api/session` | `sign_in.html:502` | none | user retries |
| 23 | `HEAD /?_offline_ping=1` | `offline.html:488` | 4 s | every 5 s |

Static requests follow after the API sections.

## 1. `GET /api/config`

- Called once at boot by `loadConfig` (`app.js:1023-1109`). No body. `fetchWithTimeout(..., 10000)`.
- Fields read. `has_content`, `prompt`, `predefined_options`, `predefined_options_defaults`.
- Fields in the oracle answer that the page ignores. `auto_resubmit_timeout`, `initial_empty`, `language`, `persistent`, `prompt_html`, `remaining_time`, `task_id`. `persistent` and `has_content` are only logged (`app.js:2468-2472`).
- Sample (probe, oracle started with a prompt). `{"auto_resubmit_timeout":240,"has_content":true,"initial_empty":false,"language":"auto","persistent":true,"predefined_options":["Option A","Option B"],"predefined_options_defaults":[],"prompt":"# Hello ...","prompt_html":"","remaining_time":240,"task_id":null}`.
- Errors. The code never checks `response.ok`. A non-JSON answer throws, `loadConfig` shows `status.loadFailed`, rethrows, and `initializeApp` starts multi-task support after 3 s (`app.js:2475-2486`).
- When `has_content` is false the page shows the no-content card. When true it renders `prompt` as Markdown into `#description`.

## 2. `GET /api/tasks`

- Called by `fetchAndApplyTasks(reason)` (`multi_task.js:1669-1820`). Reasons are `manual`, `poll`, `sse`, `sse-gap`, `sse-open`, `activate-failed`, `switch-settled`.
- Options. `cache: "no-store"`, an `AbortController` with a 6 s timer (`TASKS_POLL_TIMEOUT_MS`, `multi_task.js:843`). A new call aborts the previous one.
- Skips. A hidden page does not read unless the reason came from the stream (`:1672-1674`). During a manual task switch the read is held until the switch settles (`:1676-1680`).
- Fields read. `success`, `server_time` (sets `window.serverTimeOffset`, `:1749-1757`), `tasks[]`. `stats` is passed to `updateTasksStats`, which does nothing (`:2311-2314`). Per task the page reads `task_id`, `deadline`, `status`, `auto_resubmit_timeout`, `remaining_time`, `prompt` (first 100 characters only), `feedback_placeholder`, `header_label` (`:2616`) and `iteration_label` (`:2655`). It does not read `created_at`, `extends_used`, `extends_max`, `loop_id`, `loop_objective`, `loop_phase` or `success_criteria`.
- Sample (probe). `{"server_time":1796184577.97,"stats":{"active":1,"completed":0,"max":10,"pending":1,"total":2},"success":true,"tasks":[{"auto_resubmit_timeout":120,"created_at":"...","deadline":1796184696.97,"extends_max":3,"extends_used":0,"feedback_placeholder":"Say it","header_label":"Probe","iteration_label":null,"loop_id":null,"loop_objective":null,"loop_phase":null,"prompt":"# Task one\n\nHello","remaining_time":119,"status":"active","success_criteria":null,"task_id":"probe-1"}]}`.
- The list truncates `prompt` to 100 characters. The detail route returns all 400 characters of a 400 character prompt (probe).
- Statuses seen. `active`, `pending`, `completed`.
- Errors. A `401` calls `noteSignInEnded` (`:1724-1727`). It reloads the page once per 30 s when nothing typed would be lost, else shows `status.signInEnded` at most once per 60 s (`:1596-1668`, constants `:1601-1603`). Any other non-OK status throws and is logged. An `AbortError` returns quietly.
- Polling schedule (`scheduleNextTasksPoll`, `:1827-1848`). First call at once. After a success the next delay is 30 s while SSE is connected, else 2 s. After a failure the delay grows by 1.7 with 10 percent jitter, capped at 30 s (`getNextBackoffMs`, `:1584-1588`). Constants at `:839-843`.
- Health check (`startTasksHealthCheck`, `:1952-1966`). Every 30 s, if the page is visible and no poll timer exists, polling restarts. If SSE is neither connected nor waiting to reconnect, it reconnects.

## 3. `GET /api/events` (SSE)

- `new EventSource("/api/events?last_event_id=<id>")` (`multi_task.js:1010-1015`). The query is added only when an id was seen. The id comes from `task_changed` events (`:1040-1045`).
- Server headers (probe). `Content-Type: text/event-stream; charset=utf-8`, `Cache-Control: no-cache`, `X-Accel-Buffering: no`, chunked, `Connection: close`.
- Events the page listens to.

| Event | Page action | Cite |
| --- | --- | --- |
| `open` | mark connected, drop polling to 30 s, set status `connected`, read the list once (`sse-open`) | `:1018-1038` |
| `task_changed` | remember `lastEventId`, debounce 80 ms, read the list (`sse`) | `:1040-1058` |
| `gap_warning` | read the list at once (`sse-gap`) | `:1060-1076` |
| `config_changed` | toast `status.configChangedReload`, or `detail.hint` when the translation is missing. Suppressed for 5 s after a local save | `:1077-1130` |
| `heartbeat` | debug log only | `:1131-1141` |
| `error` | close, switch to 2 s polling, reconnect after `_sseReconnectDelay`, status `reconnecting` or `disconnected` | `:1146-1196` |

- Reconnect delay starts at 1 s and doubles. The cap is 5 s (`SSE_RECONNECT_MAX_MS`). After a stream that opened and then dropped, the cap is 30 s. A stream that lived at least 10 s resets the delay to 1 s (`:857-870`, `:1201-1208`).
- Status badge. `connected`, `reconnecting`, or `disconnected` when the next delay reaches 5 s (`:880-886`, `_setSseStatus` at `:940`).
- Many tabs. A `BroadcastChannel("aiia:sse:v1")` elects one leader tab. Only the leader holds the `EventSource`. It relays events to the others. Details are in `features.md` under F-040 and F-041.
- Last-event replay is not trusted. After every `open` the page reads the full list (`:1037`). A restarted server numbers its events from 1 again.
- I could not read frames from the oracle in 3 s on an idle server, so I have no sample frame. The event names come from the page listeners and from `sse_event_schemas.py`, which I did not read in full.

## 4. `GET /api/get-feedback-prompts`

- Three calls on first load (`settings-manager.js:483`, `multi_task.js:3962`, `multi_task.js:4176`). The multi-task copy uses `fetchWithTimeout(..., {cache:"no-store"}, 10000)`. Auto-submit calls it again at `multi_task.js:3560` to read `resubmit_prompt`.
- Fields read. `status === "success"`, `config.frontend_countdown`, `config.resubmit_prompt`, `config.prompt_suffix`, `config.resubmit_followups`, `config.resubmit_mode`, `config.prompt_suffix_presets`, `meta.config_file` (shown in `#config-file-path`).
- Sample (probe). `{"config":{"frontend_countdown":240,"prompt_suffix":"...","prompt_suffix_presets":[],"resubmit_followups":[],"resubmit_mode":"escalate","resubmit_prompt":"..."},"meta":{"config_file":"/path/config.toml","override_env":"AI_INTERVENTION_AGENT_CONFIG_FILE"},"status":"success"}`.
- Errors. A non-OK status or a thrown error keeps the in-memory defaults. `loadFeedbackConfig` falls back to `frontend_countdown: 240` and empty strings (`settings-manager.js:1760-1767`).

## 5. `POST /api/tasks/{id}/activate`

- Called by `switchTask` (`multi_task.js:2723`, request at `:2775-2800`). `taskId` is `encodeURIComponent`-encoded. No body. 10 s timeout.
- Reads `data.success`. Anything else, or any thrown error, calls `_recoverFromFailedActivate` (`:2819-2832`). That shows `status.switchFailed` and re-reads the list after 250 ms.
- Sample (probe). 200 `{"active_task_id":"probe-2","success":true}`. Unknown id gives 400 `{"error":"...","success":false}`.
- The page holds a switch lock for at least 200 ms and at most 15 s while this request runs (`:1979-1982`). The server limits activation to 60 per minute (comment at `keyboard-shortcuts.js:253`).

## 6. `GET /api/tasks/{id}`

- Called by `loadTaskDetails` (`multi_task.js:2891-2950`). 10 s timeout.
- Fields read. `success`, `task.predefined_options`, `task.predefined_options_defaults`, `task.prompt`, `task.feedback_placeholder`, `task.auto_resubmit_timeout`, `task.remaining_time`, `task.task_id`. `server_time` and `result` are not read.
- A reply for a task that is no longer active is dropped (`:2908-2912`). The options are remembered per task first (`rememberTaskOptionSet`).
- Unknown id gives 404 `{"error":"...","success":false}` (probe). The page logs `data.error`.

## 7 and 8. Submit

- Task submit `POST /api/tasks/{id}/submit` is used when a task is active. The legacy `POST /api/submit` is the fallback when none is (`app.js:1882-1883`). Both are in the contract. The oracle answered the legacy route with 200 in my probe.
- Body is `multipart/form-data` built with `FormData`.
  - `feedback_text` the trimmed text.
  - `selected_options` a JSON array string of option values.
  - `image_<n>` one file per image, `n` is the index after processing.
  - `auto_resubmit` is `"1"` only when the countdown answers with the resubmit prompt alone (`multi_task.js:3724`).
- 30 s timeout. Images still compressing are awaited first (`waitForImageProcessing`).
- The page does not send an empty answer. It shows `status.submitEmpty` when text, options and images are all empty (`app.js:1829-1836`). A countdown with nothing typed sends the configured `resubmit_prompt` instead (`multi_task.js:3560-3573`).
- Fields read. `success` (task route) or `response.ok` (`app.js`), `message`, `error`.
- Samples (probe). 200 `{"message":"Reply sent","success":true}`. Second submit 409 `{"error":"task_already_answered","message":"This question was already answered. Your reply was not sent.","status":"error","success":false}`. Unknown task 404.
- Errors. The body need not be JSON. Only a 2xx that is not JSON is an error (`multi_task.js:3750-3760`). A refusal shows the HTTP class message or `message` (`_showSubmitFailure`, `multi_task.js:3677-3698`). On 404 or 409 the page re-reads the list (`app.js:1962-1968`, `multi_task.js:3822-3828`). A background auto-submit that gets 409 `task_already_answered` stays silent (`:3809-3817`).
- After success the page clears the text, options, images and saved state of that task. If SSE is down it re-reads the list after 200 ms and switches to the next open task (`:3797-3807`).

## 9. `POST /api/tasks/{id}/extend`

- Used only for the typing hold (`multi_task.js:3373`). Body `{"seconds":60,"reason":"typing"}`, JSON. No timeout.
- Preconditions. Remaining at most 15 s, a keystroke within 10 s for the same task, none in flight, at least 6 s since the last request, the task has a timeout above zero (`:3349-3366`). Constants at `:144-149`.
- Fields read. `success`, `code`, `new_remaining_time`, `new_auto_resubmit_timeout`. `extends_used` and `extends_max` are returned (probe) and not read.
- `code === "extends_limit_reached"` blocks further typing extends for that task (`:3385-3388`). The countdown then runs out and submits.
- Sample (probe). 200 `{"extends_max":3,"extends_used":0,"new_auto_resubmit_timeout":150,"new_remaining_time":149,"success":true}`. A bad body gives 400 `{"code":"invalid_seconds","error":"...","success":false}`. The oracle accepted nine typing extends in one burst. A second burst a moment later got 429 from the rate limiter. I did not reach `extends_limit_reached`.
- The page has no button for manual extension in `web_ui.html`. I searched `static/js` for other callers and found none.

## 10. `POST /api/close`

- Called by `closeInterface` (`app.js:1998-2033`). Header `Content-Type: application/json`, no body, 10 s timeout. One call at a time (`_closeRequestInFlight`).
- It stops task polling first (`stopContentPolling`). The page awaits `response.json()` and checks `response.ok`.
- Success shows the "service stopped" card (`renderClosedTerminalState`). Failure shows `status.closeFailed` or `status.closeUIFailed` and reloads the page after 2 s (`refreshPageSafely`).
- The close button is `#close-btn` (`web_ui.html:508`, bound at `app.js:2516`).

## 11 to 16. Settings requests

| Request | Body | Response fields read | Error handling |
| --- | --- | --- | --- |
| `GET /api/get-notification-config` | none | `status`, `config.{enabled, web_enabled, auto_request_permission, sound_enabled, sound_mute, sound_volume, mobile_optimized, mobile_vibrate, bark_enabled, bark_url, bark_device_key, bark_icon, bark_action, bark_url_template}` and 11 Bark options (`bark_level`, `bark_volume`, `bark_sound`, `bark_call`, `bark_group`, `bark_is_archive`, `bark_ttl`, `bark_subtitle`, `bark_image`, `bark_markdown`, `bark_retract`) | on failure falls back to `localStorage["ai-intervention-agent-settings"]` (`:551`) |
| `POST /api/update-notification-config` | camelCase keys of the same settings plus `barkUrl`, `barkUrlTemplate` and the 11 Bark option keys (`barkLevel` and so on) | `status === "success"`, `persisted` | one write at a time, latest snapshot wins (`:612-641`). Failure shows `settings.notificationConfigSaveFailed`. `persisted: false` shows `settings.configNotPersisted` |
| `POST /api/update-feedback-config` | any of `frontend_countdown`, `resubmit_prompt`, `prompt_suffix`, `resubmit_followups`, `resubmit_mode`, `prompt_suffix_presets` | `status`, `message`, `persisted` | edits are merged and sent after 800 ms of quiet (`:2105-2120`). A 400 shows `message`. Sample 400 `{"error":"invalid_value","fields":["frontend_countdown"],"message":"Invalid value for: frontend_countdown","status":"error"}` |
| `POST /api/reset-feedback-config` | none, JSON header | `status`, `message`, `persisted`, `defaults` | without `defaults` it reloads via `get-feedback-prompts` (`:2432`) |
| `POST /api/update-language` | `{"language":"auto"\|"en"\|"zh-CN"\|"zh-TW"}` | `persisted` only | a non-OK status is logged, nothing shown. Sample 200 `{"language":"auto","status":"success"}`. Unsupported value gives 400 `{"message":"...","status":"error"}` |
| `POST /api/test-bark` | `bark_url`, `bark_device_key`, `bark_icon`, `bark_action`, `bark_url_template` and Bark options that `sendOnTest` allows (all but `bark_retract`) | `status`, `message` | shows `message` in a toast. Sample 400 `{"message":"Device Key cannot be empty","status":"error"}`. The page checks for an empty key before it sends |

Notes.

- The three save paths call `_suppressConfigChangedEchoIfAvailable` first. That hides the `config_changed` toast for 5 s so the page does not announce its own save (`multi_task.js:981-989`).
- Bark option rules (`BARK_OPTIONS`, `settings-manager.js:143-170`) clean values before they are sent. The server keeps its own rules. The Rust port must apply the same cleaning in the page.
- `GET /api/get-notification-config` returned 34 keys in the probe. The page reads 25 of them. It ignores `bark_timeout`, `debug`, `macos_native_enabled`, `retry_count`, `retry_delay`, `sound_file`, `system_enabled`, `web_icon`, `web_timeout`.

## 17 to 19. Config file and Bark address checks

| Request | Fields read | Handling |
| --- | --- | --- |
| `GET /api/system/open-config-file/info` | `success`, `editor`, `editor_available`, `system_fallback_available` | 403 disables the button with `settings.openConfigInIdeRemoteBlocked`. Other non-OK statuses disable it with `settings.openConfigInIdeUnavailable` (`:1195-1235`). Sample 200 has also `allowed_paths` and `primary_path`. The page ignores both |
| `POST /api/system/open-config-file` | `success`, `error`, `path`, `editor` | body `{}`. Shows `error` or `settings.openConfigInIdeFailed`. On success writes `path` into `#config-file-path` (`:1279-1310`) |
| `GET /api/system/network-base-url-status` | `success`, `is_loopback`, `effective_base_url`, `suggested_lan_base_url`, `recommendation` | `recommendation === "ok"` shows the ok text. Otherwise a warning with the suggested LAN address. Non-OK hides the row (`:1342-1400`) |

Credentials are `same-origin` on these three. The oracle sample for the status route has `recommendation: "configure_external_base_url"` and `is_loopback: true`.

## 20. `POST /api/system/ios-a2hs-dismiss`

- Fire and forget with `keepalive: true` when the iOS banner is dismissed (`ios_a2hs_hint.js:38-47`). The answer is ignored. Sample 200 `{"success":true}`.

## 21. `GET /api/skills`

- Called by the `/` popup. `cache: "no-store"`, `credentials: "same-origin"`, 5 s abort (`slash-commands.js:155-163`). The base URL comes from `#aiia-config[data-server-url]`. That element does not exist in `web_ui.html`, so the URL is `/api/skills`.
- Fields read. `skills[]` with `insert` (required, no whitespace, no slash), `name`, `description`, `kind` (`command` or `skill`), `source`. At most 2,000 items (`:5-14`, `:55-77`). Sample (probe) `{"skills":[],"status":"success","truncated":false}`.
- Items stay fresh for 60 s. After a failure the page waits 15 s before it asks again (`:6-8`, `:188-195`).

## 22 and 23. Standalone pages

- `sign_in.html`. `POST /api/session` with JSON `{"token": "<text>"}`, `credentials: "same-origin"`, `cache: "no-store"` (`:502-508`). A 2xx reloads the page (`:509-513`). A 429 reads `Retry-After` in seconds and shows a wait text, with 60 as the default (`:514-518`). Any other status shows the wrong-token text. A thrown error shows the network text. A `#token=` fragment in the address is read and removed before the request (`:533-560`).
- `offline.html`. `HEAD /?_offline_ping=1` with `cache: "no-store"` and `redirect: "manual"`, 4 s timeout, every 5 s, also while hidden (`:388-397`, `:478-490`). Any reply counts as recovery. It stores `aiia:offline-recovered-at` and reloads after 600 ms (`:405-410`, `:508`).

## Static and navigation requests

| Path | Who asks | Notes |
| --- | --- | --- |
| `GET /` | browser | The page. `?lang=` is read by `i18n.js:469`. A deep link `?task_id=<id>` (also `taskId` and `tid`) is read by `getDeepLinkedTaskIdFromUrl` (`multi_task.js:731-754`). `buildTaskDeepLink` writes it (`:163-179`). `?aiia_test=1` makes the page show a toast that a Bark test push opened it (`:737-743`). |
| `GET /static/css/<name>?v=` | `<link>` | `main.css`, `prism.css`, `tri-state-panel.css` |
| `GET /static/js/<name>?v=` | `<script>` | Scripts listed in `inventory.md`. `lottie.min.js` is loaded by tag, with `app.js:481` as a lazy fallback |
| `GET /static/js/prism-components/prism-<lang>.min.js?v=` | `code-highlight.js:55-71` | On demand. 32 files. The probe loaded `prism-python.min.js` (2,250 bytes) |
| `GET /static/js/tex-mml-chtml.js` | `mathjax-loader.js:448` | On demand. 205,690 bytes br in the probe. No `?v=` |
| `GET /static/js/input/tex/extensions/*.js`, `output/chtml/fonts/woff-v2/*` | MathJax | Served by Flask's own static route |
| `GET /static/locales/<lang>.json?v=` | `i18n.js:891` | `en.json` at boot. The other languages on demand. `_pseudo/pseudo.json` for the test locale |
| `GET /static/lottie/sprout.json` | `app.js:380` | 79,033 bytes br in the probe |
| `GET /sounds/deng.wav`, `/sounds/<name>.mp3` | `notification-manager.js:20`, `:913` | `fetch` then `decodeAudioData` (`:588-600`), or `new Audio(url)` |
| `GET /icons/*`, `/manifest.webmanifest`, `/favicon.ico` | `<link>` tags and notifications | `web_ui.html:12-39` |
| `GET /offline.html` | service worker | install step (`notification-service-worker.js:28`) |
| `GET /notification-service-worker.js` | `navigator.serviceWorker.register` | `notification-manager.js:189` |

## First-load sequence (Chromium probe, idle server with one prompt)

The oracle in this probe held an initial prompt (`has_content: true`). The prompt has code and math, so the page also loaded Prism Python and MathJax. The order below is the order of the probe list. Order between requests started in the same tick can change from run to run.

| Order | Request | Caller |
| ---: | --- | --- |
| 1 | `GET /static/lottie/sprout.json` | `app.js:380`, from `initHourglassAnimation` at `app.js:2462` |
| 2 | `GET /api/get-notification-config` | `settings-manager.js:501`, from `settingsManager.init` (`app.js:2494`) |
| 3 | `GET /static/locales/en.json?v=` | `i18n.js:891`, from the inline init (`web_ui.html:2408-2432`) |
| 4 | `GET /static/js/tri-state-panel.js?v=` | module import in `tri-state-panel-loader.js:29` |
| 5 | `GET /api/get-feedback-prompts` | one of `multi_task.js:4176` (`DOMContentLoaded`), `settings-manager.js:483`, `multi_task.js:3962` |
| 6 | `GET /api/config` | `app.js:1025` |
| 7 and 8 | two more `GET /api/get-feedback-prompts` | the other two callers above |
| 9 | `GET /api/tasks` | `multi_task.js:3962` through `refreshTasksList` |
| 10 | `GET /static/js/prism-components/prism-python.min.js`, `GET /static/js/tex-mml-chtml.js` | render of the config prompt |
| 11 | `GET /api/system/open-config-file/info`, `GET /api/system/network-base-url-status` | `settings-manager.js:1195`, `:1342` |
| 12 | `GET /api/tasks` | first poll, `multi_task.js:1834` |
| 13 | `GET /api/events` | `multi_task.js:1015` |
| 14 | `GET /api/tasks` | `sse-open` read, `multi_task.js:1037` |

Totals from the probe. 46 requests, 29 scripts, 12 `fetch` calls, 1 `EventSource`.

The port may merge the three `get-feedback-prompts` calls and the three `/api/tasks` calls into fewer requests. The page does not depend on three answers. Merging changes timing, so keep one request of each kind at first load and re-check first-load timing with the parity checklist.

## Routes in the contract that the page does not call

`GET /api/capabilities`, `GET /api/feedback`, `GET /api/health`, `POST /api/lease`, `POST /api/lease/release`, `GET /api/loops`, `POST /api/notify-new-tasks`, `GET /api/system/api-token-info`, `GET /api/system/health`, `GET` and `POST /api/system/log-level`, `GET /api/system/metrics`, `POST /api/system/notifications/test`, `GET /api/system/recent-logs`, `POST /api/system/rotate-api-token`, `GET /api/system/sse-stats`, `POST /api/tasks`, `POST /api/tasks/{id}/close`, `POST /api/tasks/{id}/freeze`, `GET /api/tasks/{id}/images/{n}`, `GET /api/tasks/export`, `GET /api/time`, `POST /api/update`, `GET /apidocs`, `GET /apidocs/`, `GET /fonts/<name>`.

The page never creates tasks. `POST /api/tasks` is for the MCP side and the VS Code extension. The Rust page does not need these.
