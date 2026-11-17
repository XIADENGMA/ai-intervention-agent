# AI Intervention Agent (VS Code Extension)

English | [简体中文](https://github.com/XIADENGMA/ai-intervention-agent/blob/main/packages/vscode/README.zh-CN.md)

This VS Code extension adds the AI Intervention Agent interaction panel to the sidebar so you can run workflows such as `interactive_feedback` inside the editor.

## Features

- Sidebar view in the Activity Bar
- Multiple tasks and tabs
- Countdown ring in the panel
- Light and dark theme support
- Retries and error handling for server calls

## Requirements

- VS Code `>= 1.105.0`
- A reachable AI Intervention Agent server (default: `http://localhost:8080`)

## Installation

> Open VSX page: `https://open-vsx.org/extension/xiadengma/ai-intervention-agent`
>
> The extension is published on Open VSX only. Editors that use Open VSX (Cursor, VSCodium, Windsurf, and other VS Code forks) can install it from the Extensions view. Microsoft VS Code does not search Open VSX: download the `.vsix` from Open VSX or [GitHub Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) and use Option 1.

### Option 1: Install a VSIX (best for offline or intranet use)

1. Build or download a `.vsix`
2. In VS Code, open Command Palette → **Extensions: Install from VSIX...**

### Option 2: Develop from source (monorepo)

1. Open the repository root
2. Install dependencies:

```bash
npm install
```

3. Press `F5` in VS Code to launch an Extension Development Host

## Settings

- `ai-intervention-agent.serverUrl`: server URL (default: `http://localhost:8080`)
- `ai-intervention-agent.logLevel`: extension log level (default: `info`; view: Output → AI Intervention Agent)
- `ai-intervention-agent.i18n.pseudoLocale` _(experimental)_: when `true`, renders the webview with a pseudo-localised bundle to spot hardcoded strings, layout overflow, and Unicode issues without leaving English. Default: `false`.
- `ai-intervention-agent.webview.retainContextWhenHidden` _(diagnostic)_: keep the sidebar webview alive while hidden. Leave off for normal use; the panel keeps text and checked options with `getState`/`setState`, the extension keeps attached images, and a retained webview uses more memory. Default: `false`.

> On the panel **Settings** page, **Notifications** has the master switch (**Enable Notifications**), **macOS Native Notification** (macOS hosts only), and Bark. Browser and sound channels are set on the Web UI settings page; the system channel uses `system_enabled` in `config.toml`. All of these live in server `config.toml`, not `settings.json`. Bark includes a **Push options** fold for alert level, sound, group, image, Markdown, history, and push retraction; the Web UI settings page has the same fold.

> **Feedback** on the same page holds the countdown, the text the AI reads when nobody answers, and text appended to every answer. Below them are **Follow-up sentences** (mode plus lines for rounds 2, 3, and later) and **Suffix by kind of task** (rules with loop phase, tab name, and suffix). Each row can move up, move down, or be removed; lists auto-save. The Web UI settings page has the same folds; keys are described in the configuration guide.

> **How new requests notify you.** **Enable Notifications** is the master switch. When it is off, nothing is raised. When it is on, each new request shows a VS Code toast (bottom right). With **macOS Native Notification** on macOS, the macOS banner is used and the editor keeps only a quiet status-bar message instead of a toast. If the banner cannot be sent (script error, timeout, or hidden by macOS), the toast still appears. A host that is not macOS (a Linux or Windows remote, for example) always uses the toast, and **macOS Native Notification** is hidden there. **Test Notification** exercises the same path. While **Enable Notifications** is off, options below it are dimmed but still editable.

> **Which windows announce, and when.** VS Code starts the extension in a window only when something asks for it: the first time the **AI Intervention Agent** view is shown there, or when one of its commands runs (**AI Intervention Agent: Open Panel**, **AI Intervention Agent: Open Settings (serverUrl)**). Until then that window does not announce requests; the Web UI browser and sound channels, the system channel, and Bark are unaffected. Each running window announces on its own, so several windows mean several toasts (and several banners when **macOS Native Notification** is on). Answering in any window is enough. If a banner arrived while the window was in the background, the panel opens when you return within 30 seconds.

## AppleScript executor (macOS only) · security model

The extension includes `applescript-executor.ts` for the macOS native notification path. It is **not** a user command to run arbitrary AppleScript; nothing in the Command Palette passes user input to `osascript`. Safeguards:

- Rejects non-macOS hosts with `PLATFORM_NOT_SUPPORTED` (`process.platform !== 'darwin'`).
- Calls `/usr/bin/osascript` by absolute path (no `PATH` lookup).
- Sends the script on stdin (`osascript -`), not on the command line.
- Hard timeout: 8 s default (`APPLE_SCRIPT_TIMEOUT` on overrun); child is killed with SIGTERM/SIGKILL.
- stdout/stderr capped at 1 MiB each.
- `sanitizeForLog()` folds newlines and truncates before debug logs (160 chars default, 240 for `osascript` stdout preview).
- Call sites only build scripts from constants and `toAppleScriptStringLiteral()`-escaped notification fields.

Turn off macOS native notifications under **Settings** → **Notifications** on the panel to skip the executor.

> To report a security issue on this surface, follow [`SECURITY.md`](../../.github/SECURITY.md) and open a private GitHub Security Advisory, not a public issue.

## macOS native notifications

- macOS delivery uses bundled `terminal-notifier` when possible, then `osascript display notification`.
- Content shows the task feedback summary (same idea as Bark), not only the task ID.
- Banners from the bundled notifier appear under **AI Intervention Agent** in macOS; a click brings the editor (VS Code / Cursor) forward. The `osascript` fallback tries to attribute the banner to your editor; otherwise the default sender is shown.
- Toggle in the sidebar panel → **Settings** → **Notifications** → **macOS Native Notification** (default on; row visible only on macOS). When off, new requests use a VS Code toast (see above).

### macOS notification display settings

Banner vs Notification Center is controlled by **macOS System Settings**, not the extension:

1. Open **System Settings** → **Notifications**
2. Find **AI Intervention Agent** (bundled notifier). If you use the `osascript` fallback, find your editor (**Cursor** or **Visual Studio Code**).
3. Set notification style to **Banners** (not **None** or Notification Center only)
4. Enable **Allow Notifications** and **Play sound for notifications**

> If alerts only appear in Notification Center, step 3 is often set to Notification Center only.

## Build a VSIX (.vsix)

From the repository root:

```bash
npm run vscode:package
```

The `.vsix` is written under `packages/vscode/`.

> Note: `.vsix` files are build artifacts (gitignored). To remove old packages after repeated `vscode:package` / `vscode:check` runs:
>
> ```bash
> rm -f packages/vscode/*.vsix
> ```

## Development & Tests

From the repository root:

```bash
npm run vscode:lint
npm run vscode:test
```

## Troubleshooting

- **No requests shown**:
  - Check that the server is reachable (default port 8080, or your `serverUrl`)
  - Check the VS Code Developer Tools console

## Changelog

- **Extension-only (Open VSX listing)**: [`CHANGELOG.md`](CHANGELOG.md)
- **Repository-wide (server / Web UI / docs)**: [GitHub `CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/CHANGELOG.md)

## Repository

- [`XIADENGMA/ai-intervention-agent`](https://github.com/XIADENGMA/ai-intervention-agent)
