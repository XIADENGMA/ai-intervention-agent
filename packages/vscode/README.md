# AI Intervention Agent (VS Code Extension)

English | [简体中文](https://github.com/XIADENGMA/ai-intervention-agent/blob/main/packages/vscode/README.zh-CN.md)

This extension shows the questions of your AI agent in a VS Code sidebar panel, so you can answer without leaving the editor. It needs a running AI Intervention Agent server.

## Features

- Sidebar view in the Activity Bar
- One tab for each question, so several questions can wait at once
- A countdown ring and an auto-reply, so the AI never waits forever
- Notifications in VS Code, as a macOS banner, and as a Bark push on your phone
- Light and dark themes
- Retries and clear messages when the server cannot be reached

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

1. In the repository root, install the dependencies and compile the extension:

```bash
npm install
npm -w ai-intervention-agent run compile    # builds dist/extension.js
```

2. Open the `packages/vscode` folder in VS Code (the extension root, not the repository root)
3. Press `F5` to launch an Extension Development Host. The repository has no `launch.json`: when VS Code asks which environment to use, pick **VS Code Extension Development**

## Settings

- `ai-intervention-agent.serverUrl`: server URL (default: `http://localhost:8080`). Use an address of this computer. A Web UI that listens on a LAN address asks for a token, and the extension cannot send one. For a Web UI on another computer, use an SSH tunnel.
- `ai-intervention-agent.logLevel`: extension log level (default: `info`; view: Output → AI Intervention Agent)
- `ai-intervention-agent.i18n.pseudoLocale` _(experimental)_: when `true`, renders the webview in the pseudo-locale (text such as `[!! Šé·ŧŧ·íñ·ğš· !!]`), so hardcoded strings, concatenation bugs, and layout overflow stand out. Developer-only: leave it off for daily use. Reload the window after you change it. Default: `false`.
- `ai-intervention-agent.webview.retainContextWhenHidden` _(diagnostic)_: keep the sidebar webview alive while hidden. Leave off for normal use; the panel keeps text and checked options with `getState`/`setState`, the extension keeps attached images, and a retained webview uses more memory. Reload the window after you change it. Default: `false`.

> On the panel **Settings** page, **Notifications** has the master switch (**Get notifications**), **macOS notification banner** (macOS hosts only), and Bark. Browser and sound notifications are set on the Web UI settings page; the system channel uses `system_enabled` in `config.toml`. All of these live in the server `config.toml`, not in `settings.json`. Bark has a **More options** fold for the server address, what a tap does, alert level, sound, group, image, Markdown, history, and push retraction; the Web UI settings page has the same fold.

> **Replies** on the same page holds the auto-reply countdown, the text the AI reads when nobody answers, and the text added to every reply. Below them are **Wording from the 2nd auto-reply** (a mode, plus one sentence for each later auto-reply) and **Different text for some questions** (rules with task phase, tab name, and added text). Each row can move up, move down, or be removed; lists save by themselves. The Web UI settings page has the same folds; the keys are in the configuration guide.

> **How new questions notify you.** **Get notifications** is the master switch. When it is off, nothing is raised. When it is on, each new question shows a VS Code notification (bottom right). With **macOS notification banner** on macOS, a macOS banner is used and the editor keeps only a quiet status-bar message. If the banner cannot be sent (script error, timeout, or hidden by macOS), the VS Code notification still appears. A host that is not macOS (a Linux or Windows remote, for example) always uses the VS Code notification, and **macOS notification banner** is hidden there. **Test notification** uses the same path. While **Get notifications** is off, the options below it are dimmed but still editable.

> **Which windows announce, and when.** VS Code starts the extension in a window only when something asks for it: the first time the **AI Intervention Agent** view is shown there, or when one of its commands runs (**AI Intervention Agent: Open Panel**, **AI Intervention Agent: Set Server Address**). Until then that window does not announce questions; the Web UI browser and sound channels, the system channel, and Bark are unaffected. Each running window announces on its own, so several windows mean several notifications (and several banners when **macOS notification banner** is on). Answering in any window is enough. If a banner arrived while the window was in the background, the panel opens when you return within 30 seconds.

## AppleScript executor (macOS only) · security model

The extension includes `applescript-executor.ts` for the macOS banner path. It is **not** a user command to run arbitrary AppleScript; nothing in the Command Palette passes user input to `osascript`. Safeguards:

- Rejects non-macOS hosts with `PLATFORM_NOT_SUPPORTED` (`process.platform !== 'darwin'`).
- Calls `/usr/bin/osascript` by absolute path (no `PATH` lookup).
- Sends the script on stdin (`osascript -`), not on the command line.
- Hard timeout: 8 s default (`APPLE_SCRIPT_TIMEOUT` on overrun); child is killed with SIGTERM/SIGKILL.
- stdout/stderr capped at 1 MiB each.
- `sanitizeForLog()` folds newlines and truncates before debug logs (160 chars default, 240 for `osascript` stdout preview).
- Call sites only build scripts from constants and `toAppleScriptStringLiteral()`-escaped notification fields.

Turn off **macOS notification banner** under **Settings** → **Notifications** on the panel to skip the executor.

> To report a security issue on this surface, follow [`SECURITY.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/.github/SECURITY.md) and open a private GitHub Security Advisory, not a public issue.

## macOS notification banners

- macOS delivery uses bundled `terminal-notifier` when possible, then `osascript display notification`.
- Each banner shows a short summary of the question (like Bark), not only its ID.
- Banners from the bundled notifier appear under **AI Intervention Agent** in macOS; a click brings the editor (VS Code / Cursor) forward. The `osascript` fallback tries to attribute the banner to your editor; otherwise the default sender is shown.
- Toggle in the sidebar panel → **Settings** → **Notifications** → **macOS notification banner** (default on; the row appears only on macOS). When it is off, new questions use a VS Code notification (see above).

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

If no question shows up in the panel:

- Check that the server is reachable (default port 8080, or your `serverUrl`).
- Open the **Output** panel and choose **AI Intervention Agent** to read the extension log.
- Run **Developer: Open Webview Developer Tools** and look in the console for errors.

The [troubleshooting guide](https://github.com/XIADENGMA/ai-intervention-agent/blob/main/docs/troubleshooting.md) covers a blank panel (section 2), a question that never arrives (section 3) and the other problems of the server, the panel and notifications.

## Changelog

- **Extension-only (Open VSX listing)**: [`CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/packages/vscode/CHANGELOG.md)
- **Repository-wide (server / Web UI / docs)**: [GitHub `CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/CHANGELOG.md)

## Repository

- [`XIADENGMA/ai-intervention-agent`](https://github.com/XIADENGMA/ai-intervention-agent)
