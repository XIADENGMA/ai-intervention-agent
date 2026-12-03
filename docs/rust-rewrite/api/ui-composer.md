# API map: ui-composer

Slice `ui-composer`, branch `rust-rewrite-ui-composer`. The Rust code is in `crates/aiia-ui-core/src/`. Paths below start at `aiia_ui_core`. The JavaScript files are in `src/ai_intervention_agent/static/js/`.

Each table lists every top-level name of a JavaScript file of the slice, and every method of its classes, with the Rust counterpart, "web layer" or "dropped". A name that starts with an underscore is private in JavaScript. Its Rust counterpart is private too unless the table says otherwise. A constant that a function declares for itself is listed with that function, not on its own line.

The two words that are not a path:

- **web layer**: the name touches the DOM, `fetch`, a timer, `localStorage`, the clipboard or the console. It stays in the web crate. The Rust module gives the rules, and the Notes column says what the web layer must do.
- **dropped**: the name has no Rust counterpart, and the Notes column says why.

No page crate calls these modules yet, so they add nothing to the size of the UI bundle that `cargo xtask build-ui` reports. The page slices S3 to S6 and S9 wire them in.

How to read the Rust side:

- The crate never names `web_sys`, `js_sys` or `wasm_bindgen`. Time is an argument. Every `now` is milliseconds since the epoch as an `f64`, the number that `Date.now()` gives.
- `localStorage` comes in through the trait `storage::Storage`. The foundation worker wraps the browser object. Each of its three calls may fail, and the rules read a failure as "storage is not available", as the old code does.
- The browser's `Intl` comes in through the traits `intl::PluralRules` and `intl::NumberFormat`. A missing `Intl` is a `None` answer or `intl::NoIntl`. The object URL calls come in through `image_rules::UrlHost`.
- A widget that has state is a struct with methods: `drafts::DraftSession`, `slash::picker::Picker`, `i18n::Translator`, `image_rules::Compressor`, `image_rules::UrlRegistry`. A method gives back what the web layer must do next (clear a timer, start a request, apply an edit). The web layer reports what happened (`finish_load`, `on_blob`, the timer fired).
- A rule that decides on a value that may have any JSON type takes `jscompat::JsValue` (or a `serde_json::Value`). A rule on text takes `&str`.
- A Rust string cannot hold a lone surrogate. The browser boundary turns a lone surrogate into U+FFFD. `bytes::wire_bytes_utf16` and the slash functions work on UTF-16 code units for the places where the old code counts them.
- A check does not write text. It gives the key of the message and its arguments (`image_rules::Issue`, `image_rules::Status`, `settings_rules::Say`), and the web layer turns that into text with its `t`.
- Numbers that go into JSON are written the JavaScript way (`jscompat::json_number`), so `1700000000000` has no `.0` and `1e21` becomes `1e+21`.

Documented differences from the old code are listed at the end of this file.

## Support modules

These modules have no JavaScript file. They hold rules that several ports share.

| Rust | What it is |
| --- | --- |
| `jscompat` | The rules of the JavaScript calls that the old code leans on: `trim`, `toLowerCase`, `Number(text)`, `parseInt`, `toFixed`, `Math.round`, `String(number)`, `encodeURIComponent`, the order in which `for ... in` lists keys, and `JSON.parse`. `jscompat::JsValue` is a JavaScript value of any type. `contract/vectors/ui_jscompat.json.gz` is recorded from Node and checks it. |
| `storage` | The trait `Storage` (`get`, `set`, `remove`, each may fail with `StorageError`) and `is_available`, the probe that writes a key and removes it. |
| `intl` | The traits `PluralRules` and `NumberFormat`, the enum `PluralCategory`, and `NoIntl`, the answer of a page without `Intl`. |

## Proof files

Each recorder runs the old script in a Node `vm` context against a small fake page. It writes the vectors, and the same run twice gives the same bytes. Each replay test reads the vectors and compares the Rust result with the recorded one, as JSON text.

| Rust module | Recorder (`tools/golden/js/`) | Vectors (`contract/vectors/`) | Replay test (`crates/aiia-ui-core/tests/`) |
| --- | --- | --- | --- |
| `jscompat` | `ui_jscompat.mjs` | `ui_jscompat.json.gz` | `vectors_ui_jscompat.rs` |
| `bytes` | `ui_bytes.mjs` | `ui_bytes.json` | `vectors_ui_bytes.rs` |
| `drafts` | `ui_drafts.mjs` | `ui_drafts.json.gz` | `vectors_ui_drafts.rs` |
| `shortcuts::submit_mode` | `ui_submit_mode.mjs` | `ui_submit_mode.json.gz` | `vectors_ui_submit_mode.rs` |
| `shortcuts` | `ui_shortcuts.mjs` | `ui_shortcuts.json.gz` | `vectors_ui_shortcuts.rs` |
| `slash` | `ui_slash.mjs` | `ui_slash.json.gz` | `vectors_ui_slash.rs` |
| `i18n` | `ui_i18n.mjs` | `ui_i18n.json.gz` | `vectors_ui_i18n.rs` |
| `image_rules` | `ui_image_rules.mjs` | `ui_image_rules.json.gz` | `vectors_ui_image_rules.rs` |
| `settings_rules` | `ui_settings_rules.mjs` | `ui_settings_rules.json.gz` | `vectors_ui_settings_rules.rs` |

The mutation checks are logged in `docs/rust-rewrite/decisions/ui-composer.tsv`.

## `feedback_char_counter.js`

Rust module: `bytes`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `TARGET_ID`, `COUNTER_ID`, `WARN_PERCENT`, `WARN_CLASS`, `DANGER_CLASS`, `LIMIT_ATTRIBUTE`, `I18N_KEY` | same names in `bytes` | Constants. |
| `activeBinding` | web layer | The listener and the elements of the one active counter. |
| `_formatCount` | `format_count` | Takes the `NumberFormat` trait. Without `Intl`, or when it throws, the plain number. |
| `FALLBACK_TEXT` | inside `label` | The text `{{size}} bytes`. |
| `_t` | `label` | The translation counts when it is a non-empty string and not the key. `counter_view` takes the translator as a closure. |
| `_wireBytes` | `wire_bytes`, `wire_bytes_utf16` | UTF-8 bytes, every line break as CR LF. The second reads UTF-16 units and sees a lone surrogate as three bytes. |
| `_readLimit` | `read_limit` | A whole number above zero that a JavaScript number holds exactly. |
| `_nearLimit` | `near_limit` | The same `f64` arithmetic as the old code. |
| `_resolveLabel` | `size_text`, `label` | |
| `_applyThresholdClass` | `level`, `Level`, `Level::class` | The web layer sets the class that `class()` names. |
| `updateCounter` | `counter_view`, `CounterView` | Says what to write: `bytes`, `hidden`, `text`, `level`. |
| `handleInput`, `refresh`, `init` | web layer | Listener wiring. Each calls `counter_view`. |

## `feedback_drafts.js`

Rust module: `drafts`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `STORAGE_KEY`, `SCHEMA_VERSION`, `TARGET_ID`, `TTL_MS`, `MAX_DRAFTS`, `INPUT_DEBOUNCE_MS`, `SYNC_INTERVAL_MS` | same names in `drafts` | `TTL_MS` is an `f64`, because it is compared with a difference of two `Date.now()` values. |
| `inputHandle` | web layer | Reported by `InitOutcome::has_input`. |
| `inputDebounceTimerId` | `InputDebounce` | The struct says whether a timer is pending. The web layer owns the timer. |
| `periodicSyncIntervalId` | `PeriodicSync` | The same, for the 30 s interval. |
| `lifecycleListenersInstalled` | web layer | |
| `_now` | dropped | Time is an argument. |
| `_isStorageAvailable` | `DraftStore::is_storage_available` | |
| `_readEnvelope` | `read_envelope` | Version 1, an object or an array of drafts. |
| `_writeEnvelope` | `write_envelope` | The text of `JSON.stringify`. The store writes it. |
| `_normalizeDraft` | `normalize_draft` | |
| `_applyTtlAndLru` | `apply_ttl_and_lru`, `DraftMap` | Seven days, 50 entries, newest first. Keys that look like array indexes list first, as in a JavaScript object. |
| `loadAllDrafts` | `DraftStore::load_all` | |
| `getDraft` | `DraftStore::get_draft` | |
| `saveDraft` | `DraftStore::save_draft` | An empty text removes the draft. |
| `clearDraft` | `DraftStore::clear_draft` | |
| `clearAllDrafts` | `DraftStore::clear_all_drafts` | |
| `hydrateMemoryCache` | `DraftStore::hydrate_memory_cache` | `Memory` is `window.taskTextareaContents`. |
| `reconcileMemoryToStorage` | `DraftStore::reconcile_memory_to_storage` | |
| `_getActiveTaskId` | private `active_task` | The caller passes the task id that it read. |
| `setupInputListener` | `DraftSession::on_input`, `on_debounce_fire`, `InputDebounce` | The web layer installs the listener and owns the 500 ms timer. |
| `flushActiveTextareaDraft` | `DraftSession::flush_active_textarea_draft` | |
| `setupPeriodicSync`, `stopPeriodicSync` | `PeriodicSync::start`, `stop`, `DraftSession::on_sync_tick` | |
| `flushDraftsForPageExit` | `DraftSession::flush_for_page_exit` | |
| `handleVisibilityChange` | `DraftSession::handle_visibility_change` | |
| `setupLifecycleListeners` | web layer | The `visibilitychange`, `pagehide` and `beforeunload` listeners. |
| `init` | `DraftSession::init` | Returns `None` when the storage does not work. |

## `feedback_submit_mode.js`

Rust module: `shortcuts::submit_mode`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `STORAGE_KEY`, `SCHEMA_VERSION`, `TARGET_ID`, `SUBMIT_BTN_ID`, `VALID_MODES` | same names | `SELECT_ID` is new: the id of the select that `init` looks for. |
| `DEFAULT_MODE` | `Mode::DEFAULT` | `Mode` has the two variants `CtrlEnter` and `Enter`. `as_str` and `parse` give the stored names. |
| `activeKeydownInterceptor`, `activeSelectBinding` | web layer | |
| `_isStorageAvailable` | `SubmitModeStore::is_storage_available` | |
| `getMode` | `read_mode`, `SubmitModeStore::get_mode` | |
| `setMode` | `mode_document`, `SubmitModeStore::set_mode` | |
| `_shouldSubmitOnEnter` | `should_submit_on_enter` | A key that an input method handles never counts. |
| `_triggerSubmit` | `ButtonState::can_click`, `EnterKey::click_submit` | The click is the web layer's. |
| `handleTextareaKeydown` | `textarea_keydown`, `EnterKey` | |
| `setupKeydownInterceptor` | web layer | The capture listener. |
| `handleSubmitModeSelectChange` | `SubmitModeStore::set_mode` | Called with the value of the select. |
| `setupSelectListener` | web layer, `SubmitModeStore::select_value` | |
| `init` | web layer | |

## `keyboard-shortcuts.js`

Rust module: `shortcuts`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `KeyboardShortcuts` | `Registry<A>` | Generic over the action. The callbacks belong to the web layer. |
| `MODIFIER_KEYS` | inside `parse_shortcut` | The inherited names `constructor` and `__proto__` count as modifiers that change nothing. |
| `KEY_ALIASES` | private `key_alias` | |
| `IGNORED_ELEMENTS` | `Target::is_typing_field` | Input, text area, select, or an editable element. |
| `shortcuts` | `Registry` | Keeps the order of first registration. |
| `initialized` | web layer | |
| `parseShortcut` | `parse_shortcut`, `ParsedShortcut`, `Modifiers` | |
| `normalizeKeyForId` | `normalize_key_for_id` | |
| `buildShortcutId` | `build_shortcut_id` | |
| `getShortcutId` | `shortcut_id`, `KeyEvent` | `shortcut_text_id` is the id that `register` gives a text. |
| `getActiveTaskTabIndex` | `active_tab_index` | |
| `isModalDialogOpen` | `OPEN_MODAL_SELECTOR` | The web layer asks the document and passes a `bool`. |
| `shouldIgnore` | `should_ignore`, `Options`, `Target` | |
| `handleKeydown` | `Registry::dispatch`, `Dispatch` | Says whether to prevent the default, stop the propagation and which action to run. |
| `init` | web layer | Installs the listener, then calls `register_defaults`. |
| `register` | `Registry::register` | Returns whether it replaced an entry. |
| `unregister` | `Registry::unregister` | |
| `registerDefaults` | `default_shortcuts`, `Registry::register_defaults`, `DefaultAction`, `DefaultShortcut` | The callbacks are small functions on plain values: `submit_may_click` and `task_switch`. The web layer does the clicks. `TASK_TAB_SELECTOR` and `ACTIVE_TAB_CLASS` are the selectors that it needs. |
| `showHelp` | `help_modifier`, `is_mac_platform` | The console text and the notification are the web layer's. |
| `getAll` | `Registry::ids`, `iter`, `get` | |
| `destroy` | `Registry::clear` | Removing the listener is the web layer's. |

## `app.js` (the ported part)

Rust module: `shortcuts::global`. The brief names only the two shortcut files. The page keys live in `app.js`, next to the platform tests that they need, so they are ported too. The other names of `app.js` belong to other slices.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `detectPlatform` | `detect_platform`, `Platform` | A substring test, so `darwin` is Windows, as in the old code. |
| `isMobileDevice` | `is_mobile_device` | The pattern is case-insensitive for ASCII only. |
| `updateShortcutDisplay` | `shortcut_hints`, `ShortcutHint` | Five hints. |
| `isEditableTarget` | `is_editable_target` | |
| `handleGlobalKeydown` | `handle_global_keydown`, `PageState`, `PageAction`, `PageKey` | The first rule whose key matches ends the chain. |
| `_isModalDialogOpen` | `OPEN_MODAL_SELECTOR` | The same selector as in `keyboard-shortcuts.js`. |

## `slash-commands.js`

Rust module: `slash`, with the state in `slash::picker`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `ATTRIBUTE`, `SKILLS_PATH`, `ID_PREFIX`, `FRESH_MS`, `FAILURE_BACKOFF_MS`, `FETCH_TIMEOUT_MS`, `MAX_QUERY_LENGTH`, `MAX_ITEMS`, `MAX_ROWS` | same names in `slash` | `LISTBOX_ID`, `LIST_LABEL_KEY` and `KIND_COMMAND_KEY` are the literals of the old code, named. |
| `POPUP_MAX_HEIGHT`, `POPUP_MIN_HEIGHT`, `POPUP_MAX_WIDTH`, `POPUP_MIN_WIDTH`, `POPUP_GAP`, `VIEWPORT_MARGIN` | web layer | Geometry. |
| `WHITESPACE` | private `is_space_unit` | Works on UTF-16 units. |
| `WORD_BOUNDARY` | inside `boundary_index` | |
| `FALLBACK_TEXT`, `_t` | `label_text` | |
| `findTrigger` | `find_trigger`, `Trigger` | Offsets are UTF-16 units. The checks for a caret that is not a whole number are gone, because a Rust caller cannot make that mistake. |
| `normalizeItems` | `normalize_items`, `items_from_payload`, `Item`, `Kind` | |
| `isSubsequence` | `is_subsequence` | Compares code units. |
| `boundaryIndex` | `boundary_index` | `None` where the old code gives -1. |
| `scoreItem` | `score_item` | |
| `rankItems` | `rank_items` | |
| `state` | `Picker` | |
| `isSlashTextarea` | `Field::is_slash_textarea` | The web layer reads the element and fills in `Field`. |
| `isOpen` | `Picker::is_open` | |
| `resolveEndpoint` | `endpoint` | |
| `loadItems` | `Picker::start_load`, `finish_load`, `LoadResult` | The `fetch` call and the 5 s abort timer are the web layer's. |
| `isFresh`, `inBackoff` | `is_fresh`, `in_backoff` | |
| `ensurePopup` | web layer | |
| `buildRow` | `row_view`, `RowView`, `option_id` | The web layer builds the elements. |
| `setActive` | `Picker::set_active` | |
| `revealRow` | web layer | `KeyOutcome::reveal` says when. |
| `position`, `onViewportChange`, `startTracking`, `stopTracking` | web layer | Geometry. The page calls `Picker::close` when the answer box has no size or lies outside the view. |
| `close` | `Picker::close` | |
| `render` | private `Picker::render`, called by `Picker::update` | |
| `update` | `Picker::update`, `Field`, `Update`, `Fetch` | |
| `refreshInBackground` | `Fetch::Refresh` | |
| `replaceRange` | web layer | `Replacement` says what to replace and where the caret goes. |
| `accept` | `Picker::accept`, `replacement`, `Replacement` | |
| `consume` | `KeyOutcome::consume` | |
| `move` | private `Picker::step` | Wraps at both ends. |
| `onKeydown` | `Picker::key`, `Key`, `KeyOutcome` | |
| `onInput`, `onKeyup`, `onClick`, `onCompositionEnd` | web layer | Each calls `Picker::update` when the target is an answer box of the page. |
| `onPopupClick` | `Picker::popup_click` | |
| `onFocusOut` | `Picker::focus_out` | |
| `onDocumentPointerDown` | `Picker::document_pointer_down`, `PointerTarget` | |
| `onPointerEnd` | `Picker::pointer_end` | |
| `onPopupPointerDown` | `Picker::popup_pointer_down` | |
| `onPopupMouseMove` | `Picker::hover` | |
| `onVisibilityChange` | `Picker::page_hidden` | |
| `listeners` | web layer | |
| `destroy`, `reset` | `Picker::reset` | The state half. The listeners are the web layer's. |
| `api` | `Picker::update`, `close`, `is_open`, `reset`, `rows`, `active_index` | `open`, `close`, `isOpen`, `destroy`, `reset`, `getRows` and `getActiveIndex`. `ATTRIBUTE`, `findTrigger`, `normalizeItems` and `rankItems` are ported under their own names. The global `AIIASlashCommands` is the web layer's. |

## `i18n.js`

Rust module: `i18n`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `DEFAULT_LANG` | `i18n::DEFAULT_LANG` | |
| `currentLang`, `locales` | fields of `Translator` | |
| `_INTL_LRU_MAX`, `_PLURAL_LRU_MAX`, `_pluralRulesCache`, `_pluralRulesOrdinalCache`, `_intlCache`, `_touchLru`, `_getPluralRules`, `_getPluralRulesOrdinal`, `_stableStringify`, `_stableStringifyInner`, `_shapeSignature`, `_intlKey`, `_getIntl`, `_getNumberFormat` | dropped | These cache `Intl` objects. The web layer implements `PluralRules` and `NumberFormat` and may cache there. The cache has no effect on the text. |
| `_ICU_COMPILE_LRU_MAX`, `_icuCompileCache`, `_compileIcuTemplate` | dropped | A cache of compiled templates. `render_message` parses on each call and gives the same text. |
| `_FSI`, `_PDI` | `FSI`, `PDI` | |
| `_PUA_BRACE_OPEN`, `_PUA_BRACE_CLOSE`, `_PUA_PIPE`, `_PUA_HASH`, `_PUA_APOSTROPHE`, `_PUA_CLEAN_RE`, `_puaFor` | private `pua_for` | The private-use stand-ins for quoted characters. |
| `_icuEscapeApostrophes`, `_icuUnescapePua` | `escape_apostrophes`, `unescape_pua` | |
| `_findIcuBlock` | `find_block`, `Block`, `Kind` | Offsets are byte offsets. Every delimiter is ASCII, so they agree with the old UTF-16 offsets on the text between delimiters. |
| `_parseIcuOptions` | `parse_options`, `Options` | |
| `_selectPluralOption` | `select_plural_option` | Takes the `PluralRules` trait. |
| `_selectSelectOption` | `select_select_option` | |
| `_formatNumber` | private `format_count` | Takes the `NumberFormat` trait. |
| `_interpolateMustache` | `interpolate_mustache` | |
| `_renderIcu` | `render_blocks`, `render_message` | |
| `_replaceHashAtDepth0` | `replace_hash_at_depth0` | |
| `detectLang` | `detect_lang`, `LangSources` | The web layer reads the query, the saved value, the page default and the navigator. |
| `normalizeLang` | `normalize_lang` | |
| `registerLocale` | `Translator::register_locale` | |
| `langToDir` | `lang_to_dir` | |
| `setLang` | `Translator::set_lang`, `LangApplied` | The web layer writes `lang`, `dir` and `localStorage`. `SAVED_LANG_KEY` and `PAGE_LANG_KEY` are the two keys. |
| `getLang` | `Translator::lang` | |
| `getAvailableLangs` | `Translator::available_langs` | |
| `_resolvePath` | private `Translator::resolve_path` | A name must be an own name of an object, or an index of an array. |
| `_missingKeyHandler`, `_strictMissing`, `_missingKeyStats`, `_nonStringHits`, `_NONSTRING_SEP` | fields of `Translator` | The hit set keys on a pair, so no separator is needed. |
| `_reportMissing`, `_reportNonString` | private methods of `Translator` | The console lines go to `Translator::take_diagnostics`. |
| `setMissingKeyHandler`, `setStrict` | `Translator::set_missing_key_handler`, `set_strict` | |
| `getMissingKeyStats`, `resetMissingKeyStats` | `Translator::missing_key_stats`, `reset_missing_key_stats` | |
| `t` | `Translator::t`, `I18nError` | Strict mode is an `Err`. |
| `formatNumber` | web layer | A thin call of `Intl.NumberFormat` with the options that the caller gives. |
| `_toDate`, `formatDate` | web layer | `Date` and `Intl.DateTimeFormat`. |
| `formatRelativeTime`, `formatRelativeFromNow` | `relative_time_number`, `relative_time_text`, `relative_from_now` | The web layer calls `Intl.RelativeTimeFormat` for the text. |
| `formatList` | `list_text` | The fallback when there is no `Intl.ListFormat`. |
| `wrapBidi` | `wrap_bidi` | |
| `ATTR_BINDINGS`, `translateDOM` | `DOM_BINDINGS`, `DomBinding`, `Target`, `Translator::translate_key` | The web layer walks the elements. |
| `_localeBaseUrl`, `_pendingLoads`, `_defaultPromise` | fields of `Translator` | The promise becomes `EnsureDefault` and `default_hook_pending`. |
| `_localeVersionFor`, `_appendLocaleVersion`, `_localeUrlFor` | `Translator::set_locale_versions`, `locale_url` | |
| `loadLocale` | `Translator::begin_load`, `finish_load`, `take_requests`, `Load`, `Answer`, `LoadDone`, `LocaleRequest` | The `fetch` call is the web layer's. |
| `ensureDefaultLocale` | `Translator::ensure_default_locale`, `EnsureDefault` | |
| `init` | `Translator::init_start`, `init_finish`, `InitOptions`, `InitPlan`, `InitDone` | The wait for the load sits between the two calls. |
| `_testingFlushPendingLoads`, `_testingClearIntlCaches`, `_testingGetIcuCompileCacheSize`, `_testingPeekIcuCompileKeys`, `_testingGetIntlCacheSize`, `_testingPeekIntlCacheKeys`, `_testingGetPluralRulesCacheSize`, `_testingPeekPluralRulesKeys`, `_testingGetPluralRulesOrdinalCacheSize`, `_testingPeekPluralRulesOrdinalKeys` | dropped | Test hooks of the caches and of the promises. Rust has neither. |
| `_testingGetNonStringHits`, `_testingResetNonStringHits` | `Translator::non_string_hits`, `reset_non_string_hits`, `NonStringHit` | |
| `api` | `Translator` | |
| `isOwnApiUrl`, `installRequestLanguage` | web layer | The `Accept-Language` header on the fetches of the page. The test needs the browser's `URL`. Not ported. |

## `validation-utils.js`

Rust module: `image_rules`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `__vuT` | `Issue::text` | The translation call. The Rust checks give a key and arguments. |
| `ValidationUtils` | functions of `image_rules` | |
| `ValidationUtils.validateImageFile` | `validate_image_file`, `FileMeta`, `Issue` | Constants: `SUPPORTED_IMAGE_TYPES`, `MIN_FILE_SIZE`, `MAX_FILE_SIZE`. |
| `ValidationUtils.validateFilename` | `validate_filename` | `MAX_FILENAME_LENGTH`. |
| `ValidationUtils.checkFileSecurity` | `check_file_security` | `SUSPICIOUS_EXTENSIONS`. |
| `ValidationUtils.sanitizeFilename` | `sanitize_filename` | |

## `image-upload.js`

Rust module: `image_rules`. The part of the file from line 1 to line 330 plus the summaries of `handleFileUpload`.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `selectedImages` | web layer | The rules take the list as `&[ListedImage]`. |
| `isImageItemActive`, `dataTransferHasFiles`, `forEachClipboardEntry`, `throttle`, `rafUpdate` | web layer | |
| `SUPPORTED_IMAGE_TYPES`, `MAX_IMAGE_COUNT`, `MAX_IMAGE_DIMENSION`, `COMPRESS_QUALITY` | same names in `image_rules` | |
| `MAX_IMAGE_SIZE` | `MAX_FILE_SIZE` | The name that `ValidationUtils` uses. |
| `validateImageFile` | `validate_image_file` | The copy of the checks in this file runs only without `ValidationUtils`. It is dead code and not ported. |
| `sanitizeFileName` | `sanitize_file_name` | The call `ValidationUtils.sanitizeFilename(name, 100)`. `SANITIZED_NAME_LENGTH` is the 100. The fallback copy is dead. |
| `OBJECT_URL_MAX_AGE_MS`, `OBJECT_URL_CLEANUP_INTERVAL_MS` | same names | |
| `objectURLs`, `urlCreationTime`, `objectURLCleanupIntervalId` | `UrlRegistry::tracked`, `creation_times`, `interval` | |
| `urlToFileMap` | dropped | A `WeakMap` that is written and never read. |
| `objectURLLifecycleListenersInstalled`, `setupObjectURLCleanupLifecycle` | web layer | |
| `shouldRunObjectURLCleanupInterval`, `startPeriodicCleanup` | `UrlRegistry::start_periodic` | |
| `stopPeriodicCleanup` | `UrlRegistry::stop_periodic` | |
| `stopPeriodicCleanupIfIdle` | inside `UrlRegistry::revoke` | |
| `createObjectURL` | `UrlRegistry::track` | The web layer calls `URL.createObjectURL` and passes the URL. |
| `revokeObjectURL` | `UrlRegistry::revoke` | |
| `cleanupAllObjectURLs` | `UrlRegistry::cleanup_all` | |
| `_previewUrlsInUse` | `UrlHost::urls_in_use` | |
| `cleanupExpiredObjectURLs` | `UrlRegistry::cleanup_expired` | |
| `syncObjectURLCleanupWithVisibility` | `UrlRegistry::sync_visibility` | |
| `_loadImageViaObjectURL`, `decodeImageSource` | web layer | The decoder. `Compressor::begin` takes the decoded size. |
| `compressImage` | `compresses`, `canvas_has_alpha`, `Compressor`, `Begin`, `EncodeRequest`, `Blob`, `Step`, `Outcome` | The canvas and `toBlob` are the web layer's. The steps for the page are in the module doc. Constants: `MAX_RETURN_BYTES`, `LARGE_FILE_BYTES`, `MAX_ATTEMPTS`, `UNDECODABLE_KEY`. |
| `_failureReasonByFile` | web layer | A `WeakMap` from file to reason. |
| `_reportImageFailure` | `failure_reason` | Builds the reason text. |
| `MAX_BATCH_FAILURE_REASONS` | same name | |
| `_batchFailureReasons` | `failure_reasons` | |
| `_imageCopiesWithId`, `adoptCompressedImageCopies`, `waitForImageProcessing`, `dropImageCopies` | web layer | Not ported. They work on the live list and on timers. |
| `addImageToList` | `admit`, `Refusal`, `ListedImage`, `PickedFile` | Only the checks at its start. |
| `renderImagePreview`, `updateImageCounter`, `updateImagePreviewVisibility` | web layer | |
| `prepareImageRemoval`, `removeImage`, `clearAllImages` | web layer | Not ported. |
| `cleanupOnPageExit` | web layer | It calls `UrlRegistry::cleanup_all`. |
| `handleFileUpload` | `batch_chunks`, `batch_start_status`, `progress_status`, `summary_status`, `Status`, `Level` | `MAX_CONCURRENT_UPLOADS` is the `maxConcurrent` of the function, and `BATCH_PAUSE_MS` is its pause. |
| `initializeDragAndDrop`, `initializePasteFunction`, `initializeFileSelection` | web layer | |
| `_imageModal*`, `_initImageModalOnce`, `_attachImageModalKeydownHandlers`, `_detachImageModalKeydownHandlers`, `_getImageModalPartsForOpen`, `_setImageModalCaption`, `openImageModal`, `closeImageModal`, `handleModalKeydown`, `closeImageModalFromPrompt` | web layer | The preview dialog. Out of scope. |
| `checkBrowserCompatibility`, `initializeImageFeatures` | web layer | |

## `settings-manager.js`

Rust module: `settings_rules`. The brief gives lines 540 to 620 and the defaults. The file is 2477 lines. The Bark readers, the prompt readers, the two lists of rows and the answers of the server about them sit outside those lines. They are rules of the settings object, so they are ported too.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `_tl` | dropped | The translation call. The rules give `Say::Key`. |
| `_suppressConfigChangedEchoIfAvailable` | web layer | |
| `BARK_LEVELS`, `BARK_ARCHIVE_MODES` | `LEVELS`, `ARCHIVE_MODES` | |
| `BARK_VOLUME_MIN`, `BARK_VOLUME_MAX`, `BARK_VOLUME_DEFAULT`, `BARK_TTL_MAX`, `BARK_LINE_MAX`, `BARK_IMAGE_MAX` | `VOLUME_MIN`, `VOLUME_MAX`, `VOLUME_DEFAULT`, `TTL_MAX`, `LINE_MAX`, `IMAGE_MAX` | |
| `BARK_SOUND_PATTERN`, `BARK_NUMBER_PATTERN` | private matchers in `bark` | Written by hand. The crate has no regex engine. |
| `BARK_TRUE_WORDS`, `BARK_FALSE_WORDS` | private consts in `bark` | |
| `BARK_SPACE`, `BARK_SPACE_RUN`, `BARK_SPACE_EDGES`, `BARK_SPACE_END` | private `is_space`, `strip` in `bark` | The white space of Python's `split` and `strip`, which is not that of JavaScript. |
| `BARK_IMAGE_PATTERN` | private `after_scheme`, `image` in `bark` | The flags `iu` make `httpſ://` pass. |
| `_barkText` | private `text_of` | |
| `_barkStrip` | private `strip` | |
| `_barkNumber` | private `number_of` | |
| `_barkChoice` | private `choice` | |
| `_barkArchive` | private `archive` | |
| `_barkFlag` | private `flag` | |
| `_barkVolume`, `_barkTtl` | private `volume`, `ttl` | |
| `_barkLine` | private `line` | |
| `_barkSound`, `_barkImage` | private `sound`, `image` | |
| `_barkOption`, `BARK_OPTIONS` | `BarkOption`, `BARK_OPTIONS` | Eleven rows. `BarkOption::read` is the reader. |
| `BARK_OPTION_BY_ID` | `option_by_id` | |
| `RESUBMIT_MODES`, `RESUBMIT_FOLLOWUPS_MAX`, `SUFFIX_PRESETS_MAX`, `PROMPT_TEXT_MAX`, `PRESET_PHASE_MAX`, `PRESET_LABEL_MAX` | same names | |
| `_promptCut` | `cut` | |
| `_promptMode` | `read_mode` | |
| `_promptFollowups` | `read_followups`, `followups_from_boxes` | |
| `_promptCondition` | `condition` | |
| `_isPlainObject` | dropped | `serde_json::Value::Object` is the test. |
| `_promptPresets` | `read_presets`, `presets_from_boxes`, `Preset` | |
| `PROMPT_LISTS` | `PromptKind`, `PromptIds` | |
| `PROMPT_ROW_PARTS`, `SVG_NAMESPACE`, `PROMPT_ROW_ICONS` | web layer | The row elements. |
| `SettingsManager.constructor` | `Settings::default`, `STORAGE_KEY` | The defaults are `DEFAULT_BARK_URL`, `DEFAULT_BARK_URL_TEMPLATE` and `DEFAULT_SOUND_VOLUME` and the defaults of `BARK_OPTIONS`. The saved-state fields (epochs, queues) are the web layer's. |
| `_barkUrlOrDefault`, `_barkUrlTemplateOrDefault` | `url_or_default`, `url_template_or_default` | |
| `_barkOptionsFrom` | `BarkOptions::from_source`, `from_json`, `Spelling` | |
| `_barkOptionsForTest` | `BarkOptions::for_test_json` | |
| `_showBarkOption`, `_syncBarkVolumeVisibility`, `_setElementPropertyById`, `_setFirstMatchText`, `_syncBarkLinkFieldsVisibility`, `_syncBarkFieldsVisibility`, `_setBarkDeviceKeyRevealed` | web layer | Display rules of the boxes. |
| `_handleBarkOptionChange` | `change_for_input`, `Change`, `Edit` | What a box changes, and whether the box says that its value was refused. |
| `init` | web layer | |
| `loadSettings` | `Settings::load`, `from_server`, `from_storage`, `Settings::default` | |
| `saveSettings` | `Settings::storage_text` | |
| `updateSetting` | `Settings::apply_edit`, `Edit` | The edit epoch is the web layer's. |
| `applySettings` | `Settings::notification_config`, `NotificationConfig` | The volume is divided by 100. |
| `syncConfigToBackend`, `_drainBackendConfigSyncQueue` | web layer | The queue. Not ported. |
| `_postNotificationConfigToBackend` | `Settings::backend_body`, `backend_text`, `sync_outcome`, `sync_notice`, `SyncOutcome` | |
| `resetSettings` | `Settings::after_reset` | |
| `updateUI`, `getStatusIcon`, `updateStatus` | web layer | |
| `initEventListeners` | `FlagKey::from_box`, `change_for_input` | The wiring is the web layer's. |
| `_wireCustomSoundControls`, `initOpenConfigFileButton`, `openConfigFileInIde`, `initBarkBaseUrlStatus` | web layer | Not ported. |
| `showSettings`, `_setContainerSiblingsInert`, `_safelySetInert`, `_attachSettingsKeydownHandler`, `_focusSettingsPanelControl`, `_focusElementWithoutScroll`, `_refreshSettingsForOpen`, `hideSettings` | web layer | The dialog. Out of scope. |
| `testNotification` | web layer | |
| `testBarkNotification` | `Settings::bark_test`, `BarkTest`, `bark_test_outcome`, `bark_test_failed`, `NULL_ANSWER_REASON` | |
| `loadFeedbackConfig` | `load_feedback`, `FeedbackConfig` | |
| `updateFeedbackUI` | web layer | It shows a `FeedbackConfig`. |
| `_renderPromptSwitching`, `_fillPromptList`, `_initPromptSwitching`, `_promptButton`, `_buildPromptRow` | web layer | `list_view`, `ListView` and `RowView` say what the list shows. |
| `_promptRowTexts` | `PromptKind::row_texts`, `RowTexts` | |
| `_syncPromptList` | `list_view`, `PromptKind::can_add` | |
| `_promptRowValues`, `_savePromptList` | web layer | They read the boxes and call `followups_from_boxes` or `presets_from_boxes`. |
| `_firstPromptBox` | `Focus` | |
| `_addPromptRow` | `PromptKind::can_add`, `list_view` | |
| `_actOnPromptRow` | `act`, `RowAction`, `Acted`, `Order` | |
| `_normalizeFeedbackCountdown` | `normalize_countdown`, `countdown_box`, `CountdownBox`, `mode_box`, `ModeBox` | |
| `_queueFeedbackConfigSaveFromUi`, `_cancelPendingFeedbackConfigUiSave`, `_flushStaleFeedbackConfigSaveBeforeReset`, `_refreshFeedbackConfigForOpen` | web layer | The debounce and the stale-save rules. Not ported. |
| `_handleLanguageSelectChange`, `_announceLanguageChange`, `_refreshLanguageDependentTexts`, `_queueLanguagePreferenceSave`, `_drainLanguagePreferenceSaveQueue`, `_postLanguagePreference` | web layer | Not ported. |
| `saveFeedbackConfig`, `_drainFeedbackConfigSaveQueue` | web layer | `FeedbackConfig::merge` and `FeedbackUpdate` give the body. |
| `_postFeedbackConfigUpdates` | `feedback_save_outcome`, `FeedbackSave` | |
| `_showFeedbackConfigSaveResult` | `feedback_save_notice` | |
| `resetFeedbackConfig` | `feedback_reset_outcome`, `FeedbackReset`, `ResetDefaults` | `FeedbackReset::notice` says what the status line shows. |
| `settingsManager` | web layer | The one instance. |

## What the web layer must write

- **bytes**: the listener, the `data-max-bytes` read, the translator closure, the class and `hidden` writes from `CounterView`.
- **drafts**: the 500 ms timer and the 30 s interval (act on `TimerActions`), the textarea and memory cache, the lifecycle listeners, and a `Storage` over `localStorage`.
- **shortcuts**: the `keydown` listeners, the callbacks that click buttons, the focus and modal queries, the help console text, the platform strings from `navigator`.
- **slash**: the `fetch` of the catalogue and its abort timer, the list element, row elements, scrolling, placing the list (geometry), and the text edit from a `Replacement`.
- **i18n**: the `fetch` of each `LocaleRequest`, the writes that `LangApplied` asks for, the walk over `DOM_BINDINGS`, the console lines of `take_diagnostics`, `Intl` behind the two traits, the date and relative formats, and the `Accept-Language` header.
- **image_rules**: the file reads, the decoder, the canvas and `toBlob`, `URL.createObjectURL`, the previews and the dialog, the drag, paste and picker wiring, and the removal of pictures.
- **settings_rules**: `fetch`, `localStorage`, every box and its display rules, the save queues and debounce, the language preference, the custom sound controls, the open-config-file buttons, the base URL status, and the settings dialog.

## Documented differences from the old code

- **Typed settings.** A stored or served value of the wrong JSON type becomes the default. A key that the port does not know is dropped. `null` is the default. The old object kept such values and sent them again. The page never writes them, so the two agree on everything that the page can produce. The same holds for `FeedbackConfig`.
- **Bark options.** `BarkOptions` holds values that a reader has normalized. The old page reads them a second time when it sends a test push. That second read changes nothing, so it is dropped.
- **Lone surrogates.** A Rust `str` holds none. The recorders write them as `{"$utf16": [...]}`, and the replays check the UTF-16 functions on them. The browser boundary turns a lone surrogate into U+FFFD before a `&str` rule sees it.
- **Caches.** The `Intl` caches and the template cache of `i18n.js` are not ported. They do not change any text.
- **Texts.** A check gives a key and arguments. The old code gives the translated text. The replays compare the key and arguments, and a test closure builds the text.
- **Callers that cannot go wrong.** A Rust caller cannot pass a caret that is not a whole number or a value that is not a string. The old checks for those are gone.
- **`__proto__`.** The old code keeps task ids and translation keys in plain objects. The ports copy the effects: an array-like key lists first, and `__proto__` is never stored.
- **Object property lookup.** `settingMap[e.target.id]` in the old settings code finds inherited names such as `constructor`. That lookup is not modeled. A box with such an id is not a box of the page.
