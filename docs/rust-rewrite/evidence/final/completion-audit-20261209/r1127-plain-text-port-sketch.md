# R1127 plain notification text — port sketch (docs only)

Do not implement until the `main` WIP is committed and a port branch is opened. This sketch exists so the Rust side does not rediscover the algorithm from a cold start.

## Product rule

The body shown to the OS / web `Notification` API for a new task must be plain words. Markdown markers from the prompt must not appear. The task list may still keep a short raw cut of the prompt for other UI.

## Behaviour locked by `test_notification_text_has_no_markdown_r1127.py`

1. Hold fenced code, inline code, and backslash escapes under placeholders first; restore them last so markers inside them stay text.
2. Then strip, in order: quote/list/table/heading markers, images and links (keep labels), autolinks, selected HTML tags, paired emphasis (`***` / `**` / `__` / `*` / `_` / `~~`), then a marker left open by the 100-code-point cut.
3. A marker next to a word character (or after ASCII punctuation that cannot start a word) stays text.
4. Collapse to one plain block; empty / markup-only input becomes empty.
5. Length cuts count code points after stripping when deciding the shown body, with the ellipsis rules in the test table (including astral characters).
6. Hostile / pathological inputs must still return quickly and must not leave `*` or `` ` `` from emphasis/code markers in the banner body for the cases the test names.

## Likely Rust landing zones

- The seam that builds the web / OS notification body in `aiia-ui` (not Bark markdown options).
- A pure function with golden vectors copied from the Python/JS table so host unit tests do not need a browser.
- Keep Bark's separate `bark_markdown` channel out of this slice unless a R1127 case names it.

## Verification after the port

1. Port or twin the R1127 table as Rust unit tests (same inputs / outputs).
2. One browser or page-level check that a new task with Markdown in the prompt shows a plain body.
3. Confirm Bark / other channels still behave as before unless intentionally changed.
