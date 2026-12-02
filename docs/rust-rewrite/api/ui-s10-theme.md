# API map: ui-s10-theme (slice S10)

JavaScript sources of S10: `theme.js`, `state.js`, `tri-state-panel.js`, `tri-state-panel-bootstrap.js`,
`tri-state-panel-loader.js` and `keyboard_shortcut_help.js` (all), and `app.js:153-603` (the sprout of the
no-task page, mapped in `ui-lottie.md`).
Rust: `aiia-ui-core::{theme, state_machine, tri_state, shortcut_help}`,
`aiia-ui::{theme, tri_state, shortcut_help, animations}`, `aiia-ui-lottie`.

`state.js`, `tri-state-panel*.js` and `code-highlight.js` are shared with the VS Code extension. The
JavaScript files stay in the tree. Only the page's own use is ported.

Every row is ported and checked against the old script, unless the Rust column says `dropped` or `none`. The Notes column
gives the reason for a drop and the quirks of a port. Other slices reach a piece through `AppCtx::seams()` where the
Rust column names a seam.

## What S10 gives the page

| Piece | Rust | Started by |
| --- | --- | --- |
| Theme | `aiia_ui::theme::Manager`, the seam `ThemeControl::toggle` | `registry::INITS` step `theme` |
| Tri-state panel | `aiia_ui::tri_state::{Controller, mount}` | step `tri-state` |
| Shortcut help | `aiia_ui::shortcut_help::Help`, the seam `ShortcutHelp::show` | step `shortcut-help` |
| Sprout | `aiia_ui::animations`, the seam `Animations::{sync_playback, retire, reactivate}` | step `animations` |

S10 adds four steps to `registry::INITS`, in this order: `theme`, `tri-state`, `shortcut-help`, `animations`. The sprout
reads the palette when it starts, so the theme comes before it. The theme step also queues a small task behind the first
translation of S1, which writes the labels of the toggle buttons once more. The old page translated before `theme.js`
ran, so its label stayed.

Three exports of the WASM module let a browser test reach the seams before the slices that call
them have landed: `toggle_theme() -> bool`, `show_shortcut_help() -> bool` and
`animation_call(name) -> bool`. Each gives `false` when no page is running. A later slice may drop them.

## theme.js

The rules are replayed against the old script: `contract/vectors/ui_theme.json.gz` (220 random and
about 35 curated scenarios, 2,318 snapshots), recorder `tools/golden/js/ui_theme.mjs`, replay
`crates/aiia-ui/tests/vectors_ui_theme.rs`. `ThemeCore` answers each event with a list of `Op`. The page runs
the list.

| JS | Rust | Notes |
| --- | --- | --- |
| `ThemeManager` | `aiia_ui::theme::Manager` over `aiia_ui_core::theme::ThemeCore` | ported |
| `STORAGE_KEY` | `theme::STORAGE_KEY` | `theme-preference`. The inline script of the page head reads the same key. |
| `THEMES` | `theme::Theme` | `Auto`, `Light`, `Dark` and `Other(String)`. `init` takes the stored text without a check, so `Other` keeps a text that is none of the three. It shows no `data-theme`, the dark `theme-color` and the label of `auto`. |
| `currentTheme` | `ThemeCore::theme`, the signal `AppCtx::theme` | The signal always holds the setting. |
| `systemPreference` | `ThemeCore::effective`, `System` | |
| `mediaQuery`, `detectSystemPreference`, `getSystemPreferenceMediaQuery` | `ThemeDom::prefers_light`, `InitInput::prefers_light` | `None` when the browser has no `matchMedia`. |
| `handleSystemPreferenceChange`, `listenSystemPreference`, `systemPreferenceListenerInstalled` | `ThemeCore::system_changed`, `Op::WatchSystem` | Asked once. |
| `applyTheme` | private `ThemeCore::apply`: `Op::Html`, `Op::Meta`, `Op::Announce` | |
| `updateMetaThemeColor` | `Op::Meta`, `DARK_COLOR`, `LIGHT_COLOR` | `#1a1a1f` and `#f8fafc`. The page makes the tag when it is missing. |
| `savePreference`, `loadPreference` | `Op::Save`, `ThemeDom::saved` | A failed save is a console warning, as before. A failed read is a miss and gives no warning, because `aiia_ui_web::storage::Store` hides it for every slice. |
| `createToggleButton`, `insertToggleButton` | dropped | Nothing calls them. The template holds the button. |
| `toggleThemeInternal`, `toggle` | `ThemeCore::toggle`, `Manager::toggle`, the seam `ThemeControl::toggle` | An effective theme of light goes to dark, anything else to light. |
| `updateToggleButton` | `Op::Buttons { light, auto, label }`, `Label::{key, text}` | Writes `is-light`, `is-auto`, `aria-label` and `title` of each `.theme-toggle-btn`. |
| `bindExistingButtons` | `Op::Bind(index)` | A click listener and `data-theme-bound="true"`, once per button. |
| `handleStorageChange`, `setupStorageSync`, `storageSyncListenerInstalled` | `ThemeCore::storage_changed`, `Op::WatchStorage` | Only the key `theme-preference`, only one of the three words, and only a value that differs from the setting. |
| `setupLanguageSync`, `languageSyncListenerInstalled` | `ThemeCore::language_changed`, `Op::WatchLanguage` | The label is written again after each `aiia:langchange`. |
| `init(options)` | `Manager::init(&Theme)`, `aiia_ui::theme::init(ctx)` | `options.defaultTheme` is the argument. The old script ran at `DOMContentLoaded`. |
| `setTheme`, `getTheme`, `getEffectiveTheme` | `Manager::{set, theme, effective}` | `Theme::Other` is refused and changes nothing. The old script also logged `Invalid theme:`. The page never calls `setTheme` with a free word (only `toggle` is called from outside), so that line is not ported. |
| the `DOMContentLoaded` handler | the step `theme` of `registry::INITS` | |
| `module.exports` | dropped | For the Node tests of the old script. |
| `console.debug` lines (`System theme preference changed:`, `Theme applied:`, `Theme manager initialized:`) | dropped | Debug level. Nothing reads them. |
| the event `theme-changed` | `Op::Announce` | `CustomEvent` on `window`, detail `{ theme, mode }`. `theme` is the theme that shows or `null`. |
| the label text | `Label::{key, text}`: `theme.auto`, `theme.light`, `theme.dark` | From `locales/*.json`. An empty text falls back to the text of `auto`. |

## state.js

Replayed: `contract/vectors/ui_state.json.gz` (tables, 360 machines, 4,757 snapshots, with listeners that
throw, unsubscribe, and subscribe from inside a call), recorder `tools/golden/js/ui_state.mjs`, replay
`crates/aiia-ui-core/tests/vectors_ui_state.rs`.

| JS | Rust | Notes |
| --- | --- | --- |
| `ConnectionStatus` | `state_machine::connection_status::*` | Text constants, as in the script. |
| `ContentStatus` | `state_machine::content_status::*` | |
| `InteractionPhase` | `state_machine::interaction_phase::*` | |
| `TRANSITIONS` | `Kind::{transitions, allowed, has_status}` | Same order as the old table. |
| `InvalidTransition` | `state_machine::Error::InvalidTransition`, `Error::name` | The message is the old text. |
| `createMachine(kind, initial)` | `Machine::{new, create}` | `create` takes the name. An unknown name or initial state is an `Error`. |
| `status`, `kind`, `is`, `canTransition` | `Machine::{status, kind, is, can_transition}` | |
| `transition`, `reset` | `Machine::{transition, reset}` | `transition` to the same status does nothing and calls nobody. |
| `onChange` | `Machine::on_change` -> `Unsubscribe::call` | The calls read the live list one entry at a time, as the old loop reads its array. A listener that unsubscribes itself makes the next one miss the call. `Unsubscribe::call` removes the first subscription of its callback. A listener that throws cannot exist in Rust. |
| `global.AIIAState`, `module.exports` | dropped | Rust code uses the types. |
| `createMachine` with a kind that resolves through `Object.prototype` (`__proto__`, `constructor`) | none | Not ported. The old script would build a machine from a prototype property. |

The page-wide types of S1 and S2 (`aiia_ui::state::{Task, ConnState, ...}`) are not this file. Nothing in
the page calls the `connection` and `interaction` machines yet. They are ready for the slices that need them.

## tri-state-panel.js

Replayed with the bootstrap: `contract/vectors/ui_tri_state.json.gz` (331 controllers with 3,564 snapshots,
248 mounts over 124 addresses), recorder `tools/golden/js/ui_tri_state.mjs`, replay
`crates/aiia-ui/tests/vectors_ui_tri_state.rs`.

| JS | Rust | Notes |
| --- | --- | --- |
| `VALID_STATES`, `ERROR_MODES`, `EMPTY_MODES` | `tri_state::{STATES, ERROR_MODES, EMPTY_MODES}` | |
| `DEFAULT_STATE`, `DEFAULT_ERROR_MODE`, `DEFAULT_EMPTY_MODE` | `tri_state::DEFAULT_*` | `ready`, `unknown`, `default`. |
| `isElement` | dropped | The root has the type `HtmlElement`. |
| `TriStatePanelController` | `aiia_ui::tri_state::Controller` | |
| `constructor(options)` | `Controller::new(dom, Options)` | |
| `setState`, `getState` | `Controller::{set_state, state}` | `set_state` writes `data-state`, `role`, `aria-live` and `aria-busy` in that order (`state_aria`). A word that is not on the list changes nothing. |
| `setErrorMode`, `getErrorMode`, `setEmptyMode`, `getEmptyMode` | `Controller::{set_error_mode, error_mode, set_empty_mode, empty_mode}` | |
| `_handleClick` | `WebPanel` click listener, `clicked_action` | The closest `[data-tsp-action]` inside the root, with a non-empty action. |
| `dispose` | `Drop for Controller` | Leaves the machine, then removes the click listener. |
| `noop` | the default of `Options::on_action` | |
| `VERSION` | `tri_state::VERSION` | `1.0.0`. |
| `VALID_STATES_FROZEN`, `ERROR_MODES_FROZEN`, `EMPTY_MODES_FROZEN` | the same three lists, frozen arrays in the detail of the ready event | |

## tri-state-panel-bootstrap.js and tri-state-panel-loader.js

| JS | Rust | Notes |
| --- | --- | --- |
| `ROOT_SELECTOR` (`#aiia-tri-state-panel`) | `AppCtx::els().aiia_tri_state_panel` | |
| `READY_EVENT` | `tri_state::READY_EVENT`, private `announce_ready` | `CustomEvent` on `document`, fired once at boot after the mount. The detail has `VERSION` and the three frozen lists and no `TriStatePanelController`. |
| `FAILED_EVENT`, `publishError`, `onFailed` | dropped | The panel is in the module. Nothing can fail to load. |
| `STATE_MACHINE_GLOBAL` (`AIIA_CONTENT_SM`), `ensureStateMachine` | `Machine::new(Kind::Content, "ready")` in `tri_state::init` | No global. Nothing else in the page used the machine. |
| `CONTROLLER_GLOBAL` (`AIIA_TRI_STATE_PANEL_CONTROLLER`) | dropped | Nothing read it. |
| `ACTION_DISPATCH_GLOBAL` (`AIIA_TRI_STATE_PANEL_ACTIONS`) | `tri_state::dispatch_action`, `ACTION_TABLE` | Still read, as an extension point. The meta is `{ event, sourceElement }` and has no `controller`. An action with no method logs at the info level. |
| `VALID_DEBUG_STATES`, `VALID_DEBUG_ERROR_MODES`, `VALID_DEBUG_EMPTY_MODES` | `STATES`, `ERROR_MODES`, `EMPTY_MODES` | |
| `getDebugOverrides` | `DebugOverrides::from_params`, with `PARAM_STATE`, `PARAM_ERROR_MODE`, `PARAM_EMPTY_MODE` | `aiia_tri_state`, `aiia_tri_state_error`, `aiia_tri_state_empty`. |
| `translatePanel` | dropped | The translation pass of S1 covers the document, so it covers the panel. |
| `mountController` | `tri_state::mount`, `Mounted` | A state from the address also moves the machine, silently. The line `[tri-state-panel] mounted (state=..., errorMode=..., emptyMode=...)` goes to the debug level (`mounted_line`). |
| `start`, the `DOMContentLoaded` wait | the step `tri-state` | |
| `publish`, `import('@aiia/tri-state-panel')` | dropped | One module, no dynamic import. The `importmap` goes. |
| `window.AIIA_TRI_STATE_PANEL`, `window.AIIA_TRI_STATE_PANEL_FAILURE` | dropped | Nothing read them. |

## keyboard_shortcut_help.js

Replayed: `contract/vectors/ui_shortcut_help.json.gz` (88 overlays over 11 platforms and 8 tables, 211 typing cases,
650 keydown cases, 14 tab cases), recorder `tools/golden/js/ui_shortcut_help.mjs`, replay
`crates/aiia-ui-core/tests/vectors_ui_shortcut_help.rs`. The DOM flow is checked in the browser (row D-24).

| JS | Rust | Notes |
| --- | --- | --- |
| `OVERLAY_ID`, `TRIGGER_KEY` | `shortcut_help::{OVERLAY_ID, TRIGGER_KEY}` | |
| `SHORTCUTS` | `shortcut_help::SHORTCUTS` (`Shortcut { keys, i18n_key, fallback }`) | Ten rows. |
| `_t` | `shortcut_help::translated` | A translation that equals its key counts as missing. |
| `_resolveShortcutLabel`, `_keyLabel` | `is_mac`, `key_label` | `Ctrl` shows as `Cmd` on macOS. |
| `_renderShortcutRow`, `_buildOverlayDom` | `shortcut_help::overlay`, `Element`, and `aiia_ui::shortcut_help::make` | The core builds a tree of plain values. The page turns it into nodes. |
| `_previouslyFocusedElement` | a field of `aiia_ui::shortcut_help::Help` | |
| `_safelySetInert`, `_setContainerSiblingsInert` | `set_inert` | The children of `.container` get the attribute `inert` (risk R-19). |
| `_onTabInOverlay` | `traps_tab`, `trap_tab` | Tab and Shift+Tab stay on the card. |
| `showOverlay`, `hideOverlay`, `isOverlayOpen` | `Help::{show, hide}`, `is_open`, the seam `ShortcutHelp::show` | `hide` lifts the inert marks even when the sheet was not open. Escape is not stopped. |
| `_isTypingTarget` | `is_typing_target`, `typing_focus` | |
| `_shouldTriggerHelp` | `should_trigger`, `Key` | `?` with no Ctrl, Meta or Alt, and no typing target. Shift is ignored. The focus check runs only when the key matches. |
| `_onKeydown` | `keydown_action`, `Action`, `Help::on_keydown` | A capture listener on `document`. |
| `init` | `aiia_ui::shortcut_help::init` | |
| `window.AIIA_KEYBOARD_SHORTCUT_HELP` (`showOverlay`, `hideOverlay`, `isOverlayOpen`, `OVERLAY_ID`, `TRIGGER_KEY`, `SHORTCUTS`, `_shouldTriggerHelp`, `_isTypingTarget`, `_onTabInOverlay`, `_setContainerSiblingsInert`) | dropped | Only `keyboard-shortcuts.js` called `showOverlay`. It calls the seam now. The others were test hooks. |

## app.js:153-603

`ui-lottie.md` maps every name of the range to `aiia-ui-lottie`. This table adds the part that the page owns.

| JS | Rust | Notes |
| --- | --- | --- |
| `HOURGLASS_ANIMATION_URL` | `aiia_ui_lottie::player::ANIMATION_URL` | `/static/lottie/sprout.json`. One file. |
| `_ensureHourglassData`, `_hourglassDataPromise`, `_hourglassDataText` | `animations::fetch_text`, `FetchError`, `WebPlayer::data_loaded` | A status that is not 2xx, a request that fails, and text that `JSON.parse` refuses all warn `Sprout animation data failed to load:` and show the SVG. The text of the cause differs. |
| `initHourglassAnimation` | `WebPlayer::{mount, init}`, called by `animations::init` | |
| `installHourglassAnimationLifecycleHandlers` | `WebPlayer::mount` | |
| `_syncHourglassPlayback` | `Animations::sync_playback` | |
| `retireHourglassAnimation` | `Animations::retire` | |
| the restart in `leaveClosedTerminalState` | `Animations::reactivate` | Empties the container, clears the retired flag and starts the player again. |
| `_ensureLottieLoaded`, `_lottieLoadPromise`, `window.AIIA_LOTTIE_JS_URL` | dropped | There is no `lottie.min.js`. |
| `hourglassAnimation`, the palette, the observer, the timers, the ambient class and the other names | see `ui-lottie.md` | |
| the random pick, the prefetch and the swap of the unfinished work of the owner | not ported | See "What the next slice needs". |

## Template notes

For the shell that replaces `templates/web_ui.html`:

- Keep `#hourglass-lottie` inside `#no-content-container`, the button `.theme-toggle-btn` with its two `data-i18n-*` attributes, the
  `meta[name="theme-color"]`, the inline head script that sets `data-theme`, and the markup of
  `#aiia-tri-state-panel` with its `data-tsp-action` buttons and `tri-state-panel.css`.
- Drop the script tags of `theme.js`, `state.js`, `lottie.min.js`, `keyboard_shortcut_help.js`, `tri-state-panel-loader.js` and
  `tri-state-panel-bootstrap.js`, the `importmap` for `@aiia/tri-state-panel`, the preload of `state.js`, and
  `window.AIIA_LOTTIE_JS_URL`.
- The variables `theme_version`, `state_js_version`, `lottie_min_version`, `keyboard_shortcut_help_version`,
  `tri_state_panel_version`, `tri_state_panel_loader_version` and `tri_state_panel_bootstrap_version` then have no reader.
- The CSP needs `'wasm-unsafe-eval'` for the module.

## What the next slice needs

| Slice | Call |
| --- | --- |
| S4 (shortcuts) | Bind `t` to `ctx.seams().theme.toggle()`. Bind `meta+/` on macOS and `ctrl+/` elsewhere, with `allowInInputs`, to `ctx.seams().help.show()`. `?` is bound by the overlay itself. |
| The slice that shows the no-task and content states | Call `ctx.seams().animations.sync_playback()` after `showNoContentPage` and `showContentPage` change what is visible. |
| The slice that shows the closed state | Call `retire()` in `renderClosedTerminalState` and `reactivate()` in `leaveClosedTerminalState`. |
| Any slice that reads the theme | Use `AppCtx::theme` (a signal) or listen to `theme-changed` on `window`. `aiia_ui::state::Theme` is now the type `aiia_ui_core::theme::Theme`. It is `Clone` and no longer `Copy`, because `Other(String)` keeps a stored text that is none of the three words. |

The unfinished work of the owner adds five animations (`checkmark`, `confetti`, `fireworks`, `shapes`, `windows`) and a
random pick. `aiia-ui-lottie` already draws them (`ui-lottie.md`). Wiring them in `animations.rs` needs:

- the list of six URLs in place of the one `ANIMATION_URL`;
- the key `aiia-no-task-animation` in `localStorage`, and `_pickHourglassIndex` that skips the last pick and falls back to index 0;
- a prefetch on the content page, and a swap when the no-task page opens;
- the flag `_noTaskPageOpen`, which the slice that shows the no-task page sets.

## Size

`cargo xtask build-ui` and `cargo xtask size-gate`, brotli:

| | boot.js | app.js | app_bg.wasm | Total |
| --- | --- | --- | --- | --- |
| Base `017746a3` (S1 only) | 323 | 6,384 | 103,383 | 110,090 |
| With S10 | 323 | 8,167 | 145,716 | 154,206 |
| S10 adds | 0 | 1,783 | 42,333 | 44,116 |

The budget is 430,000 bytes. The slice makes `lottie.min.js` unneeded, which is 63,677 bytes of brotli, and it makes
`theme.js`, `state.js`, `tri-state-panel*.js` and `keyboard_shortcut_help.js` unneeded on the page. The first load of the
page therefore gets smaller once the shell drops those tags.
