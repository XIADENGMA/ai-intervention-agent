# API map: ui-join-2 (the second join: tabs and Submit with the rest of the page)

This job has no JavaScript source of its own. It joins S3 (tabs, composer parking) and S4 (Submit, countdown, keys) with the
slices that `ui-join-1` joined. It adds no feature. Each row says what a join changed and the old name that went away.
The main finding is that the merged page painted no prompt, no option boxes and no placeholder for a task, because nothing
carried out the hooks `show_details`, `show_cached`, `show_options` and `show_remembered_options`, and the one loader that
did (S7) was never called. The page now has one `loadTaskDetails`.

## Names that changed

| Before | After | Notes |
| --- | --- | --- |
| `description/details.rs` (`DetailsLoader`, `DetailsPage`, `countdown_start`, about 25 tests), seam `Details` with slot, double and tests | `Live::load_details` (S2 board and driver), and `description/hooks.rs::DetailsHooks` | Two ports of `loadTaskDetails` existed. Only the board one ran. `DetailsHooks` implements `show_details` (prompt, options, placeholder, in the order of the old function) and `show_cached` (prompt and placeholder). `description_load` of the S7 test export calls `Live::load_details`. |
| seam `FocusRequests` (S3), `Countdown` (S4), `TaskSwitcher` (S4), slots, doubles, tests | none | The board asks for the focus and the countdown through `BoardHooks::apply_pending_focus` (`TabHooks`) and `draw` and `auto_submit` (`CountdownUi`). `Submit` calls `seams.tabs.switch(id)` and `seams.composer.request_focus()`. |
| `AppCtx::details_task` | none | `show_details` wrote it and nothing read it. |
| `description_probe()` swapped four seams | swaps `viewer` and `options` | `ProbeFocus` and `ProbeCountdown` are deleted. |
| `Effect::RememberOptions` wrote `local.option_set` in `driver.rs` | `seams.options.remember(id, options, defaults)` | One copy of `rememberTaskOptionSet`: `options_view::remember_set`, over `options_display::remembers`. `board::details_loaded` uses the same predicate. |
| `OptionsWidget` was only the `options` seam | also `impl BoardHooks` (`show_options`, `show_remembered_options`), added to `hooks` in `options_view::init` | The switch of a task calls them from the saved option sets. |
| no console line for a failed details load | `Driver::log_failed_details` writes `Load task details failed:` through `Browser::error` | The old function logs it in its two `catch` and `else` paths. A refusal for a task that is not the active one is silent. The `_debugLog` lines are not written. |
| `ShortcutsUi::typed` and its `input` listener (S4) | none | `WebComposer::on_text_input` (S3, the owner of `handleRealtimeTextareaAutosave`) calls `Live::typed`. The listener called it a second time. |
| `TaskLocal::{deadline, countdown, auto_submit_attempted, extend_blocked}`, `CountdownRecord`, `Toast`, `AppCtx::toasts` | none | Only tests wrote them. The countdown state is in `aiia_ui_core::countdown`. |
| own loop in `limits::plain_text_block` | `escape::escape_text_into`, with `&#13;` for a carriage return | |
| `js::truthy`, `js::to_js_string` with their own `match` | read the value through `jscompat::JsValue` | The recordings `ui_js`, `ui_jscompat` and `ui_ios_hint` are the proof. |
| `tools/browser/ui_s3_tabs.mjs` | `tools/browser/s3_tabs.mjs` | `run-all.sh` runs `s*.mjs` only. The script reads `AIIA_BROWSER_WORK`. |

## `BoardHooks` methods and the objects that define them

`python3 tools/ui-dev/seam-audit.py --check .` prints this table. Each method has one object, so the order in which the hub
calls them does not matter.

| Method | Object | File |
| --- | --- | --- |
| `draw` | `CountdownUi` | `submit.rs` (S4) |
| `auto_submit` | `CountdownUi` | `submit.rs` (S4) |
| `service_answered` | `ClosedCard` | `submit.rs` (S4) |
| `closed_card_up` | `ClosedCard` | `submit.rs` (S4) |
| `leave_closed_card` | `ClosedCard` | `submit.rs` (S4) |
| `remember_unsent` | `TabHooks` | `tabs/mod.rs` (S3) |
| `apply_pending_focus` | `TabHooks` | `tabs/mod.rs` (S3) |
| `switch_task` | `TabHooks` | `tabs/mod.rs` (S3) |
| `show_details` | `DetailsHooks` | `description/web/page.rs` registers it (S7) |
| `show_cached` | `DetailsHooks` | `description/web/page.rs` registers it (S7) |
| `show_options` | `OptionsWidget` | `options_view.rs` (S5) |
| `show_remembered_options` | `OptionsWidget` | `options_view.rs` (S5) |
| `settings_applied` | `AppliedHook` | `settings/mod.rs` (S9) |
| `page_switched` | `PageSwitched` | `animations.rs` (S10) |

The brief asked, for `show_details`, `show_options` and `show_remembered_options`, whether S2 drops the method and its calls or
a slice implements it. `multi_task.js` decides: `loadTaskDetails` calls `updateDescriptionDisplay`, `updateOptionsDisplay` and
`updateFeedbackPlaceholder`, and `switchTask` calls the options display from the saved sets. So a slice implements them and S2
keeps calling.

## Order of `init`

`registry.rs` has the text. With S3 and S4 in the list, the only thing that an `init` reads from another slice while it runs is
what `foundation` fills: `tabs` reads `translate` and `status` for the toast of a deep link, and `submit` reads no seam. The
two orders that stay on purpose are S8 before S9 and the gate of `settings_applied`.

## Seams after the join

`python3 tools/ui-dev/seam-audit.py --check .` lists 21 slots. None holds a double. Before the job it listed 25, three of
which held a double (`focus`, `countdown` and `task_switcher`), and 4 of 14 `BoardHooks` methods had no object. The
audit now also prints the objects added to `hooks` in code that counts (a `#[cfg(test)]` file or module does not), and
`--check` exits 1 on a double, a method with no object, or an object that is never added.

## Browser scripts

| Script | Change |
| --- | --- |
| `s11_story.mjs` | New. One person at the Rust server (`AIIA_WASM_UI=1`, no oracle), in Chromium and WebKit. Eight steps: the waiting page, a task arrives, the person answers, three tasks arrive, drafts survive a switch, a countdown ends and the page answers, settings change the language and the theme, another client answers a task. Each step reads the DOM and the requests the page sent, and asks the server what it holds. |
| `s3_tabs.mjs` | Renamed from `ui_s3_tabs.mjs`. Reads `AIIA_BROWSER_WORK`. The header no longer says that rows fail until S1 and S7 land. |
| `s7_render.mjs` | D-detail: the countdown row reads the ring of the tab, the focus row is deleted, and the refused-task row puts a 404 on the active task through the route of the page on both pages. The three rows read the recorders of seams that are gone, or set the page's active task without the board. |

## Kept as they are

| Item | Reason |
| --- | --- |
| `description/web/copy.rs::escape_text` | The old copy button has its own four-character rule (`dom-security.js`). The render crate has two others. Three JS functions, three rules. |
| `image_rules::sanitize_file_name`, `sound::extension`, `compress::replace_extension` | `sanitize_file_name` is already the 100-unit form of `sanitize_filename`. The other two are other JS functions. |
| seam `Shortcuts` (S4) | Filled by `submit::init`. `register` has no caller in the page, because the old `KeyboardShortcuts.register` was for scripts that the page no longer has. |
| `AppCtx::typing` (`TypingStamp`) | S3 writes it and the recording `ui_composer` checks it. No code reads it, because the board holds the stamp that the countdown reads and gets it through `Live::typed`. |

## Not joined

See the report and `docs/rust-rewrite/frontend/evidence/ui-join-2.md`.
