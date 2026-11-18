# AI Intervention Agent · VS Code extension changelog

This file is rendered on the **Changelog** tab of the Open VSX
listing page. It captures only the
extension-relevant changes; for the complete project history (PyPI
package, MCP server, Web UI internals), see the
[root `CHANGELOG.md`][root-changelog] on GitHub.

> 中文用户请阅读 [`README.zh-CN.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/packages/vscode/README.zh-CN.md)。
> 扩展与 PyPI 包用同一个版本号，一起发布。扩展运行时没有第三方 npm
> 依赖；TypeScript、ESLint 和 VS Code 测试工具只在开发时使用。

[root-changelog]: https://github.com/xiadengma/ai-intervention-agent/blob/main/CHANGELOG.md

## [Unreleased]

From 1.8.10 on, the extension's changes are recorded only in the
[root `CHANGELOG.md`][root-changelog]: this file stops at 1.8.9. The
entries there that concern the extension name the VS Code panel or the
extension host.

## [1.8.9] — 2026-07-28

### Changed

- Yes/No tasks accept an optional note: Yes/No toggles selection
  (click again to clear, other button to switch; `aria-pressed` stays
  in sync) before Send submits `yes` / `no` or `yes\n\n<note>`.
  Selection survives task switches and webview reloads (en / zh-CN /
  zh-TW).

### Added

- Settings panel **Open** next to the config path opens `config.toml`
  in the editor (`showTextDocument` with absolute-path checks).
- Loop tasks show a loop strip, tab iteration badge, and on-demand
  **Rounds** timeline from `GET /api/loops` (`ui.loop.*` i18n).

### Fixed

- Panel locale follows server `language` when `web_ui.language`
  changes in `config.toml`, without closing the webview.
- Config-fallback renders keep `header_label`, `feedback_placeholder`,
  and `question_type` when `/api/config` is unreachable.

## [1.6.0] — 2026-05-08

### Changed

- Version aligned with the PyPI server package; extension UI and
  behavior unchanged.

## [1.5.45] — 2026-05-08

### Changed

- Version aligned with the PyPI server package; extension UI and
  behavior unchanged.

## [1.5.44] — 2026-05-08

### Changed

- Version aligned with the PyPI server package; extension UI and
  behavior unchanged.

## [1.5.43] — 2026-05-08

### Changed

- Version aligned with the PyPI server package; extension UI and
  behavior unchanged.

## [1.5.42] — 2026-05-08

### Changed

- Version aligned with the PyPI server package; extension UI and
  behavior unchanged.

## [1.5.41] — 2026-05-08

### Changed

- Version aligned with the PyPI server package; extension UI and
  behavior unchanged.

## [1.5.40] — 2026-05-08

### Changed

- Version aligned with the PyPI server package; extension UI and
  behavior unchanged.

## [1.5.39] — 2026-05-08

### Added

- Extension logs server SSE `heartbeat` events at debug level for
  long-lived connection diagnostics.

## [1.5.38] — 2026-05-08

### Added

- Status bar message (6 s) when the server emits `config_changed`
  over SSE.

### Changed

- VSIX size review and hard limits are 3 MB and 5 MB (was 4 / 6 MB).

## [1.5.37] — 2026-05-08

### Fixed

- Settings panel `target="_blank"` links open in the system browser
  via `vscode.env.openExternal`.

## [1.5.36] — 2026-05-06

### Changed

- Status bar skips a second write when poll state is unchanged.
- VSIX package success log uses neutral size labels.

## [1.5.23] — 2026-05-04

### Fixed

- Feedback countdown input and save guard accept up to 3600 s,
  matching server `AUTO_RESUBMIT_TIMEOUT_MAX` (was 250).

### Changed

- README documents `ai-intervention-agent.i18n.pseudoLocale` and the
  AppleScript executor safeguards; removed stale
  `enableAppleScript` setting mention.

## [1.5.22] — 2026-05-04

### Changed

- `package.json` adds license, homepage, bugs URL, and keywords for
  Open VSX search and metadata.

### Security

- Companion PyPI server release clears prior runtime CVEs; the
  extension still ships no runtime npm dependencies.

## [1.5.21] — 2026-05-04

### Added

- Server tool annotations reduce spurious "destructive operation"
  prompts for `interactive_feedback` in MCP hosts.

### Changed

- `engines.vscode` matches `@types/vscode`; Dependabot ignores
  `@types/vscode` bumps.

## [1.5.20] — 2026-05-04

### Added

- Settings **Open in IDE** for `config.toml` (loopback, allowlisted
  editors).
- Bark deep links via `bark_url_template` placeholders.
- Default selection for `predefined_options` in the multi-task UI.
- Web UI PWA icons and `manifest.webmanifest` for installability.

### Changed

- `interactive_feedback` MCP tool description expanded for LLM
  clients at registration.

---

For all earlier versions and full project history, see the
[root `CHANGELOG.md`][root-changelog] on GitHub.
