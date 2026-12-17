<div align="center">
  <a href="https://github.com/xiadengma/ai-intervention-agent">
    <img src="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/src/ai_intervention_agent/icons/icon.svg" width="140" height="140" alt="AI Intervention Agent" />
  </a>

  <h2>AI Intervention Agent</h2>

  <p><strong>Real-time user intervention for MCP agents: pause, course-correct, resume.</strong></p>

  <p>
    <a href="https://github.com/xiadengma/ai-intervention-agent/blob/main/README.md"><img alt="English" height="40" src="https://img.shields.io/badge/English-BCDCF7" /></a>&nbsp;
    <a href="https://github.com/xiadengma/ai-intervention-agent/blob/main/README.zh-CN.md"><img alt="简体中文" height="40" src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-CDCFD4" /></a>
  </p>

  <p>
    <a href="https://github.com/xiadengma/ai-intervention-agent/releases">
      <img src="https://img.shields.io/github/v/release/xiadengma/ai-intervention-agent?style=flat-square&color=brightgreen" alt="GitHub release" />
    </a>
    <a href="https://modelcontextprotocol.io">
      <img src="https://img.shields.io/badge/MCP-Compatible-d97757?style=flat-square&logo=anthropic&logoColor=white" alt="MCP Compatible" />
    </a>
    <a href="https://github.com/xiadengma/ai-intervention-agent/actions/workflows/test.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/xiadengma/ai-intervention-agent/test.yml?branch=main&label=tests&style=flat-square&logo=github" alt="Tests" />
    </a>
    <a href="https://github.com/xiadengma/ai-intervention-agent/actions/workflows/scorecard.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/xiadengma/ai-intervention-agent/scorecard.yml?branch=main&label=OpenSSF&style=flat-square&logo=securityscorecard&logoColor=white" alt="OpenSSF Scorecard" />
    </a>
    <a href="https://github.com/xiadengma/ai-intervention-agent/blob/main/LICENSE">
      <img src="https://img.shields.io/badge/License-MIT-22c55e?style=flat-square" alt="License: MIT" />
    </a>
  </p>

  <p>
    <a href="#quick-start">Quick start</a> ·
    <a href="#screenshots">Screenshots</a> ·
    <a href="#key-features">Key features</a> ·
    <a href="#architecture-overview">Architecture overview</a> ·
    <a href="#vs-code-extension-optional">VS Code extension</a> ·
    <a href="#configuration">Configuration</a> ·
    <a href="#documentation">Documentation</a>
  </p>
</div>

---

AI Intervention Agent is an MCP server with a Web UI. When your AI agent needs a decision, it calls `interactive_feedback`. The question shows up in a web page or in the VS Code sidebar, and the agent waits for your reply, screenshots, or option picks. You stay in control, and the agent does not guess or finish on its own.

It helps when an agent skips confirmation, picks the wrong branch because a requirement is unclear, or goes quiet after a failed tool call. Works with `Cursor`, `VS Code`, `Claude Code`, `Augment`, `Windsurf`, `Trae`, and other MCP clients.

## Quick start

Point your AI tool at the MCP server with `uvx`. It downloads the prebuilt program for your platform and runs it. The program is one native executable, so it needs no Python and no Node.js at run time:

```json
{
  "mcpServers": {
    "ai-intervention-agent": {
      "command": "uvx",
      "args": ["ai-intervention-agent"],
      "timeout": 600,
      "autoApprove": ["interactive_feedback"]
    }
  }
}
```

[<img src="https://img.shields.io/badge/Install%20Server-Cursor-black?style=flat-square" alt="Install in Cursor">](https://cursor.com/en/install-mcp?name=ai-intervention-agent&config=eyJjb21tYW5kIjoidXZ4IiwiYXJncyI6WyJhaS1pbnRlcnZlbnRpb24tYWdlbnQiXSwidGltZW91dCI6NjAwLCJhdXRvQXBwcm92ZSI6WyJpbnRlcmFjdGl2ZV9mZWVkYmFjayJdfQ%3D%3D)
[<img src="https://img.shields.io/badge/Install%20Server-VS%20Code-0098FF?style=flat-square" alt="Install in VS Code">](https://vscode.dev/redirect?url=vscode%3Amcp%2Finstall%3F%257B%2522name%2522%253A%2522ai-intervention-agent%2522%252C%2522command%2522%253A%2522uvx%2522%252C%2522args%2522%253A%255B%2522ai-intervention-agent%2522%255D%252C%2522timeout%2522%253A600%252C%2522autoApprove%2522%253A%255B%2522interactive_feedback%2522%255D%257D)

`uvx ai-intervention-agent --version` prints the version that runs.

> [!IMPORTANT]
> Release 2.0 has a wheel for five platforms: Linux x86_64 and aarch64 (glibc 2.28 or newer), macOS arm64 and x86_64, and Windows x86_64. There is no source distribution. On any other platform (Linux with musl libc such as Alpine, Windows on ARM64, FreeBSD, or Linux with a glibc older than 2.28), `uvx` and `pip` skip the new release without an error. With Python 3.11 or newer they install the earlier Python release 1.9.2 instead, which is why the version does not change there. With an older Python they stop with an error and install nothing. Build the program from source on such a platform (see below).

Add the prompt snippet below to your agent rules so the agent uses `interactive_feedback` instead of ending tasks silently.

<details>
<summary>Prompt snippet (copy/paste)</summary>

```text
- Only ask me through the MCP `ai-intervention-agent` tool; do not ask directly in chat or ask for end-of-task confirmation in chat.
- If a tool call fails, keep asking again through `ai-intervention-agent` instead of making assumptions, until the tool call succeeds.

ai-intervention-agent usage details:

- If requirements are unclear, use `ai-intervention-agent` to ask for clarification with predefined options.
- If there are multiple approaches, use `ai-intervention-agent` to ask instead of deciding unilaterally.
- If a plan/strategy needs to change, use `ai-intervention-agent` to ask instead of deciding unilaterally.
- Before finishing a request, always ask for feedback via `ai-intervention-agent`.
- Do not end the conversation/request unless the user explicitly allows it via `ai-intervention-agent`.
```

</details>

<details>
<summary>Alternative: build from source</summary>

Use this on a platform that has no wheel, or to run your own build. The build needs Rust 1.90 or newer ([rustup](https://rustup.rs)). `rust-toolchain.toml` pins the tested version, 1.100.1, with the `wasm32-unknown-unknown` target. The page is a WebAssembly build, so `cargo xtask build-ui` also needs the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` 0.2.130 (the version locked in `Cargo.lock`), and `wasm-opt` from [Binaryen](https://github.com/WebAssembly/binaryen):

```bash
brew install binaryen   # or the Binaryen package of your system
git clone https://github.com/xiadengma/ai-intervention-agent.git
cd ai-intervention-agent
rustup toolchain install   # reads rust-toolchain.toml in this folder: Rust 1.100.1 and the wasm32 target
cargo install wasm-bindgen-cli --version 0.2.130 --locked
cargo xtask build-ui
cargo install --locked --path crates/ai-intervention-agent
```

Run `rustup toolchain install` inside the clone. In any other folder it installs the default toolchain, not the pinned one. The build must also use the `cargo` and `rustc` of rustup. In the clone, `rustc --print sysroot` has to print a folder under `~/.rustup/toolchains/`. A `rust` package from Homebrew or another source that comes first on `PATH` ignores `rust-toolchain.toml` and has no `wasm32` target. `cargo xtask build-ui` then stops with "the wasm32 target is not installed", and `rustup target add` does not help. [Troubleshooting §26](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/troubleshooting.md#26-cargo-xtask-build-ui-stops-with-the-wasm32-target-is-not-installed) has the fix.

On Windows with the MSVC toolchain, the cryptography library behind TLS (`aws-lc-sys`) needs [NASM](https://www.nasm.us/) on `PATH`. When NASM is not installed, set `AWS_LC_SYS_PREBUILT_NASM=1` before `cargo install` (PowerShell: `$env:AWS_LC_SYS_PREBUILT_NASM = "1"`; cmd: `set AWS_LC_SYS_PREBUILT_NASM=1`). The crate then uses the assembly objects that it ships. The release workflow sets this variable for the Windows wheel.

`cargo install` puts the `ai-intervention-agent` binary in `~/.cargo/bin`. Point your AI tool at it:

```json
{
  "mcpServers": {
    "ai-intervention-agent": {
      "command": "ai-intervention-agent",
      "timeout": 600,
      "autoApprove": ["interactive_feedback"]
    }
  }
}
```

The `command` is a name that the tool looks up on `PATH`. If the tool cannot find `~/.cargo/bin`, use the absolute path that `which ai-intervention-agent` prints.

> [!NOTE]
> The binary embeds the page when it is compiled, so run `cargo xtask build-ui` before `cargo install` or `cargo build`. A binary built without the page still starts and its API works, but `GET /` answers 503 with a short page that tells you to build it.

To run the binary from the build folder without installing it:

```bash
cargo xtask build-ui
cargo build --release -p ai-intervention-agent
```

The binary is `target/release/ai-intervention-agent` inside the clone. Give its absolute path as `command`:

```json
{
  "mcpServers": {
    "ai-intervention-agent": {
      "command": "/absolute/path/to/ai-intervention-agent/target/release/ai-intervention-agent",
      "timeout": 600,
      "autoApprove": ["interactive_feedback"]
    }
  }
}
```

To update, pull the repository and run the same commands again.

</details>

<details>
<summary>Alternative: let your AI set it up for you</summary>

If your IDE/CLI has an AI agent (Cursor, Claude Code, VS Code, Windsurf, Trae, Augment, ...), paste this prompt in chat and let it write the config:

```text
Please configure my IDE / AI tool to use the `ai-intervention-agent` MCP server:

1. Locate the correct MCP config file for my current IDE
   (e.g. `.cursor/mcp.json` or `~/.cursor/mcp.json` for Cursor,
    `~/.claude.json` for Claude Code,
    `.vscode/mcp.json` for VS Code).
2. Add this entry under `mcpServers`:
   - command: `uvx`
   - args: `["ai-intervention-agent"]`
   - timeout: 600
   - autoApprove: `["interactive_feedback"]`
   Keep every other server and setting in the file exactly as it is.
   If an `ai-intervention-agent` entry already exists, show me the
   difference and ask before replacing it.
3. Open the link below and append the rules from its
   "Prompt snippet (copy/paste)" block to my agent rules / system prompt,
   so the agent always asks me through `interactive_feedback`
   instead of ending tasks silently:
   https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/README.md
   If you cannot open that link, ask me to paste the block.
4. Verify by listing MCP servers and confirming `ai-intervention-agent` is loaded
   (tell me if I need to restart or reload the tool).
5. Finish by telling me which files you changed and what the check showed.
```

</details>

> [!NOTE]
> `interactive_feedback` is a long-running tool, and some clients enforce a hard request timeout. To keep sessions alive, the Web UI has a countdown with an auto-reply (`feedback.frontend_countdown`, default `240` seconds, range `0` or `[10, 3600]`). The default stays under the common 300-second hard timeout.

## Screenshots

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/desktop_dark_content.png">
    <img alt="Desktop - question page" src="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/desktop_light_content.png" width="600" height="795" />
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/mobile_dark_content.png">
    <img alt="Mobile - question page" src="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/mobile_light_content.png" width="180" height="694" />
  </picture>
</p>

<p align="center"><sub>Question page · one tab per question · Markdown and code in the message</sub></p>

<details>
<summary>More screenshots (empty state and settings page)</summary>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/desktop_dark_no_content.png">
    <img alt="Desktop - empty state" src="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/desktop_light_no_content.png" width="600" height="422" />
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/mobile_dark_no_content.png">
    <img alt="Mobile - empty state" src="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/mobile_light_no_content.png" width="180" height="390" />
  </picture>
</p>

<p align="center"><sub>Empty state · waiting for the next question from the AI</sub></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/desktop_dark_settings.png">
    <img alt="Desktop - settings page" src="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/desktop_light_settings.png" width="600" height="422" />
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/mobile_dark_settings.png">
    <img alt="Mobile - settings page" src="https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/.github/assets/mobile_light_settings.png" width="180" height="390" />
  </picture>
</p>

<p align="center"><sub>Settings page · notifications, sound and more</sub></p>

</details>

## Key features

- Real-time intervention: the agent pauses and waits for your input through `interactive_feedback`.
- Markdown, code highlighting, and math in every question.
- One tab for each question. Each tab has its own countdown and saves your draft. When the countdown ends, it sends your typed text and attached images, plus the options you checked when they differ from the agent's recommendation. A recommendation you left alone is never sent as your answer.
- Typing-hold: while you type, the countdown adds a minute at a time instead of sending your answer. This happens up to 30 times per question, apart from the 3 manual extensions. After that it sends what you typed. The web page and the VS Code extension behave the same.
- Skill and command picker: type `/` in the reply box to insert an installed Agent Skill or custom command (Cursor, Claude Code, and Codex folder layouts, found automatically or set with `[feedback] skill_dirs`).
- Local images in questions: when the AI writes `![alt](path/to/image.png)` in its question, the web page and the VS Code panel show the file. They read only images inside your workspace folders and the temp directory (change this with `[feedback] local_image_dirs`). Click an image to enlarge it.
- Tab names and loop context from the AI: `header_label` names the tab, `feedback_placeholder` sets the hint, and `loop_id`, `loop_phase`, and `success_criteria` describe the loop.
- Different wording for each auto-reply: from the 2nd auto-reply on, the AI can read a different sentence each time (`[feedback] resubmit_followups`), and the text added to every reply can follow the task's `loop_phase` or `header_label` (`[feedback] prompt_suffix_presets`). Edit both under **Replies** on the settings page or in the VS Code panel.
- Notifications on the web page, by sound, through the system, and as Bark pushes to your iPhone (with Bark's level, sound, group, and other push options). You can upload your own sound.
- SSH and LAN use: works through port forwarding. It listens on this computer only by default. When `network_security.bind_interface` is not a loopback address (`0.0.0.0` or a LAN address), other devices must show `network_security.api_token`, and mDNS publishes a `<host>.local` URL where supported.
- Three languages: the web page and the VS Code extension come in `en`, `zh-CN`, and `zh-TW`.
- Installable and accessible: install the page as an app (PWA) from the browser. Text colors meet WCAG 2.1 AA contrast in both themes.

The core features and the path of one question are in [`docs/product.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/product.md). The tool parameters (`header_label`, `loop_id`, and others) are in [`docs/mcp_tools.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/mcp_tools.md). Diagrams are in [`docs/architecture.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/architecture.md).

## Architecture overview

One MCP stdio server per IDE window exposes `interactive_feedback`. A shared Web UI process serves the page and the SSE event bus, and a task queue drives notifications. The MCP server starts that process from the same binary (`ai-intervention-agent web`), and it serves HTTP itself, with no separate web server in front. The VS Code extension embeds the same UI in the sidebar.

Component diagrams, sequence flows, MCP parameter tables, and deployment notes are in [`docs/architecture.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/architecture.md) and [`docs/deployment.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/deployment.md).

## VS Code extension (optional)

<p>
  <a href="https://open-vsx.org/extension/xiadengma/ai-intervention-agent">
    <img src="https://img.shields.io/open-vsx/v/xiadengma/ai-intervention-agent?label=Open%20VSX&style=flat-square&logo=eclipseide&logoColor=white" alt="Open VSX version" />
  </a>
  <a href="https://open-vsx.org/extension/xiadengma/ai-intervention-agent">
    <img src="https://img.shields.io/open-vsx/dt/xiadengma/ai-intervention-agent?label=downloads&style=flat-square" alt="Open VSX downloads" />
  </a>
  <a href="https://open-vsx.org/extension/xiadengma/ai-intervention-agent">
    <img src="https://img.shields.io/open-vsx/rating/xiadengma/ai-intervention-agent?label=rating&style=flat-square" alt="Open VSX rating" />
  </a>
</p>

Install from [Open VSX](https://open-vsx.org/extension/xiadengma/ai-intervention-agent), or use the VSIX from [GitHub Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) (required for Microsoft VS Code: Command Palette → **Extensions: Install from VSIX...**).

Set `ai-intervention-agent.serverUrl` to your Web UI URL (default `http://localhost:8080`; port from `web_ui.port` in [`config.toml.default`](https://github.com/xiadengma/ai-intervention-agent/blob/main/config.toml.default)). Settings and macOS banner behavior are in [`packages/vscode/README.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/packages/vscode/README.md).

## Configuration

On first run, `config.toml` is created from [`config.toml.default`](https://github.com/xiadengma/ai-intervention-agent/blob/main/config.toml.default) in your OS user config directory:

| OS      | User config directory                                                |
| ------- | -------------------------------------------------------------------- |
| Linux   | `~/.config/ai-intervention-agent/`                                   |
| macOS   | `~/Library/Application Support/ai-intervention-agent/`               |
| Windows | `%LOCALAPPDATA%\ai-intervention-agent\ai-intervention-agent\`        |

Full keys and defaults: [`docs/configuration.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/configuration.md). Environment variables override some values. The host overrides `network_security.bind_interface`, the port overrides `web_ui.port`, and the push language overrides `web_ui.language`:

```bash
export AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0      # listen address, default 127.0.0.1 (this computer only); 0.0.0.0 = all interfaces, and other devices need api_token
export AI_INTERVENTION_AGENT_WEB_UI_PORT=8181         # default 8080, range [1, 65535]
export AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE=en       # language of the push titles: auto / en / zh-CN / zh-TW
ai-intervention-agent
```

CLI: `--version`, `--help`, `--print-config` (merged config as redacted JSON), and the subcommand `web`, which runs only the Web UI server (see [`docs/deployment.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/deployment.md)). iPhone + Bark setup: [`docs/configuration.md#recommended-iphone-setup-shortcuts--bark`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/configuration.md#recommended-iphone-setup-shortcuts--bark).

## Documentation

- Docs index: [`docs/README.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/README.md) · [`docs/README.zh-CN.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/README.zh-CN.md)
- Product overview: [`docs/product.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/product.md)
- Configuration: [`docs/configuration.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/configuration.md)
- MCP tools: [`docs/mcp_tools.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/mcp_tools.md)
- Architecture: [`docs/architecture.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/architecture.md)
- Deployment: [`docs/deployment.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/deployment.md)
- Troubleshooting: [`docs/troubleshooting.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/troubleshooting.md)
- Performance: [`docs/performance.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/performance.md)
- Release notes: [`CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/CHANGELOG.md), and for the VS Code extension (the Open VSX listing) [`packages/vscode/CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/packages/vscode/CHANGELOG.md)
- Contributing: [`CONTRIBUTING.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/.github/CONTRIBUTING.md) · [`CODE_OF_CONDUCT.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/.github/CODE_OF_CONDUCT.md) · scripts index [`scripts/README.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/scripts/README.md) · i18n guide [`docs/i18n.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/i18n.md)
- Support and security: [`SUPPORT.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/.github/SUPPORT.md) · [`SECURITY.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/.github/SECURITY.md)
- Release recovery: [`docs/release-recovery.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/release-recovery.md)
- Ask questions about the repo: <a href="https://deepwiki.com/xiadengma/ai-intervention-agent"><img src="https://deepwiki.com/badge.svg" alt="Ask DeepWiki" valign="middle" /></a>

## Related projects

| Project | Stars (approx.) | Focus |
| --- | --- | --- |
| [mcp-feedback-enhanced](https://github.com/Minidoracat/mcp-feedback-enhanced) (Minidoracat) | ~3.8k | The largest sibling. Web UI and Tauri desktop app, automatic command execution, SSH Remote and WSL detection. |
| [cunzhi](https://github.com/imhuso/cunzhi) (imhuso) | ~1.4k | Chinese-language project that stops an agent from ending a task too early. |
| [Relay](https://glama.ai/mcp/servers/andeya/ide-relay-mcp) (andeya) | new | Multi-IDE relay, multi-tab session merging, native desktop window, Cursor usage monitoring. |
| [interactive-feedback-mcp (Node.js)](https://github.com/wellcomemayhem-spec/interactive-feedback-mcp-nodejs) | new | Node.js port with a WebSocket UI and speech-to-text through OpenAI Whisper. |
| [interactive-feedback-mcp](https://github.com/junanchn/interactive-feedback-mcp) (junanchn) | ~30 | Win32 native always-on-top window, auto-reply rules. |
| [interactive-feedback-mcp](https://github.com/poliva/interactive-feedback-mcp) (poliva) | ~310 | The direct ancestor fork (see Acknowledgements). A minimal Python MCP with one feedback dialog. |
| [interactive-feedback-mcp](https://github.com/Pursue-LLL/interactive-feedback-mcp) (Pursue-LLL) | ~30 | A smaller independent fork with minimal dependencies. |

Where AIIA fits: it goes deep on operations. The Web UI and the VS Code extension share one backend. A `/api/system/metrics` Prometheus endpoint and a [reference Grafana dashboard](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/observability/README.md) cover observability. The Web UI ships in three languages and the docs in two. The project pins its behavior with recorded scenarios that `cargo xtask contract verify` replays against the binary. For the smallest drop-in, use poliva's fork. For a desktop app, use mcp-feedback-enhanced. For voice input or a multi-tab UI, look at Relay or the Node.js port.

Feature gaps (contributions welcome): speech-to-text input, an always-on-top native window, Cursor usage monitoring, and a multi-tab session merging UI.

> Star counts are approximate snapshots (last reviewed 2026-10); check each upstream for current numbers. Submit a PR to add another related project.

## Acknowledgements

The `interactive_feedback` tool surface builds on [`noopstudios/interactive-feedback-mcp`](https://github.com/noopstudios/interactive-feedback-mcp) and [`poliva/interactive-feedback-mcp`](https://github.com/poliva/interactive-feedback-mcp). Copyright notices remain in [`LICENSE`](https://github.com/xiadengma/ai-intervention-agent/blob/main/LICENSE). Current maintainers: [@xiadengma](https://github.com/xiadengma) (Open VSX publisher).

## License

MIT License
