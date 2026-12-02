# Brief F13: page slice S9, settings dialog

Slice name: `ui-s9-settings`. Branch: `rust-rewrite-ui-s9-settings`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S9 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`settings-manager.js` (all, 2,477 lines). It is the biggest slice: you may stop after line 1737 (Bark, notification and UI wiring) and report, and the lead starts a second worker for lines 1737-2477 (reply settings and language).

## Features

F-034 dialog, F-035 reply settings, F-033 Bark, F-032 status row, the language switch part of F-037.

## Rust modules you own

`aiia-ui::settings`, using `aiia-ui-core::{settings_rules, i18n}`.

## Parity sections to pass

G (settings, theme, language). Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

Every setting must survive a reload. Config echo suppression must work (a change that the page saved must not bounce back as a `config_changed` event and reset the form). Test with the oracle's config file in a temporary home. Test buttons (Bark, system notification) call S8's `Notifier`: use its test double.

## Out of scope

Everything that another slice owns. Use its seam and its test double.
