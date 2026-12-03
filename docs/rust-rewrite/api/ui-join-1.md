# API map: ui-join-1 (the first join of the page slices)

This job has no JavaScript source of its own. It joins the page slices that were built apart: S1 foundation, S2 live
updates, S5 answer box, S6 images, S7 rendering and task details, S8 notifications, S9 settings dialog and S10
theme and animations. It adds no feature. Each row below says what a join changed, and the old name that went away.
The seams of S3 (tabs) and S4 (submit, countdown, shortcuts) and the container slot `hooks` are not touched.

## Names that changed

| Before | After | Notes |
| --- | --- | --- |
| `FlatCatalog` (`aiia-ui/src/i18n.rs`) | `impl Lookup for Translator<I>` in the same file | The lookup is the table type of `aiia_ui_core::i18n`. `foundation.rs` makes `Translator::new(WebIntl)`. The host tests make `Translator::new(NoIntl)`. The tests of `FlatCatalog` run on the translator now. |
| (none) | `aiia_ui::web_intl::WebIntl` | `PluralRules` over `Intl.PluralRules` (`aiia_ui_web::plural_rules::select`) and `NumberFormat` over `Intl.NumberFormat` (`aiia_ui_web::number_format::format`). A browser without `Intl` gives `None`, and the translator falls back as `t()` did. |
| (none) | `Translator::text_in(lang, key)` and `Translator::render(lang, template, &Params)` | `text_in` is the lookup of one language with no fallback. `render` is the ICU and mustache pass. `Lookup::render` calls it. `t_args` calls it only when the caller passes arguments, as the old `t()` does. |
| `number_format::format` only | `number_format::format_with_fraction_digits(lang, value, max)` | The private copy of the constructor call in `images/words.rs` is deleted. |
| `Manager::say_args` fills `{{name}}` by hand | `say_args` calls `seams().translate.t(key, Some(args))` | The workaround is gone. `seams::EchoTranslate` (the test double) fills `{{name}}` like the real lookup. |
| `char_counter::WebNumbers`, hand fill of `{{size}}` | `translated_label` asks the lookup with `{{size}}` | The byte counter label is a sentence on the page. |
| `ProbeTranslate` (S7 test exports) | none | The probe leaves the translator real. |
| `lang::js_trim`, `lang::encode_uri_component`, own rules of `normalize` and `detect` | `lang::normalize`, `lang::detect`, `Lang::dir` call `i18n::{normalize_lang, detect_lang, lang_to_dir}` | One copy of each language rule. `Lang` stays the typed answer that the page code reads. The URI test moved to `jscompat.rs`. |
| `seams::ConfigEcho`, its slot, double and test | `Live::suppress_config_echo(Option<f64>)` | S9 calls `ctx.seams().live.suppress_config_echo(Some(5000.0))`. The tests count the window on a `Live` double. |
| slot `notify_control` held `FakeNotifyControl` | `impl NotifyControl for Notifications` (`notifications/control.rs`) | S8 `init` fills `notifier` and `notify_control` with the same manager. Both traits have methods of one name (`init`, `update_config`, ...), so a caller that has both in scope writes `NotifyControl::name(&manager, ...)`. |
| `settings_applied` slot only | S9 `init` also registers `settings::AppliedHook` with `hooks.add` | `BoardHooks::settings_applied` returns the wait of the gate, so S2 waits for real. |
| `Notifier::init` ran at once | `notifications::start_after_settings` | S8 starts the manager after the gate opens (`app.js:2494-2503`). It looks the `settings_applied` slot up inside the waiting task, because S8 runs before S9. |
| `ImageViewer` slot held a double | `impl ImageViewer for ImagePage` (`images/viewer.rs`) | `images::init` fills the slot `viewer`. Escape stays with S4, which calls `close_from_prompt`. |
| `details::remember_option_set` (S7) | `OptionsView::remember` (S5) | `details::load` passes the raw lists. The rule is `options_view::remember_set`, over `options_display::remembers(task_id, &[Task])`, which reuses `task_diff::is_open`. The order of calls is `remember`, `show`, `placeholder`. |
| string status words | `aiia_types::TaskStatus` | `rg '"(pending\|active\|completed\|removed)"' crates/aiia-ui` finds wire JSON in tests only. |
| `Animations::sync_playback` had no caller | `animations::PageSwitched` hook | S10 `init` registers it, so S2 `page_switched` plays or stops the sprout. |
| `js::{round, is_space, string_to_number, number_to_string, encode_uri_component, trim, utf16_len}` | re-exports of `jscompat::{math_round, is_js_space, string_to_number, number_to_string, encode_uri_component, trim, utf16_len}` | One copy of each rule. Five tests moved to `jscompat.rs`. The recordings `ui_js` and `ui_jscompat` both replay over the one copy. `jscompat::number_to_string` took the tie rule of the S2 copy (`shortest_digits`), because `ui_js` has a case, `582310839090496.25`, where Rust prints `.3` and the engine prints `.2`. |

## Order of `init`

`registry.rs` explains the two orders that are kept. S8 runs before S9, because the dialog hands its settings to
`notify_control` as soon as its first reading ends. S9 fills `settings_applied` and registers its hook, and S8 waits on
the slot in a task, so it sees the gate that S9 made.

## Seams after the join

`python3 tools/ui-dev/seam-audit.py .` lists 24 slots. Seven still hold a double: `composer`, `tabs`, `new_task_hint`
and `focus` (S3), `countdown` and `shortcuts` (S4), and `hooks` (the container). Every other slot is filled by the `init`
of its owner. The audit now cuts a file only at a test module that has a body, and it ignores comment lines.

## Browser scripts

| Script | Change |
| --- | --- |
| `tools/browser/run-all.sh` | Runs every `tools/browser/s*.mjs` for Chromium and then WebKit, one after another, each with its own `AIIA_BROWSER_WORK`. Prints `name engine passed/total` and the failing checks. Exits 1 on a failure. |
| `s1_foundation.mjs` | `S1-net` checks that every call goes to a path of `api-usage.md`. The rows `A-10` and the sections `status` and `teardown` run on an oracle with a task in its queue (`addTask`), and the waiting page comes from an oracle without a prompt. The script no longer writes `display` on `#no-content-container`. The slot `settings.detecting` may hold the sentence that S9 writes at start. |
| `s6_images.mjs` | `S6-i18n` counts the texts that still show a template. It must be 0. |
| `s8_notify.mjs` | `S8-i18n` counts the texts that still show a template. It must be 0. |
| `s2_live.mjs` | Reads `AIIA_BROWSER_WORK`. `S2-start` no longer counts the warning of a blocked service worker as noise, because S8 registers one as the old page does. It accepts two or three reads of the prompts, because S9 reads them for the dialog, and it still wants the first read before the first list read. |

## Not joined

The rows below stay open. Each has a file and a reason.

| Item | File | Reason |
| --- | --- | --- |
| Two ports of `loadTaskDetails` | `tasks_sync/driver.rs` (S2 board) and `description/details.rs` (S7) | Each is proved by its own recording. A merge changes proved behavior. |
| S2 hooks `show_details`, `show_options`, `show_remembered_options` | `seams.rs` (`BoardHooks`) | S5 and S7 own the views, but nobody registers a hook for them. S2 still writes `local.option_set` itself in `Effect::RememberOptions`. |
| S3 and S4 hooks `draw`, `auto_submit`, `remember_unsent`, `apply_pending_focus`, `switch_task`, `closed_card_up`, `leave_closed_card`, `service_answered` | `seams.rs` (`BoardHooks`) | The brief keeps the container `hooks` and the seams of S3 and S4 out of this job. Only `settings_applied` (S9) and `page_switched` (S10) have a hook. |
| HTML escape in four places | `aiia-ui-render/src/escape.rs`, `aiia-ui-render/src/limits.rs`, `aiia-ui/src/description/web/copy.rs` | The copies differ in the quotes that they escape. A merge needs the recording of each caller. |
| File-name rules | `aiia-ui-core/src/image_rules/mod.rs` (`sanitize_filename`, `sanitize_file_name`), `sound.rs` (`extension`) | They port different functions of the old scripts. |
| `jscompat` and `js` hold different helpers for JSON values | `js::{truthy, to_js_string}` against `jscompat::JsValue` | The types differ. The callers are many. |
