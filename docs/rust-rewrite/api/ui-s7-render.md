# API map: ui-s7-render (slice S7)

JavaScript sources of S7: `app.js:96-152` and `:604-1022`, `multi_task.js:264-336` and `:2891-3078`, `mathjax-loader.js` (all), `code-highlight.js` (all) and `dom-security.js:310-538`.
Rust: `aiia-ui::description` (`flow`, `details`, `loader`, `math`, `latch`, `web`), `aiia-ui-core::prism` and `aiia-ui-render`. `ui-render.md` maps the string work of the Markdown pipeline name by name. This file maps the page side and repeats each name of the old ranges, so that no function of the old scripts is left without a row.

`code-highlight.js` is shared with the VS Code extension. The file stays in the tree. Only the page's own use is ported. `mathjax-loader.js` lines 1 to 68 stay JavaScript.

Every row is ported and checked against the old script, unless the Rust column says `dropped`, `none` or names another slice. The Notes column gives the reason for a drop and the quirks of a port.

## What S7 gives the page

| Piece | Rust | Started by |
| --- | --- | --- |
| The Markdown paint that waits for the frame | the seam `Render::markdown_into`, `description::web::page::WebRender` | `registry::INITS` step `description` |
| The paint at once | the seam `Render::show_prompt` (added by S7), the same `WebRender` | step `description` |
| The load of the details of a task | the seam `Details::load`, `description::details::DetailsLoader` | step `description` |
| The plugin in Prism | `description::web::prism::PrismHooks` | step `description`, and again at each paint until `Prism` exists |

S7 adds one step to `registry::INITS`, named `description`. It puts `WebRender` and `DetailsLoader` into `ctx.update_seams` and hands the `Describer` to `ctx.keep`. The teardown drops it. Every copy button, picture listener, MathJax listener, Prism hook and waiting frame is held by a guard in the `Describer`, so a second page in the same tab starts clean.

## Seams

| Seam | Owner | Notes |
| --- | --- | --- |
| `Render::markdown_into(target, text)` | S7 | `renderMarkdownContent(target, text, true)`. The only old caller is `loadConfig` (`app.js:1038`). |
| `Render::show_prompt(prompt)` | S7, added | `updateDescriptionDisplay(prompt)`. `switchTask` (`multi_task.js:2767`) calls it with the prompt of the cached task, and `slices.md` lists only the call that waits for the frame. The two skip on different marks, so one cannot stand in for the other. |
| `Details::load(id)` | S7 | `loadTaskDetails`. Callers: the end of `updateTasksList` (`multi_task.js:2307`, S2), `tryApplyDeepLinkedTask` (`:795`) and `switchTask` (`:2798`) (S3). |
| `Options::{show, placeholder}` | S5, added by S7 | `updateOptionsDisplay` and `updateFeedbackPlaceholder`. `loadTaskDetails` ends in these two calls. |
| `FocusRequests::apply_pending` | S3, added by S7 | `maybeApplyPendingInputFocus`, the last call of `loadTaskDetails`. |
| `ImageViewer::{open_from_prompt, close_from_prompt}` | S6, added by S7 | `openImageModal(src, alt, undefined, { source: "prompt" })` and `closeImageModalFromPrompt`. |

S7 also calls the seams `Countdown::start` (S4), `Translate::t` (S1) and `Spawner`, `Scheduler` and `Http` of `AppCtx` (S1). The three seams that S7 added come with recording doubles in `seams.rs`. Until their slices fill them, the slots hold those doubles and the browser test swaps them for `web::probe`.

## Exports of the WASM module for the browser test

These let `tools/browser/s7_render.mjs` reach the description before the slices that call it have landed. Each gives `false` or an empty answer when no page is running. A later slice may drop them.

| Export | What it does |
| --- | --- |
| `description_render(id, text) -> bool` | `renderMarkdownContent(getElementById(id), text, true)` through the seam. |
| `description_show(text) -> bool` | `updateDescriptionDisplay(text)` through the seam. |
| `description_load(id) -> Promise` | `loadTaskDetails(id)` through the seam. The promise settles when the load ends. |
| `description_held() -> Array` | `[copy buttons, pictures, MathJax listeners, hooks in Prism, frames that wait]`. |
| `description_probe() -> bool` | Replaces the seams of S3, S4, S5 and S6 by stand-ins that write to `window.__aiiaProbe`. The translator stays the real lookup. |
| `description_set_active(id)`, `description_set_tasks(json)` | `activeTaskId = id` and `currentTasks = JSON.parse(json)`. |

## app.js:96-152

| JS | Rust | Notes |
| --- | --- | --- |
| `window.__aiiaMarkedSecurityConfigured` (lines 91 to 93) | dropped | `comrak` has no global state. |
| `configureMarkedSecurity` | dropped | Every setting has a place in `aiia_ui_render::markdown`. See the rows below and `ui-render.md`. The call at line 152 has no counterpart. |
| `marked.use({ renderer: { html() { return "" } } })` | `aiia_ui_render::prepass`, `markdown::tree_pass` | Raw HTML is replaced by the next setting, so the empty renderer is not needed. |
| `walkTokens` that clears `token.escaped` | dropped | The fault of `marked` that it works around cannot occur: `comrak` escapes all text. |
| `marked.setOptions({ mangle: false, headerIds: false, breaks: true })` | `render.hardbreaks` in `markdown::options` | `mangle` and `headerIds` are dropped with `marked`. |
| `DOMSecurity.rawHtmlAsText()` use, `DOMSecurity.cjkFriendlyEmphasis(marked)` use | `prepass::run`, `extension.cjk_friendly_emphasis` | Rows of `dom-security.js` below. |
| the four `console.warn("marked ... config failed")` lines | dropped | Nothing in the Rust options can fail. |

## app.js:604-1022

| JS | Rust | Notes |
| --- | --- | --- |
| `renderMarkdownContent(element, content, isMarkdown)` | `Render::markdown_into`, `Describer::markdown_into`, `flow::markdown_into`, `flow::frame` | Only `isMarkdown = true` is ported, because `loadConfig` is the only caller. The skip on `dataset.renderedContent`, the next frame, the skip on `dataset.renderedPrompt`, `removeAttribute("data-i18n")`, the fragment copy, the two marks and the loading text are in `flow`. A call returns a `Pending` that holds the frame, and dropping it cancels the frame. |
| the branch of a missing or failed `marked` (`textContent = content`, `marked.js parse failed`) | dropped | `comrak` is always there and does not throw. |
| the branch `window.MathJax.typesetPromise` when `loadMathJaxIfNeeded` is missing | dropped | The Rust step does the work of `loadMathJaxIfNeeded` and does not depend on its presence. |
| `Prism.highlightAllUnder(element)` guarded by `typeof Prism` | `web::surface::WebSurface::highlight` | A page without Prism skips the step. A throw is the warning `Prism highlight failed:`. |
| `processCodeBlocks(container)` | markup: `aiia_ui_render::passes` (`Kind::Code`). Button: `web::copy::CopyButtons::add_to` through `Surface::add_copy_buttons` | The container, the toolbar and the language label (`language.toUpperCase()`, none for `text`) come with the markup. The button is made after Prism, as before, so `pre.textContent` is the text that the page copies. A repaint that drops a button drops its guard at the next call. |
| `processStrikethrough(container)` | `aiia_ui_render::strike::split`, called by `passes::apply` | `~~text~~` outside `pre`, `code`, `script`, `style` and `.tex2jax_process`. |
| `classifyPromptLink(href)` | `aiia_ui_render::links::classify_prompt_link` | `Text`, `Keep`, `NewTab`. |
| `processLinks(container)` | `passes::apply` (`Kind::Link`, `Kind::RemovedLink`) | A web link opens in a new tab with `rel="noopener noreferrer"`. A link that is text keeps its label. |
| `classifyPromptImage(src)` | `aiia_ui_render::links::classify_prompt_image`. The URL check: `web::surface::browser_reads_a_web_url` | The page asks the browser (`new URL(src, location.href)`), because only it knows how a host with non-ASCII letters resolves. |
| `processPromptImages(container)` | `passes::apply` (`image`) | A dropped image leaves its alt text. |
| `openPromptImage(image)` | `web::zoom::open_prompt_image` (private), the seam `ImageViewer::open_from_prompt` | Gives `false` for an image that failed to load (`complete` and `naturalWidth` of 0) and for an empty source. The source is `currentSrc`, then `src`, then the attribute. The alt text is trimmed. |
| `_promptImageClickHandler` | the click closure of `web::zoom::listen` | |
| `_promptImageKeydownHandler` | the keydown closure of `web::zoom::listen`, `opens_on` | Enter, Space and `Spacebar` open the picture, with no modifier and no `defaultPrevented`. The handler calls `preventDefault` before it opens the picture. |
| `_promptImageErrorHandler` | the error closure of `web::zoom::listen` | Removes `data-aiia-zoom`, `tabindex`, `role` and `aria-label`. |
| `enablePromptImageZoom(container)` | `web::zoom::Zoom::enable`, `Surface::enable_zoom` | First `ImageViewer::close_from_prompt` (the old `closeImageModalFromPrompt`). Then each `img[src]` that has no `data-aiia-zoom="1"`, is not inside `a[href]` and has not failed gets the mark, `tabindex="0"`, `role="button"` and the label `page.imageEnlargeNamed` or `page.imageEnlarge`. A picture that lost its mark to a failed load and gets it again keeps its three listeners, as `addEventListener` with the same function adds it once. |

`_scheduleNextFrame` (`app.js:1252`) is in the range of S1. `flow::markdown_into` waits on `Scheduler::next_frame` of `aiia-ui-web`, which uses `requestAnimationFrame`.

## multi_task.js:264-336

| JS | Rust | Notes |
| --- | --- | --- |
| `window.__aiiaMarkedSecurityConfigured` guard (lines 260 to 262) | dropped | |
| `configureMarkedSecurityOnce` and its call at line 314 | dropped | A copy of `configureMarkedSecurity`, so one set of options. |
| `currentTasks`, `activeTaskId`, `taskCountdowns`, `tasksCountdownTickerTimer`, `tasksPollingTimer`, `taskTextareaContents`, `taskOptionsStates`, `taskOptionSets`, `taskImages`, `pendingNewTaskCount`, `pendingNewTaskSummary`, `newTaskHintTimer`, `hasLoadedTaskSnapshot`, `feedbackPrompts`, `autoSubmitAttempted`, `barkTestOpenedPending`, `pendingDeepLinkedTaskId`, `realtimeTextareaAutosaveBinding`, `realtimeOptionsAutosaveBinding` | not S7 | Lines 316 to 335 alias the shared state. They are fields of `AppCtx` (S1) and the per-task record. S7 reads `ctx.tasks`, `ctx.active`, `ctx.per_task` and writes `ctx.details_task` (`window.lastLoadedDetailsTaskId`) and `record.option_set` (`taskOptionSets[id]`). |

## multi_task.js:2891-3078

The details load is replayed against the old function: `contract/vectors/ui_task_details.json` (209 scenarios), recorder `tools/golden/js/ui_task_details.mjs`, replay `crates/aiia-ui/tests/vectors_ui_task_details.rs`. The seams write into one list, so the order across seams is compared. The unit tests in `description/details.rs` (16 cases) cover the rules one by one, and the browser check D-detail runs the load against the old page.

| JS | Rust | Notes |
| --- | --- | --- |
| `rememberTaskOptionSet(taskId, options, defaults)` (line 2861) | the seam `OptionsView::remember` (S5: `options_view::remember_set`, `options_display::remembers`) | `details::load` hands the raw lists to the seam, and the option boxes decide: only a task that the list holds and that is not `completed` is kept (`findOpenTaskById`). A missing list is an empty list. The call comes before the stale check, so the options of an answer for a task that is no longer active are kept. A failed answer is not handed over. The order is `remember`, then `show`, then `placeholder`, as in the old function. `remember_option_set` of S7 was deleted in `ui-join-1`. |
| `loadTaskDetails(taskId)` | `Details::load`, `DetailsLoader::load`, `details::load` | `GET /api/tasks/{encodeURIComponent(id)}` with a 10,000 ms limit (`DETAILS_TIMEOUT_MS`). The status is not read: a body that is not JSON fails in `json()`. |
| `taskId !== activeTaskId` and `Skipping stale task details` | `details::load`, `DetailsPage::log_debug` | Debug line, only with `window.AIIA_DEBUG`. Nothing else is shown. |
| `data.success` false: `console.error("Load task details failed:", data.error)` | `DetailsPage::log_error(FAILED, detail)` | A missing error text reads `undefined`. A failed request and a body that is not JSON log the same first word. The text of the cause differs from the browser's. |
| `updateDescriptionDisplay(task.prompt)` | `DetailsPage::show_prompt`, `Describer::show_prompt` | |
| `updateOptionsDisplay(options, defaults)` | the seam `Options::show` | A missing list is an empty list. |
| `window.lastLoadedDetailsTaskId = taskId` | `ctx.details_task` | |
| `updateFeedbackPlaceholder(task.feedback_placeholder)` | the seam `Options::placeholder` | `None` for a task with no text. |
| `detailsTimeoutDisabled` and the first-time countdown | `details::countdown_start`, `CountdownStart`, the seam `Countdown::start` | A countdown starts the first time. It starts from `remaining_time ?? auto_resubmit_timeout`, with the time-out as the total. A time-out of zero or less leaves it alone. A task that has a countdown already is left alone. The debug lines `First-time countdown start:` and `Countdown already exists; not resetting:` are written with the numbers of a template string. |
| `maybeApplyPendingInputFocus()` | the seam `FocusRequests::apply_pending` | |
| `_debugLog("Task details loaded: ...")` | `DetailsPage::log_debug` | |
| the `catch` of `loadTaskDetails` | the early returns of `details::load` | Request failure, a body that is not JSON and a success without a task all log `Load task details failed:` once. |
| `updateDescriptionDisplay(prompt)` | `Render::show_prompt`, `Describer::show_prompt`, `flow::update_now` | The skip on `dataset.renderedPrompt` with children, `removeAttribute("data-i18n")`, `innerHTML`, the mark, then the same last steps as the other paint. It does not set `renderedContent`. |
| the branch of a missing or failed `marked` and the `catch` with `textContent = prompt` | dropped | |
| `_debugLog("Description unchanged; skipping re-render")`, `_debugLog("Synchronous Markdown render complete")` | dropped | Debug lines of a paint. |

## mathjax-loader.js

Lines 1 to 68 stay in a small JavaScript file. `slices.md` draws the line at 78, after the constants of the scanner. The part that has to be JavaScript ends at line 68, and `aiia-ui-render` declares the constants again. The scanner and the restore are in `aiia-ui-render` (`ui-render.md`). `hasMathContent` and `loadMathJaxIfNeeded` are in `aiia-ui`. The decision is replayed against the old script: `contract/vectors/ui_math_loader.json` (78 texts, 33 sequences), recorder `tools/golden/js/ui_math_loader.mjs`, replay `crates/aiia-ui/tests/vectors_ui_math_loader.rs`.

| JS | Rust | Notes |
| --- | --- | --- |
| `window.MathJax` (the configuration, lines 1 to 44) | stays in JavaScript | `startup.ready` typesets the elements that wait and empties the list. MathJax reads this object when it starts, so it must exist before the script loads. |
| `_mathJaxLoading`, `_mathJaxLoaded`, `_mathJaxPendingElements` | stay in JavaScript. Rust reads and writes them in `web::math` | `LOADING`, `LOADED` and `PENDING` are the names. |
| `_mathJaxTypeset(element)` | stays in JavaScript. Rust calls it in `web::math::typeset` | The fallback that typesets one formula at a time stays with it. |
| `SLOT_PREFIX`, `SLOT_SUFFIX`, `MAX_INLINE`, `MAX_DISPLAY`, `BLANK_LINE`, `DISPLAY_ENVIRONMENT` | `aiia_ui_render::math_slots` | |
| `protectMathDelimiters`, `escapeHtml`, `escapeAttribute`, `restoreMathDelimiters` and the helpers of the scanner | `aiia_ui_render::math_slots::{protect, restore, ...}` | Row by row in `ui-render.md`. |
| `hasMathContent(text)` | `description::math::has_math_content` | `$`, `\(`, `\[` or `\begin{`. It is true for `costs $5`. |
| `loadMathJaxIfNeeded(element, text)` | `description::math::plan`, `Step`, `MathState` for the decision. `web::math::MathLoader::typeset_if_needed` for the steps | The steps are `MarkIgnored`, `Typeset`, `Queue` and `StartLoad`. Only an element that holds a `.tex2jax_process` span goes on. |
| the script `MathJax-script`, `/static/js/tex-mml-chtml.js`, `async` | `math::{SCRIPT_ID, SCRIPT_URL}`, `MathLoader::start_load` | |
| `onload` and `onerror` of the script | `Listener`s in `MathLoader`, held until the teardown | `MathJax script loaded` and `MathJax script load failed` are the console lines of the old page, word for word. |
| `console.debug('MathJax: math content detected, loading MathJax (~1.17MB)…')` | `math::LOADING_NOTICE` | |

## code-highlight.js

Replayed against the old script: `contract/vectors/ui_prism.json` (30 components, 79 sequences), recorder `tools/golden/js/ui_prism.mjs`, replays `crates/aiia-ui-core/tests/vectors_ui_prism.rs` (the table, the names and the limit) and `crates/aiia-ui/tests/vectors_ui_prism.rs` (the scripts that load and the blocks that highlight again).

| JS | Rust | Notes |
| --- | --- | --- |
| `typeof Prism === 'undefined'` guard | `Describer::ensure_prism` | The old script ran at the load of the page and did nothing without Prism. The page may start before `prism.min.js` has run, so each paint asks again until the hooks are in. |
| `MAX_CODE_CHARS` | `aiia_ui_core::prism::MAX_CODE_CHARS` | 12,000 UTF-16 units. |
| `COMPONENTS` | `prism::COMPONENTS`, `Component { name, requires, aliases }` | 30 entries in the order of the script. |
| `script`, `data`, `version`, `nonce`, `base` | `web::prism::PrismScript::find`, `prism::COMPONENTS_BASE` | The old script read `data-version` and the nonce from its own tag. The tag goes with the template switch, so the page reads the `v` of the address and the nonce of `prism.min.js`. The server writes the same value in both. No template sets `data-components-url`, so the base is `/static/js/prism-components/`. |
| `componentOf` | `prism::component_of`, `component_named` | Case sensitive, as the `Map` is. |
| `loads` | `description::loader::Loader::loads` | A failed load is kept too, so a block of that language never asks again. |
| `addScript(name)` | `PrismEnv::add_script`, `web::prism::BrowserPrism`, `ScriptLoad` | A `<script async>` with `?v=` and the nonce in the head. It leaves the head when it has loaded or failed. Dropping a `ScriptLoad` removes the element. |
| `shareGrammar(name)` | `PrismEnv::share_grammar`, the alias loop of `Loader::load` | |
| `load(name)` | `Loader::load`, `after_load`, `Latch` | Every requirement starts before one is waited for. A component that waited for requirements acts one turn later than a block that waits on it directly, as the chained promises do. |
| `Prism.hooks.add('before-highlight', ...)` | `web::prism::PrismHooks::install`, `prism::drops_grammar` | A block over the limit loses its grammar. |
| `Prism.hooks.add('complete', ...)` | `PrismHooks::install`, `Loader::on_complete`, `prism::{wants_component, should_rehighlight}` | A block that Prism could not colour, whose language the table knows, that is not empty and not too long, loads its component and is highlighted again if it is still in the page. A failure is the debug line `code highlight failed:`. |
| `Prism.plugins.aiiaCodeHighlight = { maxChars }` | set in `PrismHooks::install`, removed by `Drop` | The hooks and the marker go when the page goes. |

## dom-security.js:310-538

| JS | Rust | Notes |
| --- | --- | --- |
| `DOMSecurity.cjkFriendlyEmphasis(marked, scanBudget)` | `extension.cjk_friendly_emphasis` in `aiia_ui_render::markdown::options` | The scan budget and the cuts of long runs are dropped, because `comrak` is linear on those shapes (`ui-render.md`). |
| `DOMSecurity.rawHtmlAsText()` | `aiia_ui_render::prepass::run`, `markdown::tree_pass` | Every tag, comment and declaration is text. Only `<br>` is a line break. |
| `DOMSecurity.MARKDOWN_MAX_CHARS` | `aiia_ui_render::limits::MARKDOWN_MAX_CHARS` | 200,000 UTF-16 units. |
| `DOMSecurity.exceedsMarkdownLimit(text)` | `limits::exceeds_markdown_limit`, used by `flow::paint` | |
| `DOMSecurity.plainTextBlock(text)` | `limits::plain_text_block`, `flow::Body::Plain` | One `pre.aiia-plain-prompt` with one `code`, inside the container of `processCodeBlocks`. |
| `DOMSecurity.replaceContent(element, content)` | none | The only caller is `image-upload.js:855` (S6). `aiia_ui_web::dom::clear` plus `append_child` do the same. |
| `window.DOMSecurity = DOMSecurity` | dropped | The members are module paths. Lines 1 to 309 belong to S1 and the slices that use them. |
| `DOMSecurity.createCopyButton(targetText)` (line 184, outside the range, used by `processCodeBlocks`) | `web::copy::CopyButtons`, `make_button`, `show_feedback`, `idle_html` | `button.copy-button` with the icon and `<span data-i18n="page.copyCode">`, `aria-label` and `data-i18n-aria-label`. A click starts the clipboard write inside the click, shows `page.copied` or `page.copyFailed` for 2,000 ms and goes back to the idle label. A new click cancels the pending return. The three icons are in `web::icons`. |
| `DOMSecurity.writeTextToClipboard` | `aiia_ui_web::clipboard::begin_write` (S1) | |

## Rust names that have no JavaScript counterpart

| Rust | Notes |
| --- | --- |
| `flow::Surface`, `Marks`, `Put`, `Body`, `Pending` | The element behind a trait, so that the order of the steps and the skips run on the host against `flow::doubles::RecordingSurface`. |
| `Latch`, `Wait` | A flag that is set once and that any number of tasks wait for. It stands for a settled `Promise`. |
| `Loader`, `PrismEnv` | The Prism loader against a trait, with `loader::doubles::FakePrism`. |
| `DetailsPage`, `details::doubles::RecordingPage` | What the load needs besides the seams. |
| `Describer`, `WebSurface`, `CopyButtons`, `Zoom`, `MathLoader`, `PrismHooks`, `ScriptLoad`, `BrowserPrism`, `PrismScript` | The browser state of the description and its guards. |
| `web::js` | `Reflect` calls into Prism and MathJax, which may be missing. A typed binding would trap on a missing global. |
| `web::probe`, `web::exports` | Stand-ins and exports for the browser test. |

## Quirks kept

- `hasMathContent` is true for `costs $5`. It is the cheap test before the walk. Only a `.tex2jax_process` span starts MathJax.
- `renderMarkdownContent` does nothing in its frame when the element already carries `renderedPrompt` and has children. A message painted by either path therefore stays: a later call with another text through this path paints nothing.
- `updateDescriptionDisplay` sets only `renderedPrompt`, so its text is not skipped by the `renderedContent` check of the other path.
- A failed Prism component is remembered. A block of that language never asks again until the page reloads.
- `_mathJaxLoading` stays true after a successful load. Only a failed load sets it to false.
- The first load of the details of a task starts the countdown with `remaining_time ?? auto_resubmit_timeout` as the seconds left, so a `remaining_time` of 0 starts a countdown at 0.

## Differences from the old page

- A task answer that has neither `remaining_time` nor `auto_resubmit_timeout` starts no countdown. The old page called `startTaskCountdown` with `undefined` for both numbers. The server always sends both, so no real answer meets this. The debug line reads `The details of ID carry no time; no countdown starts`.
- The label of a picture with an alt text reads `View larger image: {{name}}` filled with the name. `Lookup::render` of S1 does the fill since `ui-join-1`. S7 passes the argument through `Translate::t`, as the old code did.
- The Markdown differences of `ui-render.md` apply. In the 115-case corpus on the real page, 76 cases are equal, 38 are equal apart from white space between blocks, and one differs: `edge:html_entities`. A browser reads `&notanentity;` as the legacy entity `&not` followed by text, and the two parsers write that text differently.
- A failed request and a body that is not JSON log `Load task details failed:` with the text of the Rust error, where the old page logged the browser's.

## Template notes

For the shell that replaces `templates/web_ui.html` (`s1-integration.md` section 1.3):

- Keep `prism.min.js` with its `?v=` and its nonce, and `prism.css`. The Rust loader reads both from that tag.
- Keep `tex-mml-chtml.js` served at `/static/js/tex-mml-chtml.js`. It loads on demand.
- Replace `mathjax-loader.js` by its first 68 lines when the old scripts go. The browser test serves that cut, and also the whole file, and the page behaves the same.
- The two `marked.js` tags (the preload at line 110 and the script at line 131) have no reader on a page that runs the Rust renderer. They can go into the `else` side of the switch.
- `code-highlight.js` and `dom-security.js` are inside the span that the switch already cuts.
- The CSP needs `'wasm-unsafe-eval'` for the module and nothing else for S7.

## What the next slice needs

| Slice | Call |
| --- | --- |
| S1 (`loadConfig`, page switch) | Call `ctx.seams().render.markdown_into(&description, &config.prompt)` where `loadConfig` calls `renderMarkdownContent(descriptionElement, config.prompt, true)`. |
| S2 (task list) | Call `ctx.seams().details.load(&active)` at the end of `updateTasksList`, under the condition of `multi_task.js:2302`. |
| S3 (tabs, switch) | In `switchTask`, call `render.show_prompt(&cached.prompt)` for a cached task with a prompt, and `details.load(&id)` after the activate request. Call `details.load` for the deep-linked task that is already active. Fill the seam `FocusRequests` with `maybeApplyPendingInputFocus`. |
| S4 (countdown) | `Countdown::start(id, remaining, total)` is called once per task, from the details. Keep the `taskCountdowns` check that `details::load` makes through `ctx.per_task`. |
| S5 (options, composer) | Done: the slot `options` is filled by `options_view::init`, and `details::load` calls `remember`, `show` and `placeholder` on it. |
| S6 (images) | Done in `ui-join-1`: `ImagePage` implements `ImageViewer` and fills the slot `viewer`. `open_from_prompt` opens the viewer for a picture of the message and gives `true` when it opened. `close_from_prompt` closes it only when it shows a picture of the message. |
| S1 (i18n) | Done in `ui-join-1`: `Lookup::render` is the ICU and mustache renderer of `aiia-ui-core::i18n`. |
| The lead (cutover) | Cut `mathjax-loader.js` to lines 1 to 68. Remove the two `marked.js` tags from the flag-on page. |

## Size

`cargo xtask build-ui` and `cargo xtask size-gate`, brotli, on the merged tree of this branch against the same tree without the S7 commits (`rust-rewrite` at `4abcec65`):

| | boot.js | app.js | app_bg.wasm | Total |
| --- | --- | --- | --- | --- |
| Base `4abcec65` (S1, S10) | 323 | 8,167 | 146,473 | 154,963 |
| With S7 | 323 | 9,534 | 292,665 | 302,522 |
| S7 adds | 0 | 1,367 | 146,192 | 147,559 |

The two merges of `rust-rewrite` after that base brought no change to the UI crates, so the base row stands.

The budget is 430,000 bytes, so 127,478 bytes are left for the other slices. The share that `aiia-ui-render/size.sh` allows for the Markdown pipeline is 150,000 bytes, and the pipeline with its page side fits in it. The slice makes `marked.js` (13,301 bytes of brotli), `code-highlight.js`, `dom-security.js` (S7's part) and the loader of `mathjax-loader.js` unneeded on the page.
