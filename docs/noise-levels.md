# Noise levels convention

> English | [简体中文](./noise-levels.zh-CN.md)

Broadcast levels for the four output channels: aria-live, toast, log, and status bar.
`tests/test_noise_levels.py` checks that anchors listed here still exist in source.

> **Status.** This page is a convention for new code. It does not describe the code today.
> The VS Code panel (`webview-ui.js`) has no shared `notify(level, payload)` function, no rate
> caps, and no escalation breaker. Today every toast of the panel uses `role="status"` and
> `aria-live="polite"`, a toast stays 1.8 s by default (2.6 s for the error toast of
> `logError`), and the status bar shows no color state. The Web UI (`app.js`) has its own
> toast code: 1.8 s by default, 6 s for an error. Only the anchors in §5 are checked by tests.

## 1. The 3-level × 4-channel matrix

| Level | aria-live | toast | Log level | Status bar |
|-------|-----------|-------|-----------|------------|
| **critical** | `assertive` (interrupts) | error toast (~4s persistent) | `error` | Red flash + strong tooltip |
| **important** | `polite` (after current) | info / warn toast (~1.8s) | `info` | Yellow + tooltip (throttle 1s) |
| **quiet** | `off` / silent | — | `debug` | Tooltip refresh (throttle 5s) |

One level sets all four channels together. A `critical` event must use assertive
aria-live, error toast, error log, and red status bar at once.

## 2. Level semantics

### `critical`

User must know immediately or the task fails. Examples: non-retryable 4xx/5xx on
submit; SSE failures past the breaker (see §3) with server unreachable; risk of
losing unsaved data; config load failure that disables the feature.

- Rate cap: at most 1 critical every 3 seconds (extras downgrade to important).
- Must be actionable (for example a Reconnect control).
- Wording uses imperatives ("please retry", not "it failed").

### `important`

Worth knowing without interrupting. Examples: connection restored; save success; first
fetch from cache; background task done while the result is already visible.

- Rate cap: at most 1 important per second.
- Same text at the same level is not re-broadcast within 3 seconds (shared `dedupeKey`
  with toast).
- No "act immediately" wording (that is critical).

### `quiet`

Default for state changes: SSE heartbeats, poll/cache hits, state machine moves
(`ConnectionStatus` / `ContentStatus` / `InteractionPhase`), UI visibility, tooltip
refreshes.

- aria-live stays off: no `role="status"` / `role="alert"`, no hand-written
  `aria-live`.
- Status-bar tooltip throttle: 5 seconds.
- Logs use `debug`; the VS Code `logLevel` setting controls visibility. Web UI debug
  uses `console.debug`; `multi_task.js` helpers stay silent until `window.AIIA_DEBUG` is
  set.

## 3. Default rule and escalation circuit-breaker

### Default rule

All state changes start at quiet. Only an explicit `notify(level, payload)` escalates.

Do not call `logError(...)` for every fetch failure (default is debug log). Do not
`showToast` on every connection toggle (color and icons carry quiet state). Screen
readers hear nothing unless the event is important or critical.

### Escalation circuit-breaker

| Event family | quiet → important | important → critical |
|--------------|-------------------|----------------------|
| SSE connection failure | 3 consecutive failures | important for 30s without recovery |
| Submit failure | single failure | single non-retryable 4xx/5xx |
| Config load failure | N/A | single failure → critical |
| Save conflict | single conflict | would lose data on this submit |

Counters are per family. `ConnectionStatus` returning to `connected` clears that
family's count.

### aria-live deduplication

Same level and same source text within 3 seconds: do not re-broadcast. Reuse
`showToast`'s `dedupeKey` for aria-live.

## 4. Channel semantics

### aria-live (browser / webview)

Prefer `role="status"` (polite, important) and `role="alert"` (assertive, critical).
Do not hand-write `aria-live` except to set `off` at quiet. Use `aria-atomic="true"`
on containers.

### toast

Visual channel for sighted users. `TOAST_DEDUPE_WINDOW_MS` and `TOAST_MAX_VISIBLE` live
in `webview-ui.js` (the VS Code panel only; the Web UI has no such constants). Toast and aria-live share `dedupeKey` after unified `notify`.

### Log (OutputChannel / console)

Levels map to noise levels only: critical → `error`; important → `info`; quiet →
`debug`.

### Status bar (VS Code)

`statusBar.text` updates immediately. `statusBar.tooltip`: throttle 5s at quiet, 1s at
important, immediate at critical. `statusBar.backgroundColor` only for critical (for
example `ThemeColor('statusBarItem.errorBackground')`).

## 5. Anchor snapshot for tests

`tests/test_noise_levels.py` greps these sites:

| ID | Path | What |
|----|------|------|
| A1 | `packages/vscode/webview.ts` | `#toastHost` with `aria-live="polite"` and `aria-atomic="true"` |
| A2 | `packages/vscode/webview-ui.js` (`showToast`) | `role="status"` and `aria-live="polite"` on toasts |
| A3 | `src/ai_intervention_agent/templates/web_ui.html` | `#no-content-status-message` with `aria-live="polite"` |
| A4 | `src/ai_intervention_agent/templates/web_ui.html` | `#status-message` with `aria-live="polite"` |
| D1 | `packages/vscode/webview-ui.js` | `TOAST_DEDUPE_WINDOW_MS` (currently `700`) |
| D2 | `packages/vscode/webview-ui.js` | `TOAST_MAX_VISIBLE` (currently `5`) |

Change code and this section in the same commit. Tests pin names, not exact throttle
values if the constant still exists.

## 6. Anti-patterns

**`logError` fires three channels at full volume.** Most call sites are important, not
critical. Prefer `notify('important', ...)` or route through level-aware `notify`.

**Status-bar tooltip on every SSE tick.** `applyStatusBarPresentation` at quiet needs a
5s throttle on tooltip text, not on `statusBar.text`.

**Every error toast uses polite aria-live.** Map `kind='error'` to `role='alert'`, other
kinds to `role='status'`.

## 7. Review checklist

- [ ] Label the event quiet, important, or critical in the PR.
- [ ] All four channels match the matrix for that level.
- [ ] Use `role="status"` / `role="alert"`, not hand-written `aria-live` (quiet excepted).
- [ ] Breaker rule documented for the event family.
- [ ] Status-bar tooltip throttled per level.
- [ ] New user-facing strings follow the [key naming convention](i18n.md#key-naming-convention).
- [ ] New anchors added here and in `test_noise_levels.py` together.

## 8. Automated guard

`tests/test_noise_levels.py`: T1–T5 anchor grep; T6 checks that the zh-CN page still
lists `critical`, `important`, and `quiet` and the channel keywords.
`tests/test_feat_noise_levels_bilingual_parity_r408.py` keeps this page and the zh-CN
page in the same structure.
