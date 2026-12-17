<div align="center">
  <a href="https://github.com/xiadengma/ai-intervention-agent">
    <img src="src/ai_intervention_agent/icons/icon.svg" width="140" height="140" alt="AI Intervention Agent" />
  </a>

  <h2>AI Intervention Agent</h2>

  <p><strong>给 MCP 智能体加上“实时人工介入”：暂停、纠偏、继续。</strong></p>

  <p>
    <a href="./README.md"><img alt="English" height="40" src="https://img.shields.io/badge/English-CDCFD4" /></a>&nbsp;
    <a href="./README.zh-CN.md"><img alt="简体中文" height="40" src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-BCDCF7" /></a>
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
    <a href="#快速开始">快速开始</a> ·
    <a href="#界面截图">界面截图</a> ·
    <a href="#主要特性">主要特性</a> ·
    <a href="#架构总览">架构总览</a> ·
    <a href="#vs-code-扩展可选">VS Code 扩展</a> ·
    <a href="#配置说明">配置说明</a> ·
    <a href="#文档">文档</a>
  </p>
</div>

---

AI Intervention Agent 是一个带 Web UI 的 MCP 服务。AI 智能体需要你拿主意时，会调用 `interactive_feedback`：提问显示在网页或 VS Code 侧边栏里，智能体等你回复、贴图或选选项后再继续。你始终掌握方向，智能体不会自己猜，也不会擅自收尾。

适用于智能体擅自收尾、需求不清时猜错分支，或工具失败后不再询问的情况。支持 `Cursor`、`VS Code`、`Claude Code`、`Augment`、`Windsurf`、`Trae` 等 MCP 客户端。

## 快速开始

用 `uvx` 把你的 AI 工具指向这个 MCP 服务。它会下载适合你所在平台的预构建程序并运行。这个程序是单个原生可执行文件，运行时不需要 Python 和 Node.js：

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

[<img src="https://img.shields.io/badge/Install%20Server-Cursor-black?style=flat-square" alt="一键添加至 Cursor">](https://cursor.com/en/install-mcp?name=ai-intervention-agent&config=eyJjb21tYW5kIjoidXZ4IiwiYXJncyI6WyJhaS1pbnRlcnZlbnRpb24tYWdlbnQiXSwidGltZW91dCI6NjAwLCJhdXRvQXBwcm92ZSI6WyJpbnRlcmFjdGl2ZV9mZWVkYmFjayJdfQ%3D%3D)
[<img src="https://img.shields.io/badge/Install%20Server-VS%20Code-0098FF?style=flat-square" alt="一键添加至 VS Code">](https://vscode.dev/redirect?url=vscode%3Amcp%2Finstall%3F%257B%2522name%2522%253A%2522ai-intervention-agent%2522%252C%2522command%2522%253A%2522uvx%2522%252C%2522args%2522%253A%255B%2522ai-intervention-agent%2522%255D%252C%2522timeout%2522%253A600%252C%2522autoApprove%2522%253A%255B%2522interactive_feedback%2522%255D%257D)

`uvx ai-intervention-agent --version` 会打印正在运行的版本。

> [!IMPORTANT]
> 2.0 版为五个平台提供 wheel：Linux x86_64 和 aarch64（glibc 2.28 及以上）、macOS arm64 和 x86_64、Windows x86_64。没有源码分发包（sdist）。在其他平台上（使用 musl libc 的 Linux 如 Alpine、Windows on ARM64、FreeBSD，或 glibc 低于 2.28 的 Linux），`uvx` 和 `pip` 会不报错地跳过新版本。Python 为 3.11 及以上时，它们改为安装更早的 Python 版本 1.9.2，所以这些平台上版本号不会变。Python 更旧时，它们会报错退出，什么也不会安装。这类平台请从源码构建（见下文）。

把下面的提示词追加到智能体规则，让智能体通过 `interactive_feedback` 询问你，而不是自行结束任务。

<details>
<summary>提示词（可复制）</summary>

```text
- 只能通过 MCP `ai-intervention-agent` 对我进行询问，禁止直接询问或结束任务询问
- 如果调用工具发生错误，需要坚持再次使用 `ai-intervention-agent` 询问，而不是自作主张，直到工具调用成功

ai-intervention-agent 工具使用细节：

- 需求不明确时使用 `ai-intervention-agent` 询问澄清，提供预定义选项
- 在有多个方案的时候，需要使用 `ai-intervention-agent` 询问，而不是自作主张
- 在有方案/策略需要更新时，需要使用 `ai-intervention-agent` 询问，而不是自作主张
- 即将完成请求前必须调用 `ai-intervention-agent` 请求反馈
- 在没有明确通过使用 `ai-intervention-agent` 询问并得到可以完成任务/结束时，禁止主动结束对话/请求
```

</details>

<details>
<summary>备选：从源码构建</summary>

没有 wheel 的平台，或想运行自己构建的版本时用这种方式。构建需要 Rust 1.90 及以上（[rustup](https://rustup.rs)）。`rust-toolchain.toml` 固定了测过的版本 1.100.1，并带上 `wasm32-unknown-unknown` 目标。页面是 WebAssembly 构建产物，所以 `cargo xtask build-ui` 还需要 `wasm32-unknown-unknown` 目标、`wasm-bindgen-cli` 0.2.130（`Cargo.lock` 锁定的版本），以及 [Binaryen](https://github.com/WebAssembly/binaryen) 的 `wasm-opt`：

```bash
brew install binaryen   # 或你系统里的 Binaryen 包
git clone https://github.com/xiadengma/ai-intervention-agent.git
cd ai-intervention-agent
rustup toolchain install   # 读这个目录里的 rust-toolchain.toml：Rust 1.100.1 和 wasm32 目标
cargo install wasm-bindgen-cli --version 0.2.130 --locked
cargo xtask build-ui
cargo install --locked --path crates/ai-intervention-agent
```

请在克隆出来的目录里运行 `rustup toolchain install`。在别的目录里，它装的是默认工具链，不是固定的那个版本。构建还必须用 rustup 的 `cargo` 和 `rustc`：在克隆目录里，`rustc --print sysroot` 要打印 `~/.rustup/toolchains/` 下的目录。`PATH` 里排在前面的 Homebrew 或其他来源的 `rust` 包不读 `rust-toolchain.toml`，也没有 `wasm32` 目标，此时 `cargo xtask build-ui` 会停在 “the wasm32 target is not installed”，运行 `rustup target add` 也没用。修法见[故障排查 §26](docs/troubleshooting.zh-CN.md#26-cargo-xtask-build-ui-停在-the-wasm32-target-is-not-installed)。

在 Windows 上用 MSVC 工具链构建时，TLS 背后的密码库（`aws-lc-sys`）需要 `PATH` 里有 [NASM](https://www.nasm.us/)。没装 NASM 时，在 `cargo install` 之前设置 `AWS_LC_SYS_PREBUILT_NASM=1`（PowerShell：`$env:AWS_LC_SYS_PREBUILT_NASM = "1"`；cmd：`set AWS_LC_SYS_PREBUILT_NASM=1`），这个 crate 就改用它自带的汇编对象。发布工作流给 Windows 的 wheel 设了这个变量。

`cargo install` 会把 `ai-intervention-agent` 二进制文件放进 `~/.cargo/bin`。让你的 AI 工具指向它：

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

`command` 是工具在 `PATH` 里查找的名字。如果工具找不到 `~/.cargo/bin`，请改用 `which ai-intervention-agent` 打印出的绝对路径。

> [!NOTE]
> 二进制在编译时把页面嵌进去，所以在 `cargo install` 或 `cargo build` 之前先运行 `cargo xtask build-ui`。没有页面就编出来的二进制照样能启动，API 也能用，但 `GET /` 会回 503，并用一个简短的页面告诉你去构建。

不安装、直接运行构建目录里的二进制文件：

```bash
cargo xtask build-ui
cargo build --release -p ai-intervention-agent
```

二进制文件在克隆目录里的 `target/release/ai-intervention-agent`。把它的绝对路径填进 `command`：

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

更新时拉取仓库，再运行同样的命令。

</details>

<details>
<summary>备选：让 AI 帮你完成配置</summary>

如果你的 IDE/CLI 自带 AI 智能体（Cursor、Claude Code、VS Code、Windsurf、Trae、Augment 等），直接把下面这段提示词贴进对话框，让它帮你写好配置：

```text
请帮我把 `ai-intervention-agent` MCP 服务接入当前 IDE / AI 工具：

1. 找到当前 IDE 对应的 MCP 配置文件
   （Cursor: `.cursor/mcp.json` 或 `~/.cursor/mcp.json`；
    Claude Code: `~/.claude.json`；
    VS Code: `.vscode/mcp.json`）。
2. 在 `mcpServers` 下加入这一项：
   - command: `uvx`
   - args: `["ai-intervention-agent"]`
   - timeout: 600
   - autoApprove: `["interactive_feedback"]`
   文件里的其他服务和设置原样保留。
   如果已经有 `ai-intervention-agent` 这一项，先把差异给我看，问过我再替换。
3. 打开下面的链接，把里面「提示词（可复制）」那一整段
   追加到我的智能体规则 / 系统提示词，
   让智能体始终通过 `interactive_feedback` 询问我，
   而不是自行结束任务：
   https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/README.zh-CN.md
   如果打不开这个链接，就让我把那一段贴给你。
4. 列出已加载的 MCP 服务，确认 `ai-intervention-agent` 已生效
   （需要重启或重新加载的话告诉我）。
5. 最后告诉我你改了哪些文件，以及检查的结果。
```

</details>

> [!NOTE]
> `interactive_feedback` 是长时间运行的工具，部分客户端有硬超时限制。为了尽量保持会话不断开，Web UI 有倒计时和自动回复（`feedback.frontend_countdown`，默认 `240` 秒，范围 `0` 或 `[10, 3600]`）。默认值低于常见的 300 秒硬超时。

## 界面截图

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/desktop_dark_content.png">
    <img alt="桌面端 - 提问页" src=".github/assets/desktop_light_content.png" width="600" height="795" />
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/mobile_dark_content.png">
    <img alt="移动端 - 提问页" src=".github/assets/mobile_light_content.png" width="180" height="694" />
  </picture>
</p>

<p align="center"><sub>提问页 · 每条提问一个标签 · 消息里可以用 Markdown 和代码</sub></p>

<details>
<summary>更多截图（空状态和设置页）</summary>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/desktop_dark_no_content.png">
    <img alt="桌面端 - 空状态" src=".github/assets/desktop_light_no_content.png" width="600" height="422" />
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/mobile_dark_no_content.png">
    <img alt="移动端 - 空状态" src=".github/assets/mobile_light_no_content.png" width="180" height="390" />
  </picture>
</p>

<p align="center"><sub>空状态 · 等待 AI 的下一条提问</sub></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/desktop_dark_settings.png">
    <img alt="桌面端 - 设置页" src=".github/assets/desktop_light_settings.png" width="600" height="422" />
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/mobile_dark_settings.png">
    <img alt="移动端 - 设置页" src=".github/assets/mobile_light_settings.png" width="180" height="390" />
  </picture>
</p>

<p align="center"><sub>设置页 · 通知、声音等设置</sub></p>

</details>

## 主要特性

- 实时介入：AI 通过 `interactive_feedback` 暂停，等你的指示
- 提问里支持 Markdown、代码高亮和数学公式
- 每条提问一个标签页：每个标签页有独立的倒计时，草稿自动保存。倒计时结束时，发送你输入的文字和贴的图片；勾选的选项和 AI 推荐不一样时，一并发送。你没动过的推荐项不会被当成你的回答
- 输入即延长：你正在输入时，倒计时每次自动加一分钟，不会把答案发出去；每条提问最多延长 30 次，不占用 3 次手动延长；用完后发送已输入的内容（网页和 VS Code 扩展一样）
- 技能与命令选择器：在回复框里输入 `/`，插入已安装的 Agent Skill 或自定义命令（兼容 Cursor、Claude Code、Codex 的目录布局，自动查找，也可以用 `[feedback] skill_dirs` 指定）
- 提问里的本地图片：AI 在提问里写 `![说明](图片路径)`，网页和 VS Code 面板都会显示这张图。只读取工作区目录和临时目录里的图片（用 `[feedback] local_image_dirs` 调整）。点击图片可以看大图
- AI 传来的标签页名和循环信息：`header_label` 是标签页名称，`feedback_placeholder` 是输入框提示，`loop_id`、`loop_phase`、`success_criteria` 描述当前循环
- 每次自动回复换一种说法：从第 2 次自动回复起，AI 读到的句子可以逐次升级或轮换（`[feedback] resubmit_followups`）；加在每条回复末尾的附加语可以跟着任务的 `loop_phase` 或 `header_label` 变化（`[feedback] prompt_suffix_presets`）。两者都能在设置页的 **回复** 里或 VS Code 面板里编辑
- 通知：网页通知、声音、系统通知，以及发到 iPhone 的 Bark 推送（支持级别、铃声、分组等推送选项）；还可以上传自己的提示音
- SSH 与局域网：支持 SSH 端口转发。默认只监听本机；把 `network_security.bind_interface` 改成非回环地址（`0.0.0.0` 或局域网地址）后，其他设备要出示 `network_security.api_token`，并在网络支持时通过 mDNS 发布 `<host>.local` 入口
- 三种语言：网页和 VS Code 扩展都有 `en`、`zh-CN`、`zh-TW`
- 可安装、易访问：可以从浏览器把页面安装成应用（PWA）；两种主题下的文字颜色都符合 WCAG 2.1 AA 对比度

核心功能和一条提问的流转见 [`docs/product.zh-CN.md`](docs/product.zh-CN.md)。工具参数（`header_label`、`loop_id` 等）见 [`docs/mcp_tools.zh-CN.md`](docs/mcp_tools.zh-CN.md)。组件图见 [`docs/architecture.zh-CN.md`](docs/architecture.zh-CN.md)。

## 架构总览

每个 IDE 窗口各有一个 MCP stdio 服务，暴露 `interactive_feedback`；共享的 Web UI 进程提供页面与 SSE 事件总线；任务队列驱动通知。MCP 服务用同一个二进制文件（`ai-intervention-agent web`）启动这个进程，它自己提供 HTTP 服务，前面不需要另一个 Web 服务器。VS Code 扩展在侧边栏嵌入同一套界面。

组件图、时序流、MCP 参数表与部署说明见 [`docs/architecture.zh-CN.md`](docs/architecture.zh-CN.md) 与 [`docs/deployment.zh-CN.md`](docs/deployment.zh-CN.md)。

## VS Code 扩展（可选）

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

从 [Open VSX](https://open-vsx.org/extension/xiadengma/ai-intervention-agent) 安装，或从 [GitHub Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) 下载 VSIX（微软版 VS Code 需用 VSIX：命令面板 → **Extensions: Install from VSIX...**）。

设置 `ai-intervention-agent.serverUrl` 为 Web UI 地址（默认 `http://localhost:8080`；端口见 [`config.toml.default`](config.toml.default) 的 `web_ui.port`）。扩展设置与 macOS 横幅行为见 [`packages/vscode/README.zh-CN.md`](packages/vscode/README.zh-CN.md)。

## 配置说明

首次运行会以 [`config.toml.default`](config.toml.default) 为模板，在用户配置目录创建 `config.toml`：

| 操作系统 | 配置目录位置                                                  |
| -------- | ------------------------------------------------------------- |
| Linux    | `~/.config/ai-intervention-agent/`                            |
| macOS    | `~/Library/Application Support/ai-intervention-agent/`        |
| Windows  | `%LOCALAPPDATA%\ai-intervention-agent\ai-intervention-agent\` |

完整键与默认值：[`docs/configuration.zh-CN.md`](docs/configuration.zh-CN.md)。常用项可用环境变量覆盖。监听地址覆盖 `network_security.bind_interface`；端口和推送语言覆盖 `web_ui.port` 和 `web_ui.language`：

```bash
export AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0      # 监听地址，默认 127.0.0.1（只有本机）；0.0.0.0 = 所有网卡，其他设备要出示 api_token
export AI_INTERVENTION_AGENT_WEB_UI_PORT=8181         # 默认 8080，范围 [1, 65535]
export AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE=zh-CN    # 推送标题的语言：auto / en / zh-CN / zh-TW
ai-intervention-agent
```

CLI：`--version`、`--help`、`--print-config`（合并后的配置 JSON，敏感字段已脱敏），以及只运行 Web UI 服务的子命令 `web`（见 [`docs/deployment.zh-CN.md`](docs/deployment.zh-CN.md)）。iPhone + Bark：[`docs/configuration.zh-CN.md#iphone-推荐用法快捷指令--bark`](docs/configuration.zh-CN.md#iphone-推荐用法快捷指令--bark)。

## 文档

- 文档总索引：[`docs/README.zh-CN.md`](docs/README.zh-CN.md) · [`docs/README.md`](docs/README.md)
- 产品概览：[`docs/product.zh-CN.md`](docs/product.zh-CN.md)
- 配置：[`docs/configuration.zh-CN.md`](docs/configuration.zh-CN.md)
- MCP 工具：[`docs/mcp_tools.zh-CN.md`](docs/mcp_tools.zh-CN.md)
- 架构：[`docs/architecture.zh-CN.md`](docs/architecture.zh-CN.md)
- 部署：[`docs/deployment.zh-CN.md`](docs/deployment.zh-CN.md)
- 故障排查：[`docs/troubleshooting.zh-CN.md`](docs/troubleshooting.zh-CN.md)
- 性能：[`docs/performance.zh-CN.md`](docs/performance.zh-CN.md)
- 发布说明：[`CHANGELOG.md`](CHANGELOG.md)；VS Code 扩展（Open VSX 页面）的发布说明在 [`packages/vscode/CHANGELOG.md`](packages/vscode/CHANGELOG.md)
- 贡献：[`CONTRIBUTING.zh-CN.md`](.github/CONTRIBUTING.zh-CN.md) · [`CODE_OF_CONDUCT.zh-CN.md`](.github/CODE_OF_CONDUCT.zh-CN.md) · 脚本索引 [`scripts/README.md`](scripts/README.md) · i18n 指南 [`docs/i18n.md`](docs/i18n.md)
- 支持与安全：[`SUPPORT.zh-CN.md`](.github/SUPPORT.zh-CN.md) · [`SECURITY.zh-CN.md`](.github/SECURITY.zh-CN.md)
- 发布恢复：[`docs/release-recovery.zh-CN.md`](docs/release-recovery.zh-CN.md)
- 就仓库提问：<a href="https://deepwiki.com/xiadengma/ai-intervention-agent"><img src="https://deepwiki.com/badge.svg" alt="Ask DeepWiki" valign="middle" /></a>

## 同类产品

| 项目 | Stars（约） | 定位 |
| --- | --- | --- |
| [mcp-feedback-enhanced](https://github.com/Minidoracat/mcp-feedback-enhanced)（Minidoracat） | 约 3.8k | 同类中最大。Web UI 加 Tauri 桌面应用，命令自动执行，识别 SSH Remote 和 WSL。 |
| [cunzhi](https://github.com/imhuso/cunzhi)（imhuso） | 约 1.4k | 中文项目，防止 AI 过早结束任务。 |
| [Relay](https://glama.ai/mcp/servers/andeya/ide-relay-mcp)（andeya） | 新 | 多 IDE 中继、多 tab 会话合并、原生桌面窗口、Cursor 用量监控。 |
| [interactive-feedback-mcp (Node.js)](https://github.com/wellcomemayhem-spec/interactive-feedback-mcp-nodejs) | 新 | Node.js 实现，WebSocket 实时 UI，通过 OpenAI Whisper 做语音转文字。 |
| [interactive-feedback-mcp](https://github.com/junanchn/interactive-feedback-mcp)（junanchn） | 约 30 | Win32 原生置顶窗口、自动回复规则。 |
| [interactive-feedback-mcp](https://github.com/poliva/interactive-feedback-mcp)（poliva） | 约 310 | 直系上游 fork（见致谢）。最精简的 Python MCP，只有一个反馈对话框。 |
| [interactive-feedback-mcp](https://github.com/Pursue-LLL/interactive-feedback-mcp)（Pursue-LLL） | 约 30 | 体量更小的独立 fork，依赖最少。 |

AIIA 的定位：运维做得很深。Web UI 与 VS Code 扩展共用同一个后端；可观测性由 `/api/system/metrics` Prometheus 端点和[参考 Grafana 仪表盘](docs/observability/README.zh-CN.md)提供。Web UI 提供三种界面语言，文档提供中英两种。项目用录制好的场景固定行为，`cargo xtask contract verify` 会把它们对着二进制文件重放。只想要最轻量的即插即用，选 poliva 的 fork；想要桌面应用，选 mcp-feedback-enhanced；想要语音输入或多 tab 界面，看 Relay 或 Node.js 版本。

功能缺口（欢迎贡献）：语音转文字输入、原生置顶窗口、Cursor 用量监控、多 tab 会话合并界面。

> 上面的 stars 是粗略快照（最近核对：2026-10），请以各上游为准。欢迎通过 PR 补充其他同类项目。

## 致谢

`interactive_feedback` 工具形态源自 [`noopstudios/interactive-feedback-mcp`](https://github.com/noopstudios/interactive-feedback-mcp) 与 [`poliva/interactive-feedback-mcp`](https://github.com/poliva/interactive-feedback-mcp)。版权声明见 [`LICENSE`](LICENSE)。当前维护者：[@xiadengma](https://github.com/xiadengma)（Open VSX 发布者）。

## 开源协议

MIT 许可证
