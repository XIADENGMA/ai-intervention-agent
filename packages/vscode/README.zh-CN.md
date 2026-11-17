# AI Intervention Agent（VS Code 插件）

[English](https://github.com/XIADENGMA/ai-intervention-agent/blob/main/packages/vscode/README.md) | 简体中文

该 VS Code 插件在侧边栏内嵌 AI Intervention Agent 交互面板，便于在编辑器内完成 `interactive_feedback` 等流程。

## 功能特性

- 在 Activity Bar 提供侧边栏入口
- 多任务与多标签切换
- 面板内倒计时圆环
- 跟随 VS Code 明暗主题
- 服务端请求带重试与错误处理

## 环境要求

- VS Code `>= 1.105.0`
- 可访问的 AI Intervention Agent 服务端（默认 `http://localhost:8080`）

## 安装

> Open VSX 扩展页：`https://open-vsx.org/extension/xiadengma/ai-intervention-agent`
>
> 插件只发布在 Open VSX。以 Open VSX 为扩展库的编辑器（Cursor、VSCodium、Windsurf 等）可在扩展视图中按名称安装。微软 VS Code 不搜索 Open VSX：请从 Open VSX 或 [GitHub Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) 下载 `.vsix`，再按方式一安装。

### 方式一：安装 VSIX（推荐离线/内网环境）

1. 生成或下载 `.vsix`
2. VS Code → `Ctrl+Shift+P` → 选择 **Extensions: Install from VSIX...**

### 方式二：从源码调试/开发（monorepo）

1. 打开仓库根目录
2. 安装依赖：

```bash
npm install
```

3. 在 VS Code 中按 `F5` 启动 Extension Development Host

## 配置

- `ai-intervention-agent.serverUrl`：服务端地址（默认 `http://localhost:8080`）
- `ai-intervention-agent.logLevel`：日志级别（默认 `info`；Output → AI Intervention Agent）
- `ai-intervention-agent.i18n.pseudoLocale` _（实验性）_：开启后用 pseudo-localised 文案渲染 webview，用于排查硬编码字符串、布局溢出与 Unicode 问题。默认 `false`。
- `ai-intervention-agent.webview.retainContextWhenHidden` _（诊断用）_：隐藏侧边栏时仍保留 webview。日常请关闭：面板用 `getState`/`setState` 保存文字与勾选，扩展保存附加图片；保留 webview 占用更多内存。默认 `false`。

> 面板 **设置** 页的 **通知** 部分有总开关（**启用通知**）、**macOS 原生通知**（仅 macOS 宿主）和 Bark；浏览器与声音在 Web UI 设置页配置，系统通知用 `config.toml` 中的 `system_enabled`。均保存在服务端 `config.toml`，不在 VS Code `settings.json`。Bark 有 **推送选项** 折叠区（提醒级别、铃声、分组、图片、Markdown、历史与撤回）；Web UI 设置页有同样折叠区。

> 同一页的 **反馈** 部分有倒计时、无人回答时 AI 读到的文字，以及追加到每次回答末尾的文字。其下有 **后续提示语**（模式及第 2、3 轮及之后各轮的句子）和 **按任务类型换后缀**（每条含循环阶段、标签页名称与后缀）。每行可上移、下移或删除，列表自动保存。Web UI 设置页有同样折叠区；键说明见配置指南。

> **新请求如何提醒。** **启用通知** 为总开关：关闭时不发任何提醒。开启时，每个新请求弹出 VS Code 右下角提示。在 macOS 上同时开启 **macOS 原生通知** 时，以系统横幅提醒，编辑器仅保留安静的状态栏消息。横幅发送失败（脚本错误、超时或被系统隐藏）时仍会补发提示。非 macOS 的宿主（例如 Linux 或 Windows 远程机）始终用提示，且不显示 **macOS 原生通知**。**测试通知** 走同一路径。**启用通知** 关闭时，下方选项变暗但仍可编辑。

> **哪些窗口会提醒，何时提醒。** VS Code 只在有东西要用到它时才会在窗口里启动扩展：该窗口里第一次显示 **AI Intervention Agent** 视图，或其中一个命令运行时（**AI Intervention Agent: 打开面板**、**AI Intervention Agent: 打开配置（serverUrl）**）。在此之前，该窗口不会提醒新请求；Web UI 的浏览器与声音通知、系统通知和 Bark 不受影响。每个已启动扩展的窗口会各自提醒，所以开着多个窗口就会有多条提示（开启 **macOS 原生通知** 时还会有多条横幅）；在任何一个窗口里回答即可。横幅提醒时若窗口不在前台，30 秒内回到该窗口，面板会自动打开。

## AppleScript executor（仅 macOS）· 安全模型

内置 `applescript-executor.ts` 仅服务 macOS 原生通知。它**不是**让用户运行任意 AppleScript 的命令，命令面板没有把用户输入交给 `osascript` 的入口。约束如下：

- 非 `darwin` 返回 `PLATFORM_NOT_SUPPORTED`（`process.platform !== 'darwin'`）。
- 使用绝对路径调用 `/usr/bin/osascript`，不走 `PATH`。
- 脚本经 stdin 传给 `osascript -`，不作为命令行参数。
- 硬超时默认 8 秒（超时抛 `APPLE_SCRIPT_TIMEOUT`），子进程 SIGTERM/SIGKILL 结束。
- stdout/stderr 各上限 1 MiB。
- 调试日志前经 `sanitizeForLog()` 折行并截断（默认 160 字符，`osascript` 预览 240 字符）。
- 调用点仅用常量与 `toAppleScriptStringLiteral()` 转义后的通知字段拼装脚本。

在面板 **设置** → **通知** 中关闭 macOS 原生通知即可不调用执行器。

> 该路径上的安全问题请按 [`SECURITY.zh-CN.md`](../../.github/SECURITY.zh-CN.md) 通过私有 GitHub Security Advisory 上报，勿用公开 issue。

## macOS 原生通知

- 优先用内置 `terminal-notifier`，失败时回退 `osascript display notification`。
- 内容显示任务反馈摘要（与 Bark 推送一致），不仅是任务 ID。
- 内置通知程序的横幅在 macOS 中记在 **AI Intervention Agent** 名下；点击可把编辑器（VS Code / Cursor）带到前台。`osascript` 回退会尽量把横幅归属到编辑器，否则显示默认发送方。
- 开关：侧边栏面板 → **设置** → **通知** → **macOS 原生通知**（默认开启；仅 macOS 上显示该行）。关闭后新请求改用 VS Code 提示（见上）。

### macOS 通知展示方式设置

横幅或仅通知中心由 **系统设置** 控制，非插件可调：

1. 打开 **系统设置** → **通知**
2. 在应用列表中找到 **AI Intervention Agent**（内置通知程序）。若横幅来自 `osascript` 回退，则找宿主编辑器（如 **Cursor** 或 **Visual Studio Code**）。
3. 通知类型选 **横幅**（勿选“无”或仅“通知中心”）
4. 确认 **允许通知** 与 **播放通知声音** 已开启

> 若只在通知中心出现、无横幅，多为第 3 步设成了“通知中心”。

## 生成 VSIX（.vsix）

在仓库根目录执行：

```bash
npm run vscode:package
```

生成的 `.vsix` 位于 `packages/vscode/`。

> `.vsix` 为构建产物（已 gitignore）。频繁运行 `vscode:package` / `vscode:check` 后若要清理本地文件，可执行：
>
> ```bash
> rm -f packages/vscode/*.vsix
> ```

## 开发与测试

在仓库根目录执行：

```bash
npm run vscode:lint
npm run vscode:test
```

## 排错

- **看不到请求**：
  - 确认服务端可访问（默认 8080 或你的 `serverUrl`）
  - VS Code → Help → Toggle Developer Tools 查看控制台

## 更新日志

- **VS Code 插件专属**（Open VSX）：[`CHANGELOG.md`](CHANGELOG.md)
- **全仓库**（服务端 / Web UI / 文档）：[GitHub `CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/CHANGELOG.md)

## 项目地址

- [`XIADENGMA/ai-intervention-agent`](https://github.com/XIADENGMA/ai-intervention-agent)
