# Brief F9: page slice S5, composer widgets

Slice name: `ui-s5-composer`. Branch: `rust-rewrite-ui-s5-composer`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S5 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`multi_task.js:2861-2890`, `:3079-3220`. `feedback_options_dock.js`, `feedback_char_counter.js`, `feedback_textarea_height.js`, `slash-commands.js` (all). `app.js:1341-1716`, `:2314-2351`.

## Features

F-015 options and dock, F-016 height, F-017 byte counter, F-024 slash commands, F-025 insert code.

## Rust modules you own

`aiia-ui::{options_dock, textarea_height, char_counter, slash_menu, code_paste}`, using `aiia-ui-core::{slash, bytes}`.

## Parity sections to pass

D (composer), the rows for options, height, counter, slash and code paste. Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

IME composition does not submit, and Enter during composition inserts no slash item. The menu still filters while composing, as on the oracle (row D-26). The textarea is uncontrolled: never bind its value to a signal. Test with the real input method events that Playwright can send (`compositionstart`, `compositionupdate`, `compositionend`) and with mobile viewport sizes.

## Out of scope

Everything that another slice owns. Use its seam and its test double.
