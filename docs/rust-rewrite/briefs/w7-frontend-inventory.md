# Brief W7: frontend inventory (research, no Rust code)

Slice name: `frontend`. Branch: `rust-rewrite-frontend`.

## Goal

Produce the documents that plan the rewrite of the browser JavaScript into Rust compiled to WebAssembly. You write documents and no production code. The lead splits the frontend port into worker slices from your output, so the documents must be precise enough to assign work and to prove parity.

## What to read

All hand-written JavaScript under `src/ai_intervention_agent/static/js/` (ignore `*.min.js`, `*.js.br`, `*.js.gz`, and the vendored libraries `marked.js`, `lottie.min.js`, `prism*`, `mathjax*` except to note how each is used), the CSS under `static/css/`, `templates/web_ui.html`, the locale files under `static/locales/`, the service worker `notification-service-worker.js` source if it is a separate file, `packages/vscode/` (the VS Code extension has its own webview script and shares assets: note what it shares), the build scripts under `scripts/` that touch the frontend, and the JavaScript tests under `tests/` and any `*.test.js` files (they show intended behavior). About 21,000 lines of JavaScript exist.

## What to write (under `docs/rust-rewrite/frontend/`)

1. `inventory.md`: one table row per source file: path, lines, role, the global names it exports on `window`, the files it depends on, the DOM ids and classes it touches, the HTTP endpoints it calls, the `localStorage`, `sessionStorage` and cookie keys it uses, timers and intervals, browser APIs (EventSource, Notification, Audio, ServiceWorker, BroadcastChannel, ClipboardEvent, IntersectionObserver and so on).
2. `features.md`: a numbered feature catalog (F-001...). Each feature has: user-visible behavior in plain words, the files that implement it, edge cases found in code and comments, and how to observe it in a browser. Cover at least: tabs and multi-task handling, countdown and auto-resubmit, typing-hold, drafts, option dock, image paste/drop/upload and preview, submit modes and keyboard shortcuts, shortcut help, slash commands, Markdown rendering, code highlighting, math, notifications and sound and the permission bar, settings dialog, theme, language switching and i18n loading, PWA and service worker and offline page, iOS add-to-home-screen hint, SSE connection and reconnection and polling fallback, tri-state panel, Lottie animations, character counter, textarea auto-height, DOM security helpers.
3. `api-usage.md`: every request the page makes: method, path, request body shape, response fields it reads, error handling, retry rules. Cross-check against `contract/routes.json`.
4. `architecture.md`: a proposal for the Rust/WASM design: crate layout, how state is held, how the DOM is updated (Leptos 0.8 CSR is the working assumption: say where it is a poor fit and what to use instead), how the existing CSS and HTML structure are reused unchanged, how Markdown, code highlighting and math rendering are done in Rust or kept as small third-party scripts (name the crates and the trade-offs, check that each crate compiles for `wasm32-unknown-unknown` and how large the result is), how Lottie animation playback is done (no pure-Rust browser renderer exists to our knowledge: survey `velato`, `dotlottie-rs` and a hand-written Canvas2D renderer for the five JSON files in `static/lottie/`, and measure which Lottie features those five files use), how the service worker is written, how i18n JSON is loaded, bundle size budget compared with the current JS.
5. `slices.md`: a proposed split into 8 to 12 worker slices, each 1,500 to 3,000 lines of JavaScript, with the order in which they must land, the shared types they need, and the checks for each slice. Say which slices can run in parallel.
6. `parity-checklist.md`: a list of observable behaviors to compare between the old page and the new page in a real browser, grouped by feature, written so that a person or an automation can run each check in a few minutes.
7. `risks.md`: what is hard, what could force a compromise (for example Lottie, `contenteditable` and IME composition, clipboard paste of images, Safari quirks), and your recommended answer for each.

## Rules

Read before you write. Quote file names and line numbers for each claim. Do not guess behavior: when code is unclear, say so. Keep each document under 600 lines. Write plain, short sentences. No code changes outside `docs/rust-rewrite/frontend/`. You may build small throwaway experiments in `/private/tmp` (for example to measure a WASM crate size), but never commit them. Mention each experiment and its numbers in `architecture.md`.
