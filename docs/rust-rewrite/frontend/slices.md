# Worker slices for the Rust web page

Status. Research for brief W7. No production code was written.

The page has 24 hand-written scripts with 18,265 lines (`inventory.md`). This file cuts them into 10 slices of 1,500 to 3,000 lines. Each slice has one owner. Each slice maps to features in `features.md`, to modules in `architecture.md` section 3, and to checks in `parity-checklist.md`.

Counting method. Every line of the 24 scripts belongs to exactly one slice. A throwaway script (`/private/tmp/aiia-frontend-research/slice_sum.py`) assigned line ranges, checked that no line was left out or counted twice, and summed the result. The total matched `wc -l`: 18,265.

## 1. Slice table

| Slice | Name | JS lines | Depends on | Starts |
|---|---|---:|---|---|
| S1 | Foundation and shell | 2,259 | none | first, alone |
| S2 | Live updates | 1,670 | S1, stubs for S3, S4, S7 | wave 1, merges first |
| S3 | Tabs and composer parking | 1,663 | S1, stubs for S2, S5, S6, S7 | wave 1, merges after S2 |
| S4 | Countdown, submit and shortcuts | 1,740 | S1, stubs for S3, S5, S6 | wave 1, merges after S3 |
| S5 | Composer widgets | 1,909 | S1 | wave 1 |
| S6 | Images | 1,686 | S1 | wave 1 |
| S7 | Rendering and task details | 1,536 | S1 | wave 1 |
| S8 | Notifications and iOS hint | 1,717 | S1 | wave 1 |
| S9 | Settings dialog | 2,477 | S1, S8 for test buttons | wave 1 |
| S10 | Theme, Lottie, tri-state, help | 1,608 | S1 | wave 1 |
| | Total | 18,265 | | |

Line counts include blank lines and comments, as `wc -l` does.

## 2. What each slice owns

### S1 Foundation and shell

- Ranges. `i18n.js` (all). `validation-utils.js` (all). `dom-security.js:1-309`. `app.js:1-95`, `:1023-1340`, `:2277-2313`, `:2460-2534`. `multi_task.js:1-152`.
- Features. F-001 boot, F-002 page switch, F-003 status and toast, F-037 i18n loading, F-045 DOM helpers.
- New work with no JS twin.
  - Create all crates (`architecture.md` section 3). `aiia-types` gets every type in `api-usage.md`.
  - `aiia-ui-web`: `Els::bind`, `storage`, `timers`, `events`, `http`, `dom`, `clipboard`.
  - `AppCtx` with every field in `architecture.md` section 4. The `multi_task.js:2-142` globals become these fields.
  - Seams (section 4 below) as traits with test doubles.
  - `cargo xtask build-ui` with the size gate.
  - A slice registry in `boot.rs`.
- Exit. The Rust page loads in Chromium beside the oracle. Every required id is bound or reported by name. Status line, toast and three languages work. Console is clean. Parity section A passes. The size gate runs.

### S2 Live updates

- Ranges. `multi_task.js:337-387`, `:529-614`, `:808-2315`. `app.js:2195-2219`.
- Features. F-040 SSE, F-041 leader election, F-042 polling and health check, the list diff of F-008, sign-in reload gate, offline recovery mark, prompts fetch.
- Modules. `aiia-ui-core::{backoff, leader, task_diff}`, `aiia-ui-web::{sse, channel}`, `aiia-ui::tasks_sync`.
- Exit. Parity section H items on SSE and polling pass. A second tab elects one leader. A killed server shows the offline states and recovers.

### S3 Tabs and composer parking

- Ranges. `multi_task.js:153-263`, `:388-528`, `:615-807`, `:2316-2860`, `:3843-4178`. `feedback_drafts.js` (all).
- Features. F-005 tabs, F-006 copy id and link, F-007 switch, F-009 unsent bar, F-010 per-task composer state, F-014 drafts, the new-task hint of F-008, deep links, realtime autosave.
- Modules. `aiia-ui-core::drafts`, `aiia-ui::{tabs, composer_port, unsent_bar, deep_link}`.
- Exit. Parity sections B and the draft items of D pass with two or more tasks.

### S4 Countdown, submit and shortcuts

- Ranges. `multi_task.js:3221-3842`. `app.js:1717-2194`, `:2220-2276`, `:2378-2459`. `keyboard-shortcuts.js` (all). `feedback_submit_mode.js` (all).
- Features. F-004 close and closed card, F-011 ring, F-012 auto-resubmit, F-013 typing hold, F-021 submit and modes, F-022 global shortcuts.
- Modules. `aiia-ui-core::{countdown, shortcuts}`, `aiia-ui::{submit, countdown_ui, closed_card}`.
- Exit. Parity section C and the submit items of D pass. Auto-resubmit and typing hold match the oracle at 0 s, 15 s and after the extension limit.

### S5 Composer widgets

- Ranges. `multi_task.js:2861-2890`, `:3079-3220`. `feedback_options_dock.js`, `feedback_char_counter.js`, `feedback_textarea_height.js`, `slash-commands.js` (all). `app.js:1341-1716`, `:2314-2351`.
- Features. F-015 options and dock, F-016 height, F-017 byte counter, F-024 slash commands, F-025 insert code.
- Modules. `aiia-ui-core::{slash, bytes}`, `aiia-ui::{options_dock, textarea_height, char_counter, slash_menu, code_paste}`.
- Exit. Parity section D items on options, height, counter, slash and code paste pass. IME composition does not submit, and Enter during composition inserts no slash item. The menu still filters while composing, as on the oracle (D-26).

### S6 Images

- Ranges. `image-upload.js` (all).
- Features. F-018 pick, paste and drop, F-019 limits and compression, F-020 previews and the large view.
- Modules. `aiia-ui-core::image_rules`, `aiia-ui::images`.
- Exit. Parity section D items on images pass in Chromium and WebKit. Compression output stays within the same size class as the oracle.

### S7 Rendering and task details

- Ranges. `app.js:96-152`, `:604-1022`. `multi_task.js:264-336`, `:2891-3078`. `mathjax-loader.js` (all), `code-highlight.js` (all), `dom-security.js:310-538`.
- Features. F-026 Markdown, F-027 code, F-028 math, prompt image zoom, task details load, description display.
- Modules. `aiia-ui-render` (all), `aiia-ui::description`.
- Split. `mathjax-loader.js:1-78` (the MathJax config and typeset helper) stays as a small JS file. Lines 78-458 move to Rust.
- Exit. Parity section E passes on the 115-case corpus in `architecture.md` section 7.1 plus the math and code samples.

### S8 Notifications and iOS hint

- Ranges. `notification-manager.js` (all). `app.js:2352-2377`. `ios_a2hs_hint.js` (all).
- Features. F-029 notification, F-030 sound, F-031 vibration, F-032 permission state (logic), F-039 iOS hint, service worker registration.
- Modules. `aiia-ui-web::{notify, audio}`, `aiia-ui::{notifications, ios_hint}`.
- Exit. Parity section F passes. Audio unlock works after the first click in Chromium and WebKit.

### S9 Settings dialog

- Ranges. `settings-manager.js` (all).
- Features. F-034 dialog, F-035 reply settings, F-033 Bark, F-032 status row, the language switch part of F-037.
- Modules. `aiia-ui-core::settings`, `aiia-ui::settings`.
- Exit. Parity section G items on settings pass. Every setting survives a reload. Config echo suppression works.
- Note. This is the largest slice. Split it in two if the owner needs to. Cut at `settings-manager.js:1737`. Lines 1-1736 hold Bark, notification and UI wiring. Lines 1737-2477 hold reply settings and language.

### S10 Theme, Lottie, tri-state panel, help overlay

- Ranges. `app.js:153-603`. `theme.js`, `state.js`, `tri-state-panel.js`, `tri-state-panel-bootstrap.js`, `tri-state-panel-loader.js`, `keyboard_shortcut_help.js` (all).
- Features. F-036 theme, F-044 Lottie, F-043 tri-state panel, F-023 shortcut help.
- Modules. `aiia-ui-lottie`, `aiia-ui::{theme, tri_state, shortcut_help}`.
- Exit. Parity section G theme items and section I pass. The renderer passes the pixel test in `architecture.md` section 8 on its own crate.

### Features without a slice

| Feature | Why |
|---|---|
| F-038 service worker and offline page | The 255-line worker stays JS. S8 registers it. The offline page is a template. |
| F-046 sign-in, not found, offline pages | Standalone templates with inline scripts. The server slice serves them. |

## 3. Feature to slice map

| Feature | Slice | Feature | Slice | Feature | Slice |
|---|---|---|---|---|---|
| F-001 | S1 | F-017 | S5 | F-033 | S9 |
| F-002 | S1, S7 | F-018 | S6 | F-034 | S9 |
| F-003 | S1 | F-019 | S6 | F-035 | S9 |
| F-004 | S4 | F-020 | S6, S7 | F-036 | S10 |
| F-005 | S3 | F-021 | S4 | F-037 | S1, S9 |
| F-006 | S3 | F-022 | S4 | F-038 | S8 (register) |
| F-007 | S3 | F-023 | S10 | F-039 | S8 |
| F-008 | S2, S3 | F-024 | S5 | F-040 | S2 |
| F-009 | S3 | F-025 | S5 | F-041 | S2 |
| F-010 | S3 | F-026 | S7 | F-042 | S2 |
| F-011 | S4 | F-027 | S7 | F-043 | S10 |
| F-012 | S4 | F-028 | S7 | F-044 | S10 |
| F-013 | S4 | F-029 | S8 | F-045 | S1, S7 |
| F-014 | S3 | F-030 | S8 | F-046 | none |
| F-015 | S5 | F-031 | S8 | | |
| F-016 | S5 | F-032 | S8, S9 | | |

## 4. Shared types and seams

S1 fixes these before wave 1 starts. Other slices code against them and against test doubles.

Types.

| Crate | Types |
|---|---|
| `aiia-types` | `Task`, `TaskStatus`, `TasksResponse`, `TaskDetail`, `SubmitResult`, `ExtendRequest`, `ExtendResult`, `ConfigResponse`, `NotificationConfig` (34 keys), `FeedbackPrompts`, `SseEvent` (`task_changed`, `gap_warning`, `config_changed`, `heartbeat`), `ApiError { code, message }`. The shapes come from `api-usage.md` and `contract/routes.json`. |
| `aiia-ui-core` | `TaskId`, `ComposerSnapshot { text, options, images }`, `ImageItem`, `Deadline`, `ConnState`, `Toast`, `Shortcut`, `Lang`, `Theme`, `Draft` |
| `aiia-ui-web` | `Els`, `Storage`, `Timer` and `Listener` guards, `Http`, `I18n` handle with `t(key, args)` |

Seams. A seam is one function or trait that crosses a slice boundary. Today these are bare `window` names or DOM events.

| Seam | Owner | Callers | JS today |
|---|---|---|---|
| `status(msg, kind)` | S1 | all | `showStatus` (`app.js:1188`) |
| `t(key, args)` | S1 | all | `window.AIIA_I18N.t` |
| `Http` | S1 | S2, S4, S6, S8, S9 | `fetchWithTimeout` (`app.js:23`) |
| `TaskStore` reads and writes | S1 types, S2 fills | S3, S4, S5, S7, S8 | `window.currentTasks`, `activeTaskId` |
| `ComposerPort { snapshot, restore, clear, focus }` | S3 | S4, S5, S6 | `saveComposerState`, `restoreComposerInputs` (`multi_task.js:428-516`) |
| `Render::markdown_into(el, text)` | S7 | S3, S4, S9 | `renderMarkdownContent` (`app.js:604`) |
| `Notifier::dispatch(event)` | S8 | S3 | `notificationManager.dispatchEvent` (`notification-manager.js:1002`), called at `multi_task.js:3937` |
| `Tabs { render, ring_colors, clear_local, set_active, apply_deep_link }` | S3 | S2, S4 | `renderTaskTabs`, `clearTaskLocalState`, `setActiveTaskId` (`multi_task.js:2403`, `:615`, `:388`) |
| `NewTaskHint::show(count, ids, summary)` | S3 | S2 | `showNewTaskNotification` (`multi_task.js:3930`) |
| `Details::load(id)` | S7 | S2, S3 | `loadTaskDetails` (`multi_task.js:2891`) |
| `Images { collect, clear, count }` | S6 | S3, S4 | `collectImagesForTask` (`multi_task.js:3575`) |
| `Countdown { start, stop, extend_blocked }` | S4 | S2, S3 | `startTaskCountdown` (`multi_task.js:3488`) |
| `Shortcuts::register` | S4 | S5, S9, S10 | `KeyboardShortcuts.register` |
| DOM events `theme-changed`, `aiia:langchange`, `aiia:tri-state-panel-ready` | S10, S1, S10 | S10, S1, S10 | custom events |

The DOM events keep firing. Tests and the VS Code extension listen to them.

## 5. Landing order and parallelism

1. S1 lands alone. No other slice builds without its crates, `AppCtx` and seams.
2. Wave 1 runs in parallel. S2, S5, S6, S7, S8, S9, S10 depend only on S1. S3 and S4 also start here, against test doubles.
3. Merge order inside wave 1. S2 first, because S3 and S4 need real task data. Then S3. Then S4, which needs the composer port and images.
4. The lead runs the whole parity checklist on the merged page. Fixes go back to the owning slice.
5. Only then are the JS files removed, except the ones in section 6.

Critical path. S1, then S2, then S3, then S4, then the full parity run. The other seven slices sit beside it.

Conflict surface. Slices touch different modules. Three shared files exist.

| File | Rule |
|---|---|
| `crates/aiia-ui/src/boot.rs` | One line per slice in the registry. Merge conflicts reduce to that line. |
| `crates/aiia-ui/src/app_ctx.rs` | S1 owns it. A slice that needs a field adds it at the end in its own commit. |
| Per-crate `Cargo.toml` | Add dependencies and `web-sys` features alphabetically. |

## 6. What stays JavaScript

| File | Why |
|---|---|
| `notification-service-worker.js` (255) | `architecture.md` section 9. |
| `mathjax-loader.js:1-78` | The config must exist before MathJax loads. |
| `marked.js`, `lottie.min.js`, `prism*.js`, `prism-components/`, `tex-mml-chtml.js` | Vendored. Prism and MathJax are used lazily. `marked.js` and `lottie.min.js` are fallbacks. |
| `code-highlight.js`, `slash-commands.js`, `state.js`, `tri-state-panel*.js` | The VS Code extension carries byte-identical copies (`inventory.md`, `packages/vscode/` section). Do not delete the Web UI copies until the extension has another source of truth. |
| `templates/offline.html`, `sign_in.html`, `not_found.html` | Standalone pages. |

## 7. Checks per slice

Every slice.

1. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
2. `cargo xtask build-ui` passes the size gate.
3. Unit tests for each `aiia-ui-core` module. Expected values come from running the JS function on the same input in Node, as the existing Python tests do (227 of them call `node`).
4. Open the Rust page and the Python oracle side by side. Run the parity section for the slice. Record the result in the slice report.
5. No console error or warning. No missing id.

Slice specific.

| Slice | Reference tests to port first | Parity sections |
|---|---|---|
| S1 | `tests/test_i18n_icu_plural.py` | A |
| S2 | `test_sse_last_event_id_r41.py`, `test_tasks_health_check_lifecycle_r123.py`, `test_countdown_changes_reach_other_clients_over_sse_r890.py` | H |
| S3 | `test_feedback_drafts_r139.py`, `test_feedback_drafts_runtime_r452.py` | B, D drafts |
| S4 | `test_closed_card_goes_away_when_the_service_is_back.py`, `test_feat_countdown_extend.py`, `test_background_countdown_answers_its_task_r938.py`, `test_keyboard_shortcuts_runtime_r452.py` | C, D submit |
| S5 | `test_slash_commands_js_r722.py` | D |
| S6 | `test_image_upload_*_r452.py` | D images |
| S7 | `test_markdown_anchor_links_resolve_r910.py`, `test_app_markdown_code_fence_loop_r599.py` | E |
| S8 | `test_sw_static_cache_r21_2.py` (worker stays JS, keep the test) | F |
| S9 | none uses jsdom. Read `tests/` names that mention `settings-manager.js` (60 files). | G |
| S10 | `test_lottie_canvas_lifecycle_r727.py`, `test_tri_state_panel_parity.py` | G theme, I |

Six tests use jsdom. They are the only existing tests that run JS logic in a DOM. Port them first, because they show the intended behavior in executable form. Most other tests read JS text and assert on it. Those tests cannot run against Rust and must be replaced by the parity checks and the Rust unit tests above.

## 8. Rules for workers

- Work in a slice branch. Touch only the crates and modules listed for the slice. Ask the lead for changes to the seams.
- Name a module as in section 2. Do not rename seams.
- Keep ids and classes as `web_ui.html` has them. Do not edit `main.css` or the template for a slice.
- Log each non-obvious choice with `tools/decide.sh`.
- Report sizes. State the brotli bytes of the slice's code after `cargo xtask build-ui`.
- Do not remove a JS file in a slice branch. The lead removes them after the full parity run.

## 9. Open questions

1. Who owns the tests that compare the Web UI copies with the extension copies (`tests/test_tri_state_panel_parity.py`, `tests/test_i18n_retranslate_vscode_parity.py`) once the JS copies go away? `inventory.md` lists this as open.
2. The i18n check scripts in `scripts/` read JS sources. S1 must say whether they move to Rust sources. They stop being meaningful otherwise.
3. S9 is 2,477 lines. The owner decides whether to split it at line 1737.
4. The lead decides the merge order if S3 and S4 finish before S2.
