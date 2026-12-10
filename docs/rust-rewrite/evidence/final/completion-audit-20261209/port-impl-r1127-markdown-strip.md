# Implementation plan: R1127 notification plain text (Rust)

Docs only. Do not change product code until authorized.

## Goal

Desktop/page notification bodies show plain words. Task list Markdown stays. Strip markers before title/body assembly.

## Evidence already extracted

- Golden table: `r1127-golden-extract.json` (154 rows)
- Implementation excerpt: `r1127-strip-markdown-excerpt.json`
- Sketch: `port-sketch-r1127-markdown-strip.md`

## Algorithm order (must match WIP)

1. Hold fenced code (`NOTIFICATION_MARKDOWN_FENCE`)
2. Hold escapes / inline code (`NOTIFICATION_MARKDOWN_HELD`)
3. Apply `NOTIFICATION_MARKDOWN_RULES` replacements
4. Restore held segments
5. On error, return the raw string

## Rust landing zones

| Area | Notes |
| --- | --- |
| `aiia-ui` / notify body builder | Call strip once on the prompt before truncation |
| Shared pure fn | Prefer a `strip_markdown_for_notification(raw: &str) -> String` unit-tested against the golden table |
| Host Bark / MCP notify paths | Confirm server-side notify already plain or share the same rules if they surface Markdown |

## Suggested tests

- Import / replay the 154 golden rows from `r1127-golden-extract.json`
- Edge: empty, only fences, only emphasis, tables, nested ticks
- Ensure notification path asserts zero unmatched `` ` `` / `**` in covered fixtures

## Authorize gates

1. Main WIP committed or abandoned.
2. Explicit “port R1127 into rust-rewrite”.
3. After: unit goldens green; notify vectors unchanged except body text.
