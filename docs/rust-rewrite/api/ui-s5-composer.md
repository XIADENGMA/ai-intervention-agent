# API map: ui-s5-composer (slice S5)

JavaScript sources of S5: `feedback_options_dock.js`, `feedback_char_counter.js`, `feedback_textarea_height.js` and
`slash-commands.js` (all), `multi_task.js:2861-2890` and `:3079-3220`, and `app.js:1341-1716` and `:2314-2351`.
Rust: `aiia-ui-core::{options_dock, textarea_height, code_paste, options_display, slash_geometry}` with the rules of
`ui-composer.md` (`bytes`, `slash`, `slash::picker`), `aiia-ui::{composer_widgets, options_view, options_dock,
textarea_height, char_counter, code_paste, slash_menu}`, and the helpers `aiia-ui-web::{clipboard_read, focus,
number_format, resize_watch, events}`.

`slash-commands.js` is shared with the VS Code extension (`packages/vscode/slash-commands.js`). The JavaScript files and
their `.min.js` builds stay in the tree. Only the page's own use is ported.

Every row is ported and checked against the old script, unless the Rust column says `dropped` or `none`. The Notes
column gives the reason for a drop and the quirks of a port. Other slices reach a piece through `AppCtx::seams()` where
the Rust column names a seam.

## What S5 gives the page

| Piece | Rust | Started by |
| --- | --- | --- |
| Option boxes and the placeholder of the answer box | `aiia_ui::options_view::{OptionsWidget, WebPage}`, the seam `OptionsView::{show, remember, show_remembered, placeholder}` | `composer_widgets::init`, first |
| Options dock (tray, grip, pin button) | `aiia_ui::options_dock::{WebDockPage, init}` over `aiia_ui_core::options_dock::Dock` | the same, second |
| Height of the answer box | `aiia_ui::textarea_height::{WebHeightPage, Settle, init}` over `aiia_ui_core::textarea_height::HeightBinding` | third |
| Byte counter | `aiia_ui::char_counter::{Counter, init}`, the seam `CounterControl::refresh` | fourth |
| Insert code (button, dialog, Alt+C flow) | `aiia_ui::code_paste::{WebPastePage, init}` over `aiia_ui_core::code_paste::CodePaste`, the seam `CodeInsert::insert_from_clipboard` | fifth |
| Slash list | `aiia_ui::slash_menu::{SlashMenu, init}` over `slash::picker::Picker` and `slash_geometry` | sixth. No seam. It works through DOM events. |

S5 adds one step to `registry::INITS`: `composer-widgets`, which runs `composer_widgets::init`. The step starts the six
widgets in the order of the table. Each widget keeps its listeners, observers and timers as guards in the context
(`AppCtx::keep`), so `teardown()` drops them all.

Each seam has a recording double in `seams::doubles` (`RecordingOptions`, `RecordingCounter`, `RecordingCodeInsert`).
A slice that calls a seam before S5 has started sees the call in the double and nothing on the page.

Seven exports of the WASM module let the browser test reach the seams before the slices that call them have landed. Each
gives `false` when no page is running. A later slice may drop them:

| Export | What it does |
| --- | --- |
| `set_task_state(tasks_json, active)` | Puts a task list and an active task into `AppCtx` (`tasks`, `active`). Stands in for S2 and S3. |
| `save_option_ticks(id, ticks_json)` | Saves the ticks of a task, as `saveComposerState` of S3 does. |
| `show_options(options_json, defaults_json)` | `OptionsView::show`. |
| `remember_options(id, options_json, defaults_json)` | `OptionsView::remember`. |
| `show_remembered_options()` | `OptionsView::show_remembered`. |
| `set_feedback_placeholder(text)` | `OptionsView::placeholder`. |
| `insert_code_from_clipboard()` | `CodeInsert::insert_from_clipboard`, the way Alt+C of S4 starts it. |

## Proof files

Each recorder runs the old script in a Node `vm` context against a model of the page. It writes the vectors. The same run
twice gives the same bytes. Each replay test reads the vectors and compares the Rust result with the recorded one.
Behavior that needs a real layout engine (focus, selection, IME, geometry) is checked in the browser, by
`tools/browser/s5_composer.mjs`. See `frontend/evidence/ui-s5-composer.md`.

| Rust module | Recorder (`tools/golden/js/`) | Vectors (`contract/vectors/`) | Replay test (`crates/aiia-ui-core/tests/`) |
| --- | --- | --- | --- |
| `options_dock` | `ui_options_dock.mjs` | `ui_options_dock.json.gz` | `vectors_ui_options_dock.rs` |
| `textarea_height` | `ui_textarea_height.mjs` | `ui_textarea_height.json.gz` | `vectors_ui_textarea_height.rs` |
| `code_paste` | `ui_code_paste.mjs` | `ui_code_paste.json.gz` | `vectors_ui_code_paste.rs` |
| `options_display` | `ui_options_display.mjs` | `ui_options_display.json.gz` | `vectors_ui_options_display.rs` |
| `slash_geometry` | `ui_slash_geometry.mjs` | `ui_slash_geometry.json.gz` | `vectors_ui_slash_geometry.rs` |
| `bytes`, `slash`, `slash::picker` | see `ui-composer.md` | | |

The mutation checks of each module are in `decisions/ui-s5-composer.tsv`.

## feedback_options_dock.js

Rust: `aiia_ui_core::options_dock` for the rules and the state (`Dock<P: DockPage>`), `aiia_ui::options_dock` for the
page. Browser rows D-04 and D-05.

| JS | Rust | Notes |
| --- | --- | --- |
| `STORAGE_KEY`, `PIN_STORAGE_KEY`, `SCHEMA_VERSION`, `MIN_HEIGHT_PX`, `MAX_STORED_HEIGHT_PX`, `ARROW_STEP_PX`, `PAGE_STEP_PX`, `VIEWPORT_MAX_PERCENT`, `RESERVE_MARGIN_PX`, `HEIGHT_VAR`, `RESERVE_VAR`, `UNPINNED_CLASS` | same names in `options_dock` | The numbers are `f64`, as a stored number is. |
| `LIST_ID`, `HANDLE_ID`, `DOCK_ID`, `PIN_BUTTON_ID` | `Els::{options_container, options_resize_handle, options_dock, options_pin_btn}` | `aiia_ui_web::els` finds each element once at boot. |
| the class that `init` toggles while a drag runs | `DRAGGING_CLASS` | `is-dragging`. A literal inside `init`, named here. |
| `activeBinding`, `disconnectActiveBinding` | the guards that `AppCtx::keep` holds | One start per page, so there is no second binding to replace. `ctx.dispose()` drops the nine listeners and the observer. |
| `finiteNumberOrNull` | private `finite` | |
| `clampHeight` | `clamp_height` | |
| `normalizeStoredHeight` | `normalize_stored_height` | |
| `resolveKey` | `resolve_key`, `KeyResolution` | |
| `readPersistedHeight`, `readPersistedPinned` | `read_persisted_height(raw)`, `read_persisted_pinned(raw)` | They take the stored text. The page reads the key (`DockPage::stored`). |
| `persistHeight` | `Dock::persist_height`, `height_write`, `HeightWrite` | |
| `persistPinned` | private `Dock::persist_pinned`, `pin_write`, `PinWrite` | |
| `init` | `Dock::new`, `aiia_ui::options_dock::init` | `Dock::new` reads the two keys, writes the height and applies the pin, as the first lines of `init` do. `init` of the page then binds the listeners in the old order: pin click, `pointerdown`, `pointermove`, `pointerup`, `pointercancel`, `lostpointercapture`, `keydown`, `dblclick`, `focus`, window `resize`, and the `ResizeObserver` on the list. |
| the functions inside `init`: `currentHeight`, `heightBounds`, `sync`, `applyPinned`, `onPinClick`, `writeHeight`, `resizeTo`, `endDrag`, `onPointerDown`, `onPointerMove`, `onKeyDown`, `onDoubleClick` | `Dock::{current_height, height_bounds, sync, apply_pinned, on_pin_click, write_height, resize_to, on_pointer_end, on_pointer_down, on_pointer_move, on_key_down, on_double_click}` | `DockPage` is what the dock asks of the page (rectangles, scroll, variables, classes, pointer capture, storage, clock). The handlers that stop the default action return `true`. |
| the `pinnable` fallback (a tray or a button that is missing) | dropped | The shell has both, and `Els::bind` refuses a page that lacks one. `Dock::new` still takes the flag. |
| `window.AIIA_FEEDBACK_OPTIONS_DOCK` | dropped | A test hook. Nothing in the page reads it. |
| the `DOMContentLoaded` wait | the step `composer-widgets` | |

## feedback_textarea_height.js

Rust: `aiia_ui_core::textarea_height` and `aiia_ui::textarea_height`. Browser row D-07.

| JS | Rust | Notes |
| --- | --- | --- |
| `STORAGE_KEY`, `SCHEMA_VERSION`, `MIN_HEIGHT_PX`, `MAX_HEIGHT_PX`, `DEBOUNCE_MS`, `TARGET_ID` | same names in `textarea_height` | `DEBOUNCE_MS` is `u32`, the others as in the old file. |
| `activeResizeBinding`, `disconnectActiveResizeBinding` | the guards that `AppCtx::keep` holds (`ResizeWatch`, `Settle`, the two fallback listeners) | Dropping `Settle` cancels the timer that waits. |
| `_clamp` | `clamp` | |
| `readPersistedHeight` | `read_persisted_height(raw)` | |
| `persistHeight` | `persist_text`, `persist_height` | |
| `_inlineHeight` | `HeightPage::inline_height` | |
| `applyPersistedHeight` | `HeightBinding::apply_persisted` | The height that it applies is remembered as accounted for, so the observer does not save it back. |
| `setupResizeObserver` | `aiia_ui::textarea_height::{init, Settle}`, `HeightBinding::on_settled` | `Settle` restarts one timer of 150 ms on each size report. Without a `ResizeObserver` the box listens for `mouseup` and `touchend`, as the old file does. |
| `init` | `aiia_ui::textarea_height::init` | |
| `window.AIIA_FEEDBACK_TEXTAREA_HEIGHT` | dropped | A test hook. Nothing in the page reads it. |

## feedback_char_counter.js

The rules are in `aiia_ui_core::bytes`, mapped name by name in `ui-composer.md`. This table adds the page. Rust:
`aiia_ui::char_counter`. Browser row D-08.

| JS | Rust | Notes |
| --- | --- | --- |
| `TARGET_ID`, `COUNTER_ID`, `WARN_PERCENT`, `WARN_CLASS`, `DANGER_CLASS`, `LIMIT_ATTRIBUTE`, `I18N_KEY` | `bytes::*` | `Els::{feedback_text, feedback_char_counter}` find the two elements. |
| `_t`, `FALLBACK_TEXT`, `_wireBytes`, `_readLimit`, `_nearLimit`, `_resolveLabel`, `_applyThresholdClass` | `bytes::*` | See `ui-composer.md`. |
| `_formatCount` (the call of `Intl.NumberFormat`) | `bytes::format_count` over `aiia_ui_web::number_format::format` | The call goes through `Reflect`. A missing or throwing `Intl` gives `None`, so the plain number shows. |
| `updateCounter` | `Counter::view`, `Counter::update`, private `translated_label` | `view` takes the translator as an argument. `update` writes the text, the class and the `hidden` attribute and gives the byte count. `translated_label` fills `{{size}}` in the translator's answer when the translator hands the template back, as the lookup of the page does until it renders messages. |
| `handleInput` | the `input` listener of `char_counter::init` | |
| `refresh` | `Counter::update`, the seam `CounterControl::refresh` | S3 and S4 call it after they set the text of the box without an `input` event. |
| `init`, `activeBinding` | `aiia_ui::char_counter::init`, the guards of `AppCtx::keep` | |
| `window.AIIA_FEEDBACK_CHAR_COUNTER` | the seam `CounterControl` | `multi_task.js:422` is the only reader. It calls `refresh`. The underscore names were test hooks. |

## slash-commands.js

The rules and the state are in `aiia_ui_core::slash` and `slash::picker`, mapped in `ui-composer.md`. S5 owns the
geometry and the page. Rust: `aiia_ui_core::slash_geometry` and `aiia_ui::slash_menu::SlashMenu`. Browser rows D-25 to
D-28. This table has a row for every name of the old file. The first rows repeat the names of the rules with their Rust
names, so that this map covers the whole file. The later rows are the geometry and the page.

| JS | Rust | Notes |
| --- | --- | --- |
| `ATTRIBUTE`, `SKILLS_PATH`, `ID_PREFIX`, `FRESH_MS`, `FAILURE_BACKOFF_MS`, `FETCH_TIMEOUT_MS`, `MAX_QUERY_LENGTH`, `MAX_ITEMS`, `MAX_ROWS` | same names in `slash` | `data-aiia-slash-commands`, `/api/skills`, `aiia-slash-`, 60 s, 15 s, 5 s, 64, 2000 and 300. |
| `WHITESPACE`, `WORD_BOUNDARY` | private `is_space_unit`, inside `boundary_index` | |
| `FALLBACK_TEXT`, `_t` | `label_text` | |
| `findTrigger` | `find_trigger`, `Trigger` | |
| `normalizeItems` | `normalize_items`, `items_from_payload`, `Item`, `Kind` | |
| `isSubsequence`, `boundaryIndex`, `scoreItem`, `rankItems` | `is_subsequence`, `boundary_index`, `score_item`, `rank_items` | |
| `state` | `Picker` | |
| `isSlashTextarea`, `isOpen` | the flag `Field.is_slash_textarea`, which `SlashMenu` sets from the attribute of the box; `Picker::is_open` | |
| `resolveEndpoint`, `isFresh`, `inBackoff` | `endpoint`, `is_fresh`, `in_backoff` | |
| `accept`, `move` | `Picker::accept`, `replacement`, `Replacement`; private `Picker::step` | `move` wraps at both ends. |
| `POPUP_MAX_HEIGHT`, `POPUP_MIN_HEIGHT`, `POPUP_MAX_WIDTH`, `POPUP_MIN_WIDTH`, `POPUP_GAP`, `VIEWPORT_MARGIN` | same names in `slash_geometry` | 320, 96, 560, 260, 6 and 8. |
| `position` | `slash_geometry::place`, `Rect`, `Viewport`, `Anchor`, `Placement`, `Place`; `SlashMenu::position` | `place` says where the list goes, or that it closes. `Math.round` halves go up, as in the old file. `SlashMenu::position` reads the rectangle, the viewport and the document height and writes the five style values. |
| `revealRow` | `slash_geometry::reveal`; `SlashMenu::reveal_row` | |
| `onViewportChange`, `startTracking`, `stopTracking` | `SlashMenu::on_viewport_change`; the four listeners of `slash_menu::init` | The listeners for the window (`resize`, `scroll` in capture) and the visual viewport (`resize`, `scroll`) are added once and do nothing while the list is closed. The old file adds them when the list opens and removes them when it closes. |
| `ensurePopup` | `SlashMenu::ensure_popup` | The list element is made once in the body, and again if something removes it. It has the listeners `mousedown`, `pointerdown`, `mousemove` and `click`. |
| `buildRow` | `SlashMenu::build_row`, `slash::{row_view, RowView}`; the class `aiia-slash-item` (`ROW_CLASS`) | |
| `setActive` | `Picker::set_active`, `SlashMenu::dom_set_active` | |
| `close`, `render`, `update` | `Picker::{close, update}`, `SlashMenu::{dom_close, close, follow_picker, rebuild, update}` | After each call into the picker, `follow_picker` closes the list in the document if the picker closed it. |
| `loadItems`, `refreshInBackground` | `Picker::{start_load, finish_load}`, `SlashMenu::{load, finish}`, `Waiter` | One request serves every caller that arrives while it is on its way. The address comes from `#aiia-config` `data-server-url`, read when a load starts. The request goes through `AppCtx::http()` with the time-out `FETCH_TIMEOUT_MS` (5 s). |
| `replaceRange` | `SlashMenu::replace_range`, `slash::Replacement` | The edit is `execCommand("insertText")`, so undo works. The list is closed in the document first, so the one `input` event of the edit finds it closed. |
| `onKeydown`, `consume` | `SlashMenu::on_keydown`, `Picker::key`, the flag `KeyOutcome.consume`, `slash_menu::consume` | A capture listener on `document`. `consume` is `preventDefault` and `stopImmediatePropagation`. |
| `onInput`, `onCompositionEnd` | `SlashMenu::on_input` | The handler has no composition check, as the old one. The menu filters while a composition runs (row D-26). |
| `onKeyup`, `onClick` | `SlashMenu::on_attached_event` | |
| `onPopupClick`, `onPopupPointerDown`, `onPopupMouseMove` | `SlashMenu::on_popup_click`, the `pointerdown` closure of `ensure_popup`, `SlashMenu::on_popup_move` | |
| `onFocusOut`, `onDocumentPointerDown`, `onPointerEnd`, `onVisibilityChange` | `SlashMenu::{on_focus_out, on_pointer_down, on_visibility}`, the `pointerup` and `pointercancel` closures of `init` | |
| `listeners` | `slash_menu::init` | Ten listeners on `document`, in the old order and with the old capture flags, and the four of the table above. |
| `destroy`, `reset` | `Drop for SlashMenu`, `Picker::reset` | `teardown()` removes the list element and every listener. |
| `api`, `window.AIIASlashCommands` | dropped | Nothing in the page reads it. The VS Code extension keeps its own copy. |

## multi_task.js:2861-2890 and :3079-3220

Rust: `aiia_ui_core::options_display` for the rules, `aiia_ui::options_view` for the page. Browser row D-06 (the boxes
and their ticks).

| JS | Rust | Notes |
| --- | --- | --- |
| `rememberTaskOptionSet` | `OptionsView::remember`, `options_display::remembers`, `state::OptionSet` | A task that is not in the list, or is completed, is not remembered. The record is `TaskLocal::option_set` in `AppCtx::per_task`. The JS holds it in `taskOptionSets`, which S3 owns. |
| `showRememberedOptionsOfActiveTask` | `OptionsView::show_remembered`, `options_display::show_remembered` | Reads the active task, the remembered options and the saved ticks from `AppCtx` when it runs. |
| `updateFeedbackPlaceholder` | `OptionsView::placeholder`, `options_display::update_placeholder`, `PlaceholderPage`, `PLACEHOLDER_KEY` | A blank text gives the translated default and puts back the key `data-i18n-placeholder`, so a change of language translates it again. |
| `updateOptionsDisplay` | `OptionsView::show`, `options_display::update_options_display`, `OptionsPage`, `Want`, `OptionBox`, `signature`, `box_id` | The container keeps `data-rendered-signature` and `data-rendered-task-id`, as the old `dataset` did. `_debugLog` lines are dropped (debug level). |
| the ids `options-container`, `separator`, `feedback-text` | `CONTAINER_ID`, `SEPARATOR_ID`, `ANSWER_ID` | |
| `taskOptionsStates` (read here, owned by S3) | `TaskLocal::options_state` | The saved ticks of the task. S3 writes them. |

The boxes keep the old markup: `div.option-item` holding `input#option-N` (a checkbox, `value` the text of the option,
`data-recommended="true"` when the AI recommends it) and `label[for=option-N]`. S4 reads the ticks from these boxes.

## app.js:1341-1716 and :2314-2351

Rust: `aiia_ui_core::code_paste` for the rules and the order of events (`CodePaste<P: PastePage>`),
`aiia_ui::code_paste` for the page. Browser rows D-29 and D-30.

| JS | Rust | Notes |
| --- | --- | --- |
| `insertCodeFromClipboard` | `CodePaste::{begin_read, on_read_timeout, on_read_result}`, `aiia_ui::code_paste::start_read`, the seam `CodeInsert::insert_from_clipboard` | The clipboard call starts inside the click handler, before any `await`, because Safari wants it so. The wait holds the flow weakly. The timer is `READ_TIMEOUT_MS` (1,500 ms). |
| `_fillCodePasteDialogIfEmpty` | private `CodePaste::fill_dialog_if_empty` | |
| `buildMarkdownCodeFence` | `build_markdown_code_fence` | |
| `insertCodeBlockIntoFeedbackTextarea` | `CodePaste::insert_code_block`, `plan_insert`, `AnswerCursor`, `InsertPlan`; `WebPastePage::{answer_cursor, insert_into_answer}` | The splice works on the string of the browser (`JsString`), so a lone surrogate in the box stays. A bubbling `input` event follows (`events::dispatch_bubbling`). |
| `getClipboardFailureHint` | `failure_hint_key`, `ReadFailure`, `HINT_HTTP`, `HINT_DENIED`, `HINT_EMPTY`, `HINT_TIMEOUT`, `HINT_NO_TEXT`, `HINT_DEFAULT` | |
| `_codePasteModalPreviouslyFocusedElement` | private field `CodePaste::previous` | |
| `_codePasteModalKeydownWired`, `installCodePasteModalKeydownHandler`, `removeCodePasteModalKeydownHandler` | private field `CodePaste::keydown_wired`, `PastePage::set_keydown_listener` | The page adds one `keydown` listener on `document` at start and sets a flag (`armed`). The listener does nothing while the flag is down. The old page adds the listener when the dialog opens and removes it when it closes. |
| `_codePasteModalFocusTimerId`, `_codePasteModalFocusGeneration`, `clearCodePasteModalFocusTimer`, `scheduleCodePasteModalTextareaFocus` | `PastePage::{start_focus_timer, cancel_focus_timer}`, `CodePaste::on_focus_timer` | The generation counter is dropped. A timer guard that cancels on drop does the same work. |
| `_isCodePasteModalOpen` | `PastePage::dialog_is_open` | The panel has the class `show`. |
| `focusCodePasteModalTextarea`, `focusCodePasteModalRestoreTarget` | `PastePage::{focus_dialog_textarea, focus_element}`, `aiia_ui_web::focus::focus_without_scroll` | Focus with `preventScroll`, then plain focus when that throws. |
| `openCodePasteModal` | `CodePaste::open_dialog` | |
| `closeCodePasteModal` | `CodePaste::close_dialog` | |
| `_setContainerSiblingsInert`, `_safelySetInert` | `inert_targets`, `Tree`, `aiia_ui::code_paste::WebTree`, `PastePage::set_background_inert` | The `inert` attribute (risk R-19). The walk is generic, so S9 can reuse it. |
| `handleCodePasteModalKeydown` | `CodePaste::on_keydown`, `KeyFacts`, `KeyOutcome`, `aiia_ui_web::focus::trap_tab_focus` | `DOMSecurity.trapTabFocus` has its port here. S9 can call it. |
| `handleCodePasteInsertClick` | `CodePaste::on_insert_click` | |
| `handleCodePasteBackdropClick` | `CodePaste::on_backdrop_click` | |
| `bindCodePasteModalControls` | `aiia_ui::code_paste::init` | Binds the insert button of the answer box, the close, cancel and insert buttons of the dialog, the backdrop and the keys. It registers the seam. |
| `SUBMIT_BTN_ORIGINAL_HTML` (line 1715) | none | The range ends one line after the keydown handler. The name belongs to S4. |

## Template notes

For the shell that replaces `templates/web_ui.html`:

- Keep `#options-dock`, `#options-container`, `#options-resize-handle`, `#options-pin-btn`, `#separator`,
  `#feedback-text` with the attribute `data-aiia-slash-commands`, `#feedback-char-counter` with `data-max-bytes`,
  `#insert-code-btn`, the dialog `#code-paste-panel` with `#code-paste-title`, `#code-paste-close-btn`,
  `#code-paste-hint`, `#code-paste-textarea`, `#code-paste-cancel-btn` and `#code-paste-insert-btn`, and
  `#aiia-config` with `data-server-url`. The list of ids is in `aiia-ui-web/src/els.rs`.
- Drop the script tags of `feedback_textarea_height.js`, `feedback_options_dock.js`, `feedback_char_counter.js` and
  `slash-commands.js`.
- The variables `feedback_textarea_height_version`, `feedback_options_dock_version`, `feedback_char_counter_version`
  and `slash_commands_version` then have no reader. `feedback_text_max_bytes` stays.
- The slash list needs the style rules of `.aiia-slash-popup` and `.aiia-slash-item` that the old page has.

## What the next slice needs

| Slice | Call |
| --- | --- |
| S2 and S3 (task list, switch, details) | Call `seams.options.remember(id, options, defaults)` when a task's details arrive. Call `seams.options.show(options, defaults)` for the active task, `seams.options.show_remembered()` right after the active task changed, and `seams.options.placeholder(Some(text))` or `None` for the placeholder. Fill `AppCtx::{tasks, active}` and `per_task` before the call, because the widget reads them when it runs. |
| S3 (composer state) | Call `seams.counter.refresh()` after `restoreComposerInputs` and `clearComposerInputs`. Write the ticks to `TaskLocal::options_state`. |
| S4 (shortcuts and submit) | Bind Alt+C to `seams.code_insert.insert_from_clipboard()`. Keep the checks of the old handler: `event.repeat` does nothing, and no shortcut runs while a dialog is open (`_isAriaModalOpen`). Call `seams.counter.refresh()` after a submit clears the box. Read the ticks from `#options-container input[type=checkbox]` (`data-recommended` marks the AI's pick). |
| S4, order of listeners | Register the `keydown` listeners of `document` in an `init` that runs before `composer-widgets`, as `registry::INITS` already does. The code dialog's listener comes after them, as in the old page, where it was added last. |
| S9 (settings dialog) | Reuse `aiia_ui_web::focus::trap_tab_focus` and `aiia_ui_core::code_paste::{Tree, inert_targets}` for the dialog. The foundation map lists `DOMSecurity.trapTabFocus` for S9. It is here already. |
| S7 (rendering) | `DOMSecurity.createCopyButton` is listed as S5 in `ui-ui-foundation.md`. Its only user is `processCodeBlocks` (`app.js:781`), which is S7's code. S5 did not port it. |
| Any slice | `AppCtx::seams()` panics after the teardown. A callback that may run later must hold the flow weakly, as `code_paste::start_read` and `slash_menu::load` do. |

## Documented differences

| What | Old page | Rust page |
| --- | --- | --- |
| Label of the byte counter | The translation of `feedback.byteCounter` with `{{size}}` filled in. | The same text. The counter fills `{{size}}` itself (`translated_label`), because `FlatCatalog::render` of `aiia-ui/src/i18n.rs` (S1) hands the template back. Any other text with `{{name}}` or a plural block stays raw on the page until that `render` is connected to `aiia_ui_core::i18n::render_message`. |
| Dock without tray or button | Stays pinned. | Not possible. The shell has both. |
| Listeners of the code dialog | Added when the dialog opens, removed when it closes. | Added once and gated. Escape and Cmd/Ctrl+Enter close the dialog from inside the listener, which a guard must not drop. |
| Listeners for the place of the slash list | Added when the list opens, removed when it closes. | Added once and gated, for the same reason. |
| Focus generation counter | A counter that makes a late focus timer do nothing. | None. Cancelling the timer does the same. |
| Failed clipboard read in the console | `Clipboard read failed:` and the error object. | The same words and the name and message of the error as one text. A call that throws before it returns a promise is reported one task later. |
| Insert with no answer box | Shows the success toast and drops the code. | The same. The shell always has the box. |
| Redraw of the boxes for the same task with other options | Keeps the ticks by place. | The same. |
| A stored number beyond the range of a double | `JSON.parse` gives `Infinity`. | `serde_json` refuses it, so the key reads as absent. Only a hand-edited store shows it. |
| An id of `__proto__` and options that are not a list | Handled as the object model of JavaScript does. | Not modeled. The typed seam cannot pass them. |
| Globals `AIIA_FEEDBACK_OPTIONS_DOCK`, `AIIA_FEEDBACK_TEXTAREA_HEIGHT`, `AIIASlashCommands` | Set on `window`. | None. `AIIA_FEEDBACK_CHAR_COUNTER.refresh` is the seam `CounterControl`. |

## Size

`cargo xtask build-ui` and `cargo xtask size-gate`, brotli. The size of the final build is in
`frontend/evidence/ui-s5-composer.md`. The budget is 430,000 bytes.
