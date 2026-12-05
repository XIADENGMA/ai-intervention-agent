# Risks of the Web UI port

Status. Research for brief W7. No production code was written. Each risk has evidence, the harm if it goes wrong, an answer to adopt and a compromise to fall back on. "Read" means I read the code. "Measured" means a throwaway experiment under `/private/tmp/aiia-frontend-research/` (`architecture.md` section 13). Nothing was tested on a real phone, in Firefox or at a device pixel ratio of 2. Update after the build: Firefox 157.0 has since run every browser script and the matrix (`../evidence/final/firefox/README.md`). The text below is the research state and stays as it was.

## How to read

- Severity. High can block parity or the size budget. Medium needs a decision or a test and has a known answer. Low is a note.
- Owner is a slice from `slices.md`. Check ids point to `parity-checklist.md`. Feature ids point to `features.md`.
- Cites follow the convention of `features.md`. A bare `:123` belongs to the file named earlier in the same bullet.

## 1. Ranked list

| Id | Risk | Severity | Owner | Answer in one line |
|---|---|---|---|---|
| R-01 | Lottie renderer covers only the static subset | Medium | S10 | Canvas2D renderer plus a build scan. Fall back to `lottie.min.js`. |
| R-02 | Input methods and the native textarea | High | S4, S5 | Uncontrolled textarea. One IME helper for every key handler. |
| R-03 | Clipboard copy, paste and read | High | S3, S5, S6, S9 | Start the browser call in the handler. Await it in a task. |
| R-04 | Safari and iOS differences | High | S5, S8, S10 | Read the audio state as a string. Test the gesture rules in WebKit. |
| R-05 | Bundle size | High | S1, S7 | Gate at 430 KB brotli. Pull the levers in order. |
| R-06 | Leptos cannot adopt the server HTML | High | S1 | Three tiers. Typed id handles for the shell. |
| R-07 | CSP needs `'wasm-unsafe-eval'` | Medium | server, S1 | Add it for the page only. Test it in Firefox (done, see the update at the top). |
| R-08 | Markdown parity and safety | Medium | S7 | `comrak` with the page rules. Fall back to `marked.js`. |
| R-09 | Service worker cache and module pairing | Medium | S1, build | One hash for glue and module. Pass the module URL to `init`. |
| R-10 | Toolchain pins and build time | Medium | build | Pin the versions. Check them in `xtask`. |
| R-11 | Closures, listeners and timers that outlive their owner | Medium | all | RAII guards in `aiia-ui-web`. No `Closure::forget`. |
| R-12 | Time-dependent behavior is hard to test | Medium | S2, S4 | Pass the time into `aiia-ui-core`. Run real-time checks for the rest. |
| R-13 | The old tests read JS text | High | all | Port the six jsdom tests first. Write new checks on behavior. |
| R-14 | The VS Code extension keeps copies of shared files | Medium | S5, S10 | Keep the copies. Port the logic for the page only. |
| R-15 | i18n checks read JS, and `Intl` differs by browser | Medium | S1 | Re-point the checks. Keep `Intl`. |
| R-16 | Browser coverage is thin | Medium | all | Run A to I in WebKit. Run a smoke pass in Firefox (done, and every script ran there). |
| R-17 | Slice size and shared files | Medium | S1, S9 | Land S1 alone. Split S9 at `settings-manager.js:1737`. |
| R-18 | Duplicate paths in the old page | Low | S2, S3, S4, S7 | Port one path. Keep the observable result. |
| R-19 | Focus traps, `inert` and keyboard use | Medium | S1, S9 | Set `inert` as an attribute. Walk the tab order in checks. |

## 2. Risks named in the brief

### R-01 Lottie renderer covers only the static subset

- Read. One animation loads, `static/lottie/sprout.json` (`app.js:156`). The page draws it on a canvas and loops it. Dark theme inverts fill and stroke colors, and the player rebuilds on `theme-changed` after 50 ms (`app.js:350-375`). It pauses when the page is hidden or blurred. An inline SVG shows when loading fails (`app.js:433-474`). No script loads `hourglass.json` (`inventory.md:183`).
- Measured. `sprout.json` uses only static transforms (`architecture.md` section 8). The proof of concept is 146 lines and 22,150 B brotli with its own `serde_json`. It matched lottie-web in 5 setups of 72 frames each at a pixel ratio of 1.
- Size context. `sprout.json` is 445,285 B (77,937 brotli, `inventory.md:182`). `lottie.min.js` is 305,543 B (63,677 brotli, `inventory.md:153`).
- Not tested. A pixel ratio of 2, Safari, Firefox, and frame time on a slow phone.
- Harm. A new animation file draws wrong with no error. Another engine can antialias differently. Only Chromium was compared.
- Answer. Keep the renderer in `aiia-ui-lottie`. Make `xtask` fail when a file the page loads uses an unsupported feature (animated properties, masks, mattes, effects, gradients, strokes, repeaters, text, images, time remap). Run I-04 in Chromium and WebKit at ratios 1 and 2.
- Compromise. Load `lottie.min.js` lazily and bind three calls (load, play, destroy). This costs 64,797 B on the wire, as today (`architecture.md` section 12), and removes the renderer risk. Take this path if I-04 fails the Shot threshold in `parity-checklist.md` section 1 at ratio 2 or in WebKit.
- Check. I-01 to I-07.

### R-02 Input methods and the native textarea

- Read. The composer is a native `<textarea id="feedback-text">`. No element sets `contenteditable` (`features.md`, "Where the brief and the code differ"). `keyboard_shortcut_help.js:324-326` still treats an editable element as a typing target. The port keeps that test.
- Read. Four key handlers skip input-method keys. `slash-commands.js:478`, `feedback_submit_mode.js:63-65`, `app.js:1695` and `settings-manager.js:1555`. The slash menu also listens for `compositionend` (`slash-commands.js:574`). Two comments say Safari reports key code 229 right after `compositionend` (`app.js:1693-1694`, `settings-manager.js:1554`).
- Read. The slash menu replaces text with `document.execCommand('insertText')` so undo keeps working. If that fails it calls `setRangeText` and fires an `input` event (`slash-commands.js:434-447`).
- Read. `web-sys` 0.3.107 binds `KeyboardEvent::is_composing`, `key_code`, `CompositionEvent`, `HtmlDocument::exec_command_with_show_ui_and_value` and `HtmlTextAreaElement::set_range_text_with_start_and_end_and_mode`. None carries a `deprecated` attribute, so `-D warnings` needs no `allow`.
- Harm. A controlled input (Rust writes `value` on every `input` event) breaks composition. Text doubles or disappears. A key handler that skips the guard sends the prompt when the user confirms a candidate with Enter.
- Answer. Keep the textarea uncontrolled. Write `value` only for draft restore, task switch and slash insertion. Put the four guards in one `is_ime_key` function in `aiia-ui-web`. Call it from every key handler. Do not add a guard to the slash menu `input` handler, because the oracle has none. Try `execCommand` first, as today.
- Run. I scripted a composition in Chromium 156 against the oracle in `enter` mode with `Input.imeSetComposition` (a throwaway script, not committed). While `ni` was open, an Enter keydown arrived with `isComposing` true and key code 13. The oracle sent no request and the box kept `ni`. After `Input.insertText` with `你好` and a plain Enter, the oracle sent one submit with that text and cleared the box.
- Run. I repeated it for the slash menu with `/api/skills` mocked. A composition that starts with `/` opened the menu. With a typed `/` and a composition `de` after it, the menu filtered to `/deploy`. Enter during the composition inserted nothing. The `input` handler has no composition check (`slash-commands.js:510-512`), so only the key handler is guarded.
- Not tested. A real input method. Key code 229, because the script reports 13 (`feedback_submit_mode.js:65` was not reached). Safari's order of `compositionend` and `keydown`. The slash menu with a real input method.
- Compromise. If Leptos fights the element, use plain `web-sys` for it. The plan already does (`architecture.md` section 5).
- Check. D-18, D-19, D-26.

### R-03 Clipboard copy, paste and read

Copy.

- Read. `DOMSecurity.writeTextToClipboard` calls `navigator.clipboard.writeText`. If the browser refuses, it copies through a hidden textarea and `execCommand('copy')` (`dom-security.js:126-166`). A comment says Safari honors the selection copy only inside the user-gesture stack, so callers run it before any `await` (`multi_task.js:151-152`). Callers are `multi_task.js:157`, `dom-security.js:226` and `settings-manager.js:1431`.
- Read. `spawn_local` always runs the future on the next microtask, even when it is ready at once (`js-sys-0.3.107/src/futures/mod.rs:90-91`). A Rust handler that spawns a task and copies inside it runs after the handler returned.
- Answer. Start the browser call in the handler and hand only the waiting to the task. For the Clipboard API, create the `Promise` in the handler. For the selection copy, run it in the handler. The same rule covers `AudioContext.resume()` and `Notification.requestPermission()`.
- Not tested. Whether one microtask hop breaks WebKit's rule.

Image paste.

- Read. `pasteHandler` reads `clipboardData.items`, then `files`, then scans `text/html` and `text/plain` for `data:image/` URIs. It acts only when the textarea has focus (`image-upload.js:1287-1342`). It calls `preventDefault` before its first `await` (`:1343-1344`). A data URI over 15 MiB of base64 is skipped (`:1250-1253`).
- Read. Decoding uses `createImageBitmap` and falls back to `new Image()` (`:296`, `:321-323`). Compression uses `canvas.toBlob` (`:484`). Previews use object URLs (`:148`).
- Platform rule. A `DataTransfer` stops giving data once the event finished dispatching. The JS reads it before its first `await`. I did not test this.
- Answer. In the Rust closure, read the items, files and strings and call `prevent_default`. Pass owned `File` and `String` values to `spawn_local`. `web-sys` 0.3.107 binds `ClipboardEvent`, `DataTransferItemList`, `HtmlCanvasElement`, `ImageBitmap` and `Window::create_image_bitmap_with_blob`.
- Check. D-09 to D-13.

Read.

- Read. The insert-code button calls `navigator.clipboard.readText()`. A 1,500 ms timer opens the paste dialog if the read has not finished. A late result fills the dialog only when it is open and empty (`app.js:1341-1403`). The comment names Chrome's permission prompt and Safari's Paste button (`:1372-1374`).
- Harm. A port that drops the late result loses the text the reviewer agreed to share. A port without the flag opens the dialog twice.
- Answer. Keep one shared state for the timer and the promise (`Rc<Cell<State>>`). Port the three outcomes as a table test.
- Check. D-29, D-30.

Compromise for all three. Keep `DOMSecurity` as a small JS shim loaded with the page and bind it from Rust. This costs 538 lines of JS (`inventory.md:65`) and removes the timing risk. Take it only if WebKit checks fail after the answers above.

### R-04 Safari and iOS differences

WebKit 26.5 was run only for page load, the DOM counts and the CSP test (`architecture.md` section 13, E12 and E13). No row below was run on a device.

| Quirk | Evidence | Rust consequence | Answer |
|---|---|---|---|
| Audio unlocks on the end of a touch | `notification-manager.js:26-31` | A `touchstart` listener never unlocks | Listen for `click`, `keydown`, `touchend`, passive |
| The audio context can be `interrupted` | `notification-manager.js:359-372`, `:788-789` | `web-sys` `AudioContextState` has three variants. Measured (E14, Chromium with a patched getter): `interrupted` reads as `__Invalid`, equal to neither `Running` nor `Suspended` | Read `state` as a string with `Reflect::get`. Treat anything but `running` as locked |
| The JS falls back to the prefixed `webkitAudioContext` | `notification-manager.js:334-335` | `AudioContext::new` calls the standard name only | Look up both names with `Reflect` |
| Key code 229 after `compositionend` | `app.js:1693-1694`, `settings-manager.js:1554` | See R-02 | One `is_ime_key` |
| Selection copy needs the gesture stack | `multi_task.js:151-152` | See R-03 | Start the call in the handler |
| `readText` waits for a Paste button | `app.js:1372-1374` | See R-03 | Shared state for timer and promise |
| iPad in desktop mode reports `MacIntel` | `ios_a2hs_hint.js:74-86` | `Navigator::platform` and `max_touch_points` are bound | Keep the three-part test |
| `navigator.standalone` is non-standard | `ios_a2hs_hint.js:89-90` | No `web-sys` binding (checked in `gen_Navigator.rs`) | `Reflect::get` |
| The hint shows only in iOS Safari, not in in-app browsers | `ios_a2hs_hint.js:84-86`, `:239` | None | Port the tests as they are |

- Notifications on iOS. The page shows an Add to Home Screen hint on iOS Safari. The code does not say why. I did not test notifications on iOS.
- Harm. A silent sound after an interruption. A copy button that does nothing. A hint on the wrong browser.
- Compromise. If a quirk cannot be solved from Rust, move that one function into a small JS file under `static/js/` and bind it. The service worker already stays JS.
- Check. F-06, F-08, D-19, D-30, H-05, K-04.

## 3. Size, framework and serving

### R-05 Bundle size

- Measured. Today the first load carries 213,519 B of scripts on the wire (`architecture.md` section 12). The Rust floor is 68,052 B brotli for Leptos, `serde_json` and 15 `web-sys` features, plus 5,824 B of glue. `comrak` with the page rules adds 119,524 B. The `Intl` bindings add 5,089 B.
- Not measured. A full port. Settings, images, notifications and slash menu are the largest unwritten parts.
- Harm. A first load larger than today's 213,519 B. Init time stays small in the measurements (53.1 ms for `leptos_real`, 3.4 ms for `comrak`), so the cost is transfer time on a slow link.
- Answer. Gate at 430 KB brotli for glue plus WASM, printed by `xtask` for every file. The first slice that lands real code publishes the number. Pull the levers in the order of `architecture.md` section 12: keep `marked.js`, lazy settings module, typed structs, `opt-level = "s"`.
- Compromise. Raise the gate only with a written reason in `decisions/`. Keep DOMContentLoaded within 2 times the oracle's 217 ms (K-03).
- Check. K-03.

### R-06 Leptos cannot adopt the server HTML

- Read. The server renders 145 ids and 640 nodes in 89,609 B of HTML (`inventory.md`, `architecture.md` section 2). The page binds that tree by id and fills it.
- Read. `mount_to` appends into an existing element (`leptos-0.8.23/src/mount.rs:175-213`). `hydrate_from` needs the `hydrate` feature and a tree that matches the one Leptos would build (`:58-100`). The shell is a hand-written template, so it does not match.
- Harm. Rewriting the shell in Leptos moves 640 nodes into Rust and makes every template edit a Rust change.
- Answer. Three tiers (`architecture.md` section 5). The shell stays server HTML with typed `Els::bind()` handles. Dynamic lists use `mount_to`. Markdown output uses `inner_html`.
- Compromise. Drop Leptos and use plain `web-sys` everywhere. Saves about 68 KB brotli. Costs the reactive helpers for tab bar, options list and settings forms. Decide at S1 exit, from the real size report.
- Check. A-01, A-02, A-04.

### R-07 CSP needs `'wasm-unsafe-eval'`

- Read. `script-src` is `'self'` plus the nonce (`web_ui_security.py:473-483`). It has no `'wasm-unsafe-eval'`.
- Measured. In Chromium 156.0.8078.4 and WebKit 26.5, `WebAssembly.compile` is blocked without it and allowed with it. `eval` stays blocked in both (`architecture.md` section 11, E12). Firefox was not tested.
- Harm. A blank page with one console error. The server slice owns the header, so S1 depends on another worker.
- Answer. The server slice adds the keyword for the page route only. The VS Code webview keeps its own CSP. S1 tests the page with the final header in Chromium and WebKit, and runs one smoke load in Firefox.
- Compromise. None that keeps WASM. Without the keyword the page needs JS.
- Check. A-04, K-06.

### R-08 Markdown parity and safety

- Read. The pipeline caps input at 200,000 characters (`dom-security.js:509`). It protects math, parses with raw HTML shown as text (only `<br>` breaks), restores math, then runs the DOM passes for code, strike, links, images and zoom (`architecture.md` section 7).
- Measured. On a 115-case corpus, `comrak` 1.2.0 matches `marked` 18.1.1 in 113 cases. `pulldown-cmark` 0.13.6 matches in 99. In the 2 `comrak` differences, `javascript:` and `data:` links come out with an empty `href`, and entities are written differently (`architecture.md` section 7.1). The DOM pass must treat an empty `href` as unsafe.
- Harm. A different parser changes the HTML for a few real prompts. A pass written wrong lets a link scheme through (`javascript:`) or drops text.
- Answer. Use `comrak` and port the passes as pure functions over the parsed tree where possible. Run the 115-case corpus and E-02 to E-04 in CI.
- Compromise. Keep the vendored `marked.js` and drive it from Rust. Saves about 106 KB brotli and keeps the exact output. The cost is a second language in the render path.
- Avoid. The `regex` crate adds 565,277 B opt (`architecture.md` section 13, E11). Use string scans or `js_sys::RegExp`.
- Check. E-01 to E-12.

### R-09 Service worker cache and module pairing

- Read. The worker answers `/static/js/` requests cache-first and refreshes in the background. It matches by full URL, including `?v=` (`notification-service-worker.js:10-20`, `:122-139`). It caches any 200 response of type `basic` or `default` (`:172-191`).
- Read. The `wasm-bindgen` glue resolves the module as `new URL('NAME_bg.wasm', import.meta.url)` (`out/safari_state/safari_state.js:293` in the experiment tree). That URL has no query, so two builds share one cache key.
- Harm. A new glue file runs with the old module for one load. Import names differ and instantiation fails.
- Answer. Pass the module URL to `init` with the same `?v=` hash (`architecture.md` section 11). One hash for both files. Serve both under `/static/js/wasm/`.
- Check. H-02, H-03. Add one build check that the two URLs carry the same hash.

### R-10 Toolchain pins and build time

- Measured. The experiments used the `wasm-bindgen` CLI 0.2.130 with the crate pinned to `=0.2.130`, `wasm-opt` version 133, rustc 1.94.0 and the `wasm32-unknown-unknown` target. `wasm-opt` 133 gave identical bytes with and without the feature flags (E15). I tested no other `wasm-opt` version.
- Measured. `tree-sitter` failed to build for `wasm32` (missing `stdlib.h`). `dotlottie-rs` needed Homebrew LLVM clang. Both have other reasons against them in `architecture.md` sections 7 and 8.
- Read. The CLI and the crate must have the same `wasm-bindgen` version. The experiments pinned both. The release profile `release-wasm` sets `strip = "debuginfo"` because the root `strip = true` warns when inherited (`architecture.md` section 11).
- Harm. A contributor with another CLI version cannot build the page. One with another `wasm-opt` can get other bytes.
- Answer. `xtask` compares `wasm-bindgen --version` with the locked crate version and stops on a mismatch. It prints the `wasm-opt` version next to the sizes.
- Check. None in the checklist. Add an `xtask` self-test.

## 4. Behavior and tests

### R-11 Closures, listeners and timers that outlive their owner

- Read. The page has long-lived services (SSE, `BroadcastChannel`, a 1 s countdown, drafts, audio) and many short-lived listeners on dialogs, thumbnails and the slash menu (`architecture.md` section 6).
- Harm. A `Closure::forget` leaks one closure per call. A listener left on a removed node fires on dead state. A dropped `Closure` while the browser still holds the callback throws at run time.
- Answer. Wrap every listener, timer and observer in an RAII guard in `aiia-ui-web` that removes it on drop. Ban `Closure::forget` and `Box::leak` with a text scan in `xtask`. Services live for the page and are created once at boot.
- Check. B-11, B-12, D-14, I-05. Count listeners with the DevTools `getEventListeners` before and after ten open and close cycles.

### R-12 Time-dependent behavior is hard to test

- Read. The countdown catches up after the tab was hidden (C-03). Typing holds the countdown and extends it at most every 6 s (`multi_task.js:146-149`). One tab leads the SSE connection, with heartbeat and watchdog timers of 2 s and 2.5 s (`architecture.md` section 6, F-041). Drafts save after a 500 ms debounce and sync every 30 s while visible (`features.md`, F-014).
- Harm. These behaviors pass a screenshot test and fail in use. A wrong catch-up shows a negative number or sends an answer early.
- Answer. Pass the current time into `aiia-ui-core` functions. Do not read `Date.now()` there. Test the rules on the host with a fake clock. Run C-01 to C-11 and H-06 to H-12 in a real browser with short timeouts.
- Check. C-01 to C-11, D-01 to D-03, H-06 to H-12.

### R-13 The old tests read JS text

- Read. `tests/` holds 1,156 Python files. 194 mention frontend files, 227 call `node`, and 6 use jsdom (`inventory.md:280-283`). Most assert on the text of a JS file (`slices.md:221`). `test_web_page_script_globals_unique_r756.py` exists only because classic scripts share one global scope.
- Harm. Deleting the JS removes the safety net. Many tests fail at once for a reason unrelated to behavior.
- Answer. Port the six jsdom tests first (`slices.md` section 7). For each ported module, write the expected values by running the old JS function in Node on the same input. Retire a text-reading test only in the slice that removes the file it reads, and say so in the commit.
- Compromise. Keep a list of retired tests in `decisions/frontend.tsv` until the full parity run passes.
- Check. K-02.

### R-14 The VS Code extension keeps copies of shared files

- Read. `code-highlight.js`, `slash-commands.js`, `state.js` and `tri-state-panel*.js` have identical copies in the extension, and so do `marked.js`, `lottie.min.js`, `prism.min.js` and `sprout.json` (`inventory.md:227-234`, `slices.md:193`). `tests/test_tri_state_panel_parity.py:85` compares the tri-state files by SHA-256. `test_vscode_marked_follows_the_lockfile_r1059.py` and `test_vscode_heavy_asset_budget_r452.py` also name shared vendored files.
- Harm. Deleting the Web UI copy breaks the extension build or its tests.
- Answer. Keep the Web UI copies until the extension has another source. Port the logic into Rust for the page. Mark the JS files as extension-only in `inventory.md` when S5 and S10 land.
- Owner. The lead decides when the extension moves, outside this slice.

### R-15 i18n checks read JS, and `Intl` differs by browser

- Read. Nine scripts check locales and keys. Four read JS or HTML sources (`check_i18n_js_no_cjk.py`, `check_i18n_orphan_keys.py`, `check_i18n_param_signatures.py`, `js_source_scan.py`) (`inventory.md:255-277`). After the port they must read Rust sources and the generated HTML.
- Read. Plural rules use `Intl.PluralRules` (`i18n.js:36-67`). Number formatting uses `Intl.NumberFormat` (`feedback_char_counter.js:21-23`).
- Measured. `js_sys::Intl` costs 13,056 B opt. ICU4X costs 76,750 B (`architecture.md` section 10).
- Harm. A check that scans no files passes. A browser with another plural table gives another word.
- Answer. Re-point each check at `aiia-ui` sources and fail when it finds zero call sites. Keep `Intl`, as the old page does.
- Check. G-09 to G-13.

## 5. Process

### R-16 Browser coverage is thin

- Measured. Chromium 156 and WebKit 26.5 for load, DOM counts, CSP and size. Chromium for the Lottie pixel test and the timing bench. Chromium also ran 47 parity rows against the oracle, with a macOS user agent (`parity-checklist.md`, Evidence).
- Not tested. Firefox, a pixel ratio of 2, any real phone, the installed PWA, notifications on any platform.
- Answer. Run A to I in WebKit (K-04). Run a smoke pass in Firefox (K-06). List the rest as manual rows that the lead signs off.

### R-17 Slice size and shared files

- Read. S9 owns 2,477 lines, the largest slice. `settings-manager.js:1737` is a natural split (`slices.md` section 2). Three files take edits from several slices: `boot.rs`, `app_ctx.rs` and each `Cargo.toml` (`slices.md` section 5).
- Harm. Merge conflicts in the three files. S9 runs long and blocks the full parity run.
- Answer. S1 lands alone with stubs for every seam. Each slice adds one line to `boot.rs` in its own commit. Split S9 in two at the line above if it exceeds one worker.

### R-18 Duplicate paths in the old page

- Read. The old page configures `marked` in two places and renders Markdown through two paths. It binds Ctrl+Enter twice. It sends three duplicate requests at load (`features.md`, "Where the brief and the code differ"; `api-usage.md`, "First-load sequence").
- Harm. A port that copies both paths copies the bug. A port that merges them can change timing or the number of requests.
- Answer. Port one path per behavior. Keep what a user or the server can see, and record each merge in `decisions/frontend.tsv`. Do not drop a request if a test counts it. Check A-03 before and after.

### R-19 Focus traps, `inert` and keyboard use

- Read. Dialogs set `inert` on siblings through a helper (`app.js:1678-1689`, `settings-manager.js:1539-1544`, `keyboard_shortcut_help.js:211-216`). The helper assigns the property and falls back to the attribute only when the assignment throws. A browser without the property ignores the assignment.
- Read. A comment notes that `inert` blocks clicks but not scripted clicks, so the submit shortcut checks for a modal itself (`keyboard-shortcuts.js:216`).
- Harm. A dialog that leaves the page behind it reachable by Tab.
- Answer. Set the `inert` attribute with `set_attribute` and skip the property. Port `trapTabFocus` (`dom-security.js`) and the modal check in the shortcut. Walk the tab order in K-05.

## 6. Decisions the lead should make first

1. Accept the crate split of `aiia-ui` into five crates (`architecture.md` section 14, question 1). Every slice depends on it.
2. Pick the server template engine and confirm who adds `'wasm-unsafe-eval'` (R-07, R-09).
3. Choose `comrak` or `marked.js` after the first size report (R-05, R-08).
4. Confirm that the VS Code copies stay (R-14).
5. Approve the Shot threshold in `parity-checklist.md` section 1, or give another one.

## 7. What I could not verify

- Any behavior in Firefox, on a phone, at a pixel ratio of 2 or in an installed PWA.
- Real input methods, real clipboard permission prompts and real notification delivery.
- Whether a microtask hop breaks WebKit's gesture rules (R-03).
- The size of a full port, and the init time of a full port.
- `wasm-bindgen-test` in headless Chromium. It was not tried (`architecture.md` section 14, question 5).
