# Brief F14: page slice S10, theme, lottie wiring, tri-state panel, help overlay

Slice name: `ui-s10-theme`. Branch: `rust-rewrite-ui-s10-theme`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S10 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`app.js:153-603`. `theme.js`, `state.js`, `tri-state-panel.js`, `tri-state-panel-bootstrap.js`, `tri-state-panel-loader.js`, `keyboard_shortcut_help.js` (all).

## Features

F-036 theme, F-044 Lottie, F-043 tri-state panel, F-023 shortcut help.

## Rust modules you own

`aiia-ui::{theme, tri_state, shortcut_help, animations}`, using `aiia-ui-lottie` (the player is built).

## Parity sections to pass

G (theme rows) and I (panels and animation). Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

`code-highlight.js`, `slash-commands.js`, `state.js` and `tri-state-panel*.js` are shared with the VS Code extension: leave the JavaScript files in place, and port only the page's own use. The five new animations of the owner's unfinished work (`checkmark`, `confetti`, `fireworks`, `shapes`, `windows`) are in the main tree, not in this repository: wire the loader so that they can be added later, and test with `sprout.json`. The DOM events `theme-changed` and `aiia:tri-state-panel-ready` keep firing.

## Out of scope

Everything that another slice owns. Use its seam and its test double.
