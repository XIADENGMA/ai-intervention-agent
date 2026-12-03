# API map: ui-foundation (slice S1)

JavaScript sources of S1 (`slices.md` section 2): `i18n.js` (all), `validation-utils.js` (all), `dom-security.js:1-309`, `app.js:1-95`, `:1023-1340`, `:2277-2313`, `:2460-2534`, `multi_task.js:1-152`.
Rust: `aiia-types::page`, `aiia-ui-core::{lang, status}`, `aiia-ui-web::*`, `aiia-ui::*`, `xtask`.

The brief for F5 limits S1 to the frame, the status line, the toast and the language switch. The Notes column says what each row is:

- **ported**: the behavior is copied and checked against the old script.
- **handle**: a type or field that later slices fill.
- **later (Sx)**: not ported in F5. The owner is named.
- **dropped**: no Rust twin, with the reason.

## How a slice plugs in

| Need | Rust |
| --- | --- |
| Start code with the page | One `Init { name, run }` line in `aiia_ui::registry::INITS`. `run` is `fn(&AppCtx)`. |
| State and services | `AppCtx` (signals), `AppCtx::{http, local, session, clock, scheduler, spawner, els}` (services). |
| Call another slice | `ctx.seams().<slot>`. Every slot holds a recording double until its slice fills it. |
| Keep a listener or timer alive | `ctx.keep(guard)`. Teardown drops it. |
| Test without a browser | `AppCtx::for_tests()` gives the context and `Handles` (`http`, `scheduler`, `clock`, `spawner`) with `settle()` and `advance(ms)`. |

## i18n.js

The runtime half is replayed against the old script: `registerLocale`, `t`, `loadLocale`, `ensureDefaultLocale`, `init`, `translateDOM` and the language half of `_handleLanguageSelectChange`. The recorder `tools/golden/js/ui_i18n_runtime.mjs` loads the real `i18n.js` and `settings-manager.js` in a vm with a `fetch` that can hold an answer. It records 260 table cases and 270 load, init and switch flows, with a snapshot of everything the page shows after each step (`contract/vectors/ui_i18n_runtime.json.gz`). `crates/aiia-ui/tests/vectors_ui_i18n_runtime.rs` makes the same steps against `I18n` with the fake page and the routed `Http` double.

| JS | Rust | Notes |
| --- | --- | --- |
| `DEFAULT_LANG` | `aiia_ui_core::lang::Lang::DEFAULT` | ported |
| `normalizeLang` | `lang::normalize(&str) -> Lang` | ported. Recorded from `i18n.js` in `contract/vectors/ui_lang.json`. |
| `langToDir` | `Lang::dir` | ported |
| `detectLang` | `lang::detect(&Hints)`, `I18n::detect()` | ported. Order: query `lang`, `localStorage['aiia_i18n_lang']`, `window.__AIIA_I18N_LANG`, `navigator.language`. |
| `registerLocale` | `I18n::register_locale(&str, Value)` | ported. Empty names and data that is not an object or an array are ignored. |
| `setLang` | `I18n::set_lang(&str) -> Lang` | ported. Writes `<html lang dir>`, `ctx.lang` and `localStorage['aiia-page-language']`. |
| `getLang` | `I18n::lang`, the signal `AppCtx.lang` | ported |
| `getAvailableLangs` | `I18n::available` | ported |
| `_resolvePath` | `Lookup::get` (`Translator::text_in`) | ported for dotted keys, array indices and the blocked names. The first catalog, `FlatCatalog`, was deleted in `ui-join-1`. |
| `t(key, params)` | `I18n::{t, t_args}`, the seam `Translate` | ported. Falls back to English, then to the key. Starts the English fetch only while another language is on screen. |
| `_renderIcu`, `_compileIcuTemplate`, `_findIcuBlock`, `_parseIcuOptions`, `_selectPluralOption`, `_selectSelectOption`, `_replaceHashAtDepth0`, `_interpolateMustache`, `_icuEscapeApostrophes`, `_icuUnescapePua`, `_puaFor`, `_PUA_*`, `_FSI`, `_PDI`, `_ICU_COMPILE_LRU_MAX`, `_icuCompileCache` | `Lookup::render(lang, raw, args)` | later (ui-composer, `aiia-ui-core::i18n`). The stopgap returns the raw text. |
| `_touchLru`, `_getPluralRules`, `_getPluralRulesOrdinal`, `_stableStringify*`, `_shapeSignature`, `_intlKey`, `_getIntl`, `_getNumberFormat`, `_formatNumber`, `_INTL_LRU_MAX`, `_PLURAL_LRU_MAX`, the caches | none | later (ui-composer). The browser's `Intl` is reached through `js_sys` there. |
| `formatNumber`, `formatDate`, `formatRelativeTime`, `formatRelativeFromNow`, `formatList`, `_toDate`, `wrapBidi` | none | later (ui-composer). `dom-security.js` and `image-upload.js` call `formatNumber`. |
| `setMissingKeyHandler`, `setStrict`, `getMissingKeyStats`, `resetMissingKeyStats`, `_reportMissing`, `_reportNonString`, `_missingKeyStats`, `_nonStringHits` | none | dropped for now. They only reach the console of the old page, and only for a key that names a table node. The Rust page returns the key and says nothing. ui-composer may add counters. |
| `_localeBaseUrl`, `_localeVersionFor`, `_appendLocaleVersion`, `_localeUrlFor` | `lang::{locale_path, locale_url, encode_uri_component}`, `I18n::locale_url_of` | ported. `?v=` takes `encodeURIComponent` of the version. `pseudo` lives at `/_pseudo/pseudo.json`. |
| `loadLocale`, `_pendingLoads` | `I18n::load_locale(Lang) -> LoadFuture` | ported. Loads of one language share one future. A failed load gives `false`. |
| `ensureDefaultLocale`, `_defaultPromise` | `I18n::ensure_default_locale` | ported. The result is kept for good, so a failed English load is never retried. |
| `init(options)` | `I18n::init(InitOptions)` | ported |
| `translateDOM(root)`, `ATTR_BINDINGS` | `I18n::translate_dom`, `i18n::translate_page` | ported for the whole document. A `root` argument is not needed by S1. Order: text, html, then `title`, `placeholder`, `alt` (properties), `aria-label` (attribute), `value` (property). |
| `isOwnApiUrl`, `installRequestLanguage` | `aiia_ui_web::http::{is_own_api_url, WebHttp::with_language}` | ported. The page sets `Accept-Language` on requests to its own `/api/`. |
| `api`, `window.AIIA_I18N`, `window.AIIA_I18N__test`, `_testing*` | none | dropped. Rust code calls the runtime through `Translate`. The test hooks are for the old tests. |
| `_handleLanguageSelectChange` (`settings-manager.js:2154-2191`), the language half | `I18n::{switch, switch_in_background}`, `i18n::bind_language_select` | ported. The save to the server (second half) is later (S9) through `LangHooks::after_switch`. |
| the event `aiia:langchange` | `LangPage::announce`, `WebLangPage` | ported. `CustomEvent` on `window` with `detail.lang`. |

## app.js

| JS | Rust | Notes |
| --- | --- | --- |
| `fetchWithTimeout` (`:23`) | `aiia_ui_web::http::{Http, WebHttp, HttpRequest::with_timeout}` | ported as a seam. Errors are values (`HttpError`). Doubles: `ScriptedHttp`, `RoutedHttp`. |
| `config` (`:79`) | none | later. `ConfigResponse` in `aiia-types::page` is the type. |
| `t` (`:81`) | the seam `Translate` | ported |
| `__aiiaMarkedSecurityConfigured` (`:92`) | none | later (S7) |
| `loadConfig` | none | later (S1 rest, with S2). Reads `GET /api/config` into `ConfigResponse`. |
| `setElementDisplayById`, `showNoContentPage`, `showContentPage`, `enableSubmitButton` | none | later (S1 rest, with S2) |
| `showStatus` | `aiia_ui::status::StatusLine::show`, the seam `Status` | ported. 181 recorded scenarios (`contract/vectors/ui_status.json.gz`). |
| `hideInlineStatus` | `StatusLine::hide_inline` | ported |
| `_statusDismissTimers`, `_statusDismissGenerations`, `_clearStatusDismissTimer` | the timers inside `StatusLine` | ported. A new message replaces the stored timer token, and a dropped token cancels its timer. No generation counter is needed. |
| `_MODAL_DIALOG_IDS`, `_isModalDialogOpen`, `_isAriaModalOpen`, `_ERROR_TOAST_MS` | `aiia_ui_core::status::{PageState, ERROR_TOAST_MS}` | ported |
| `_scheduleNextFrame`, `_removeElement`, `_toastHideTimerId`, `_toastGeneration`, `_showToast` | `StatusLine` toast path, `status::{TOAST_ID, TOAST_STYLE, TOAST_HIDDEN_TRANSFORM, TOAST_SHOWN_TRANSFORM}`, `Scheduler::next_frame` | ported. The pill `#_aiia-toast` is created once. |
| `_isElementEventWired`, `_markElementEventWired`, `bindOptionalClick` | none | dropped. The flag guarded a second run of the script. A Rust listener is a guard that `init` owns once. |
| `initializeApp` | `aiia_ui::boot::start`, `registry::INITS` | partly ported. The boot, the order of the inits and the error screen are there. The calls of the other slices are theirs. |

## multi_task.js:1-152

| JS | Rust | Notes |
| --- | --- | --- |
| `currentTasks` | `AppCtx.tasks` | handle. `state::Task` is the wire type `aiia_types::Task`. |
| `activeTaskId` | `AppCtx.active` | handle |
| `serverTimeOffset` | `AppCtx.offset_ms` | handle |
| `feedbackPrompts` | `AppCtx.prompts` (`aiia_types::page::FeedbackPrompts`) | handle |
| `hasLoadedTaskSnapshot`, `lastLoadedDetailsTaskId` | `AppCtx.snapshot_loaded`, `AppCtx.details_task` | handle |
| `pendingNewTaskCount`, `pendingNewTaskSummary` | `AppCtx.new_task_hint` | handle |
| `taskDeadlines`, `taskCountdowns`, `taskTextareaContents`, `taskOptionsStates`, `taskOptionSets`, `taskImages`, `autoSubmitAttempted`, `__aiiaTypingAutoExtendBlocked` | `AppCtx.per_task`, one `TaskLocal` per task | handle. One record replaces eight maps. `with_task_local` and `clear_task_local` reach it. |
| `lastFeedbackTypingAtMs`, `lastFeedbackTypingTaskId`, `__aiiaTypingAutoExtendInFlight`, `__aiiaTypingAutoExtendNextAtMs` | `AppCtx.typing` (`TypingStamp`) | handle. Not reactive on purpose. |
| `tasksCountdownTickerTimer`, `tasksPollingTimer`, `tasksHealthCheckTimer`, `newTaskHintTimer`, `taskCountdowns` timers | none | dropped. A timer is a guard that the slice which starts it keeps with `ctx.keep`. |
| `_t` | the seam `Translate` | ported |
| `_debugLogEnabled`, `_debugLog`, `_debugSseTaskChanged`, `_debugSseDetail` | none | later (S2). Debug output goes to the console there. |
| `TYPING_HOLD_IDLE_MS`, `TYPING_HOLD_TRIGGER_S`, `TYPING_EXTEND_MIN_GAP_MS` | none | later (S4, `aiia-ui-core::countdown` of ui-live) |

## validation-utils.js and dom-security.js

| JS | Rust | Notes |
| --- | --- | --- |
| `ValidationUtils` (`validateImageFile`, `validateFilename`, `checkFileSecurity`, `sanitizeFilename`, the limits) | none | later (S6, `aiia-ui-core::image_rules` of ui-composer) |
| `DOMSecurity.clearContent` | `aiia_ui_web::dom::clear` | ported |
| `DOMSecurity.writeTextToClipboard`, `copyThroughSelection` | `aiia_ui_web::clipboard::{begin_write, PendingCopy::finish, copy_through_selection}` | ported. `begin_write` starts inside the click, as the browser requires. |
| `DOMSecurity.createNotification` | none | later (S8) |
| `DOMSecurity.createImagePreview` | none | later (S6) |
| `DOMSecurity.createCopyButton` | none | later (S5) |
| `DOMSecurity.trapTabFocus` | none | later (S9) |
| `__vuT`, `__domSecT`, `__domSecFormatNumber` | the seam `Translate`, later `formatNumber` | handle |
| the HTML policy of `set_html` | `aiia_ui_web::dom::{TrustedHtml, set_html}` | new. Only a value of `TrustedHtml` reaches `innerHTML`. |

## New names with no JavaScript twin

| Rust | What it is |
| --- | --- |
| `aiia_ui_web::els::{Els, Bound, BindError, WrongType, NOT_BOUND}` | `Els::bind()` finds 137 ids once. It reports every missing id and every id with the wrong element type, not the first. `NOT_BOUND` lists the five ids with no handle and why. |
| `aiia_ui_web::events::{Listener, dispatch_custom}` | A listener that removes itself on drop. |
| `aiia_ui_web::timers::{Timeout, Interval, Frame, RafLoop, TimerToken, Scheduler, WebScheduler, ManualScheduler, FRAME_MS}` | Timer guards. `Scheduler` is the seam, and `ManualScheduler` runs timers by hand in tests. |
| `aiia_ui_web::storage::{Store, WebStore, MemoryStore}` | `localStorage` and `sessionStorage`. A thrown `SecurityError` reads as nothing. |
| `aiia_ui_web::http::{Http, HttpRequest, HttpResponse, HttpError, ScriptedHttp, RoutedHttp}` | `fetch` with an abort timeout, JSON in and out. `RoutedHttp` answers by URL and can hold and release a request. |
| `aiia_ui_web::clock::{Clock, SystemClock, ManualClock}`, `spawn::{Spawner, WebSpawner, ManualSpawner}` | Time and background tasks behind traits. |
| `aiia_ui_web::{sse::EventStream, channel::Channel, visibility, env}` | Raw wrappers for S2: `EventSource`, `BroadcastChannel`, the visibility state, and the readers of the page environment. |
| `aiia_ui::{AppCtx, Env, Handles}` | The context, its services and the test handles. |
| `aiia_ui::seams::*` | The 13 seam traits, `Seams` with 12 slots (`AppCtx` itself is the `TaskStore`), and a double for each. |
| `aiia_ui::boot::{Init, start, teardown, show_status, run_inits, error_screen_text}` | The boot. `start` waits for the document, binds `Els`, makes the context and runs the inits. A failed bind shows an error screen with the list. |
| `aiia_ui::foundation::init` | The init of S1. |
| `aiia_ui::state::*` | The values behind `AppCtx`. |
| `app.js` exports `teardown()` and `show_status(message, kind)` | The page and the browser test call them. `teardown` drops every guard. `show_status` gives `false` for an unknown kind or a page that is not running. |
| `aiia_types::page::*` | `ConfigResponse`, `NotificationConfig` (34 keys) and `NotificationConfigResponse`, `FeedbackPrompts`, `FeedbackPromptsMeta`, `FeedbackPromptsResponse`, `FeedbackDefaults`, `PromptSuffixPreset`, `SubmitResult`, `ActivateResult`, `WriteReply`, `SuccessReply`, `OpenConfigFileInfo`, `OpenConfigFileResult`, `NetworkBaseUrlStatus`, `Skill`, `SkillsResponse`, `NotificationConfigUpdate`, `FeedbackConfigUpdate`, `LanguageUpdate`, `BarkTestRequest`. Unknown keys never fail parsing. |
| `cargo xtask build-ui`, `cargo xtask size-gate` | The build of the page and its budget. See `s1-integration.md`. |
| `tools/browser/s1_foundation.mjs`, `tools/golden/ui_template_switch.py` | The browser test and the template switch with its proof. |
