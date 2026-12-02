# Brief F3: the Markdown pipeline

Slice name: `ui-render`. Branch: `rust-rewrite-ui-render`. Read `docs/rust-rewrite/frontend/worker-guide-ui.md` first.

## Goal

Build `crates/aiia-ui-render`: the pipeline that turns a prompt (Markdown text) into the HTML that the page shows, and the rules that keep it safe. The user decided to use `comrak` (with `marked.js` as the fallback if the size budget breaks). The pipeline is in `docs/rust-rewrite/frontend/architecture.md` section 7. The behavior is in `features.md` F-026 to F-028 and F-045.

## What to build

1. The text pipeline: cap the input at 200,000 characters; protect math delimiters with slots and restore them afterwards (`mathjax-loader.js:78-410`, put the slot logic in `aiia-ui-core::math_slots` if it has no HTML dependency, else in your crate); parse the Markdown with `comrak` and the page options (tables, strikethrough, task lists, autolink, CJK-friendly emphasis, hard breaks, no raw HTML: raw HTML becomes text and only `<br>` is a line break, see the 60-line pre-pass and the AST pass that the research describes); set the result.
2. The HTML rules that are string logic and do not need a DOM: classification of a link (keep `http`, `https`, `mailto`, `tel` and `#` links; other schemes become text; an empty `href` that `comrak` writes for `javascript:` or `data:` is unsafe), the rule for which image sources are safe, the code block wrapper structure (class names, language label), the `~~` strike rule, the safe-text rules of `dom-security.js:310-538`. Express them as pure functions on strings or on a small tree, so they test on the host. A thin function that applies them to a real DOM belongs to the later app slice, not to you, but design the API so that it is a short loop.
3. The corpus test: 115 cases (59 chunks of the repo docs and 56 hand-written edge cases: CJK emphasis, nested lists, tables, tilde strike, bare URLs, `javascript:` links, entities, raw HTML, fenced code). The research kept the corpus and a `comrak` prototype under `/private/tmp/aiia-frontend-research/md/` and `/private/tmp/aiia-frontend-research/exp/`. If those still exist, copy what you need into the repo (small files only, under `crates/aiia-ui-render/tests/` or `contract/vectors/`). If they are gone, rebuild the corpus. Record the expected HTML by running the old pipeline in Node: `marked.js` with the page extensions (`app.js:96-152`, `multi_task.js:264-314`) plus the old DOM passes under jsdom or `linkedom` (install in a temporary folder). Compare as HTML token streams (parse both into a normalized tree and compare), not as strings. Target: the research got 113 of 115. Each remaining difference must have a written reason in `decisions/ui-render.tsv` and be either fixed or accepted explicitly (the entity writing differences are acceptable).
4. Size: build the crate for `wasm32-unknown-unknown` with the `release-wasm` profile (see `architecture.md` section 11; add the profile to the root `Cargo.toml` if it is missing), run `wasm-opt -Oz` and `brotli -q 11`, and report the bytes. If the pipeline pushes the first-load budget (430 KB br total) over its share (about 150 KB br for this crate), report it and say what to cut.

## Rust API

A function `render(markdown: &str) -> Rendered` where `Rendered` holds the HTML string and the facts the page needs afterwards (has math, list of code blocks with languages, list of images). Keep `comrak` features minimal (default features off).

## Tests you must write

The corpus replay, a test per safety rule with the old behavior from Node, vectors for the link classification (`app.js:854-947`) and for the math slots, a test that the output has no `javascript:` or event-handler attribute for a list of hostile inputs, and the size report.

## Out of scope

Applying the result to a real DOM, Prism, MathJax, image zoom, copy buttons.
