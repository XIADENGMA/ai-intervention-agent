# Frontend inventory

This file lists every frontend source in the Python baseline. It is the map for the port. Nothing here changes code.

## How to read this file

- Paths are relative to `src/ai_intervention_agent/` unless they start with `packages/`, `scripts/` or `tests/`.
- Line counts come from `wc -l`. A cite such as `app.js:380` points at the source file, not at a `.min.js` copy.
- "Exports" means a `window.X` assignment or a top-level declaration. All classic scripts share one global scope. Every top-level `function`, `const`, `let` and `class` in them is a global too.
- `tests/test_web_page_script_globals_unique_r756.py` fails if two scripts declare the same top-level name.
- I scanned every file with a throwaway script (`getElementById`, `querySelector`, storage calls, `fetch`, timers, listeners). I then read each file and checked each cite against the source. Ids built from variables are listed as patterns.
- Where code is unclear I say so.

## Scale

- There are 24 hand-written page scripts. They total 18,265 lines. The service worker adds 255 lines.
- Five files hold 12,290 of those lines. `multi_task.js` 4,178, `app.js` 2,534, `settings-manager.js` 2,477, `image-upload.js` 1,686, `notification-manager.js` 1,415.
- Third-party scripts are not counted. They are `marked.js`, `lottie.min.js`, `prism.min.js`, `prism-components/*`, `tex-mml-chtml.js` and the MathJax data under `static/js/input` and `static/js/output`.
- `templates/web_ui.html` has 2,528 lines and 142 element ids. The loaded page has 145 ids.
- `static/css/main.css` has 5,724 lines.
- Chromium 156 against the oracle (idle server, no task) made 46 requests on first load. It moved 556,707 encoded bytes, reached `DOMContentLoaded` in 217 ms and held 640 DOM nodes. The probe counted 678 new properties on `window` after load.

## Load order of `templates/web_ui.html`

Order matters. Deferred classic scripts run in document order and share globals.

| Line | Item | Notes |
| --- | --- | --- |
| 47-63 | inline script | Rewrites host `0.0.0.0` to `127.0.0.1`. |
| 65-82 | inline script | Anti-flash theme. Reads `localStorage["theme-preference"]`, sets `data-theme` on `<html>`. |
| 84-118 | seven `<link rel=preload>` | `prism.css`, `app.js`, `multi_task.js`, `i18n.js`, `state.js`, `marked.js`, `prism.min.js`. |
| 122, 133, 139 | `defer` scripts | `mathjax-loader.js`, `marked.js`, `prism.min.js`. |
| 126-129 | stylesheet | `prism.css`. |
| 143-152 | stylesheets | `main.css`, `tri-state-panel.css`. |
| 2356-2399 | `defer` scripts | `validation-utils`, `theme`, `keyboard-shortcuts`, `dom-security`, `code-highlight` (reads `data-version`), `state`, `multi_task`, `i18n`. |
| 2403-2406 | inline, optional | `window._AIIA_INLINE_LOCALE_LANG` and `window._AIIA_INLINE_LOCALE`. Only when `inline_locale_json` is set. |
| 2408-2432 | inline | `AIIA_CONFIG_LANG`, `AIIA_LOTTIE_JS_URL`, `AIIA_LOCALE_VERSIONS`, `AIIA_IOS_A2HS_DISMISSED`. Then a `DOMContentLoaded` hook that registers the inline locale and calls `AIIA_I18N.init({localeBaseUrl: '/static/locales', lang})`. `lang` is `AIIA_CONFIG_LANG` unless that is `auto`. |
| 2436-2506 | `defer` scripts | `notification-manager`, `settings-manager`, `image-upload`, `lottie.min`, `app`, `feedback_textarea_height`, `feedback_options_dock`, `feedback_char_counter`, `feedback_drafts`, `ios_a2hs_hint`, `feedback_submit_mode`, `keyboard_shortcut_help`, `slash-commands`. |
| 2510-2516 | `importmap` | Maps `@aiia/tri-state-panel` to `/static/js/tri-state-panel.js`. |
| 2517-2521 | `type=module` | `tri-state-panel-loader.js`. |
| 2522-2527 | `defer` script | `tri-state-panel-bootstrap.js`. |

Inline scripts with `defer` run at once, because `defer` has no effect without `src`. The Rust page must keep this order. Config globals come first, then the WASM start.

The Jinja variables the shell needs are listed here.

- `csp_nonce` (33 uses).
- `html_lang`, `html_dir`, `language`, `locale_versions`, `inline_locale_json`, `ios_a2hs_dismissed`.
- `github_url`, `feedback_text_max_bytes` (used at `web_ui.html:829`).
- `version`, `css_version`, `apple_touch_icon_version`.
- 30 `*_version` values for cache busting.

The Python side fills them in `web_ui.py:1250-1413`.

## Hand-written JS, table A (role, exports, links)

Files are in load order. "Uses" lists globals read from other files. I confirmed each entry by reading the use site. The column "Top-level names" counts top-level declarations from my scan.

| File | Lines | Role | Exports | Uses |
| --- | ---: | --- | --- | --- |
| `static/js/mathjax-loader.js` | 458 | MathJax config, lazy loader, math delimiter protect and restore | `window.MathJax` (`:1`), `protectMathDelimiters` (`:78`), `restoreMathDelimiters` (`:388`), `hasMathContent` (`:411`), `loadMathJaxIfNeeded` (`:416`), `_mathJaxLoading`, `_mathJaxLoaded`, `_mathJaxPendingElements`, `_mathJaxTypeset` | the `MathJax` script it loads (`:448`) |
| `static/js/validation-utils.js` | 157 | Image file checks, filename cleanup | `class ValidationUtils` (`:16`), `__vuT` (`:1`) | `AIIA_I18N.t` |
| `static/js/theme.js` | 287 | Theme preference, `data-theme`, toggle button | `const ThemeManager` (`:1`) | `AIIA_I18N` |
| `static/js/keyboard-shortcuts.js` | 327 | Global key bindings | `window.KeyboardShortcuts` (`:318`) | `ThemeManager.toggle` (`:236-240`), `notificationManager`, `closeImageModal` (`:202`), `AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay` (`:264-268`), `AIIA_I18N` |
| `static/js/dom-security.js` | 538 | Safe DOM builders, copy to clipboard, in-page toast, `marked` extensions | `window.DOMSecurity` (`:538`) | `AIIA_I18N`, `marked`, `openImageModal` (`:96-98`), `removeImage` (`:109`) |
| `static/js/code-highlight.js` | 112 | Lazy Prism language loader | none (IIFE, `Prism.plugins.aiiaCodeHighlight` at `:111`) | `Prism`, `document.currentScript` (`:41-45`) |
| `static/js/state.js` | 136 | Three small state machines | `window.AIIAState` (`:131`) | none |
| `static/js/multi_task.js` | 4178 | Tasks, tabs, SSE, polling, countdown, auto-resubmit, typing hold, per-task composer state | 24 `window.*` state names (`:2-142`), `copyTaskIdToClipboard` (`:255`), `window.multiTaskModule` (`:4146`), `refreshTasksList` (`:4167`); 206 top-level names | `fetchWithTimeout`, `_showToast`, `processCodeBlocks`, `processLinks`, `processPromptImages`, `showContentPage` and 8 more from `app.js`; `clearAllImages`, `renderImagePreview`, `selectedImages`, `updateImageCounter`, `waitForImageProcessing` from `image-upload.js`; `notificationManager`; `DOMSecurity`; `marked`; `Prism`; MathJax helpers |
| `static/js/i18n.js` | 1116 | Locale registry, `t()`, plural and select subset, DOM translation, language detection | `window.AIIA_I18N` (`:1047`), `window.fetch` patch (`:1089`), `AIIA_I18N__test` (`:1099`) | `AIIA_LOCALE_VERSIONS` |
| `static/js/notification-manager.js` | 1415 | Web Notification, sound, vibrate, title flash, in-page toast, permission bar | `const notificationManager` (global); 15 top-level names | `showStatus` (typeof-guarded, `:1154`), `DOMSecurity`, `AIIA_I18N` |
| `static/js/settings-manager.js` | 2477 | Settings panel, notification and reply forms, Bark, language, config file, reset | `const settingsManager`, `window.AIIA_CONFIG_LANG` write (`:2186`); 51 top-level names | `showStatus` (`:408`, `:635`, `:639`), `notificationManager`, `DOMSecurity`, `AIIA_I18N` |
| `static/js/image-upload.js` | 1686 | Image add by pick, paste and drop. Compress, preview, modal, object URL lifecycle | 71 top-level names, `window.__aiInterventionAgentDragDropCleanup` (`:1230`), `window.__aiInterventionAgentPasteHandler` (`:1359`) | `showStatus` (`:577`, `:1014`), `hourglassAnimation` (`:960`), `taskImages` (`:219`), `ValidationUtils`, `DOMSecurity` |
| `static/js/app.js` | 2534 | Boot, `config`, `fetchWithTimeout`, Markdown post-processing, Lottie sprout, status toast, submit and close, page lifecycle | 131 top-level names, `let config` (`:79`), `window.__aiiaMarkedSecurityConfigured` (`:93`), `window.__aiiaNotificationSettingsApplied` (`:2500`) | `DOMSecurity`, `multi_task.js` and `image-upload.js` helpers, `notificationManager`, `settingsManager`, `lottie`, `marked`, `Prism`, MathJax helpers |
| `static/js/feedback_textarea_height.js` | 169 | Persist manual textarea height | `window.AIIA_FEEDBACK_TEXTAREA_HEIGHT` (`:156`) | none |
| `static/js/feedback_options_dock.js` | 338 | Options dock height, drag resize, pin | `window.AIIA_FEEDBACK_OPTIONS_DOCK` (`:321`) | none |
| `static/js/feedback_char_counter.js` | 193 | Byte counter for the composer | `window.AIIA_FEEDBACK_CHAR_COUNTER` (`:176`) | `AIIA_I18N` |
| `static/js/feedback_drafts.js` | 337 | Draft storage with TTL and cap | `window.AIIA_FEEDBACK_DRAFTS` (`:314`) | `taskTextareaContents` (`:142`, `:234`) |
| `static/js/ios_a2hs_hint.js` | 276 | iOS add-to-home-screen banner | `window.__iosA2hsInternal` (`:262`), `AIIA_IOS_A2HS_DISMISSED` (`:54`) | `AIIA_I18N` |
| `static/js/feedback_submit_mode.js` | 174 | Submit mode select, Enter key behavior | `window.AIIA_FEEDBACK_SUBMIT_MODE` (`:158`) | none |
| `static/js/keyboard_shortcut_help.js` | 388 | `?` help overlay | `window.AIIA_KEYBOARD_SHORTCUT_HELP` (`:369`) | `AIIA_I18N`. It has its own inert helpers (`:208`, `:221`). |
| `static/js/slash-commands.js` | 623 | `/` command popup in the composer | `window.AIIASlashCommands` (`:621`) | `AIIA_I18N` (fallback text if absent) |
| `static/js/tri-state-panel.js` | 126 | ES module with `TriStatePanelController` | `export class`, `VERSION` | none |
| `static/js/tri-state-panel-loader.js` | 39 | ES module loader, sets globals and events | `window.AIIA_TRI_STATE_PANEL` (`:6`), `AIIA_TRI_STATE_PANEL_FAILURE` (`:17`) | dynamic `import()` (`:29`) |
| `static/js/tri-state-panel-bootstrap.js` | 181 | Mounts the panel into `#aiia-tri-state-panel` | none | `AIIAState`, `AIIA_TRI_STATE_PANEL`, `AIIA_I18N` |
| `static/js/notification-service-worker.js` | 255 | Offline page and static cache. Notification click | none (worker scope) | none |

Note on globals. `multi_task.js` declares `window.currentTasks`, `window.activeTaskId`, `window.taskCountdowns`, `window.taskImages` and 20 more at `:2-142`. Other files read them as bare names. A Rust port needs one shared state struct for these.

## Hand-written JS, table B (DOM and network)

Cites for endpoints point at the line that holds the URL string.

| File | DOM ids and classes touched | HTTP endpoints |
| --- | --- | --- |
| `mathjax-loader.js` | `.tex2jax_process` (`:53`, `:423`), `tex2jax_ignore` (`:428`) | script `/static/js/tex-mml-chtml.js` (`:448`) |
| `theme.js` | `.theme-toggle-btn` (`:146`), `is-auto`, `is-light` (`:159-160`), `data-theme`, `data-theme-bound` | none |
| `keyboard-shortcuts.js` | `#image-modal` (`:200`), `#submit-btn` (`:218`), `#settings-btn` (`:232`), `.task-tab:not(.hidden)` (`:246`) | none |
| `dom-security.js` | creates `in-page-notification` (+ `-content`, `-title`, `-message`, `-close`), `image-preview-item`, `image-loading`, `loading-spinner`, `image-preview-thumbnail`, `-remove`, `-info`, `copy-button`, `aiia-plain-prompt`. Toggles `copied` and `error` (`:216-221`) | none |
| `multi_task.js` | `#feedback-text`, `#options-container`, `#image-previews`, `#unsent-text-bar` (`:691`), `#unsent-text-preview`, `#unsent-text-restore-btn`, `#unsent-text-dismiss-btn`, `#config-file-path` (`:822`), `#sse-status-indicator` (`:942`), `#content-container`, `#no-content-container` (`:2264-2265`), `#task-tabs`, `#task-tabs-container`, `#description`, `#separator`, `#new-task-hint` (`:3870`), `#countdown-<taskId>` (`:2838`, `:3227`). Classes `task-tab`, `task-tab-text`, `task-tab-iter`, `task-tab-enter`, `task-tab-exit`, `countdown-ring`, `.countdown-number`, `option-item`, `copy-flash-ok`, `copy-flash-err`, `.sse-status-label`. Attributes `data-task-id`, `data-copyable-task-id`, `data-sse-state` (`:944`) | `GET /api/get-feedback-prompts` (`:811`), `GET /api/events` (`:1010`, `new EventSource` at `:1015`), `GET /api/tasks` (`:1723`), `POST /api/tasks/{id}/activate` (`:2776`), `GET /api/tasks/{id}` (`:2894`), `POST /api/tasks/{id}/extend` (`:3373`), `POST /api/tasks/{id}/submit` (`:3742`) |
| `i18n.js` | attributes `data-i18n`, `-html`, `-title`, `-placeholder`, `-alt`, `-aria-label`, `-value` (`:797-820`) | `GET /static/locales/<lang>.json?v=` (`:891`). The patched `fetch` adds a language header to same-origin `/api/` calls (`:1057-1089`) |
| `notification-manager.js` | `.in-page-notification-title`, `-message`, `-close` (`:1253-1255`) | `/sounds/deng.wav` (`:20`), `/sounds/<name>.mp3` (`:913`), `/icons/icon-192.png` (`:111`), registers `/notification-service-worker.js` (`:189`) |
| `settings-manager.js` | 26 literal ids, among them `settings-panel`, `settings-btn`, `settings-close-btn`, `reset-settings-btn`, `language-select`, `bark-*`, `custom-sound-*`, `feedback-countdown`, `feedback-resubmit-prompt`, `feedback-resubmit-mode`, `feedback-prompt-suffix`, `open-config-file-*`, `config-file-path`. Classes `prompt-row*`, `prompt-field*`, `setting-input`, `is-ok`, `is-error`, `is-success`, `is-warning`, `hidden` | `GET /api/get-notification-config` (`:501`), `POST /api/update-notification-config` (`:646`), `GET /api/system/open-config-file/info` (`:1195`), `POST /api/system/open-config-file` (`:1279`), `GET /api/system/network-base-url-status` (`:1342`), `POST /api/test-bark` (`:1702`), `GET /api/get-feedback-prompts` (`:1739`), `POST /api/update-language` (`:2267`), `POST /api/update-feedback-config` (`:2352`), `POST /api/reset-feedback-config` (`:2413`) |
| `image-upload.js` | `#image-previews`, `#image-count`, `#image-preview-container`, `#feedback-text`, `#drag-overlay`, `#file-upload-input`, `#upload-image-btn`, `#image-modal`, `#modal-image`, `#modal-info`, `#clear-all-images-btn`, `#hourglass-lottie` (`:968`), `#preview-<id>`, `.image-modal-close`. Classes `hidden`, `show`, `visible`, `textarea-drag-over`, `image-preview-item` | none |
| `app.js` | `#hourglass-lottie`, `#description`, `#options-container`, `#separator`, `#task-tabs-container`, `#submit-btn`, `#insert-code-btn`, `#feedback-text`, `#no-content-container`, `#status-message`, `#_aiia-toast`, `#code-paste-panel`, `#code-paste-textarea`, `#code-paste-hint`, `#no-content-buttons`, `#sse-status-indicator`, `#upload-image-btn`. Classes `code-block-container`, `code-toolbar`, `language-label`, `no-content-mode`, `option-item`, `selected`, `status-message status-<type>` | `GET /api/config` (`:1025`), `POST /api/tasks/{id}/submit` (`:1882`), `POST /api/submit` (`:1883`), `POST /api/close` (`:2007`), `GET /static/lottie/sprout.json` (`:156`, fetched at `:380`), script `/static/js/lottie.min.js` (`:481`) |
| `feedback_textarea_height.js` | `#feedback-text` (`:9`) | none |
| `feedback_options_dock.js` | `#options-container`, `#options-resize-handle`, `#options-dock`, `#options-pin-btn` (`:15-18`), `is-dragging`, CSS variables `--aiia-options-height`, `--aiia-options-reserve` (`:13-14`) | none |
| `feedback_char_counter.js` | `#feedback-text` (`:4`), `#feedback-char-counter` (`:5`), `data-max-bytes` (`:15`) | none |
| `feedback_drafts.js` | `#feedback-text` (`:6`) | none |
| `ios_a2hs_hint.js` | creates `ios-a2hs-banner` and `__content`, `__icon`, `__text`, `__title`, `__desc`, `__dismiss`; toggles `ios-a2hs-banner--visible` | `POST /api/system/ios-a2hs-dismiss` (`:41`) |
| `feedback_submit_mode.js` | `#feedback-text` (`:8`), `#submit-btn` (`:9`), `#feedback-submit-mode-select` (`:121`) | none |
| `keyboard_shortcut_help.js` | creates `aiia-kshelp-overlay`, `-card`, `-title`, `-subtitle`, `-rows`, `-row`, `-keys`, `-key`, `-plus`, `-label`, `-hint`. Reads `.container` (`:222`) | none |
| `slash-commands.js` | any `<textarea data-aiia-slash-commands>` (`:4`), `#aiia-config` `data-server-url` (`:148-149`), creates `aiia-slash-popup`, `-item`, `-head`, `-token`, `-label`, `-kind`, `-desc`. `web_ui.html:819` sets the attribute on `#feedback-text`. No `#aiia-config` element exists in the page, so the base URL is empty | `GET /api/skills` (`:5`, `fetch` at `:159`, 5 s abort at `:156`) |
| `tri-state-panel*.js` | `#aiia-tri-state-panel`, `[data-tsp-action]` (`tri-state-panel.js:92-94`) | none |
| `notification-service-worker.js` | none (worker) | `/offline.html` (`:6`, fetched at `:28`), same-origin GET of static paths (`:79-103`) |
| `state.js`, `validation-utils.js` | none | none |
| `code-highlight.js` | none | `/static/js/prism-components/prism-<lang>.min.js` (base at `:45`, script tag built in `addScript` at `:55-71`) |

## Hand-written JS, table C (storage, timers, browser APIs)

| File | Storage keys | Timers | Browser APIs and events |
| --- | --- | --- | --- |
| `theme.js` | `localStorage["theme-preference"]` (`:4`, read `:101`, write `:93`) | none | `matchMedia` (`:27`), `storage` event (`:193`), `CustomEvent("theme-changed")` (`:72`), `aiia:langchange` listener (`:208`) |
| `i18n.js` | reads `localStorage["aiia_i18n_lang"]` (`:478`), writes `["aiia-page-language"]` (`:548`) | none | `Intl.PluralRules` (`:36-67`), `fetch` patch, `URLSearchParams` (`?lang=`, `:469`) |
| `dom-security.js` | none | 1 `setTimeout` (`:218`) | `navigator.clipboard` (`:128`), `getSelection` (`:142`), `execCommand` (`:161`) |
| `mathjax-loader.js` | none | none | dynamic `<script>` insert |
| `code-highlight.js` | none | none | dynamic `<script>` insert with nonce |
| `keyboard-shortcuts.js` | none | none | `keydown` on `document` (`:159`) |
| `keyboard_shortcut_help.js` | none | none | `inert` (`:211-216`), `keydown` (`:277`, `:366`) |
| `slash-commands.js` | none | abort timer (`:156`) | `AbortController` (`:155`), `visualViewport` (`:283-329`), `setSelectionRange` (`:436`), `execCommand` (`:440`) |
| `feedback_char_counter.js` | none | none | `Intl.NumberFormat` (`:21-23`), `input` listener (`:163`) |
| `feedback_drafts.js` | `localStorage["aiia.feedbackDrafts.v1"]` (`:4`), probe write (`:24`) | debounce `setTimeout` (`:205`), `setInterval` (`:244`) | `visibilitychange` (`:283`), `pagehide` (`:289`) |
| `feedback_options_dock.js` | `localStorage["aiia.feedbackOptionsHeight.v1"]` (`:4`), `["aiia.feedbackOptionsPinned.v1"]` (`:5`) | none | `ResizeObserver` (`:284`), pointer events with capture (`:275-279`) |
| `feedback_submit_mode.js` | `localStorage["aiia.submitMode.v1"]` (`:4`), probe write (`:16`) | none | `keydown` (`:104`), `change` (`:137`) |
| `feedback_textarea_height.js` | `localStorage["aiia.feedbackTextareaHeight.v1"]` (`:4`) | debounce `setTimeout` (`:109`) | `ResizeObserver` (`:128`), `mouseup` (`:136`), `touchend` (`:137`) |
| `ios_a2hs_hint.js` | `localStorage["aiia.iosA2hsDismissed.v1"]` (`:4`), probe write (`:12`) | `setTimeout` (`:148`, `:241`), `requestAnimationFrame` (`:145`) | `matchMedia` (`:93-94`) |
| `notification-manager.js` | `localStorage["aiia.notif.customSound.v1"]` (`CUSTOM_SOUND_LS_KEY`, `:444`), `["ai-intervention-fallback-events"]` (`:1406`) | `setTimeout` at `:432`, `:748`, `:862`, `:1288`, `:1309`, `:1315`. `setInterval` at `:1193` (title flash) | `Notification` (`:86`, `:303`, `:745`), `serviceWorker.register` (`:189`), `registration.showNotification` (`:718`), `AudioContext` (`:334-341`), `new Audio` (`:912`), `FileReader.readAsDataURL` (`:528-531`, custom sound upload), `navigator.vibrate` (`:762`), `userActivation` (`:288`), `CustomEvent("notification-permission-changed")` (`:312`) |
| `settings-manager.js` | `localStorage[this.storageKey]` (`:551`, `:570`) | `setTimeout` at `:1441`, `:1487`, `:2114` | `inert` (`:1539-1544`), `keydown` (`:1562`), listens to `notification-permission-changed` (`:1071`) and `aiia:langchange` (`:1016`), dispatches `aiia:langchange` (`:2206`) |
| `image-upload.js` | none | `setTimeout` at `:46`, `:55`, `:650`, `:947`, `:1056`, `:1146`. `setInterval` at `:255` (object URL cleanup) | `createImageBitmap` (`:321`), `canvas.toBlob` (`:484`), `URL.createObjectURL` (`:148`), `paste` on `document` (`:1360`), drag events (`:1099-1228`), `pageshow` (`:288`), `pagehide` (`:980`). `FileReader` is only probed in a capability check (`:1617`) |
| `multi_task.js` | `sessionStorage["aiia.signInReloadAt"]` (`:1642`), `["aiia:seen-task-ids"]` (`:2027`), `["aiia:offline-recovered-at"]` (`:2075`) | 20 `setTimeout` (`:213`, `:800`, `:1171` SSE reconnect, `:1291` SSE debounce, `:1396` election, `:1711`, `:1738`, `:1832` poll, `:2069`, `:2133`, `:2411`, `:2452`, `:2751`, `:2812`, `:2830`, `:3798`, `:3818`, `:3920`). `setInterval` at `:1388` leader heartbeat, `:1491` watchdog, `:1957` health check, `:3319` countdown tick | `EventSource` (`:1015`), `BroadcastChannel` (`:1223`), `AbortController` (`:1695`), `visibilitychange` (`:1873`, `:3277`), `beforeunload` (`:1883`), `online` (`:1893`), `pageshow` (`:1907`), `setSelectionRange` (`:709`) |
| `app.js` | none | `setTimeout` at `:53`, `:596`, `:1229`, `:1257`, `:1326`, `:1354`, `:1573`, `:2031`, `:2480` | `AbortController` (`:48`), `ResizeObserver` (`:423`), `navigator.clipboard` (`:1362`), `inert` (`:1681`), `error` and `unhandledrejection` listeners (`:16-19`), `pageshow`, `pagehide`, `visibilitychange`, `blur`, `focus` (`:274-312`), `theme-changed` (`:589`) |
| `state.js`, `validation-utils.js`, `tri-state-panel.js`, `tri-state-panel-bootstrap.js` | none | none | none, except `tri-state-panel-bootstrap.js` waits for `DOMContentLoaded` (`:177`) |
| `notification-service-worker.js` | Cache Storage `aiia-static-v2` (`:1`), `aiia-offline-v7` (`:5`) | none | `caches`, `clients`, `skipWaiting`, events `install`, `activate`, `fetch`, `notificationclick` |

Cookies. No JS file reads or writes a cookie. The probe saw an empty `document.cookie`. The session cookie, when auth is on, is set by the server.

Not used anywhere in the page scripts. `IntersectionObserver`, `MutationObserver`, `Worker`, `WebSocket`, `contenteditable`. I checked with `rg` across `static/js`.

## Third-party scripts

| File | Size raw / br | Version | How the page uses it |
| --- | --- | --- | --- |
| `static/js/marked.js` | 47,956 / 13,301 | marked `^18.1.1` (root `package.json:40`) | `marked.parse` and `marked.use` with page extensions (`app.js:96-152`, `multi_task.js:264-314`) |
| `static/js/lottie.min.js` | 305,543 / 63,677 | lottie-web 5.12.2 (string in file) | canvas renderer for `sprout.json` (`app.js:156-480`) |
| `static/js/prism.min.js` | 24,821 / 7,302 | prismjs `^1.30.0` (root `package.json:41`) | `Prism.highlightElement`, hooks in `code-highlight.js:95-109` |
| `static/js/prism-components/*.min.js` | 32 files, 120 KB br in total | same | one file per language, loaded on demand |
| `static/js/tex-mml-chtml.js` | 1,173,008 / 204,579 | MathJax 3.2.2 (`VERSION` string) | lazy. `typesetPromise` on `.tex2jax_process` |
| `static/js/input/tex/extensions/` | 12 files | MathJax 3.2.2 | `action`, `amscd`, `boldsymbol`, `braket`, `bussproofs`, `cancel`, `color`, `enclose`, `extpfeil`, `mhchem`, `unicode`, `verb` |
| `static/js/output/chtml/fonts/woff-v2/` | 22 files, 328,684 B | MathJax 3.2.2 | CHTML web fonts |

Nested paths under `/static/` (MathJax fonts, TeX extensions, `static/locales/_pseudo/`) are served by Flask's own static endpoint, not by the routes in `web_ui_routes/static.py` (`:570-580`).

## Stylesheets

| File | Lines | Min / min br | Role |
| --- | ---: | --- | --- |
| `static/css/main.css` | 5,724 | 93,284 / 13,801 | All page styles. Dark is the default. `[data-theme="light"]` overrides. Media queries |
| `static/css/prism.css` | 123 | 1,396 / 515 | Token colors |
| `static/css/tri-state-panel.css` | 137 | 2,846 / 639 | Tri-state panel |

Facts about `main.css`.

- The `.feedback-textarea` block is at `:2505-2540`. It sets `resize: vertical` at `:2520`.
- Light theme overrides use `[data-theme="light"]` (for example `:4564`, `:4587`, `:4912`).
- The probe saw `main.css` at 14,905 bytes br on the wire. That is larger than `main.min.css.br` on disk (13,801). I did not find out why the oracle served that copy.
- The Rust page keeps class names and ids unchanged, so this file is reused as is.
- `scripts/check_css_quote_consistency.py` and `scripts/check_brand_color_consistency.py` guard it.

## Other page assets

| Path | Notes |
| --- | --- |
| `static/lottie/sprout.json` | 445,285 B, br 77,937. Used. `architecture.md` lists its feature set. |
| `static/lottie/hourglass.json` | 26,518 B. No script loads it. The container id `hourglass-lottie` is a leftover name. |
| `static/locales/en.json`, `zh-CN.json`, `zh-TW.json` | 356, 356 and 359 string leaves, 10 top-level groups (`page`, `feedback`, `settings`, `status`, `validation`, `env`, `notify`, `theme`, `shortcuts`, `aiia`). `zh-TW.json` adds a `_meta` group. 28 values hold `{{name}}` placeholders. Sizes 23,478, 23,083, 23,488 B |
| `static/locales/_pseudo/pseudo.json` | 356 leaves, 47,942 B. Test locale from `scripts/gen_pseudo_locale.py` |
| `icons/manifest.webmanifest` | served at `/manifest.webmanifest` (`web_ui_routes/static.py:304-326`) |
| `icons/*`, `sounds/*` | served at `/icons/<name>` (`:266`) and `/sounds/<name>` (`:350`) |

The brief says five JSON files in `static/lottie/`. The tree has two.

## Templates

| File | Lines | Notes |
| --- | ---: | --- |
| `templates/web_ui.html` | 2,528 | Main page. 142 ids. Four inline blocks and an importmap. The settings panel starts at line 912. |
| `templates/offline.html` | 557 | Own message table. `HEAD /?_offline_ping=1` every 5 s with a 4 s timeout (`:388-396`, `:488`). Reloads 600 ms after a reply (`:508`). Writes `sessionStorage["aiia:offline-recovered-at"]` (`:407`). Cannot use WASM. |
| `templates/sign_in.html` | 565 | `POST /api/session` (`:502`), reads `Retry-After` (`:515`), reads a `#token=` hash (`:533-539`). Cannot use WASM. |
| `templates/not_found.html` | 233 | Language from `localStorage["aiia-page-language"]` (`:188`) or `navigator.language` (`:196`). |

The three standalone pages read `localStorage["aiia-page-language"]` and `localStorage["theme-preference"]`. They carry their own text so they work with no page scripts.

## Service worker, manifest and serving rules

- `/notification-service-worker.js` is served with `Cache-Control: no-cache, no-store, must-revalidate` and `Service-Worker-Allowed: /` (`web_ui_routes/static.py:481-490`).
- Constants are at `notification-service-worker.js:1-20`. The caches are `aiia-static-v2` and `aiia-offline-v7`. The entry cap is 200.
- Install fetches `/offline.html` with `cache: 'reload'` into the offline cache, then `skipWaiting` (`:22-45`).
- Activate deletes older `aiia-static-*` and `aiia-offline-*` caches, then `clients.claim` (`:47-77`).
- The fetch handler skips non-GET, cross-origin and `text/event-stream` requests (`:82-93`).
- Navigations go to the network. On failure they return the cached offline page, or an empty 503 with `X-AIIA-SW-Offline: 1` (`:95-98`, `:105-120`, `:193-199`).
- Paths under `/static/css`, `/static/js`, `/static/lottie`, `/static/locales`, `/static/images`, `/icons`, `/sounds`, `/fonts` and `/manifest.webmanifest` are cache-first with a background refresh (`:10-20`, `:122-161`). Only `200` `basic` or `default` responses are stored (`:172-191`). The cache keeps the newest 200 entries (`:201-216`).
- `notificationclick` focuses a window with the same pathname or opens one (`:218-255`).
- Static route rules to reproduce in Rust (`web_ui_routes/static.py`).
  - `.min.js` and `.min.css` are preferred when present and fresh (`:385-480`). A copy more than 10 s older than its source is stale (`:105-121`).
  - `.br` then `.gz` are chosen by `Accept-Encoding` (`:43-200`). `Vary: Accept-Encoding` is set (`:190-192`).
  - With `?v=` the header is `public, max-age=31536000, immutable`. Without it, `max-age=86400` (`:426-430`, `:473-477`, `:511-515`).
  - `/offline.html` is `max-age=600` (`:346`). `/manifest.webmanifest` is `max-age=3600` (`:326`).
  - `/favicon.ico` is `no-cache` (`:565`).
  - Static assets are exempt from the default rate limit of 10 per second (`:570-580`).
- `scripts/precompress_static.py` writes the `.br` and `.gz` copies. `scripts/minify_assets.py` writes `.min.js` and `.min.css`.

## `packages/vscode/`

The VS Code extension keeps its own webview. It copies some Web UI files. I compared them with `shasum -a 256`.

| Web UI file | Extension file | Result |
| --- | --- | --- |
| `static/js/code-highlight.js` | `code-highlight.js` | identical |
| `static/js/slash-commands.js` | `slash-commands.js` | identical |
| `static/js/state.js` | `webview-state.js` | identical |
| `static/js/tri-state-panel.js`, `-loader.js`, `-bootstrap.js` | same names | identical |
| `static/css/tri-state-panel.css` | `tri-state-panel.css` | identical |
| `static/js/marked.js` | `marked.min.js` | identical |
| `static/js/lottie.min.js`, `prism.min.js` | same names | identical |
| `static/lottie/sprout.json` | `lottie/sprout.json` | identical |
| `static/css/prism.min.css` | `prism.min.css` | identical |
| `static/js/i18n.js` | `i18n.js` | differs |
| `static/locales/*.json` | `locales/*.json` | differ |
| `static/js/tex-mml-chtml.js` | `mathjax/tex-mml-svg.js` | different build (SVG output) |

Extension-only files.

- Webview JS. `webview-ui.js` 7,303 lines, `webview-settings-ui.js` 1,936, `webview-helpers.js` 480, `webview-notify-core.js` 294, `prism-bootstrap.js` 14.
- Host TypeScript. `webview.ts` 2,500, `extension.ts` 1,156, plus `lang.ts`, `net-utils.ts`, `notification-center.ts`, `notification-models.ts`, `notification-providers.ts`, `sse-parser.ts`, `server-url.ts`, `message-format.ts`, `logger.ts`, `applescript-executor.ts`.
- CSS. `webview.css` 2,415 lines.
- Tests. `packages/vscode/test/*.js`, 23 files, 6,464 lines. These are the only JS test files in the repository.

Impact for the port. The extension stays as it is. The identical files stay in the extension. Tests that compare the two copies (`tests/test_tri_state_panel_parity.py`, `tests/test_i18n_retranslate_vscode_parity.py`) need a new source of truth once the Web UI copy goes away. 246 test files mention `packages/vscode`. This is an open question for the lead.

## Build, check and generation scripts (frontend only)

| Script | Lines | Role |
| --- | ---: | --- |
| `scripts/minify_assets.py` | 207 | Writes `.min.js` and `.min.css` under `static/` |
| `scripts/precompress_static.py` | 423 | Writes `.br` and `.gz` next to static files |
| `scripts/check_css_quote_consistency.py` | 159 | Quote style drift in CSS |
| `scripts/check_brand_color_consistency.py` | 244 | Hard-coded brand color in CSS |
| `scripts/check_i18n_js_no_cjk.py` | 165 | No CJK literals in JS |
| `scripts/check_i18n_ts_no_cjk.py` | 123 | No CJK literals in extension TypeScript |
| `scripts/check_i18n_html_coverage.py` | 125 | No hard-coded CJK in templates |
| `scripts/check_i18n_locale_parity.py` | 132 | Locale files share keys and placeholders |
| `scripts/check_i18n_locale_shape.py` | 218 | Locale JSON is an object tree with string leaves |
| `scripts/check_i18n_orphan_keys.py` | 239 | Keys no code uses |
| `scripts/check_i18n_param_signatures.py` | 363 | `t('key', {...})` arguments against placeholders |
| `scripts/check_i18n_duplicate_values.py` | 156 | Same value under several keys |
| `scripts/check_locales.py` | 201 | Web UI and extension key sets |
| `scripts/gen_i18n_types.py` | 130 | `i18n-keys.d.ts` for the extension |
| `scripts/gen_pseudo_locale.py` | 287 | Pseudo locale |
| `scripts/gen_zhtw_from_zhcn.py` | 1,002 | Derive `zh-TW.json` from `zh-CN.json` |
| `scripts/generate_pwa_icons.py` | 498 | PWA PNG and ICO from SVG |
| `scripts/js_source_scan.py` | 316 | Lexer scan used by the i18n checks |
| `scripts/red_team_i18n_runtime.mjs` | 643 | Runtime i18n fuzz in Node |
| `scripts/perf_e2e_bench.py`, `perf_gate.py`, `perf_report.py` | 612, 388, 205 | Cold start and hot path timing |
| `scripts/package_vscode_vsix.mjs`, `run_vscode_host_tests.mjs`, `bench_vscode_webview_retain.mjs` | 310, 199, 148 | Extension packaging and tests |

The i18n checks read JS and HTML sources. After the port they must read Rust sources and the generated HTML, or they stop being meaningful.

## Tests that cover the frontend

- No `*.test.js` exists outside `packages/vscode/test/`.
- `tests/` holds 1,156 Python files.
  - 194 mention `static/js`, `static/css`, `static/locales`, `static/lottie`, `templates/`, `web_ui.html`, `offline.html` or `main.css`.
  - 227 call `node` (pattern `shutil.which("node")`, `["node"` or `"node",`).
  - 6 use jsdom. They are `test_closed_card_goes_away_when_the_service_is_back.py`, `test_i18n_icu_plural.py`, `test_slash_commands_js_r722.py`, `test_sse_last_event_id_r41.py`, `test_sw_static_cache_r21_2.py` and `test_tasks_health_check_lifecycle_r123.py`.
  - None mention Playwright, Selenium or Puppeteer.
- Most tests read the JS or CSS text and assert on it (regex, order of lines). They do not run a browser.
- Test files that name one source, by `rg -l`.

| Source | Test files |
| --- | ---: |
| `app.js` | 110 |
| `multi_task.js` | 106 |
| `web_ui.html` | 90 |
| `main.css` | 78 |
| `settings-manager.js` | 60 |
| `i18n.js` | 47 |
| `notification-manager.js` | 36 |
| `image-upload.js` | 32 |
| `notification-service-worker.js` | 17 |
| `dom-security.js` | 16 |
| `tri-state-panel` | 15 |
| `keyboard-shortcuts.js` | 14 |
| `offline.html` | 13 |

After the port these tests lose their input. `parity-checklist.md` replaces them with browser checks.

## What the port must cover

| Group | Files | Lines |
| --- | --- | ---: |
| Task engine | `multi_task.js` | 4,178 |
| Page shell and Markdown | `app.js`, `dom-security.js`, `mathjax-loader.js`, `code-highlight.js` | 3,642 |
| Settings | `settings-manager.js` | 2,477 |
| Images | `image-upload.js`, `validation-utils.js` | 1,843 |
| Notifications | `notification-manager.js`, `notification-service-worker.js` | 1,670 |
| i18n | `i18n.js` | 1,116 |
| Composer helpers | five `feedback_*.js`, `slash-commands.js`, `keyboard-shortcuts.js`, `keyboard_shortcut_help.js` | 2,549 |
| Small shell modules | `theme.js`, `state.js`, `ios_a2hs_hint.js`, three `tri-state-panel*.js` | 1,045 |

The groups sum to 18,520 lines. They feed the slice plan in `slices.md`.
