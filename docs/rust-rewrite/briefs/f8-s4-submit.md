# Brief F8: page slice S4, countdown, submit and shortcuts

Slice name: `ui-s4-submit`. Branch: `rust-rewrite-ui-s4-submit`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S4 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`multi_task.js:3221-3842`. `app.js:1717-2194`, `:2220-2276`, `:2378-2459`. `keyboard-shortcuts.js` (all). `feedback_submit_mode.js` (all).

## Features

F-004 close and closed card, F-011 ring, F-012 auto-resubmit, F-013 typing hold, F-021 submit and modes, F-022 global shortcuts.

## Rust modules you own

`aiia-ui::{submit, countdown_ui, closed_card}`, using `aiia-ui-core::{countdown, shortcuts}`.

## Parity sections to pass

C (countdown) and the submit rows of D. Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

Auto-resubmit and the typing hold must match the oracle at 0 s, 15 s and after the extension limit. Use short timeouts (`--auto-resubmit-timeout`) and real time. Check the submit modes, IME composition (Enter during composition must not submit), the closed card, and `Ctrl/Cmd+Enter`. You own the seam `Countdown` and `Shortcuts::register`.

## Out of scope

Everything that another slice owns. Use its seam and its test double.
