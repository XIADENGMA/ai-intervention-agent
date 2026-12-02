# Brief F11: page slice S7, rendering and task details

Slice name: `ui-s7-render`. Branch: `rust-rewrite-ui-s7-render`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S7 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`app.js:96-152`, `:604-1022`. `multi_task.js:264-336`, `:2891-3078`. `mathjax-loader.js` (all; lines 1-78 stay JavaScript), `code-highlight.js` (all), `dom-security.js:310-538`.

## Features

F-026 Markdown, F-027 code, F-028 math, prompt image zoom, task details load, description display.

## Rust modules you own

`aiia-ui::description`, using `aiia-ui-render` (already built) and the DOM pass that applies its result.

## Parity sections to pass

E (rendering). Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

Run the 115-case corpus of `architecture.md` section 7.1 through the real page and compare the DOM with the oracle (normalized tree). Prism and MathJax stay lazy third-party JavaScript: load them the way the old page does, in the same order. Math with `$` in prose, code in lists, tables, task lists, links with odd schemes, images, very long lines. You own `Render::markdown_into` and `Details::load`.

## Out of scope

Everything that another slice owns. Use its seam and its test double.
