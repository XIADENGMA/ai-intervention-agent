# Architecture of the Rust web page

Status. Research for brief W7. No production code was written. The numbers come from throwaway experiments built and measured on 2026-12-02. They live in `/private/tmp/aiia-frontend-research/` and were never committed.

Sources. `inventory.md` lists every file. `features.md` lists the behavior (F-001 to F-046). `api-usage.md` lists the requests. A cite such as `app.js:96-152` points into `src/ai_intervention_agent/static/js/`.

Toolchain used for every number below.

- `rustc` 1.94.0, `wasm-bindgen` CLI 0.2.130, `wasm-opt` 133, `brotli` 1.2.1, `trunk` 0.22.2 (installed, not used for numbers).
- Profile `release-wasm`. It inherits `release` with `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "debuginfo"`.
- Pipeline for each crate. `cargo build --target wasm32-unknown-unknown --profile release-wasm`, then `wasm-bindgen --target web`, then `wasm-opt -Oz`, then `brotli -q 11`. Sizes named "opt" are after `wasm-opt`. Sizes named "br" are the brotli file.
- Browsers. Chromium 156.0.8078.4 (headless shell) and WebKit 26.5 through Playwright for the first measurements. Later rounds used WebKit 27.2 and Firefox 157.0 (Playwright 1.64.0). See section 11 and `../evidence/final/firefox/README.md`.

## 1. Decisions at a glance

| Area | Recommendation | Section |
|---|---|---|
| Framework | Leptos 0.8 CSR for state and for dynamic subtrees. The page shell stays server HTML. Typed handles bind the existing DOM. | 4, 5 |
| Crates | `aiia-types`, plus `aiia-ui-core`, `aiia-ui-web`, `aiia-ui-render`, `aiia-ui-lottie`, `aiia-ui`. The split of `aiia-ui` is my proposal. | 3 |
| Build | `cargo xtask` runs cargo, `wasm-bindgen`, `wasm-opt`, then writes `.br` and `.gz` files. `trunk` is for local development only. | 11 |
| CSP | The server adds `'wasm-unsafe-eval'` to `script-src`. Measured in two engines. | 11 |
| Markdown | `comrak` in WASM with the page rules. Fallback: keep vendored `marked.js` and call it from Rust. | 7 |
| Code highlight | Keep Prism, lazy. No Rust option is small enough or builds. | 7 |
| Math | Keep MathJax, lazy. | 7 |
| Lottie | Hand-written Canvas2D renderer for the static subset that `sprout.json` uses. Pixel-identical in the experiment. | 8 |
| i18n | `Intl` through `js-sys`. Locale JSON by `fetch`. | 10 |
| Service worker | Keep the 255-line JS file. Serve WASM under `/static/js/` so its cache rule matches. | 9 |
| Size budget | At most 430 KB brotli for WASM plus glue on first load. That is twice today's scripts. | 12 |

## 2. Facts that shape the design

- The page is one server-rendered HTML file plus 24 hand-written classic scripts. They total 18,265 lines (`inventory.md`).
- First load in Chromium against the Python oracle (empty state). The DOM has 145 ids and 640 nodes. The HTML is 89,609 bytes. DOMContentLoaded was 217 ms, load was 219 ms.
- Wire bytes on that load. HTML 18,429. CSS 18,272 (3 files). Scripts 213,519 (27 files). `sprout.json` 79,033. `en.json` 7,587.
- Of the scripts, the 24 hand-written files are 125,887. `marked.js` is 14,417. `lottie.min.js` is 64,797. `prism.min.js` is 8,418.
- Lazy files add more. `prism-python.min.js` was 2,250. `tex-mml-chtml.js` (MathJax) was 205,690. It loaded because the sample prompt has math.
- Shared state is a set of `window.*` names declared at `multi_task.js:2-142`. After load, about 427 names stay on `window`. A Rust page keeps none of them.
- The ids and classes in `web_ui.html` are the contract with `main.css` (122,787 bytes of source). The brief says to reuse CSS and HTML unchanged.
- Two copies of the Markdown setup exist (`app.js:96-152`, `multi_task.js:264-314`). Two copies of the render path exist (`app.js:604-733`, `multi_task.js:2954-3077`). The Rust page needs one of each.
- The first load asks for `get-feedback-prompts` three times (`api-usage.md`). A Rust boot sequence should ask once.
- No element uses `contenteditable`. The composer is a native `<textarea>` (`templates/web_ui.html:816-825`).
- Inline scripts run before the page scripts. They set the theme and redirects (`templates/web_ui.html:47-82`) and the config globals (`:2408-2432`). A module script runs after parsing, so these inline scripts always run first.

## 3. Crate layout

PLAN.md lists `aiia-types` and `aiia-ui`. I propose to split `aiia-ui` so that workers own separate crates and pure logic runs in host tests.

```text
crates/
  aiia-types/        request, response and SSE event types shared with the server
  aiia-ui-core/      no web-sys. Pure logic. Tested with plain cargo test.
  aiia-ui-web/       thin typed wrappers over web-sys and js-sys
  aiia-ui-render/    Markdown pipeline, link and image rules, code block and math hooks
  aiia-ui-lottie/    Canvas2D player for the static Lottie subset
  aiia-ui/           Leptos app. Stores, components, boot. The crate that xtask builds.
xtask/               build-ui: cargo, wasm-bindgen, wasm-opt, precompress, asset manifest
```

Dependency rules.

- `aiia-types` depends on `serde` only.
- `aiia-ui-core` depends on `aiia-types`. It never names `web_sys`.
- `aiia-ui-web` depends on `web-sys`, `js-sys`, `wasm-bindgen`. The workspace denies `unsafe_code`. A `#[wasm_bindgen] extern "C"` block (`base/src/lib.rs:12` in the experiments) compiled under that lint, so no exception is needed.
- `aiia-ui-render` depends on `comrak` and `aiia-ui-core`. Its string logic builds on the host.
- `aiia-ui` depends on all of them and on `leptos`.

What goes into `aiia-ui-core`, with the JS it replaces.

| Module | Logic | JS source |
|---|---|---|
| `countdown` | remaining time, server offset, hold at zero, typing hold rules | `multi_task.js:3284-3507` |
| `backoff` | poll and reconnect delays, jitter | `multi_task.js:1584-1588`, `:857-870` |
| `leader` | election state machine for the SSE tab leader | `multi_task.js:1223-1580` |
| `task_diff` | added, removed and changed tasks, tab labels | `multi_task.js:2085-2165`, `:2316-2400` |
| `drafts` | envelope, TTL, size cap, merge | `feedback_drafts.js:32-135` |
| `bytes` | UTF-8 byte count with CRLF rules | `feedback_char_counter.js:56-88` |
| `slash` | trigger finder and scoring | `slash-commands.js:40-120` |
| `shortcuts` | key matching, ignore rules, submit mode | `keyboard-shortcuts.js:106-122`, `feedback_submit_mode.js:57-107` |
| `i18n` | key lookup, `{{name}}` and plural or select subset | `i18n.js:659-694` |
| `links` | link and image classification | `app.js:854-947` |
| `math_slots` | protect and restore math delimiters | `mathjax-loader.js:78-410` |

These modules hold about a third of the logic and need no browser. Each one gets unit tests whose expected values come from running the JS on the same input.

What goes into `aiia-ui-web`.

| Wrapper | Browser API | Notes |
|---|---|---|
| `storage` | `localStorage`, `sessionStorage` | every call tolerates a throwing store |
| `timers` | `setTimeout`, `setInterval`, `requestAnimationFrame` | guard types cancel on drop |
| `events` | `addEventListener` | guard types remove on drop, so no leaked closures |
| `http` | `fetch`, `AbortController` | timeout, `Accept-Language`, error classes (`app.js:1787-1996`) |
| `sse` | `EventSource` | reconnect rules stay in `aiia-ui-core::backoff` |
| `channel` | `BroadcastChannel` | message kinds from `features.md` F-041 |
| `clipboard` | `navigator.clipboard`, `execCommand` | three fallbacks (`dom-security.js:128-161`) |
| `notify` | `Notification`, service worker | F-029 |
| `audio` | `AudioContext`, `Audio` | F-030 |
| `dom` | element lookup and safe setters | text and attribute setters only |

## 4. State model

The JS keeps one global per concern. The Rust page keeps one context struct that holds signals. Leptos signals are `Copy`, so the struct is cheap to pass. Components read it with `use_context`.

| Rust state | Replaces | Notes |
|---|---|---|
| `tasks: RwSignal<Vec<Task>>` | `currentTasks` | `Task` comes from `aiia-types` |
| `active: RwSignal<Option<TaskId>>` | `activeTaskId` | switch rules in F-007 |
| `offset_ms: RwSignal<i64>` | `serverTimeOffset` | set from each tasks read |
| `per_task: StoredValue<HashMap<TaskId, TaskLocal>>` | `taskDeadlines`, `taskCountdowns`, `taskTextareaContents`, `taskOptionsStates`, `taskOptionSets`, `taskImages`, `autoSubmitAttempted`, `__aiiaTypingAutoExtendBlocked` | eight maps keyed by task id become one record |
| `prompts: RwSignal<FeedbackPrompts>` | `feedbackPrompts` | fetched once at boot |
| `conn: RwSignal<ConnState>` | `_sseConnected`, SSE status words | connected, reconnecting, disconnected |
| `typing: StoredValue<TypingStamp>` | `lastFeedbackTypingAtMs`, `lastFeedbackTypingTaskId`, extend gate | not reactive on purpose |
| `settings: RwSignal<Settings>` | `ai-intervention-agent-settings`, config reads | server and local parts kept apart |
| `lang`, `theme` | i18n and theme managers | write `<html>` attributes in an effect |
| `toasts: RwSignal<Vec<Toast>>` | `_showToast` DOM nodes | F-003 |
| `unsent: RwSignal<Option<Unsent>>` | unsent text bar | F-009 |

`TaskLocal` holds the parked composer (text, selected options, images), the deadline, the last auto-submit try, and the extend-blocked flag. One `clear_task_local(id)` replaces `clearTaskLocalState`.

Rules.

- The textarea value is not a signal. The DOM holds the text. The code reads it on demand and writes it only on restore. This keeps IME, undo and caret alone.
- The countdown ticker is one interval. It writes ring attributes straight to the DOM, as `multi_task.js:3319` does. One signal per ring would cost more than it saves.
- Services (SSE, channel, timers) live outside the reactive graph. They call plain functions that write signals.

## 5. DOM strategy and where Leptos fits

Leptos CSR builds DOM from `view!`. It cannot adopt 640 server nodes. `leptos::mount::mount_to(parent, f)` builds a view and appends it to `parent` (`leptos-0.8.23/src/mount.rs:175-213`). `hydrate_from` needs the `hydrate` feature and a view tree that matches the DOM (`mount.rs:58-100`). That is a server-rendering feature and not a fit.

So the page works in three tiers.

| Tier | What | How |
|---|---|---|
| 1. Static shell | header, panels, buttons, dialogs, settings forms | Server HTML stays as is. `Els::bind()` finds every needed id once at boot and fails with the list of missing ids. Effects write text, class and attributes on those elements. |
| 2. Dynamic subtrees | task tabs, option list, image previews, toasts, shortcut help, slash menu, code-paste dialog | `mount_to` into an empty container that already exists in the shell. These are the parts the JS rebuilds with `createElement`. |
| 3. Raw HTML | rendered prompt | A Markdown string becomes HTML. The code sets it with `inner_html`, then runs a DOM pass (links, images, code blocks). No diffing inside. |

Where Leptos fits poorly, and what to use instead.

| Area | Why it fits poorly | Use instead |
|---|---|---|
| Adopting the shell | No CSR API adopts existing DOM. | Tier 1 with typed handles. |
| Native textarea and IME | Controlled `prop:value` fights composition and caret. Slash menu and drafts read selection ranges. | Plain `web_sys::HtmlTextAreaElement` in a `NodeRef`. Listen for `input`, `keydown`, `compositionstart` and `compositionend`. |
| `EventSource`, `BroadcastChannel`, `AudioContext`, `Notification` | Callback APIs with their own lifetime. | RAII wrappers in `aiia-ui-web`. Callbacks write signals. |
| Markdown output | Leptos does not diff HTML strings. | Tier 3. |
| Canvas animation | Frame loop, no DOM tree. | `aiia-ui-lottie` with `requestAnimationFrame`. |
| Settings dialog | About 2,500 lines of form wiring (`settings-manager.js`). Large `view!` blocks inflate WASM and compile time. | Keep the existing markup. Bind inputs by id in a table-driven way. |
| Compile time and size | `leptos_hello` is 46,932 bytes opt. `leptos_real` is 186,182. The bare `web-sys` base is 15,938. | Use `view!` only in tier 2. |

Alternatives that I did not measure. `gloo` crates for events and storage, `leptos-use` for browser hooks, `dominator`, `sycamore`, `yew`. I rejected none on evidence. `gloo-timers` 0.3 was in the experiment and cost little.

## 6. Services and timers

All timers in the JS, grouped by owner. Each becomes a guard in `aiia-ui-web::timers`.

| Timer | Period | Source |
|---|---|---|
| countdown ticker | 1 s | `multi_task.js:3319` |
| tasks poll | 2 s base, up to 30 s, 6 s request timeout | `multi_task.js:839-843` |
| tasks health check | 30 s | `multi_task.js:1952-1966` |
| SSE reconnect | 1 s doubling to 5 s (30 s after a drop) | `multi_task.js:857-870` |
| leader election, heartbeat, watchdog | 160 ms, 2 s, 2.5 s | `multi_task.js:867-870`, `:1491` |
| list read debounce after `task_changed` | 80 ms | `multi_task.js:1048` |
| draft write debounce, draft sync | 500 ms, 30 s | `feedback_drafts.js:205-210`, `:244-247` |
| textarea height save | 150 ms | `feedback_textarea_height.js:109-124` |
| object URL cleanup | 5 min tick, 20 min age | `image-upload.js:113-114` |
| iOS hint delay | 1.5 s | `ios_a2hs_hint.js:7` |

Boot order for the Rust page.

1. Inline scripts have already set the theme and the config globals.
2. Module script loads glue and WASM.
3. `Els::bind()`, then stores and context.
4. Fetch the locale JSON for the language. Apply `data-i18n*` attributes.
5. Fetch config, notification config and prompts once each (the JS does it three times).
6. First tasks read, then SSE (leader election first), then polling rules.
7. Mount tier 2 components. Start tickers.

`inventory.md` lists the browser APIs per file. Enable the `web-sys` features in one place, `aiia-ui-web/Cargo.toml`, so the set stays reviewable. Each feature adds glue code.

## 7. Markdown, highlighting and math

Pipeline to keep (F-026 to F-028).

1. Cap at 200,000 characters (`dom-security.js:509`).
2. Protect math delimiters with slots.
3. Parse Markdown. Raw HTML becomes text. Only `<br>` is a line break. Soft breaks are breaks.
4. Restore math slots. Set `inner_html`.
5. DOM pass. Highlight code (Prism). Wrap code blocks. Handle `~~` strike. Classify links (http, https, mailto, tel and `#` kept, other schemes become text). Keep only safe image sources. Enable image zoom.
6. Typeset math when slots exist (MathJax, lazy).

### 7.1 Markdown engines

Corpus. 115 cases. 59 are chunks of the repo docs and 56 are hand-written edge cases (CJK emphasis, nested lists, tables, tilde strike, bare URLs, `javascript:` links, entities, raw HTML, fenced code). Reference output is `marked` 18.1.1 with the page config. The comparison parses both outputs into HTML token streams and compares them.

| Engine | Version | opt | br | Match with marked | Render, 22 KB | Render, 200 KB |
|---|---|---|---|---|---|---|
| marked (today) | 18.1.1 | 47,956 (JS) | 13,301 | reference | 2.94 ms | 8.08 ms |
| pulldown-cmark | 0.13.6 | 186,655 | 68,245 | 99 of 115 | 0.68 ms | 2.24 ms |
| comrak, page rules | 1.2.0 | 408,240 | 119,524 | 113 of 115 | 0.88 ms | 4.10 ms |
| markdown-rs | 1.0.0 | 295,643 | 93,966 | not scored | 3.86 ms | 28.44 ms |

Notes.

- Render times are the mean of 5 runs after one warm-up, in headless Chromium on one machine. The input is the repo README (22,330 characters) and a 200,000-character repeat of it. The `marked` run uses `gfm` and `breaks` without the page extensions. The `comrak` time is for the plain build (397,127 opt). The page-rules build (408,240) was not timed.
- `pulldown-cmark` has 16 differences. They are 4 emphasis cases next to CJK text or punctuation (for example `**“引号内”**后面`), 2 bare-URL cases, entities, Markdown inside HTML, and 8 README chunks (4 per language). It also lacks single-tilde strike. Rejected.
- `comrak` 1.2.0 has `cjk_friendly_emphasis`. Options used. `table`, `strikethrough`, `tasklist`, `autolink`, `cjk_friendly_emphasis`, hard breaks. Default features off.
- Raw HTML as text needs extra code in `comrak`. A 60-line pre-pass marks lines that start an HTML block, and an AST pass turns `HtmlBlock` and `HtmlInline` nodes into text (`<br>` becomes a line break). The experiment is 157 lines in total.
- The 2 remaining differences. `javascript:`, `JaVaScRiPt:` and `data:` links come out with an empty `href` in `comrak`, while `marked` keeps them. The DOM pass must treat an empty `href` as unsafe. Also `marked` leaves `&notanentity;` as is and writes `'` as `&#39;`, while `comrak` writes `&amp;notanentity;` and `'`.
- All four crates compile for `wasm32-unknown-unknown`.

Recommendation. Use `comrak` with the page rules. The price is about 106 KB brotli over `marked.js`. If the budget in section 12 breaks, the first lever is to keep `marked.js` (13,301 br) and call it through `js-sys`. The security passes (steps 1, 2, 5) stay in Rust either way, because they do not depend on the engine. One rendering function serves both prompt paths.

### 7.2 Code highlighting

| Option | Result |
|---|---|
| Prism (today) | `prism.min.js` 24,821 bytes, 7,302 br. 32 component files (31 languages and one helper) load on demand from `static/js/prism-components/` through `code-highlight.js:55-71`. |
| `syntect` 5.3.0 (`parsing`, `html`, `regex-fancy`, `default-syntaxes`) | Compiles. 1,384,857 opt, 602,073 br. Its CSS class names differ from Prism (`token keyword`), so `prism.css` needs a remap. |
| `tree-sitter` with a grammar | Does not build here. The C compile of `tree-sitter-javascript` fails on `stdlib.h`. The target `wasm32-unknown-unknown` has no libc headers. A wasi sysroot is not installed, so I did not retry. |

Recommendation. Keep Prism as a lazy third-party script. Rust calls `Prism.highlightElement` through a small extern. The token class names stay, so `prism.css` stays. The `syntect` build costs about 80 times the Prism core in brotli bytes (602,073 against 7,302), before any Prism language file.

Cost note for any Rust regex. `regex` 1.13.2 adds 565,277 opt (172,595 br). `fancy-regex` 0.14 adds 916,166 (232,601 br). `serde_json` 1.0.154 adds 48,830 (21,924 br; that was the version in the lock when this was measured, and the lock has 1.0.157 since round 27, which I did not measure again). Avoid `regex` in the page. Scan strings by hand or use `js_sys::RegExp`.

### 7.3 Math

| Option | Result |
|---|---|
| MathJax `tex-mml-chtml.js` (today) | 1,173,008 bytes, 204,579 br. Loads only when a prompt has math. |
| `latex2mathml` 0.2.3 | Compiles. 91,610 opt, 30,516 br. |
| `pulldown-latex` 0.7.1 | Compiles. 180,833 opt, 64,188 br. |

Browsers draw MathML natively, but the glyphs and spacing differ from MathJax output. I made no visual comparison. VS Code uses the MathJax SVG build, so the page and the extension would also drift apart.

Recommendation. Keep MathJax as a lazy script. Keep the loader config (`mathjax-loader.js:1-43`) as a small JS asset, because it must exist before MathJax loads. The slot logic moves to `aiia-ui-core::math_slots`.

## 8. Lottie

What the page needs (F-044). One file, `static/lottie/sprout.json` (`app.js:156`), looped on a canvas. Dark theme inverts every fill and stroke color (`app.js:350-375`). The player pauses when the page is hidden or the window loses focus. A fallback SVG exists (`app.js:433-474`). `hourglass.json` has no caller.

Feature scan of both files (throwaway script `lottie_scan.py`).

| Property | `sprout.json` | `hourglass.json` |
|---|---|---|
| File size | 445,285 bytes | 26,518 bytes |
| Version, frame rate | 5.12.1, 12 fps | 5.9.6, 60 fps |
| Size, frames | 1200 by 1200, 72 | 200 by 200, 300 |
| Layers (all, including inside assets) | 137 (2 precomp, 135 shape) | 7 (all shape), 6 parented |
| Shape items | group 184, path 362, merge paths 72, fill 184, transform 184 | group 12, path 8, fill 10, stroke 5, rect 2, ellipse 2, transform 12 |
| Animated properties | none (685 transform and 2,018 shape properties are static) | 4 transform and 5 shape properties, 53 keyframes with bezier easing |
| Masks, mattes, effects, time remap, 3D, blend modes | none | none |

Options.

| Option | Compiles for wasm32 | opt | br | Notes |
|---|---|---|---|---|
| `velato` 0.12.0, no default features (parse only) | yes | 326,872 | 109,266 | Needs a Canvas2D sink for its `RenderSink` trait. The default renderer needs `vello` and WebGPU. |
| `dotlottie-rs` 0.1.61 (`dotlottie`, `tvg-cpu`, `wasm-bindgen-api`) | yes, with Homebrew LLVM clang for the ThorVG C++ code (39 s build) | 197,344 | 77,674 | Draws to a pixel buffer, then `putImageData`. Every build machine needs that clang. |
| Hand-written Canvas2D, 146 lines plus `serde_json` | yes | 53,651 | 22,150 | Static subset only. |
| `lottie.min.js` (today) | not Rust | 305,543 | 63,677 | The fallback. |

`serde_json` alone is 48,830 opt in a separate crate. By subtraction the renderer adds about 5 KB opt over it. The two crates exercise slightly different `serde_json` paths, so treat that as an estimate. The page links `serde_json` for API types anyway.

Pixel test. The Rust renderer and `lottie-web` drew all 72 frames of `sprout.json` in five canvas setups on a device pixel ratio of 1. Setups. 300 by 300 light, 300 by 300 dark, 280 by 200 light, 600 by 600 dark, 200 by 400 light. In every setup, 0 pixels differed by more than 48 in any channel. The mean difference was 0. The ink area was equal (1,657, 740 and 6,704 pixels in the three sizes). Total time for 72 frames ranged from 3.8 to 15.1 ms for `lottie-web` and from 5.8 to 13.9 ms for Rust. These are single runs and noisy.

Not tested. A device pixel ratio of 2. Safari. Keyframes, strokes, masks or mattes.

Recommendation. Ship the Canvas2D renderer. Keep the inline SVG fallback for parse errors. Add an xtask check that scans every `static/lottie/*.json` and fails when a file uses a feature the renderer lacks (animated properties, masks, mattes, effects, gradients, strokes, repeaters, text, images, time remap). That keeps a future asset swap from failing silently. If a later asset needs those features, extend the renderer or ship `lottie.min.js` as a lazy asset again.

## 9. Service worker, manifest, offline page, static files

- Keep `notification-service-worker.js` as a JS file (255 lines). A service worker starts cold on push and click events. A WASM module would add compile time to each start for 255 lines of logic. I did not measure that cost. PLAN.md already says to keep a stub.
- Its cache-first rule only covers these paths (`notification-service-worker.js:10-20`). `/static/css/`, `/static/js/`, `/static/lottie/`, `/static/locales/`, `/static/images/`, `/icons/`, `/sounds/`, `/fonts/`, and the manifest.
- Serve the glue and the module under `/static/js/wasm/`. The rule then matches with no change to the worker. Use one `?v=` hash for both files. The cache key includes the query, so a new build gets a new entry. A glue file and a module from different builds do not work together.
- The worker does not filter by content type (`:172-191`). `application/wasm` responses are cached.
- The offline page, the sign-in page and the not-found page are standalone templates with inline scripts (F-046). They are not built from Rust. They stay as templates.
- Cache names stay as the Python product had them (`aiia-static-v2`, `aiia-offline-v7`, which 2.0.0 also ships). Bump one only when the worker logic changes, or when a page or a file that the worker keeps changes. The second case came after 2.0.0: the offline page has a new look and plays an animation (`/static/lottie/overview.json`, drawn on a canvas by a small player in the page). The worker keeps that file next to the page (`OFFLINE_ASSET_URLS`) and answers requests for it from the offline cache first, because the page opens when the server is away. The offline cache is now `aiia-offline-v9`. A test (`test_empty_and_offline_pages_reach_aa_r995.py`) binds the name to the digests of the page and of the file, so a page or a file that changes needs a new name.

## 10. i18n

- Locale files are nested JSON. `en.json` is 23,478 bytes (6,497 br) with 356 leaf keys. Five messages use plural syntax. 28 use `{{name}}`. `zh-CN` and `zh-TW` have the same shape.
- The page fetches `/static/locales/{lang}.json?v=…` and flattens keys. In Rust, `serde_json` reads it into `HashMap<String, Value>` and flattens once.
- Fallback order stays `current language`, then `en`, then the key (`i18n.js:659-694`).
- Plural rules. The JS calls `Intl.PluralRules` (`i18n.js:36,47,56,67`). Number formatting calls `Intl.NumberFormat` (`feedback_char_counter.js:21-23`). Use `js_sys::Intl` for both.
- Measured. `Intl` through `js-sys`: 13,056 opt, 5,089 br. ICU4X 2.4.0 (`icu_plurals`, `icu_decimal`, `icu_locale`): 76,750 opt, 30,774 br. `Intl` is smaller, matches today's behavior and follows the user's browser data.
- Keep the `data-i18n*` attribute walk (`i18n.js:797-830`) as one DOM pass in `aiia-ui-web`. Keep the `aiia:langchange` event.
- Add a test that every `data-i18n` attribute in the template and every `t("…")` literal in Rust exists in `en.json`. Existing Python tests do this for the JS.

## 11. Build, CSP and serving

Pipeline in `cargo xtask`.

1. `cargo build -p aiia-ui --target wasm32-unknown-unknown --profile release-wasm`.
2. `wasm-bindgen --target web --no-typescript --out-dir …`.
3. `wasm-opt -Oz` with `--enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue --enable-mutable-globals`. With `wasm-opt` version 133 the same command without the flags gave identical bytes (E15). The flags stay as a guard for other `wasm-opt` versions. I tested no other version.
4. Write `.br` (`brotli -q 11`) and `.gz` (`gzip -9`) next to each file.
5. Hash the files, write the `?v=` value to a manifest, embed with `rust-embed`.

Profile note. The workspace `[profile.release]` sets `strip = true`, and the build warned when `release-wasm` inherited it (I did not keep the text). Setting `strip = "debuginfo"` in `release-wasm` removes the warning and shrank the `leptos_real` module from 189,219 to 186,182 bytes. The root `Cargo.toml` is outside this slice, so I did not change it.

Why not `trunk` for production. The server renders the page with a CSP nonce, `?v=` hashes and config globals. `trunk` writes its own HTML. Use `trunk serve` only for local work.

Loading the module. The server template gets one inline module script, nonce attached.

```html
<script type="module" nonce="{{ csp_nonce }}">
  import init from "/static/js/wasm/aiia_ui.js?v=HASH";
  init({ module_or_path: "/static/js/wasm/aiia_ui_bg.wasm?v=HASH" });
</script>
```

Add `<link rel="modulepreload">` for the glue and a preload for the module. The server must send `Content-Type: application/wasm` so streaming compile works. Not measured.

CSP. Today `script-src` is `'self' 'nonce-…'` (`web_ui_security.py:473-483`). Test pages under that policy gave these results.

| Engine | Without `'wasm-unsafe-eval'` | With it |
|---|---|---|
| Chromium 156 | `new WebAssembly.Module` and `WebAssembly.compile` blocked | compile and instantiate allowed |
| WebKit 26.5 | both blocked | both allowed |
| WebKit 27.2 | `new WebAssembly.Module`, `compile` and `instantiate` blocked | all three allowed |
| Firefox 157.0 | `new WebAssembly.Module`, `compile` and `instantiate` blocked | all three allowed |

`eval` and `new Function` stayed blocked in every engine in both cases. The last two rows come from the Firefox round (`../evidence/final/firefox/csp-probe.txt`). A result that one `page.evaluate` awaits inside itself is exempt from the policy in WebKit and Firefox, so the probe reads each result in a later call. The server slice must add `'wasm-unsafe-eval'` to `script-src` for the page. The VS Code webview keeps its own JS and its own CSP.

## 12. Bundle-size budget

Today (wire, first load, Chromium, empty state).

| Item | Bytes |
|---|---|
| 24 hand-written scripts | 125,887 |
| `marked.js` | 14,417 |
| `lottie.min.js` | 64,797 |
| `prism.min.js` | 8,418 |
| Scripts total | 213,519 |

Measured pieces of the Rust page, brotli.

| Piece | br |
|---|---|
| Leptos plus `serde_json` plus 15 `web-sys` features, 193 lines (`leptos_real`) | 68,052 |
| Its `wasm-bindgen` glue JS | 5,824 |
| `comrak` with page rules | 119,524 |
| Lottie renderer with its own `serde_json` (`lottie_poc`, standalone) | 22,150 |
| `Intl` bindings | 5,089 |

Budget. At most 430 KB brotli for glue plus WASM on first load. That is twice today's script total. The measured floor is 68 KB. The room for ported app logic is the rest. A full port cannot be measured before it exists. The first slice that lands real code should publish the number.

Levers if the budget breaks, in order.

1. Keep `marked.js` instead of `comrak`. Saves about 106 KB.
2. Move the settings dialog into a second WASM module that loads on first open. Not measured.
3. Avoid `serde_json::Value` in hot types. Use typed structs.
4. Try `opt-level = "s"` for non-hot crates. Not measured.

Startup. A 397 KB `comrak` module compiled and instantiated in 3.4 ms. `leptos_real` took 53.1 ms to initialize, and that includes its start function. Today's whole page loads in 219 ms.

CI gate. `xtask` prints the brotli size of each file and fails above the budget.

## 13. Experiments

All throwaway. Paths are under `/private/tmp/aiia-frontend-research/wexp/` unless noted. Nothing is committed.

| Id | What | Result |
|---|---|---|
| E1 | `base`: `wasm-bindgen` plus `web-sys` only | 15,938 opt, 6,494 br |
| E2 | `leptos_hello`: Leptos 0.8.23 CSR | 46,932 opt, 16,849 br |
| E3 | `leptos_real`: tabs, countdown, composer, drafts, SSE, fetch, settings toggle | 186,182 opt, 68,052 br, glue 34,209 (5,824 br), init 53.1 ms |
| E4 | `md_pulldown`, `md_comrak`, `md_markdownrs`, `md_comrak_full` | see 7.1 |
| E5 | Markdown corpus of 115 cases in `../md/`, host build in `../exp/` | 99 of 115 and 113 of 115 |
| E6 | Render time and init time in Chromium (`h/run_bench.js`) | see 7.1 and 12 |
| E7 | `hl_syntect`; `hl_ts` (tree-sitter) | 1,384,857 opt; build failed |
| E8 | `math_latex2mathml`, `math_pulldown_latex` | 91,610 and 180,833 opt |
| E9 | `lottie_velato`, `lottie_dotlottie`, `lottie_poc`; `lottie_scan.py` | see 8 |
| E10 | `i18n_icu4x`, `i18n_intl` | 76,750 and 13,056 opt |
| E11 | `dep_serde_json`, `dep_regex`, `dep_fancy_regex` | 48,830, 565,277, 916,166 opt |
| E12 | CSP test in Chromium and WebKit (`h/run_csp.js`) | see 11 |
| E13 | Probe of the oracle page in Chromium 156 and WebKit 26.5 | wire sizes and DOM counts in section 2 |
| E14 | `safari_state`: what `web-sys` returns for the Safari-only audio state `interrupted` (`h/run_safari.js`, Chromium with a patched getter) | `__Invalid`, equal to neither `Running` nor `Suspended` (`risks.md`, R-04) |
| E15 | `wasm-opt` version 133 on `leptos_real` and `safari_state` with no feature flags | identical bytes (186,182 and 15,113) |

Crate versions. `leptos` 0.8.23, `reactive_graph` 0.2.16, `tachys` 0.2.19, `comrak` 1.2.0, `pulldown-cmark` 0.13.6, `markdown` 1.0.0, `syntect` 5.3.0, `latex2mathml` 0.2.3, `pulldown-latex` 0.7.1, `velato` 0.12.0, `dotlottie-rs` 0.1.61, `icu_plurals` and `icu_decimal` 2.4.0, `serde_json` 1.0.154 (the version of the lock at the time; 1.0.157 since round 27), `regex` 1.13.2, `fancy-regex` 0.14.0, `wasm-bindgen` 0.2.130, `web-sys` 0.3.107.

## 14. Open questions

1. Is the split of `aiia-ui` into five crates accepted? PLAN.md lists one.
2. `comrak` or `marked.js`. The render slice owner decides after the first real size report.
3. Answered. Firefox 157.0 was tested for the CSP result (section 11) and for the page: every browser script and the matrix pass (`../evidence/final/firefox/README.md`).
4. A device pixel ratio of 2 and Safari were not tested for the Lottie renderer.
5. `wasm-bindgen-test` in headless Chromium was not tried. The host tests for `aiia-ui-core` need no browser.
6. The server slice owns the template engine. The page needs the same nonce, `?v=` hashes and inline config globals that `web_ui.html` has today.
