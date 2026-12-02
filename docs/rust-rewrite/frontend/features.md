# Feature catalog

This file lists what a person can see or do on the Web UI. Each feature has a stable id. `parity-checklist.md` and `slices.md` use the ids.

## How to read this file

- Paths are relative to `src/ai_intervention_agent/static/js/` unless they start with `templates/`, `static/`, `tests/` or `web_ui`.
- A cite such as `multi_task.js:2403` points at the source line. A bare `:2403` or `:2403-2410` refers to the nearest file named before it in the same bullet. If none is named, it refers to the first file in the Files line of that feature.
- I read each cite in the source while I wrote this file.
- Each feature has four parts. Behavior, files, edge cases, and how to observe it.
- "Observe" assumes the Python baseline serves the page and one task is waiting. Open the page in a browser and use the developer tools where it says so.
- Where the code does not say what happens, I say so. I did not guess.
- Platform key. Shortcuts that name "Ctrl or Cmd" below use one key, not either. It is Cmd on macOS and Ctrl elsewhere. The registry decides with `navigator.platform.includes('Mac')` (`keyboard-shortcuts.js:212`, `:225`, `:230`). The global handler decides with `detectPlatform()` (`app.js:2231-2240`, `:2387-2388`). Pressing Ctrl on a Mac does nothing. I ran Ctrl plus Enter and Ctrl plus comma on a Mac user agent in Chromium and neither reacted.

## Where the brief and the code differ

- Textarea auto-height. The composer does not grow with its text. It has `min-height: 180px` and `resize: vertical` (`static/css/main.css:2505-2520`). `feedback_textarea_height.js` only saves the height a person drags. I read the brief line as that save. See F-016.
- Permission bar. I found no bar. Permission state is one row in the settings dialog (`templates/web_ui.html:1862-1865`, `settings-manager.js:889`). See F-032.
- Lottie animations. The page loads one file, `static/lottie/sprout.json` (`app.js:156`). `hourglass.json` has no caller. See F-044.
- Tri-state panel. It is mounted but hidden. Only a query string shows it (`tri-state-panel-bootstrap.js:35-49`). See F-043.
- `contenteditable`. No element in the page uses it. The composer is a native `<textarea>` (`templates/web_ui.html:816-825`).

## A. Page shell

### F-001 Boot order

- Behavior. The page rewrites host `0.0.0.0` to `127.0.0.1`, sets the theme before first paint, loads about 25 deferred scripts in order, then runs `initializeApp`.
- Files. `templates/web_ui.html:47-82` (redirect, theme), `:2356-2527` (scripts), `:2408-2432` (config globals). `app.js:2460` (`initializeApp`).
- Edge cases. `initializeApp` starts the sprout (`app.js:2462`), `loadConfig` (`:2464`), `initMultiTaskSupport` (`:2475`, `:2483`) and `settingsManager.init` (`:2494`). The inline config block runs before the page scripts that read it, so the Rust start must come after it. All scripts share one global scope (`tests/test_web_page_script_globals_unique_r756.py`).
- Observe. Open the page with the network panel. The first requests are `main.css`, then scripts in document order, then `/api/config`.

### F-002 Prompt panel and waiting page

- Behavior. With a prompt, the page shows the prompt, the options and the composer. With none, it shows a waiting card with the sprout animation.
- Files. `app.js:1023` (`loadConfig`), `:1116-1146` (`showNoContentPage`, `showContentPage`). `templates/web_ui.html:486-540`. `multi_task.js:2954` (`updateDescriptionDisplay`), `:3107` (`updateOptionsDisplay`).
- Edge cases. The page reads only `has_content`, `prompt`, `predefined_options` and `predefined_options_defaults` from `/api/config`. A failed load falls back to the waiting card. `showContentPage` also leaves the "service stopped" card (F-004).
- Observe. Stop all tasks and reload. The waiting card shows. Start a task and the card is replaced.

### F-003 Status line and toast

- Behavior. Short messages show in `#status-message` or as a pill at the top of the page. Inline messages hide after 3 s (success), 5 s (warning) and 10 s (error) (`app.js:1220-1227`). A toast hides after 1.8 s, or after 6 s for an error shown while a dialog is open (`app.js:1169`, `:1199`, `:1337`). Measured in Chromium. 3.02 s, 5.05 s and 10.03 s inline. 1.81 s and 6.05 s as a toast.
- Files. `app.js:1188-1243` (`showStatus`), `:1274-1340` (`_showToast`). `templates/web_ui.html:903`.
- Edge cases. On the task page, success and warning show as a toast, an error shows inline, and an info message shows nowhere (`app.js:1194-1202`). While a dialog is open, success, warning and error all show as a toast (`:1192-1200`). On the waiting page every type shows inline in `#no-content-status-message` (`:1204-1206`). A newer message cancels the older hide timer (`:1212-1214`). The toast has `role="status"` and `aria-live="polite"` (`:1279-1280`).
- Observe. Copy a task id (F-006). A "copied" pill shows at the top for about two seconds.

### F-004 Close button and "service stopped" card

- Behavior. `#close-btn` asks the server to stop. On success the page shows a check mark and "service stopped".
- Files. `app.js:1998-2033` (`closeInterface`), `:2051-2193` (card), `:2516` (binding). `templates/web_ui.html:508`.
- Edge cases. The card is a state, not the end. A task list answered after a 5 s grace shows the previous page again (`app.js:2051`, `:2187-2193`). A failed request shows an error and reloads the page after 2 s (`:2031-2033`). The task stream keeps running on purpose (`:2048-2050`).
- Observe. Click the close button. Start a new task from the agent. The card goes away after five seconds.

## B. Tasks and tabs

### F-005 Task tabs

- Behavior. One tab per open task. Completed tasks have no tab. The bar is hidden when no open task exists.
- Files. `multi_task.js:2316` (`_buildTaskTabRenderState`), `:2403-2519` (`renderTaskTabs`), `:2597-2720` (`createTaskTab`), `:2521-2539` (overflow hint).
- Edge cases. A tab label is the server `header_label` cut to 16 code points (`:2593-2595`). Without one it is the id split at the last dash. A prefix longer than 12 characters is cut to 11 and `... ` and the last part follow (`:2622-2631`). An `iteration_label` shows as a badge (`:2654-2663`). Up to two changes are applied in place with enter and exit animations, more rebuild the bar (`:2434-2491`). Enter animation delay is 60 ms per tab (`:2480`). Exit lasts at most 300 ms (`:2448-2454`). Tabs have `role="tab"`, `aria-selected` and a roving `tabindex` (`:2600-2605`). I found no key handler on a tab, so keyboard users switch with `[` and `]` (F-021). The bar sets `data-overflow-left` and `data-overflow-right` for the edge fade (`:2532-2535`).
- Observe. Create three tasks. Three tabs show. Answer one and its tab fades out.

### F-006 Copy task id and link, deep link

- Behavior. Double-click a tab label to copy the task id. Shift plus double-click copies a link to that task. `?task_id=<id>` opens the page on that task.
- Files. `multi_task.js:2642-2650`, `:163-179` (`buildTaskDeepLink`), `:183-200`, `:731-754` (`getDeepLinkedTaskIdFromUrl`). `dom-security.js:128-161` (clipboard).
- Edge cases. The link also accepts `taskId` and `tid`. An id over 200 characters is ignored (`:749`). `?aiia_test=1` shows a toast that a Bark test push opened the page (`:737-743`). The tab tooltip is rebuilt on `aiia:langchange` (`:2572-2587`). The copy helper falls back to `execCommand` (`dom-security.js:161`).
- Observe. Double-click a tab. Paste somewhere. Shift plus double-click and paste. Open the pasted link in a new tab.

### F-007 Task switch

- Behavior. Clicking a tab makes it active at once, asks the server to activate it, and loads its details.
- Files. `multi_task.js:2723-2833` (`switchTask`, `_recoverFromFailedActivate`), `:1979-1982` (lock constants), `:388-409` (`setActiveTaskId`).
- Edge cases. A switch holds back task-list reads for at least 200 ms and at most 15 s, and only the newest switch opens the lock (`:2730-2751`). The page shows cached prompt and options before details arrive (`:2763-2771`). A failed activation shows `status.switchFailed` and rereads the list (`:2819-2833`). `taskSwitchStart` and `taskSwitchComplete` events fire on `window` (`:2743-2755`).
- Observe. Click between two tabs quickly. The prompt changes at once. The network panel shows one `activate` and one details request per switch.

### F-008 New tasks and the list diff

- Behavior. When a task appears, the page shows "Received N new questions" for 3 s. When the page is away, a system notification is sent instead.
- Files. `multi_task.js:2085-2160` (`updateTasksList`), `:3843-3928` (`showNewTaskVisualHint`), `:3930-3954`. `notification-manager.js:1039-1122` (`notifyNewTasks`).
- Edge cases. The first list after load announces nothing, except right after the offline page recovered (`:2017-2018`, `:2072-2083`). Ids in `sessionStorage["aiia:seen-task-ids"]` stop a recovered page from announcing tasks it showed before (`:2022-2049`). Completed tasks never count (`:2096-2101`). With a task on screen and the page visible, counts are batched for 150 ms (`:2123-2147`). Otherwise the announcement is immediate (`:2149-2151`). `notifyNewTasks` then shows a system notification when the page is hidden or unfocused and the in-page hint when it is in front (`notification-manager.js:1079-1112`). One new task shows its prompt, cut to 100 characters (`:1029-1037`). More than one shows a count. A sound plays after both (`:1114-1119`).
- Observe. Open the page, then create a task from another client. A hint shows in the top right.

### F-009 Unsent text bar

- Behavior. Text typed for a task that closed before it was sent is offered back above the composer, with Restore and Dismiss.
- Files. `multi_task.js:645-730`. `templates/web_ui.html` ids `unsent-text-bar`, `unsent-text-preview`, `unsent-text-restore-btn`, `unsent-text-dismiss-btn`.
- Edge cases. The preview is cut to 80 characters (`:682-687`). Restore appends after a blank line when the box has text (`:698-713`). If several tasks closed, the one on screen wins (`:671-674`).
- Observe. Type in the box. Let the task time out on the server. The bar shows.

### F-010 Per-task composer state

- Behavior. Text, ticked options and images belong to a task. Switching away keeps them and switching back restores them.
- Files. `multi_task.js:428-459` (`saveComposerState`), `:461-500` (clear and restore), `:2858-2889` (option sets). Globals `taskTextareaContents`, `taskOptionsStates`, `taskImages` (`:2-142`).
- Edge cases. Images are cloned per task (`:411-419`). Options are restored only when the rendered options belong to that task (`:436-440`). After the answer goes out, the task's saved state is cleared (`app.js:1728`).
- Observe. Type in task A, switch to B, type, switch back. Both texts return.

## C. Countdown

### F-011 Countdown ring

- Behavior. Each open task with a timeout shows a ring and a number of seconds in its tab.
- Files. `multi_task.js:3284-3347` (ticker, remaining), `:3429-3507` (`tickTaskCountdown`, `startTaskCountdown`), `:2670-2716` (ring markup). `main.css` classes `countdown-ring`, `countdown-number`.
- Edge cases. One shared 1 s timer ticks all tasks (`:3319`). Remaining time is `deadline - (now + serverTimeOffset)` (`:3286-3292`), so a sleeping laptop catches up. A task with `auto_resubmit_timeout <= 0` gets no ring (`:2665-2673`). The active tab ring is white, the others orange (`:2695-2697`). Hidden pages skip DOM writes and redraw on `visibilitychange` (`:3243-3281`, `:3436-3438`). The count stops at 0 (`:3294-3296`).
- Observe. Set the countdown to 30 s in the settings. The ring drains and the number falls each second.

### F-012 Auto-resubmit at zero

- Behavior. At zero the page sends what is in the composer. If it is empty, it sends the configured resubmit prompt.
- Files. `multi_task.js:3509-3570` (`autoSubmitTask`), `:3575-3611` (collect helpers), `:3724` (`auto_resubmit=1`).
- Edge cases. A task is tried at most once per 30 s (`:3513-3523`). Images still compressing are awaited, failed ones are left out (`:3534-3544`). Typed text, ticked options or images all count as an answer (`:3546-3558`). With no resubmit prompt configured the page does nothing (`:3563-3568`). Background tasks are answered too, from saved state (`:3474-3476`).
- Observe. Set a 10 s countdown with a resubmit prompt. Do nothing. A request goes out at zero.

### F-013 Typing hold and typing extension

- Behavior. While you type near the end of the countdown, the page asks the server for 60 more seconds.
- Files. `multi_task.js:144-149` (constants), `:3335-3427` (`isUserActivelyTyping`, `maybeAutoExtendCountdownForTyping`), `:3461-3469`.
- Edge cases. A keystroke counts for 10 s and only for the task it was typed in (`:3336-3346`). It triggers at 15 s left or less (`:3356`). Requests are at least 6 s apart (`:149`). The reply `422 extends_limit_reached` blocks the task and the countdown then submits (`:3385-3388`, `:3465-3469`). The countdown holds at 0 while the server may still extend (`:3463-3469`).
- Observe. Set a 20 s countdown. Keep typing. The network panel shows `extend` requests and the ring does not run out.

## D. Composer

### F-014 Drafts

- Behavior. Text is saved as you type and survives reloads for seven days.
- Files. `feedback_drafts.js:4-10` (constants), `:109-135`, `:189-215` (input hook), `:241-292` (sync and lifecycle).
- Edge cases. Key `aiia.feedbackDrafts.v1`. It keeps the newest 50 drafts and drops those older than 7 days (`:75-94`). Saves are debounced 500 ms (`:205-210`), synced every 30 s while visible (`:244-247`) and flushed on `visibilitychange` and `pagehide` (`:265-290`). An empty text deletes the draft (`:114-115`). The key holds `{schema_version: 1, drafts: {<task id>: {text, saved_at}}, saved_at}` (`:32-62`).
- Observe. Type, wait one second, reload. The text returns. Check `localStorage`.

### F-015 Options and the option dock

- Behavior. Predefined options show as checkboxes in a dock above the composer. The dock can be pinned, and dragged to a new height.
- Files. `feedback_options_dock.js:4-19` (constants), `:143-313` (binding). `multi_task.js:3107-3219` (`updateOptionsDisplay`). `templates/web_ui.html:568-586`.
- Edge cases. Height keys `aiia.feedbackOptionsHeight.v1` (min 96 px, max stored 4000) and `aiia.feedbackOptionsPinned.v1`. Only "unpinned" is stored (`:102-134`). The handle supports pointer drag, arrow keys (24 px), Page keys (96 px), Home, End and double-click reset (`:42-65`, `:265-281`). The height is capped at 70% of the window (`:11`, `:162`). The dock sets CSS variables `--aiia-options-height` and `--aiia-options-reserve` (`:13-14`). A pinned dock reserves room under the page (`:176-177`).
- Observe. Pin and unpin. Drag the handle. Reload and check the height.

### F-016 Textarea height

- Behavior. The composer keeps the height you dragged. It does not grow with its text.
- Files. `feedback_textarea_height.js:4-8`, `:58-141`. `static/css/main.css:2505-2526`.
- Edge cases. Key `aiia.feedbackTextareaHeight.v1`, 100 to 800 px, saved 150 ms after the last resize (`:6-8`, `:109-124`). Only a change of the inline `style.height` counts as a drag, so layout changes never overwrite the saved value (`:51-56`, `:101-123`). Without `ResizeObserver` it falls back to `mouseup` and `touchend` (`:136-139`).
- Observe. Drag the grip, reload, and see the same height.

### F-017 Byte counter

- Behavior. A counter under the box shows the size of the answer in bytes. It turns amber at 80% of the server limit and red above it.
- Files. `feedback_char_counter.js:4-17`, `:56-138`. `templates/web_ui.html:827-829`.
- Edge cases. It counts the trimmed text as UTF-8 with every line break as two bytes (`:56-88`, `:126`). A lone surrogate counts as three bytes (`:58`). The limit is `data-max-bytes` from `feedback_text_max_bytes` (`:15`, `:92-98`). Empty text hides the counter (`:127-132`). Numbers use `Intl.NumberFormat` (`:21-23`).
- Observe. Paste a long text. The counter shows "used / limit" past 80%.

### F-018 Add images by picker, paste and drop

- Behavior. Images are added with the upload button, Ctrl or Cmd plus V in the box, or by dropping files on the box.
- Files. `image-upload.js:1002-1088` (picker), `:1239-1361` (paste), `:1090-1237` (drag and drop), `:1363-1403`. `templates/web_ui.html:658-669`, `:862`.
- Edge cases. Paste works only while the textarea has focus (`:1291`). It reads clipboard items, then files, then `data:image/...;base64` text in `text/html` or `text/plain` (`:1296-1329`). A pasted data URI over 15 MiB base64 is skipped (`:1250`). When the paste has no text, or only a data URI, the default paste is cancelled (`:1343-1345`). Dropped files show an overlay and a `textarea-drag-over` class (`:1133-1139`). Ctrl or Cmd plus U opens the picker (`app.js:2417-2429`). Delete clears all images when no field has focus (`:2430-2440`).
- Observe. Copy a screenshot. Click in the box and paste. A thumbnail shows with a spinner, then the picture.

### F-019 Image limits and compression

- Behavior. Large images are shrunk before they are sent.
- Files. `image-upload.js:59-70` (limits), `:344-571` (`compressImage`), `:699-826` (`addImageToList`), `:637-668` (`waitForImageProcessing`).
- Edge cases. Types are JPEG, PNG, GIF, WebP and BMP, at most 10 MiB and 10 images (`:59-68`). A duplicate is the same name, original size and `lastModified` (`:717-727`). GIF and SVG are not recompressed (`:346-348`). Files over 2 MiB are always recompressed, over 5 MiB at lower quality (`:350-353`, `:422-427`). The longest side is at most 1920 px, or 1200 px for large inputs (`:401-404`). Quality is 0.8 and can fall to 0.55 in a loop (`:422-431`, `:529-531`). Canvas has alpha only for PNG and WebP (`:359-362`). A file that cannot be decoded is refused (`:373`). Object URLs older than 20 minutes are revoked on a 5 minute timer (`:113-114`).
- Observe. Add a 6 MB photo. The thumbnail shows a smaller size.

### F-020 Image previews and the large view

- Behavior. Thumbnails show in a strip with a count and a clear-all button. Clicking one opens a large view with a caption.
- Files. `image-upload.js:828-1000` (strip), `:1405-1611` (modal). `templates/web_ui.html:622-660`, `:672`.
- Edge cases. The large view has a Tab trap and background click close (`:1405-1424`). Esc closes it from `keyboard-shortcuts.js:199-209` and from `handleModalKeydown` (`image-upload.js:1599-1603`). Images in the prompt open the same view on click, Enter or Space (`app.js:953-1021`). A prompt that is written again closes a view opened from the old one (`image-upload.js:1608-1611`).
- Observe. Add two images, click one, press Esc.

### F-021 Submit, submit modes and shortcuts

- Behavior. The submit button sends text, ticked options and images. A mode setting decides if plain Enter also sends.
- Files. `app.js:1787-1996` (`submitFeedback`), `:2386-2450` (`handleGlobalKeydown`). `feedback_submit_mode.js:4-9`, `:57-107`. `keyboard-shortcuts.js:196-258`.
- Edge cases. Modes are `ctrl_enter` (default) and `enter`, stored in `aiia.submitMode.v1` (`feedback_submit_mode.js:4-7`). In `enter` mode, Shift, Alt, Ctrl, Meta, IME composition and keyCode 229 do not send (`:57-66`). Held keys do not repeat (`:83`, `keyboard-shortcuts.js:215`, `app.js:2395`). The platform key plus Enter is bound twice, in `keyboard-shortcuts.js:212-222` and `app.js:2391-2399`. The second call stops at the disabled-button check (`app.js:1790-1791`). I did not time the order in a browser. An empty answer shows `status.submitEmpty` (`app.js:1829-1836`). With a modal dialog open the shortcut does nothing (`keyboard-shortcuts.js:217`, `app.js:2398`). Mac uses Cmd, other systems Ctrl (`keyboard-shortcuts.js:212`).
- Observe. Type text, press the platform key plus Enter. Switch the mode in the settings and press Enter.

### F-022 Global shortcuts

- Behavior. `[` and `]` switch tasks, `T` toggles the theme, the platform key plus `,` opens settings, the platform key plus `/` opens help, Esc closes the large image view.
- Files. `keyboard-shortcuts.js:1-327`. `app.js:2386-2450`.
- Edge cases. A shortcut is ignored while focus is in `INPUT`, `TEXTAREA`, `SELECT` or an editable element, unless it sets `allowInInputs`. Only Submit and Help set it (`:35`, `:106-122`, `:222`, `:228`). Bracket keys also register with Alt and Ctrl plus Alt for layouts that need them (`:254-257`). Tab switching wraps (`:244-252`). Each switch calls activation, which the server limits to 60 per minute (`:253`). Other keys in `app.js`. Alt plus C inserts code from the clipboard (F-024), the platform key plus Shift plus N tests notifications (`:2441-2448`).
- Observe. Click outside the box and press `T`. The theme flips.

### F-023 Shortcut help

- Behavior. `?` outside a text box, or the platform key plus `/`, opens a card that lists the shortcuts.
- Files. `keyboard_shortcut_help.js:4-62` (list), `:157-206` (markup), `:247-362` (show, hide, keys). `keyboard-shortcuts.js:225-228`.
- Edge cases. The card is `role="dialog"` and `aria-modal="true"` (`:157-158`). It makes the page content inert and returns focus on close (`:208-228`, `:280-308`). Tab keeps focus on the card (`:230-245`). On macOS "Ctrl" shows as "Cmd" (`:111-119`). Rows have i18n keys with English fallbacks (`:10-62`).
- Observe. Press `?` with no field focused.

### F-024 Slash commands

- Behavior. Typing `/` at the start of a word in the composer opens a list of skills and commands. Enter or Tab inserts one.
- Files. `slash-commands.js:40-53` (`findTrigger`), `:94-120` (ranking), `:363-463` (popup), `:476-508` (keys). `templates/web_ui.html:819`.
- Edge cases. The query is at most 64 characters, the list at most 300 rows, the source at most 2,000 items (`:10-12`). A second `/` in the same word cancels the trigger (`:49`). The list is fetched when first needed, kept fresh 60 s, and a failure waits 15 s (`:7-8`, `:188-195`). Esc dismisses until the query changes (`:500-506`). Ctrl or Cmd plus Enter closes the popup (`:494`, either key). The platform key then submits through the global handler. Insertion uses `execCommand('insertText')` then `setRangeText` (`:434-447`). The key handler skips every key during composition and for key code 229 (`:478`). The `input` and `keyup` handlers have no such check (`:510-516`), so the menu still opens and filters while the user composes. A scripted composition in Chromium confirmed it (`parity-checklist.md` D-26). The popup follows `visualViewport` (`:283-329`). The `#aiia-config` element is absent from the page, so the base URL is empty (`:148-149`).
- Observe. Type `/` in the box. A list shows when `/api/skills` returns items.

### F-025 Insert code from the clipboard

- Behavior. Alt plus C or the code button reads the clipboard and inserts it as a fenced code block. If the browser refuses, a small dialog takes pasted text.
- Files. `app.js:1341-1450` (insert, fence), `:1586-1716` (dialog). `templates/web_ui.html:702-731`, `:839`.
- Edge cases. The fence is longer than any backtick run in the text (`buildMarkdownCodeFence`, `app.js:1405`). The dialog is modal with inert siblings and its own key handler (`:1657-1716`). macOS Option plus C is matched by `event.code` (`:2402-2403`).
- Observe. Copy code. Press Alt plus C in the box.

## E. Rendering

### F-026 Markdown

- Behavior. The prompt is shown as Markdown, with a line break for every newline.
- Files. `app.js:96-152` (marked setup), `:604-733` (`renderMarkdownContent`). `multi_task.js:264-314` (same setup again), `:2954-3077` (task prompt render). `dom-security.js:310-525`.
- Edge cases. Order is math protect, `marked.parse`, math restore, `innerHTML`, Prism, code toolbar, strikethrough, links, images, zoom, MathJax (`multi_task.js:2987-3068`). Raw HTML is shown as text and only `<br>` is a break (`dom-security.js:479-503`). Messages over 200,000 characters show as one plain block (`:509-525`). CJK-friendly emphasis and a scan budget limit worst cases (`:380-465`). Links are classified. `http`, `https` and `//` open in a new tab with `noopener noreferrer`. `mailto`, `tel` and `#` stay. Other schemes become text (`app.js:854-897`). Images keep `data:image/`, same-origin paths and `http(s)`. Others are dropped and the alt text stays (`app.js:910-947`). Unchanged prompts are not rendered again (`multi_task.js:2959-2967`). The render path exists twice, in `app.js` and in `multi_task.js`.
- Observe. Show a prompt with a table, a task list, `~~strike~~` and a `javascript:` link. The link is plain text.

### F-027 Code highlighting and code blocks

- Behavior. Fenced code is highlighted. Each block has a language label and a copy button.
- Files. `code-highlight.js:41-109`, `app.js:736-787` (`processCodeBlocks`). `dom-security.js` (`createCopyButton`). Vendored `prism.min.js`, `prism-components/*`.
- Edge cases. Prism languages load on demand as `/static/js/prism-components/prism-<lang>.min.js` with the page nonce (`code-highlight.js:55-71`). The label is the `language-` class in upper case (`app.js:762-779`). The copy button shows `copied` or `error` for a moment (`dom-security.js:216-221`). Text inside `code`, `pre`, `script` and `style` is skipped by the strikethrough pass (`app.js:789-800`).
- Observe. Show a Python block. The network panel loads `prism-python.min.js` once.

### F-028 Math

- Behavior. `$x$`, `$$x$$`, `\(x\)` and `\[x\]` render as math. MathJax loads only when a prompt has math.
- Files. `mathjax-loader.js:1-78` (config), `:78-410` (protect and restore), `:411-458` (loader). Vendored `tex-mml-chtml.js` and `static/js/input`, `static/js/output`.
- Edge cases. Delimiters are replaced by slots `%%AIIA_MATH_SLOT_n%%` before Markdown and restored after (`:70-78`). Inline math is capped at 2,000 characters and display math at 30,000 (`:73-74`). The `html` and `bbox` TeX packages are blocked (`:15-19`). Code, `pre`, `textarea` are skipped (`:22`). Typeset errors retry per span (`:49-68`). Typeset is off at startup (`:27`).
- Observe. Show a prompt with `$E=mc^2$`. The network panel loads `tex-mml-chtml.js` once.

## F. Notifications

### F-029 System notification and in-page fallback

- Behavior. A new task raises a system notification when the page is away, or an in-page hint when it is in front.
- Files. `notification-manager.js:604-700` (`showNotification`), `:710-770` (`showSystemNotification`), `:1124-1320` (fallback, title flash, in-page card), `:1002-1122`.
- Edge cases. "Away" is hidden or unfocused (`:1079-1088`). Insecure contexts, unsupported browsers, denied permission and failures fall back to an in-page card with a reason (`:610-644`, `:683-697`). It tries the service worker first, then `new Notification` (`:712-745`). Click focuses the window. Events are logged to `localStorage["ai-intervention-fallback-events"]` (`:1338-1415`). The title flashes when the page is away (`:1186-1203`).
- Observe. Switch to another tab and create a task.

### F-030 Sound

- Behavior. A sound plays for new tasks and tests. A custom sound can replace it.
- Files. `notification-manager.js:331-440` (audio context), `:442-602` (custom sound), `:772-940` (playback and fallback).
- Edge cases. Web Audio plays the buffer, with volume 0 to 1 (`:825-834`). A locked context skips the sound and unlocks on the next click, key or touch end (`:26-32`, `:802-809`). It retries twice, then uses `new Audio` (`:860-866`, `:890`). Custom sound limits. 700 KiB, 30 s, listed MIME types and extensions (`:34-56`). It is stored as a data URI in `localStorage["aiia.notif.customSound.v1"]`. Decoding uses bytes parsed from the data URI because CSP forbids `fetch` of it (`:64-81`). Built-in sounds are `/sounds/deng.wav` and `/sounds/<name>.mp3` (`:20`, `:913`).
- Observe. Settings, sound, test. Upload a short file and test again.

### F-031 Vibration and mobile options

- Behavior. With the option on, a notification vibrates `200, 100, 200` ms on devices that support it.
- Files. `notification-manager.js:761-763`, `:926-940`. Settings keys `mobile_optimized`, `mobile_vibrate`.
- Edge cases. Vibration runs on the page `Notification` path (`:761-763`). It also runs when audio playback fails (`:918-922`, `:926-931`). The service worker path does not vibrate.
- Observe. Phone only. I did not test this.

### F-032 Permission state

- Behavior. The settings dialog shows browser support, secure context, notification permission and audio state.
- Files. `settings-manager.js:816-900` (`updateStatus`). `notification-manager.js:163-330` (state, request, auto request). `templates/web_ui.html:1855-1870`.
- Edge cases. With "ask automatically" on and permission still `default`, the first click, key press or touch asks, once (`notification-manager.js:199-246`). A notification that finds no permission asks as well (`:627-630`). Insecure contexts never ask (`:202-205`). The rows are rebuilt after a language change (`settings-manager.js:2220-2228`).
- Observe. Open the settings dialog and read the four rows.

### F-033 Bark push

- Behavior. Settings can send a push through a Bark server. A test button sends a sample.
- Files. `settings-manager.js:143-170` (`BARK_OPTIONS`), `:1664-1790` (test). `templates/web_ui.html:1180-1860`.
- Edge cases. There are 11 options besides URL, key, icon and action. Values are cleaned in the page before sending (`:143-170`). An empty device key stops the test before any request. A Bark push opens the page with `?aiia_test=1` (F-006). Result text comes from the server `message`. See `api-usage.md` for the request.
- Observe. Enter a fake key and press test. The server message shows as a toast.

## G. Settings, theme, language

### F-034 Settings dialog

- Behavior. A modal with notification, reply and configuration sections. Changes apply as you edit.
- Files. `settings-manager.js:1451-1663` (`showSettings`, `hideSettings`). `templates/web_ui.html` from `:912`. `dom-security.js` (`trapTabFocus`).
- Edge cases. Opening makes the other page parts inert (`:1515-1547`). Esc closes. Tab is trapped. IME composition keys are ignored (`:1549-1563`). A backdrop click closes (`:928-930`). The dialog refreshes reply values from the server on open (`:1501`). Notification settings save to the server and to `localStorage["ai-intervention-agent-settings"]` (`:568-676`).
- Observe. Press the platform key plus `,`. Press Tab many times. Focus stays inside.

### F-035 Reply settings

- Behavior. Countdown seconds, the resubmit prompt list, the after-last mode, the prompt suffix and its presets.
- Files. `settings-manager.js:178` (`RESUBMIT_MODES`), `:244` (`PROMPT_LISTS`), `:2105-2120`, `:2291-2440`. `templates/web_ui.html:1903-2175`.
- Edge cases. Countdown is 0 to 3600, 0 turns it off (`templates/web_ui.html:1958-1961`). Modes are `escalate` and `rotate` (`settings-manager.js:178`). Edits merge and send after 800 ms (`:2105-2120`). Reset calls the server and rereads (`:2413-2440`). A save error shows the server message.
- Observe. Change the countdown. After one second a `update-feedback-config` request goes out.

### F-036 Theme

- Behavior. The page is dark or light. It follows the system until you toggle it.
- Files. `theme.js:1-287`. `templates/web_ui.html:65-82` (first paint). `static/css/main.css` `[data-theme="light"]` rules.
- Edge cases. Key `theme-preference` holds `auto`, `light` or `dark`. The toggle only switches between light and dark (`:134-142`). `data-theme` is set on `<html>`. `meta[name=theme-color]` becomes `#f8fafc` or `#1a1a1f` (`:79-89`). Other tabs follow through the `storage` event (`:179-198`). Default is dark when `prefers-color-scheme` is not light (`:18-24`). A `theme-changed` event drives the sprout colors (F-044).
- Observe. Press `T`. Open a second tab. It flips too.

### F-037 Language and i18n loading

- Behavior. English, Simplified Chinese and Traditional Chinese. "Auto" follows the browser.
- Files. `i18n.js:469-552` (detect, set), `:797-830` (DOM), `:870-930` (load), `:1056-1090` (fetch patch). `settings-manager.js:2160-2289`. `static/locales/*.json`.
- Edge cases. Order is `?lang=`, `localStorage["aiia_i18n_lang"]`, `window.__AIIA_I18N_LANG`, `navigator.language`, `en` (`:469-520`). `setLang` writes `lang` and `dir` on `<html>` and `localStorage["aiia-page-language"]` for standalone pages (`:535-552`). `t(key)` looks in the current language, then English, then returns the key (`:659-682`). Values go through a small ICU subset (plural, select) and `{{name}}` slots (`:684-692`). `data-i18n`, `-html`, `-title`, `-placeholder`, `-alt`, `-aria-label` and `-value` mark text (`:797-820`). A switch ignores stale results through an epoch (`settings-manager.js:2164-2176`). It then fires `aiia:langchange` so script-built text rewrites itself (`:2203-2211`). The save to the server is serialized (`:2236-2289`).
- Observe. Change the language in the settings. All text changes without a reload.

## H. Offline, install, connection

### F-038 Service worker and offline page

- Behavior. When the server is down, a page load shows an offline page that retries and reloads when the server is back.
- Files. `notification-service-worker.js:1-255`, `templates/offline.html:388-510`, `notification-manager.js:176-198`.
- Edge cases. A manifest is linked at `templates/web_ui.html:39`. Details of the worker are in `inventory.md` under "Service worker". The offline page probes every 5 s with `HEAD /?_offline_ping=1` (`offline.html:388-397`, `:478-490`) and marks recovery in `sessionStorage` (`:405-410`). A notification click focuses or opens a window (`notification-service-worker.js:218-255`).
- Observe. Stop the server, reload. Start it. The page returns.

### F-039 iOS add-to-home-screen hint

- Behavior. On Safari for iPhone or iPad, outside standalone mode, a banner explains how to add the page to the home screen.
- Files. `ios_a2hs_hint.js:1-276`. `templates/web_ui.html:2408-2432` (server flag).
- Edge cases. It shows after 1.5 s (`:7`, `:241-252`). It hides once dismissed, in `localStorage["aiia.iosA2hsDismissed.v1"]`, in the server flag, or in the global (`:20-36`). Dismiss posts to `/api/system/ios-a2hs-dismiss` with `keepalive` (`:38-50`). iOS Chrome, Firefox, Edge and Opera are excluded, and iPad desktop mode counts as iOS (`:74-87`).
- Observe. Use a spoofed iPhone user agent in the developer tools.

### F-040 Live updates (SSE)

- Behavior. The page learns about task changes from `/api/events`. A small badge shows connected, reconnecting or disconnected.
- Files. `multi_task.js:857-1215` (open, events, errors, backoff), `:940-960` (badge). `templates/web_ui.html:274-290`.
- Edge cases. `task_changed` triggers a list read after 80 ms. `gap_warning` triggers a full read. `config_changed` shows a toast unless the page saved a setting in the last 5 s (`:1077-1129`, `:981-989`). Reconnect starts at 1 s, doubles, and caps at 5 s, or 30 s after a stream that had opened and dropped. A stream that lived at least 10 s resets the delay (`:857-870`, `:1201-1208`). The page reads the full list after every open (`:1037`). Details are in `api-usage.md`.
- Observe. Restart the server. The badge goes to reconnecting, then connected.

### F-041 Multi-tab leader election

- Behavior. Only one tab holds the event stream. The others receive events through a broadcast channel.
- Files. `multi_task.js:867-870` (constants), `:1223-1580` (election, relay, watchdog). Channel `aiia:sse:v1`.
- Edge cases. Message kinds are `hello`, `leader`, `leader_gone`, `open`, `event` and `error` (`:1031`, `:1051`, `:1359`, `:1515`, `:1563`, `:1177`). Election waits 160 ms, the leader beats every 2 s, and 5 s of silence makes it stale (`:867-870`). A watchdog runs every 2.5 s (`:1491`). `BroadcastChannel` is absent in some old browsers. I did not trace the no-channel path.
- Observe. Open two tabs. The network panel of one shows an `events` request and the other none.

### F-042 Polling fallback and health check

- Behavior. When the stream is down, the page polls the task list. A 30 s health check restarts a dead loop.
- Files. `multi_task.js:839-843` (constants), `:1584-1588` (backoff), `:1827-1848` (`scheduleNextTasksPoll`), `:1952-1966` (health check).
- Edge cases. Poll base 2 s, 30 s while the stream is up, 6 s request timeout. After a failure the delay grows by 1.7 with up to 10% jitter and caps at 30 s (`:1584-1588`). Hidden pages do not poll but keep the stream (`:1672-1674`). A 401 triggers the sign-in guard. It reloads at most once per 30 s, or shows a notice at most once per 60 s when typed text would be lost (`:1596-1668`, `:1724-1727`).
- Observe. Block `/api/events` in the developer tools. Requests to `/api/tasks` start every 2 s.

## I. Panels and animation

### F-043 Tri-state panel

- Behavior. A panel with skeleton, loading, empty and error states. In the Web UI it is always hidden.
- Files. `tri-state-panel.js:1-126`, `tri-state-panel-loader.js:1-39`, `tri-state-panel-bootstrap.js:1-181`, `state.js:1-136`. `static/css/tri-state-panel.css:18-40`. `templates/web_ui.html:381-480`.
- Edge cases. The page mounts it in `ready`, which is `display: none`. Nothing in the page changes the state. `?aiia_tri_state=skeleton|loading|empty|error`, `aiia_tri_state_error` and `aiia_tri_state_empty` force a state (`bootstrap:35-49`). The VS Code panel shares these files and a parity test checks them (`tests/test_tri_state_panel_parity.py`). The loader uses `import()` through an import map (`loader:29`).
- Observe. Open `/?aiia_tri_state=error&aiia_tri_state_error=network`.

### F-044 Sprout animation

- Behavior. The waiting card shows a looping sprout. It pauses when the page is hidden or the window is not in front.
- Files. `app.js:156-570` (lifecycle, load, palette). Vendored `lottie.min.js`. `static/lottie/sprout.json`.
- Edge cases. The player is lottie-web with the canvas renderer, looping (`:499-507`). The JSON is fetched once. In the dark theme every fill and stroke color is inverted (`:350-375`). A `theme-changed` event rebuilds the player after 50 ms and keeps the current frame (`:566-602`). `sprout.json` has 2 layers, 72 frames at 12 fps, 1200 by 1200 (`static/lottie/sprout.json`). If lottie or the JSON fails, an inline SVG with a CSS animation shows (`app.js:433-474`). A closed card swaps in a check mark (`app.js:2126-2134`). `hourglass.json` is not loaded by any script.
- Observe. Open the page with no task. Switch tabs. The sprout stops.

### F-045 DOM security helpers

- Behavior. Text from the server and the agent is put into the page as text, not as markup.
- Files. `dom-security.js:1-538`. Used by `app.js`, `multi_task.js`, `notification-manager.js`, `settings-manager.js`.
- Edge cases. Builders create elements with `textContent` and never `innerHTML` for data. The few `innerHTML` writes with data go through `marked` after its HTML rules are off (F-026) or carry the comment `AIIA-XSS-SAFE` (`multi_task.js:3901`). The file also holds copy to clipboard with three fallbacks (`dom-security.js:128-161`), the in-page toast, `trapTabFocus` and the `marked` extensions. `tests/test_i18n_innerhtml_safety_comment.py` checks the comment.
- Observe. Show a prompt with `<img src=x onerror=alert(1)>`. It shows as text.

## J. Standalone pages

### F-046 Sign-in, not found and offline pages

- Behavior. A browser that has no valid token gets the sign-in page instead of the app. A missing path gets the not-found page. `/offline.html` shows while the server is down.
- Files. `templates/sign_in.html`, `templates/not_found.html`, `templates/offline.html`. The server renders them in `web_ui_routes/auth.py:75-100` and `web_ui.py:1206`.
- Edge cases. They carry their own text and styles and need no page scripts. They read `localStorage["aiia-page-language"]` and `["theme-preference"]`. The sign-in page reads a `#token=` hash and removes it (`sign_in.html:533-560`). It shows a wait text on 429 (`:514-518`). These pages stay plain HTML in the port.
- Observe. Open each page. Check the language follows the main page.
