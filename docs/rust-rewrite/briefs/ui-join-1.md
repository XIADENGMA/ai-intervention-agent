# Brief J1: join the page slices that are merged

Slice name: `ui-join-1`. Branch: `rust-rewrite-ui-join-1`.

Ten workers ported the page (the Web UI that runs in the browser) in parallel, one slice each. The base `rust-rewrite` now holds eight of them: S1 foundation, S2 live updates, S5 answer box widgets, S6 images, S7 rendering and task details, S8 notifications, S9 settings dialog, S10 theme and animations. S3 (tabs) and S4 (submit, countdown, shortcuts) are still in other worktrees and merge later. Do not touch their slots.

Each slice called the code of the others through a seam: a trait in `crates/aiia-ui/src/seams.rs` with a slot in `Seams`. A seam that nobody has filled holds a recording double, so a call into it does nothing in the page. Some slices also made a small copy of code that another slice owns. This job joins them. It adds no feature and it changes no behavior of the page that a slice has proved.

## Rules of this job

- Read `docs/rust-rewrite/worker-guide.md` and `docs/rust-rewrite/frontend/worker-guide-ui.md` first. Read `docs/rust-rewrite/api/ui-s*.md` of every slice you touch. The API maps say which Rust path replaces each JavaScript name.
- Keep the behavior that each slice proved. Each slice has a browser script `tools/browser/s*_*.mjs` and a page of evidence in `docs/rust-rewrite/frontend/evidence/`. When a join changes a slice, run that slice's script again.
- Where two slices hold a copy of the same rule, keep the copy of the slice that owns the JavaScript function (the `Owner:` line of the seam) and delete the other. Move the tests of the deleted copy to the one that stays. List each deletion in `docs/rust-rewrite/decisions/ui-join-1.tsv` (`AIIA_SLICE=ui-join-1 tools/decide.sh ...`).
- The machine is loaded by other workers. A timing test that fails under load is run again alone before you call it a failure. The oracle answers `429` when two browser scripts hit it at the same time, so run browser scripts one after the other, never in parallel.

## Known joins (do these first)

1. **Translation lookup.** `crates/aiia-ui/src/i18n.rs` has `FlatCatalog`, a stopgap that returns the stored text and renders neither ICU nor `{{name}}`. `crates/aiia-ui-core/src/i18n/` holds the real tables, the ICU pass and the mustache pass. Implement `Lookup` for it (the four methods `has`, `langs`, `register`, `get`, and `render(lang, raw, args)`), replace `FlatCatalog::new()` in `foundation.rs`, and delete the stopgap. `docs/rust-rewrite/frontend/s1-integration.md` ("Language and ui-composer") says how. `settings/manager.rs` has a comment about the stopgap too. The browser script `tools/browser/s8_notify.mjs` prints an `S8-i18n` line that counts the texts that show a raw template. That count must become 0.
2. **Settings dialog (S9) and its neighbors.** S9 made three seams for members that other slices own.
   - `ConfigEcho` stands in for `window.suppressLocalConfigChangedEcho`. S2 has it: `Live::suppress_config_echo(Option<f64>)`. Delete `ConfigEcho` and its slot and call the `live` seam.
   - `NotifyControl` is what the dialog needs from the notification manager. S8 owns the manager (`crates/aiia-ui/src/notifications/`). Implement the trait for it and fill the slot `notify_control` in the `init` of S8. Today only a test fills it.
   - `SettingsApplied` is S9's promise (`window.__aiiaNotificationSettingsApplied`). S9 must fill the slot `settings_applied` in its own `init`. S2 waits for it through `BoardHooks::settings_applied` (register a hook with `HookHub::add`), and S8 starts the notification manager after it. Make both waits real.
3. **Large view of a picture.** S7 added the seam `ImageViewer` (owner S6) for the pictures in the message of the agent. S6 has the modal. `crates/aiia-ui/src/images/exports.rs` has two functions that say "as slice S7 will" and "as the Escape shortcut of slice S4 will". Implement `ImageViewer` with the modal of S6 and fill the slot `viewer`. Leave the Escape key to S4: S4 calls `ImageViewer::close_from_prompt`.
4. **Remembered options.** `description::details::remember_option_set` (S7) and `OptionsView::remember` (S5) are two ports of `rememberTaskOptionSet`. Keep S5's, call it through the seam from S7, delete S7's function and move its tests. S7's seam `Options` was merged into S5's `OptionsView` already (the double of S7 is now `ShownOptions`). Check that S7's `loadTaskDetails` calls `options.show` and `options.placeholder` in the order the old code did.
5. **Typed task status.** S2 made `Task` the wire type with a `TaskStatus` enum. Search the page crates for a status compared or built from a string (`rg '"(pending|active|completed|removed)"' crates/aiia-ui`) and use the enum.
6. **Found at the merge.** The S1 script `tools/browser/s1_foundation.mjs` has two checks that the live updates made false. `S1-net` says "the page makes no API call in S1". The rows `A-10 task page ...` fake the task page by setting `display` on `#no-content-container`, and the live updates now set it from the task list, so the toast and the inline messages go to the waiting page. Change the script so that it starts the oracle with a task (`startSite({ prompt, options })`) when it needs the task page, and replace `S1-net` by a check that the page calls only the paths of `docs/rust-rewrite/frontend/api-usage.md`. Do the same for any other check of any script that the join makes false, and say so in the decision log.

## Then find the rest

- `python3 tools/ui-dev/seam-audit.py .` lists every slot of `Seams` and the non-test code that fills it. A slot that stays unfilled must belong to S3 or S4 (`composer`, `new_task_hint`, `focus`, `shortcuts`, `countdown`, `tabs`) or be the container `hooks`. Every other slot must be filled by the `init` of its owner.
- `rg -n -i "stand-in|stopgap|as slice S[0-9]+ (will|does)|until S[0-9]+|when S[0-9]+ lands" crates/aiia-ui crates/aiia-ui-core crates/aiia-ui-web` lists the comments where a slice says that another one will do something. Join each one that belongs to a slice that is merged now.
- Look for rules that two slices keep in two places (the `jscompat` and `js` modules of `aiia-ui-core`, number formatting, the escape of HTML, the rules for a file name). Keep one.
- Every `init` of `registry.rs` must be in the order that `registry.rs` explains. If two slices need an order, say it in a comment there.

## Check the whole page

1. Write `tools/browser/run-all.sh`. It runs every script `tools/browser/s*.mjs` for Chromium, then for WebKit, one after the other, with `AIIA_BROWSER_WORK` set to a folder of its own for each, and prints one line per script (`name engine passed/total`) and the failing checks. It exits 1 when a check fails. Read `tools/ui-dev/README.md` for the setup (Playwright 1.64.0 in `/private/tmp/aiia-pw`, `AIIA_ORACLE_PYTHON`).
2. Run it. Fix every failure in code that is yours to fix. A check that fails the same way on the base before your change goes into the report with the log. A check that failed only under load is run again alone.
3. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cargo xtask contract verify`, `cargo xtask contract mcp-verify`, `cargo xtask build-ui` and `cargo xtask size-gate`.
4. Report the size of the page in bytes of brotli before and after your change. The budget is 430,000 bytes. The sum of all slices will be over it. Do not cut features to fit. Report which crates and which dependencies are the biggest (`cargo xtask build-ui` prints the files; use `twiggy` or `cargo bloat` if they are installed, and say when they are not).

## Limits

Commit in small verified steps, at least once an hour. Run each long command with `timeout` (for example `timeout 1500`). Never start a command that waits for input. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Stop within 150 minutes. Do not start a command that runs longer than 10 minutes in the last 15 minutes. Commit, then write the report, even if an item is open, and list each open item with the file and the reason.
