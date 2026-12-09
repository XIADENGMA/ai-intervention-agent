# Port sketch: R1127 notification plain text (no Markdown)

Docs-only. Do not apply until an authorized merge of main WIP.

## Goal

New-question desktop/page notifications show plain words. The task list may still show Markdown. Strip markers before the notification body is built.

## Source of truth in WIP

- `NotificationManager.stripMarkdown` in the page notification manager
- Constants: `NOTIFICATION_MARKDOWN_FENCE`, `NOTIFICATION_MARKDOWN_HELD`, `NOTIFICATION_MARKDOWN_RULES`
- Full excerpt: `r1127-strip-markdown-excerpt.json`

## Port steps (when authorized)

1. Copy or reimplement the strip rules with the same hold/restore order (fences, then held escapes/inline code, then rule pairs).
2. Call strip once on the raw prompt before title/body truncation.
3. Add a regression test that feeds Markdown fixtures and asserts the notification text has no `#`, `**`, backticks, or link markers in the cases covered by main's R1127 tests.
4. Keep CHANGELOG wording aligned with the main WIP note (notification plain; task list unchanged).

## Hard stops

- Do not modify product JS from this sketch alone.
- Do not bump lockfiles or merge main WIP without an explicit authorize reply.
