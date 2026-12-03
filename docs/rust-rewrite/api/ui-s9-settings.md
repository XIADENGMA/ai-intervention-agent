# API map: ui-s9-settings (slice S9)

JavaScript source of S9: `settings-manager.js` (all 2,477 lines, both phases of the brief).
Rust: `aiia-ui-core::settings_rules::{bark, prompts, settings, status, dialog}` and
`aiia-ui::settings::{manager, page, web, fake}`.

Every name is ported and checked against the old script, unless the Rust column says `dropped`. The Notes column gives the
reason for a drop and the quirks of a port. Other slices reach a piece through `AppCtx::seams()` where the Rust column
names a seam.

The old file had two jobs. It held the rules (what a box means, what is stored, what is sent) and the sequence around
them (the order of the requests, the queues, the epochs, the dialog). The rules live in `aiia-ui-core` and replay
recordings of the old script. The sequence lives in `aiia-ui::settings::manager`, over a page trait, so the host tests
run it without a browser.

## What S9 gives the page

| Piece | Rust | Started by |
| --- | --- | --- |
| The settings dialog, the reply settings, Bark, the status rows | `aiia_ui::settings::manager::Manager` over `settings::web::WebPage` | `registry::INITS` step `settings` |
| The gate that stands for `window.__aiiaNotificationSettingsApplied` | `settings::manager::Gate`, the seam `SettingsApplied::{is_applied, wait}` | `settings::init` puts it into `Seams` |
| The language hook | `Manager::after_language_switch`, registered with `LangHooks::after_switch` | `settings::init` |
| The page trait and its table of listeners | `settings::page::{SettingsPage, BINDINGS, Event}` | |
| A page for the host tests | `settings::fake::FakePage` | tests only |

S9 adds one step to `registry::INITS`: `settings`. It runs after `foundation`, so the translation, the status line and the
language hooks of S1 exist. `init` makes the manager, replaces the `SettingsApplied` slot of `Seams`, hooks the
language switch and calls `Manager::boot`. `boot` does what `app.js:2494-2500` did at load: `init()`, then
`applySettings({ syncBackend: false })`, then the gate opens.

S9 owns one seam, `SettingsApplied`. It uses three that others own: `Live::suppress_config_echo` (S2), `NotifyControl`
(S8) and the foundation seams `status`, `translate`, `lang_hooks` (S1). The first two are real since `ui-join-1`: the
`live` slot holds the driver of S2 and S8 fills `notify_control`. S9 also registers a `BoardHooks` hook
(`settings::AppliedHook`) so that S2 can wait for the gate (`BoardHooks::settings_applied`). The page keeps no global of its own. The old page left
`settingsManager` and `window.__aiiaNotificationSettingsApplied` as globals. Nothing in the Rust page reads either.

## Rules replayed against the old script

| Vector | Recorder | Replay | Covers |
| --- | --- | --- | --- |
| `contract/vectors/ui_settings_rules.json.gz` | `tools/golden/js/ui_settings_rules.mjs` | `crates/aiia-ui-core/tests/vectors_ui_settings_rules.rs` | the Bark readers, the reply readers, `Settings`, the feedback outcomes, the row rules, the change handler |
| `contract/vectors/ui_settings_dialog.json.gz` | `tools/golden/js/ui_settings_dialog.mjs` | `crates/aiia-ui-core/tests/vectors_ui_settings_dialog.rs` | `getStatusIcon`, `updateStatus`, the IME test, the Tab trap, the template fill of `_tl` texts |

## Top of the file (lines 1-285)

| JS | Rust | Notes |
| --- | --- | --- |
| `_tl(key, fallback)` | `Manager::tl` | The translation, or the fallback when the key has none or the text equals the key. |
| `_suppressConfigChangedEchoIfAvailable(ms)` | `Manager::suppress_echo`, the seam `Live::suppress_config_echo(Some(ms))` | The old script passes no argument, so the window is 5000 ms: `manager::ECHO_WINDOW_MS`. It runs before each of four requests: `/api/update-notification-config`, `/api/update-language`, `/api/update-feedback-config` and `/api/reset-feedback-config`. The old call looked for `window.suppressLocalConfigChangedEcho` (`multi_task.js:981`) and did nothing when it was missing. The slot `live` holds the driver of S2, so the call reaches its ignore window. S9 first had a trait `ConfigEcho` of its own for this call. The join `ui-join-1` deleted it. |
| `BARK_LEVELS`, `BARK_ARCHIVE_MODES` | `bark::LEVELS`, `bark::ARCHIVE_MODES` | |
| `BARK_VOLUME_MIN`, `BARK_VOLUME_MAX`, `BARK_VOLUME_DEFAULT`, `BARK_TTL_MAX`, `BARK_LINE_MAX`, `BARK_IMAGE_MAX` | `bark::{VOLUME_MIN, VOLUME_MAX, VOLUME_DEFAULT, TTL_MAX, LINE_MAX, IMAGE_MAX}` | |
| `BARK_TRUE_WORDS`, `BARK_FALSE_WORDS` | `bark::{TRUE_WORDS, FALSE_WORDS}` | |
| `BARK_SOUND_PATTERN`, `BARK_NUMBER_PATTERN`, `BARK_IMAGE_PATTERN` | `bark::sound`, `bark::is_number_text`, `bark::image` with `after_scheme` | The page crates do not use `regex`, so each pattern is a hand-written matcher. The image pattern runs with the flags `i` and `u`, where the long s folds to `s`, and `after_scheme` keeps that. |
| `BARK_SPACE`, `BARK_SPACE_RUN`, `BARK_SPACE_EDGES`, `BARK_SPACE_END` | `bark::is_space`, `strip`, `line` | The white space of Python's `str.split()`. |
| `_barkText`, `_barkStrip`, `_barkNumber` | `bark::text_of`, `bark::strip`, `bark::number_of` | Over `aiia_ui_core::jscompat::JsValue`, which stands for any JavaScript value. |
| `_barkChoice`, `_barkArchive`, `_barkFlag` | `bark::choice`, `bark::archive`, `bark::flag` | |
| `_barkVolume`, `_barkTtl`, `_barkLine`, `_barkSound`, `_barkImage` | `bark::{volume, ttl, line, sound, image}` | |
| `_barkOption(key, server, id, read, extra)` | `bark::BarkOption`, `Field` | One table row. `read` is `BarkOption::read`. |
| `BARK_OPTIONS`, `BARK_OPTION_BY_ID` | `bark::BARK_OPTIONS`, `bark::option_by_id` | Eleven options in the order of the page. |
| `RESUBMIT_MODES`, `RESUBMIT_FOLLOWUPS_MAX`, `SUFFIX_PRESETS_MAX`, `PROMPT_TEXT_MAX`, `PRESET_PHASE_MAX`, `PRESET_LABEL_MAX` | `prompts::{RESUBMIT_MODES, RESUBMIT_FOLLOWUPS_MAX, SUFFIX_PRESETS_MAX, PROMPT_TEXT_MAX, PRESET_PHASE_MAX, PRESET_LABEL_MAX}` | |
| `_promptCut`, `_promptMode`, `_promptFollowups`, `_promptCondition`, `_promptPresets` | `prompts::{cut, read_mode, read_followups, condition, read_presets}` | |
| `_isPlainObject` | dropped | `serde_json::Value::as_object` is the same test: an object that is not an array and not `null`. |
| `PROMPT_LISTS` | `prompts::{PromptKind, PromptIds}` | `PromptKind::{name, key, max, first, ids, row_texts, can_add}`. |
| `PROMPT_ROW_PARTS` (a `WeakMap`) | dropped | The Rust page finds the boxes and buttons of a row by place (`WebPage::boxes_of`, `row_at`, `button_of`) and keeps no map. |
| `SVG_NAMESPACE`, `PROMPT_ROW_ICONS` | `web::SVG_NAMESPACE`, `WebPage::prompt_button`, `make_svg` | The same three icons, drawn with `createElementNS`. |

## class SettingsManager: state and Bark boxes (lines 286-470)

| JS | Rust | Notes |
| --- | --- | --- |
| `constructor` | `Manager::new`, the private `State` | The fields of the old object are the fields of `State`: settings, reply settings, the two epochs, the queues, the flags. |
| `_barkUrlOrDefault`, `_barkUrlTemplateOrDefault` | `settings::url_or_default`, `settings::url_template_or_default` | |
| `_barkOptionsFrom` | `BarkOptions::from_source`, `from_json`, with `Spelling::{Page, Server}` | The page spells names in camel case and the server in snake case. |
| `_barkOptionsForTest` | `BarkOptions::for_test_json` | The options of a test push, under the names of `/api/test-bark`. |
| `_showBarkOption` | `Manager::show_bark_option` | A box shows what the page kept. |
| `_syncBarkVolumeVisibility` | `Manager::sync_bark_volume_visibility` | The volume box shows for the level `critical` only. |
| `_handleBarkOptionChange` | `Manager::on_change`, `settings::change_for_input`, `BarkOption::read` | A value that the server would refuse goes back to the box and is not saved. The old script sent no request for it, and the Rust page sends none. |
| `_setElementPropertyById`, `_setFirstMatchText` | `SettingsPage::{set_text, set_html, set_value, set_checked, set_hidden, set_disabled, set_attr, set_class, set_text_of_first}` | The old function took a property name. The trait has one typed method for each. |
| `_syncBarkLinkFieldsVisibility`, `_syncBarkFieldsVisibility` | `Manager::sync_bark_link_fields_visibility`, `sync_bark_fields_visibility` | |
| `_setBarkDeviceKeyRevealed` | `Manager::set_bark_device_key_revealed`, `toggle_device_key` | Switches the box between `password` and `text`, and the icon, `aria-label` and `title` of the button. |

## class SettingsManager: loading, saving, applying (lines 472-800)

| JS | Rust | Notes |
| --- | --- | --- |
| `init` | `Manager::init` | One flight: callers that come while it runs wait for the same run (`Shared` future). |
| `loadSettings` | `Manager::load_settings`, `Settings::load`, `from_answer`, `server_read_error`, `from_server`, `from_storage` | The server first, then the copy under `ai-intervention-agent-settings`, then the defaults. An answer counts when its status is `success` and it has a `config` (`from_answer`). Any other answer sends the page to the saved copy, and that copy is judged then, so a broken copy is warned about after a 200 with an error status too. A `null` answer, and a `success` with a missing or `null` `config`, make the old script throw. The page warns with the message of Chrome and goes on (`server_read_error`). |
| `saveSettings` | `Manager::save_settings`, `Settings::storage_text` | |
| `updateSetting` | `Manager::update_setting`, `Settings::apply_edit` | Bumps the edit epoch, stores, saves, applies, sends. |
| `applySettings` | `Manager::apply_settings`, the seam `NotifyControl::update_config` | `Settings::notification_config` is the part that the notification manager takes. |
| `syncConfigToBackend` | `Manager::sync_config_to_backend` | Keeps the newest settings. At most one run is saving. |
| `_drainBackendConfigSyncQueue` | `Manager::drain_sync_queue`, `settings::sync_notice` | One status line for the last answer of a run. |
| `_postNotificationConfigToBackend` | `Manager::post_notification_config`, `settings::sync_outcome`, `Settings::backend_body` | The body has 25 camel-case keys from `enabled` to `barkRetract`. |
| `resetSettings` | `Manager::reset_settings`, `Settings::after_reset` | After the confirmation: defaults, except the Push URL and the Device Key. The custom sound goes too. |
| `updateUI` | `Manager::update_ui`, `show_language_choice` | |
| `getStatusIcon` | `status::Icon::{parse, html}` | An unknown word is the warning icon. |
| `updateStatus` | `Manager::update_status`, `status::rows` | Reads `NotifyControl::{is_supported, permission, audio_state}` and the page (`secure_context`, `origin`). |

## class SettingsManager: listeners, files, Bark base URL (lines 902-1450)

| JS | Rust | Notes |
| --- | --- | --- |
| `initEventListeners` | `Manager::init_event_listeners`, `Manager::handle`, `page::BINDINGS` | Once. The table lists each listener with its place, event and the `Event` that it makes. |
| the listeners on each row and box of the two lists | `BINDINGS` entries `followups_*`, `presets_*`, one on each list | The Rust page listens once on the list and finds the row from the target. A row that removes itself would otherwise drop a listener from inside its own callback. The events that reach the manager are the same. |
| `_wireCustomSoundControls` | `Manager::refresh_custom_sound`, `sound_picked`, `show_sound_error`, the seam `NotifyControl::{custom_sound, save_custom_sound, play_custom_sound, clear_custom_sound}` | Wired only when all four elements are in the page. The file work belongs to S8. |
| `initOpenConfigFileButton` | `Manager::init_open_config_file_button`, `open_config_file_info`, `disable_open_button` | One reason text for each way the button can be off. |
| `openConfigFileInIde` | `Manager::open_config_file_in_ide` | |
| `initBarkBaseUrlStatus` | `Manager::init_bark_base_url_status`, `render_base_url_status`, `copy_base_url` | Drawn once at start, again on the recheck button and after a language switch. |

## class SettingsManager: the dialog (lines 1451-1736)

| JS | Rust | Notes |
| --- | --- | --- |
| `showSettings` | `Manager::show_settings`, `open_panel`, `refresh_after_open`, `SettingsPage::{remember_focus, show_panel, listen_keys}` | The two reads go out after the panel shows. Their answers are dropped when the person changed something meanwhile. |
| `_setContainerSiblingsInert`, `_safelySetInert` | `WebPage::set_siblings_inert`, `set_inert` | The property where there is one, the attribute where the property throws. |
| `_attachSettingsKeydownHandler` | `SettingsPage::listen_keys`, `Manager::on_key` | The old script adds the listener at each open and removes it at each close. The Rust page adds it once and gates it with a flag, which acts the same. |
| `_focusSettingsPanelControl`, `_focusElementWithoutScroll` | `SettingsPage::{find_first_control, focus_first_control}`, `WebPage::focus_without_scroll` | The first control takes the focus 50 ms after the open (`FOCUS_DELAY_MS`). |
| `_refreshSettingsForOpen` | `Manager::refresh_settings_for_open` | |
| `hideSettings` | `Manager::hide_settings`, `SettingsPage::{hide_panel, restore_focus}` | |
| `testNotification` | `Manager::test_notification`, the seam `NotifyControl::send_test` | The lines of the answer come from S8's `describeTestResult`. |
| `testBarkNotification` | `Manager::test_bark`, `Settings::bark_test`, `settings::bark_test_outcome`, `bark_test_failed`, `SettingsPage::response_json_error` | The old script read the answer with `response.json()`, and the toast shows the message of that error. A body that is no JSON gets the message from a `Response` built over the text (`WebPage::response_json_error`), so each engine words it in its own way: Chrome has `Failed to execute 'json' on 'Response': ` in front. The host double builds the same text from `json_error`. |

## class SettingsManager: reply settings and language (lines 1737-2477)

| JS | Rust | Notes |
| --- | --- | --- |
| `loadFeedbackConfig` | `Manager::load_feedback_config`, `prompts::load_feedback`, `Manager::show_config_path` | `show_config_path` is not in this function of the old script. See the first difference below. A `null` answer makes the old script read `data.status` of null. The page logs a warning with the message of Chrome and keeps the defaults. |
| `updateFeedbackUI` | `Manager::update_feedback_ui` | |
| `_renderPromptSwitching`, `_fillPromptList` | `Manager::render_prompt_switching`, `SettingsPage::fill_rows` | |
| `_initPromptSwitching` | `page::BINDINGS` (`followups_*`, `presets_*`, `add_followup`, `add_preset`, `reply_*`) | |
| `_promptButton`, `_buildPromptRow` | `WebPage::prompt_button`, `build_row` | The same elements, classes, `data-action` and ARIA as the old row. |
| `_promptRowTexts` | `PromptKind::row_texts` | |
| `_syncPromptList` | `Manager::sync_prompt_list`, `prompts::list_view`, `SettingsPage::sync_rows` | |
| `_promptRowValues` | `SettingsPage::row_boxes` | |
| `_savePromptList` | `Manager::save_prompt_list`, `prompts::{followups_from_boxes, presets_from_boxes}` | A list that is not in the page reads nothing. That is not the same as no rows, which would empty the list on the server. |
| `_firstPromptBox` | `SettingsPage::focus_prompt` | |
| `_addPromptRow` | `Manager::add_prompt_row`, `PromptKind::can_add` | |
| `_actOnPromptRow` | `Manager::act_on_row`, `prompts::act` | Up, down and remove, with the place of the focus after each. |
| `_normalizeFeedbackCountdown` | `prompts::normalize_countdown`, `countdown_box` | |
| `_queueFeedbackConfigSaveFromUi` | `Manager::queue_feedback_update` | 800 ms of quiet (`FEEDBACK_DEBOUNCE_MS`), then one merged request. |
| `_cancelPendingFeedbackConfigUiSave` | `Manager::cancel_pending_feedback_ui_save` | |
| `_flushStaleFeedbackConfigSaveBeforeReset` | `Manager::flush_stale_feedback_save_before_reset` | |
| `_refreshFeedbackConfigForOpen` | `Manager::refresh_feedback_for_open` | |
| `_handleLanguageSelectChange` | S1: `I18n` switch and the listener on `#language-select` (`i18n.rs`). S9: `Manager::after_language_switch` | S1 owns the load of the locale, the epoch of the switch, `translateDOM` and the event `aiia:langchange`. S9 holds the new preference (`AIIA_CONFIG_LANG`) and queues the save. Only a switch that is still the newest runs the hook. |
| `_announceLanguageChange` | S1: `I18n` dispatches `aiia:langchange` | |
| `_refreshLanguageDependentTexts` | `Manager::refresh_language_dependent_texts`, the `Event::LangChanged` binding | On `aiia:langchange`. |
| `_queueLanguagePreferenceSave`, `_drainLanguagePreferenceSaveQueue`, `_postLanguagePreference` | `Manager::{queue_language_preference_save, drain_language_queue, post_language_preference}` | |
| `saveFeedbackConfig`, `_drainFeedbackConfigSaveQueue` | `Manager::{save_feedback_config, drain_feedback_queue, run_feedback_queue}` | |
| `_postFeedbackConfigUpdates` | `Manager::post_feedback_updates`, `prompts::feedback_save_outcome` | |
| `_showFeedbackConfigSaveResult` | `prompts::feedback_save_notice` | |
| `resetFeedbackConfig` | `Manager::reset_feedback_config`, `prompts::feedback_reset_outcome` | A `null` answer is logged at the level of an error, with the message of Chrome. The line on screen is the plain failure. |

## The end of the file

| JS | Rust | Notes |
| --- | --- | --- |
| `const settingsManager = new SettingsManager()` | `settings::init` makes one `Manager` and the context keeps it (`ctx.keep`) | |
| `module.exports` | dropped | The export served the old Node tests. The recorders load the script in `vm`. The Rust items are `pub` where a test needs them. |

## Behavior kept, and what differs

The console lines of the old script are kept, with their levels. `console.error` carries `Save settings failed`, `Sync
notification config to server failed` (a call that threw), `Open config file failed`, `Test notification failed`, `Bark
notification send failed`, `Bark test notification failed`, `Save feedback config failed` and `Reset feedback config
failed`. `console.warn` carries the other failed calls and the answers that said no. The second argument of a console
call is an error or an object that the engine formats. The Rust page prints one string, so the browser test compares the
level and the first string.

Five differences are known, and all are accepted.

- The box `#config-file-path` is filled by S9 when it reads `/api/get-feedback-prompts`
  (`Manager::show_config_path`: `meta.config_file`, and the attribute `data-i18n-value` goes). In the old page that
  was done by `fetchFeedbackPromptsFresh` (`multi_task.js:818-826`), which is not ported, so nothing else fills the box.
  The old page filled it a moment after load. S9 fills it at the first read of the answer, and again at each open.
- The lists listen once each, not once for each row (see above). No observable event differs.
- The key listener is added once and gated by a flag.
- A `null` answer makes the old script read a property of null, and the engine words that error. The Rust page words it
  as Chrome does (`Cannot read properties of null (reading 'status')`). That text is in the toast of a Bark test
  (`bark_test_outcome`) and in the first string of four console lines: the settings read (`Settings::server_read_error`),
  the reply read, the reply reset and the Bark test. The old page showed the message of whatever engine ran it. The
  browser test compares the first string up to the first colon, so the other engines pass, and it leaves the toast of the
  Bark test out in WebKit.
- A typed `Settings` holds values of the right JSON type only. The old object kept a hand-edited copy such as
  `"enabled": "yes"`, and the Rust page takes the default for it. The same holds for a reply setting that a server sends
  as the wrong type, such as a countdown of `"7"`. The page never writes such a value, and neither server sends one. The
  note at the top of `settings_rules/mod.rs` has the rule.

The fillers `{{name}}` of a message are rendered by the lookup of the page (`Lookup::render`, see `ui-join-1.md`).
`Manager::say_args` calls the seam `translate` with the arguments and does nothing else. It used to fill the fillers by hand,
because the first catalog gave back the stored text. Rows G-04, G-09 and the line `status.barkTestFailed` read the
filled text.

`showStatus` is S1's. With the dialog open, `success` and `warning` show a toast for 1.8 s, `error` for 6 s, and `info`
shows none.

## Template notes

- Keep every element id of the dialog: `#settings-panel` with its `role="dialog"` and `aria-modal`, `#settings-btn`,
  `#settings-close-btn`, the boxes of the notification and Bark options, the status rows, the two reply lists with their
  folds (`#resubmit-followups-fold`, `#suffix-presets-fold`), `#language-select`, `#open-config-file-btn` and the
  Bark base URL status item.
- Drop the script tag `/static/js/settings-manager.js?v={{ settings_manager_version }}` (`web_ui.html:2442`). The variable
  `settings_manager_version` (`web_ui.py:1338`) then has no reader.
- `AIIA_CONFIG_LANG` stays in the template. The page reads it at load and the language hook keeps it current.

## What the next slice needs

| Slice | Call |
| --- | --- |
| S2 (live updates) | Done in `ui-join-1`. S9 calls `ctx.seams().live.suppress_config_echo(Some(5000.0))` before each of four POSTs, and the driver of S2 keeps the window of `window.suppressLocalConfigChangedEcho` (`multi_task.js:981`: the later end wins, the default is 5000 ms). Row G-06 is in `s2_live.mjs`. |
| S2 (live updates) and S8 | Done in `ui-join-1`. S2 waits through `BoardHooks::settings_applied`, which S9 registers, for 3000 ms at most (`multi_task.js:2050-2068`, `NOTIFICATION_SETTINGS_WAIT_MS`). S8 starts its manager after `ctx.seams().settings_applied.wait()` (`app.js:2494-2503`), and looks the slot up in the waiting task because it runs before S9 in `registry.rs`. |
| S1 (foundation) | Done in `ui-join-1`. `Lookup::render` is real and `Manager::say_args` is the call to the seam alone. |
| The owner of `AppCtx.prompts` | The old page asks for `/api/get-feedback-prompts` three times at load (`multi_task.js:4176`, `settings-manager.js:483`, `multi_task.js:3962`), and S9 asks again at each open of the dialog. S9 keeps both of its calls, because the dialog needs the whole answer. A merged first fetch (`architecture.md`) is for the owner of `AppCtx.prompts`. `Manager::load_feedback_config` is the one place in S9 to change. |
| S4 (shortcuts) | The dialog handles Escape and Tab itself while it is open. The platform key plus `,` clicks `#settings-btn` (`keyboard-shortcuts.js:232`). Do not bind Escape for the dialog. The old `app.js` also rewrites the hints in `#shortcuts-fold` for macOS (`Cmd+Enter`, `Option+C`). Until S4 does that, the dialog shows the plain `Ctrl` and `Alt` text of the template. The browser test compares the hints after `Cmd+` became `Ctrl+` and `Option+` became `Alt+`. |
| The owner of `fetchFeedbackPromptsFresh` | Its box write (`multi_task.js:818-826`) is done by `Manager::show_config_path`, so that function can stay dropped. If it is ported with the write, one of the two writers can go. Both write the same value. |
| S8 (notifications) | Done in `ui-join-1`. `Notifications` implements `NotifyControl` (`notifications/control.rs`) and fills the slot `notify_control` in its `init`. The dialog reads it at call time. S8 starts its manager after the gate and gets `update_config` from each `applySettings`. |
| Any slice that reads a Bark or sound setting | Take it from `NotifyControl::update_config` (a `NotificationConfig`), not from the page. |
| Cutover | Remove the script tag and the variable named under Template notes. |

## Size

`cargo xtask build-ui`, brotli:

| | boot.js | app.js | app_bg.wasm | Total |
| --- | --- | --- | --- | --- |
| Base `bb4f9470` | 323 | 8,167 | 146,473 | 154,963 |
| With S9 | 323 | 9,446 | 207,656 | 217,425 |
| S9 adds | 0 | 1,279 | 61,183 | 62,462 |
| With S9, after the fixes of the continuation run | 323 | 9,507 | 209,649 | 219,479 |

The budget is 430,000 bytes. The fixes of the continuation run (the null answers and the Bark message) added 2,054
bytes to the total. S10 is already in the base. The slice makes `settings-manager.js` unneeded on the page. Its
brotli copy is 12,863 bytes for the minified file and 17,709 for the plain one.
