# API map: ui-render

JavaScript ranges (slice S7): `app.js:96-152` and `:604-1022`, `multi_task.js:264-336` and `:2891-3078`, `mathjax-loader.js` (all), `code-highlight.js` (all), `dom-security.js:310-538`.

Rust crate: `aiia-ui-render`, in `crates/aiia-ui-render/`. The paths below are inside that crate. Names marked "app slice" belong to `aiia-ui::description` and `aiia-ui-web`. This crate has no `web_sys`, no `js_sys` and no `regex`.

## How the page uses it

The old page ran seven steps after it set the markup: Prism, `processCodeBlocks`, `processStrikethrough`, `processLinks`, `processPromptImages`, `enablePromptImageZoom` and MathJax. The crate does the string work of the five in the middle. The page does Prism, the copy buttons, the zoom listeners and MathJax.

```rust
let shown = aiia_ui_render::render_with(&prompt, &BrowserUrlCheck);
element.set_inner_html(&shown.html);
// Prism runs on `pre code[class*="language-"]` here, as before.
// For the n-th `.code-toolbar`, add the copy button for `shown.code_blocks[n].text`.
// For the n-th `<img>`, `shown.images[n].zoomable` says whether it opens large.
// If `shown.has_math`, add `tex2jax_ignore` to the element and load MathJax.
```

`render` is `render_with` with `HostUrlCheck`, which tests on the host. The page passes a check that asks the browser, because only `new URL(src, location.href)` gives the exact answer for a host with non-ASCII letters.

```rust
struct BrowserUrlCheck;
impl ImageUrlCheck for BrowserUrlCheck {
    fn is_web_url(&self, target: &str) -> bool { /* new URL(target, location.href).protocol is http: or https: */ }
}
```

The markup holds only these elements: `a`, `blockquote`, `br`, `code`, `del`, `div` (the code container and its toolbar), `em`, `h1` to `h6`, `hr`, `img`, `input` (task box), `li`, `ol`, `p`, `pre`, `span` (`tex2jax_process` and `language-label`), `strong`, `table`, `tbody`, `td`, `th`, `thead`, `tr`, `ul`. No attribute that runs code can appear. `tests/hostile_input.rs` checks this on 148 attacks alone and in 20 Markdown contexts, on 35 pieces of markup that no formatter writes, on every recorded text (7,562 of them) and on 6,000 random mixtures.

## Rust names that have no JavaScript counterpart

| Rust | Notes |
| --- | --- |
| `render(&str) -> Rendered` | The whole pipeline with the host URL check. |
| `render_with(&str, &dyn ImageUrlCheck) -> Rendered` | The same with the check of the page. |
| `Rendered { html, has_math, code_blocks, images }` | The markup and what the page reads from the DOM after the old passes. |
| `CodeBlock { language, text }` | One per `.code-toolbar`. `text` is `pre.textContent`, the text of the copy button. |
| `PromptImage { src, alt, zoomable }` | One per `<img>` that stays. `zoomable` is false inside a link that stays. |
| `url_check::ImageUrlCheck` | The question that only a browser answers: does `new URL(src, page)` give `http:` or `https:`. A closure `Fn(&str) -> bool` also works. |
| `url_check::HostUrlCheck`, `url_check::resolves_to_web_url` | The URL standard for an `http` page, with one gap: a host with non-ASCII letters counts as valid, because IDNA needs a table that does not belong in a page crate. |
| `passes::Passed`, `passes::apply(&str, &dyn ImageUrlCheck)` | The DOM passes as one walk over the markup. |
| `math_slots::Guard`, `math_slots::Restored` | The result of `protect` and of `restore`. `Restored::spans` counts the formula spans. |
| `strike::Piece`, `strike::split` | A run of text cut at its `~~word~~` parts. |
| `links::LinkKind`, `links::ImageKind` | The answers of the two classifiers: `Text`, `Keep`, `NewTab` and `Keep`, `Drop`. |

## `app.js`

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `window.__aiiaMarkedSecurityConfigured` | dropped | `comrak` has no global state. The options are built for every call. |
| `configureMarkedSecurity()` | `markdown::options` (private) and `markdown::to_html` (crate-private) | `marked.use` with `html() { return "" }` and `walkTokens` is dropped: raw HTML becomes text in the tree pass, and `comrak` escapes all text, so the `token.escaped` fault of `marked` cannot occur. `breaks: true` is `render.hardbreaks`. `mangle` and `headerIds` are dropped. `rawHtmlAsText` and `cjkFriendlyEmphasis` are listed under `dom-security.js`. |
| `renderMarkdownContent(element, content, isMarkdown)` | `render_with` for the text, app slice for the rest | The rendered-content cache, the next-frame scheduling, the fragment copy and the loading text are DOM work. |
| `processCodeBlocks(container)` | `passes::apply` (`Kind::Code`), `passes::push_code_toolbar` (crate-private), `Rendered::code_blocks` | The container, the toolbar and the language label are in the markup. The copy button is not, because its text comes from the translations. The language comes from `links::code_language`, which applies the class rewrite of Prism first, because the page runs `Prism.highlightAllUnder` before this function. |
| `processStrikethrough(container)` | `strike::split`, called by `passes::apply` for every run of text outside `pre`, `code`, `script`, `style` and `.tex2jax_process` | A run of text is one text node, as in the browser. |
| `classifyPromptLink(href)` | `links::classify_prompt_link(&str) -> LinkKind` | `new-tab` is `NewTab`, `keep` is `Keep`, `text` is `Text`. |
| `processLinks(container)` | `passes::apply` (`Kind::Link`, `Kind::RemovedLink`) | A web link gets `target="_blank"` and `rel="noopener noreferrer"`. A link that is text loses its tag and keeps its label. |
| `classifyPromptImage(src)` | `links::classify_prompt_image(&str, &dyn ImageUrlCheck) -> ImageKind` | The check of the page decides the last step. A second lock keeps a scheme other than `http` and `https` out, even if the check says yes. |
| `processPromptImages(container)` | `passes::apply` (`image`) | A dropped image leaves its alt text. |
| `openPromptImage(image)` | app slice | Opens the image modal. Out of scope for this crate. |
| `_promptImageClickHandler`, `_promptImageKeydownHandler` | app slice | Listeners. |
| `_promptImageErrorHandler` | app slice | Removes the zoom attributes of an image that failed to load. |
| `enablePromptImageZoom(container)` | `PromptImage::zoomable` for the rule, app slice for the attributes and listeners | The rule is that an image inside a link that stays is not zoomable. The load state (`complete` and `naturalWidth`) can only be read in the page. |

## `multi_task.js`

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `configureMarkedSecurityOnce()` | dropped | A copy of `configureMarkedSecurity`. There is one set of options. |
| `currentTasks`, `activeTaskId`, `taskCountdowns`, `tasksCountdownTickerTimer`, `tasksPollingTimer`, `taskTextareaContents`, `taskOptionsStates`, `taskOptionSets`, `taskImages`, `pendingNewTaskCount`, `pendingNewTaskSummary`, `newTaskHintTimer`, `hasLoadedTaskSnapshot`, `feedbackPrompts`, `autoSubmitAttempted`, `barkTestOpenedPending`, `pendingDeepLinkedTaskId`, `realtimeTextareaAutosaveBinding`, `realtimeOptionsAutosaveBinding` | not in this slice | Lines 316 to 335 alias the shared state. They become fields of `AppCtx` in slice S1. They are inside the range of the slice table only because the range ends at the next block. |
| `loadTaskDetails(taskId)` | app slice (`aiia-ui::description`, `Details::load`) | Fetch, stale check, countdown start. It calls `render_with` through the description update. |
| `updateDescriptionDisplay(prompt)` | `render_with` for the text, app slice for the rest | The size cap, the plain block, the math guard, the Markdown parse, the restore and the four passes are in the crate. The unchanged-prompt skip, `innerHTML`, Prism, the copy buttons, the zoom and MathJax are in the page. |

## `mathjax-loader.js`

Lines 1 to 68 stay in a small JavaScript file: the MathJax configuration, the loader state and the typeset helper. `slices.md` draws the line at 78, after the constants of the scanner, and this crate declares those constants again. The scanner, the restore and `hasMathContent` (lines 70 to 415) are in this crate. `loadMathJaxIfNeeded` (lines 416 to 458) is the app slice.

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `window.MathJax` | stays in JavaScript | The MathJax configuration object. |
| `_mathJaxLoading`, `_mathJaxLoaded`, `_mathJaxPendingElements`, `_mathJaxTypeset` | stays in JavaScript | Loader state and the typeset helper with its fallback per span. |
| `SLOT_PREFIX`, `SLOT_SUFFIX`, `MAX_INLINE`, `MAX_DISPLAY` | `math_slots` consts (private to the module) | Same values. |
| `BLANK_LINE`, `DISPLAY_ENVIRONMENT` | `Scan::crosses_blank_line`, `is_display_environment` with `DISPLAY_ENVIRONMENTS` | Written by hand. The page crates must not use `regex`. |
| `protectMathDelimiters(text)` | `math_slots::protect(&str) -> Guard` | The scan runs over UTF-16 units, as the old code did, so the limits and positions are the same. |
| `finder`, `isEscaped`, `isSpace`, `isDigit`, `startOfLine`, `quoteDepth`, `stripQuoteMarkers`, `formulaText`, `emit`, `crossesBlankLine`, `skipFence`, `skipCodeSpan`, `skipLinkDestination`, `skipImage`, `isUrlStart`, `skipBareUrl`, `tryEnclosed`, `tryEnvironment`, `tryDisplayDollars`, `tryInlineDollar` | `math_slots::Finder`, `Scan::{is_escaped, start_of_line, quote_depth, formula_text, emit, crosses_blank_line, skip_fence, skip_code_span, skip_link_destination, skip_image, is_url_start, skip_bare_url, try_enclosed, try_environment, try_display_dollars, try_inline_dollar}`, `strip_quote_markers`, `is_space`, `is_digit` | Private. The loop of `protectMathDelimiters` is `Scan::run`. |
| `escapeHtml`, `escapeAttribute` | `escape::escape_text_into`, `escape::escape_attribute_into` | Crate-private. Shared with the passes. |
| `restoreMathDelimiters(html, segments)` | `math_slots::restore(&str, &[String]) -> Restored` | A token in text becomes `<span class="tex2jax_process">`, in code it becomes plain text, in a tag it becomes an escaped attribute value. |
| `hasMathContent(text)` | `math_slots::has_math_content(&str) -> bool` | Used by `protect` as the first test. |
| `loadMathJaxIfNeeded(element, text)` | `Rendered::has_math` for the test, app slice for the script | `has_math` is true when the markup holds a `tex2jax_process` span. The page then adds `tex2jax_ignore` and loads the script. |

## `code-highlight.js`

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `MAX_CODE_CHARS`, `COMPONENTS`, `script`, `data`, `version`, `nonce`, `base`, `componentOf`, `loads`, `addScript`, `shareGrammar`, `load`, the two Prism hooks, `Prism.plugins.aiiaCodeHighlight` | not in this crate | Prism stays a lazy third-party script (`architecture.md` section 7.2) and the brief puts it out of scope. The markup keeps `<code class="language-x">`, which is what Prism reads. |

## `dom-security.js:310-538`

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `DOMSecurity.cjkFriendlyEmphasis(marked, scanBudget)` | `Options::extension.cjk_friendly_emphasis` in `markdown::options` | The scan budget, the cut of runs of 1,024 characters and the cut of 1,024 spaces guard `marked` against quadratic time. `comrak` is linear on the 95 shapes of `tests/adversarial.rs`, so they are dropped. |
| `DOMSecurity.rawHtmlAsText()` | `prepass::run` (crate-private) and `markdown::tree_pass` (private) | Every tag, comment, declaration and processing instruction is text. Only `<br>`, `<br/>` and `<br />` in any case are a line break. |
| `DOMSecurity.MARKDOWN_MAX_CHARS` | `limits::MARKDOWN_MAX_CHARS` | 200,000 UTF-16 units. |
| `DOMSecurity.exceedsMarkdownLimit(text)` | `limits::exceeds_markdown_limit(&str) -> bool` | |
| `DOMSecurity.plainTextBlock(text)` | `limits::plain_text_block(&str) -> String` | The markup is the block after `processCodeBlocks`: container, `pre.aiia-plain-prompt`, `code`, empty toolbar. A carriage return is written as `&#13;`. |
| `DOMSecurity.replaceContent(element, content)` | app slice | Clears an element and appends a node. |
| `window.DOMSecurity = DOMSecurity` | dropped | The members above are module paths now. Lines 1 to 309 of the class belong to slice S1. |

## What differs from the old page

The page author needs these. The reason for each class is a `quirk` row in `decisions/ui-render.tsv`, and the cases are in `tests/accepted_render_differences.tsv`. 293 of 7,562 recorded messages differ, and none of the differences is a safety fault.

- A table, a `===` underline or a delimiter row right after a lazy line of a quote or a list item is text. `marked` started the table or the heading inside the quote or the item.
- A link definition above a line is read differently, because `marked` takes the definition out first. A bare `-` or an indented line after it starts an item or a code block in `marked` and joins the paragraph in `comrak`. A definition above a delimiter row such as `|---|` becomes the header of a table in `comrak`.
- A bare address begins and ends where `comrak` says. `abchttp://x.test/a` and `见www.x.test` are links in the old page and text now, because `comrak` wants a gap before the address. `请访问http://x.test/a` is a link in both. `***` marks after an address belong to the address. `marked` has a state that a literal `<a href=...>` in the message switches off autolinks until the next `</a>`. `comrak` has no such state.
- A name that starts with a legacy reference but is none, such as `&notit;`, shows as typed. The browser read the old markup as `¬it;`.
- A lone `%` in a destination becomes `%25`.
- A destination with a blank that only one parser trims reads differently: a no-break space, a tab from an entity, or spaces inside angle brackets. A link can be text in one page and a link in the other. An image `src` can end in `%20` in the old page.
- A destination with more than 32 levels of nested parentheses is text.
- A NUL character is U+FFFD. The old page lost it in the browser.
- A byte order mark at the start of a message is skipped.
- A table cell that holds only a no-break space keeps the space.
- Emphasis next to a strike run is read differently in a few shapes. `_em_~one~` and `**~~ a ~~**` keep their marks as text. `*em*` inside `<...>` is emphasis. `a\~~b~~ ~~c\~~` gives two `del` elements where the old page nested them.
- A code span over a line break loses the indentation of the next line, as CommonMark says.
- A line that holds only a pipe, or a marker such as `2)`, right after a table is a row for `marked` and ends the table for `comrak`. A table header that runs over two lines is read differently.
- A tab after a quote or list marker is four spaces in `marked` and moves to the next multiple of four columns in `comrak`. `> \tcode` is a code block in the old page and a paragraph now, and `- - \tcode` is the other way round.
- Some nests of quotes and list items next to a line that starts a tag end a paragraph, an item or a quote on another line than in the old page. A fence on the line of a nested item, followed by a lazy line, is one example.
- A host with non-ASCII letters counts as valid in `HostUrlCheck`. The page's own check is exact.
- The passes drop an element or attribute that the formatter does not write: Prism spans inside a `code`, a class on a `pre`, and a `code` class that does not start with `language-`.
- The guards of `cjkFriendlyEmphasis` (a scan budget and a cut for runs of 1,024 characters) are not ported. `comrak` is linear on the shapes that they were written for.
