# AI Intervention Agent（VS Code 插件）

[English](https://github.com/XIADENGMA/ai-intervention-agent/blob/main/packages/vscode/README.md) | 简体中文

该 VS Code 插件用于在侧边栏内嵌 AI Intervention Agent 的交互面板，便于在编辑器内完成 `interactive_feedback` 等交互流程。

## 功能特性

- **侧边栏集成**：在 VS Code Activity Bar 中提供面板入口
- **多任务/多标签**：支持多个任务的切换与展示
- **倒计时展示**：可视化圆环进度
- **主题自适应**：跟随 VS Code 明暗主题
- **稳定性**：内置重试与错误处理

## 环境要求

- VS Code `>= 1.105.0`
- 本地可访问的 AI Intervention Agent 服务端（默认 `http://localhost:8080`）

## 安装

> Open VSX 扩展页：`https://open-vsx.org/extension/xiadengma/ai-intervention-agent`
>
> 插件只发布在 Open VSX。以 Open VSX 为扩展库的编辑器（Cursor、VSCodium、Windsurf 等基于 VS Code 的编辑器）
> 可以在扩展视图里直接按名字搜到。微软的 VS Code 不搜索 Open VSX：请从 Open VSX 页面或
> [GitHub Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) 下载 `.vsix`，再按方式一安装。

### 方式一：安装 VSIX（推荐离线/内网环境）

1. 生成或下载 `.vsix`
2. VS Code → `Ctrl+Shift+P` → 选择 **Extensions: Install from VSIX...**

### 方式二：从源码调试/开发（monorepo）

1. 打开主仓库根目录（本仓库）
2. 安装依赖：

```bash
npm install
```

3. 在 VS Code 中按 `F5` 启动 Extension Development Host 调试

## 配置

- `ai-intervention-agent.serverUrl`：服务端地址（默认 `http://localhost:8080`）
- `ai-intervention-agent.logLevel`：日志级别（默认 `info`；查看位置：Output → AI Intervention Agent）
- `ai-intervention-agent.i18n.pseudoLocale` _（实验性）_：开启后用 pseudo-localised 文案替换当前 UI 语言包；用于在不切英文环境的前提下排查硬编码字符串、布局溢出与 Unicode 渲染问题。默认 `false`。
- `ai-intervention-agent.webview.retainContextWhenHidden` _（诊断用）_：侧边栏 webview 隐藏时也保留。日常使用保持关闭：面板用 `getState`/`setState` 保存文字和勾选，附加的图片由扩展保存，保留 webview 会多占内存。默认 `false`。

> 面板 **设置** 页的 **通知** 部分有总开关（**启用通知**）、**macOS 原生通知**（只在 macOS 宿主上显示）和 Bark；浏览器和声音通知在 Web UI 的设置页里设置，系统通知用 `config.toml` 里的 `system_enabled`。它们都保存在服务端 `config.toml`，不放在 VS Code 的 `settings.json` 里。Bark 有一个名为 **推送选项** 的折叠区，可设置提醒级别、铃声、分组、图片、Markdown、历史记录和推送的撤回；Web UI 的设置页里有同样的折叠区。

> 同一个设置页的 **反馈** 部分有倒计时、没人回答时 AI 读到的话，以及追加到每次回答末尾的文字。它们下面有两个折叠区：**后续提示语**（一个模式，加上第 2 轮、第 3 轮和之后各轮要说的句子）和 **按任务类型换后缀**（一组规则，每条有循环阶段、标签页名称和后缀）。每一行有自己的上移、下移和删除按钮，列表会自动保存。Web UI 的设置页里有同样的折叠区；这些键的说明见配置指南。

> **新请求怎么提醒你。** **启用通知** 是总开关：关闭时什么提醒都不会发出。开启时，每个新请求都会弹出一条普通的 VS Code 通知（右下角的提示）；如果同时开启了 **macOS 原生通知**，并且扩展运行在 macOS 上，则以 macOS 横幅作为提醒，编辑器里只保留安静的状态栏消息，不再弹提示；扩展发不出横幅时（脚本出错或超时），仍会补发右下角的提示（被 macOS 自己隐藏的横幅，见下文的系统设置，在扩展看来是发出去了的）。远程或非 macOS 的宿主发不出横幅，所以那里总是用右下角的提示，面板里也不会显示 **macOS 原生通知** 这一行。面板里的 **测试通知** 按钮走的就是这条路径。**启用通知** 关闭时，它下面的选项会变暗，但仍可编辑，所以可以先把 Bark 配好。

> **哪些窗口会提醒，何时提醒。** VS Code 只在有东西要用到它时，才会在窗口里启动扩展：该窗口里第一次显示 **AI Intervention Agent** 视图时，或者其中一个命令运行时（**AI Intervention Agent: 打开面板**、**AI Intervention Agent: 打开配置（serverUrl）**）。在此之前，这个窗口不会提醒任何事；不经过扩展的渠道（Web UI 页面的浏览器通知和声音、系统通知、Bark）不受影响。每个已经启动扩展的窗口都会各自提醒新请求，所以开着多个窗口时，每个窗口都会弹出一条提示；开启 **macOS 原生通知** 时，每个窗口也都会发一条横幅；在其中任何一个窗口里回答即可。窗口不在最前时，如果请求是用横幅提醒的，那么在 30 秒内回到该窗口，面板会自动打开。

## AppleScript executor（仅 macOS）· 安全模型

插件内置一个 AppleScript 执行器（`applescript-executor.ts`），仅服务于 macOS 原生通知。它**不是**面向用户的"任意运行 AppleScript"命令——命令面板里没有把用户输入交给 `osascript` 的入口。约束如下：

- **平台校验**：非 `darwin` 一律 `PLATFORM_NOT_SUPPORTED`（`process.platform !== 'darwin'`）。
- **绝对路径**：调用 `/usr/bin/osascript`，不走 `PATH` 查找，免疫 PATH poisoning。
- **stdin 传脚本**：脚本体通过 stdin 传给 `osascript -`，不作为命令行参数，杜绝 shell quoting 漏洞。
- **硬超时**：默认 8 秒（超时抛 `APPLE_SCRIPT_TIMEOUT`），子进程通过 SIGTERM/SIGKILL 终止。
- **输出上限**：stdout / stderr 各 1 MiB 缓冲。
- **日志脱敏**：`sanitizeForLog()` 折行 + 默认截断至 160 字符（`osascript` 的 stdout 预览为 240 字符）后才允许进入 debug 日志。
- **不接受用户脚本**：仅有的调用点用常量 + `toAppleScriptStringLiteral()` 转义后的通知字段拼装脚本。

若想完全关闭这条路径，在面板 **设置** 页的通知部分关掉 macOS 原生通知，执行器就不会被触发。

> 在这条路径里发现安全问题？请按仓库
> [`SECURITY.zh-CN.md`](../../.github/SECURITY.zh-CN.md) 流程上报；走私有 GitHub
> Security Advisory，不要在公开 issue 里披露。

## macOS 原生通知

- macOS 原生通知优先通过内置的 `terminal-notifier` 发送，失败时回退为 `osascript display notification`。
- 通知内容将显示任务的**反馈内容摘要**（与 Bark 推送一致），而非仅显示任务 ID。
- 内置通知程序发出的横幅，在 macOS 里记在 **AI Intervention Agent**（通知程序自己的名字）名下；点击横幅会把编辑器（VS Code / Cursor 等）切到前台。通知程序无法运行时，`osascript` 回退会尝试把横幅归属到编辑器，这一步属于尽力而为：不支持时横幅显示为默认发送方。
- 如需开关：侧边栏面板 → **设置** → **通知** → **macOS 原生通知**（默认开启；只有扩展运行在 macOS 上时才显示这一行）。关闭后，新请求改由 VS Code 通知提醒（见上）。

### macOS 通知展示方式设置

macOS 通知的展示方式（横幅 / 仅通知中心）由**系统设置**控制，非插件可调：

1. 打开 **系统设置** → **通知**
2. 在应用列表中找到 **AI Intervention Agent**（扩展内置的通知程序）。如果横幅来自 `osascript` 回退，就找宿主编辑器（如 **Cursor** 或 **Visual Studio Code**）。
3. 将“通知类型”设置为 **横幅**（而非“无”或仅“通知中心”）
4. 确认 **允许通知** 已开启，且 **播放通知声音** 已勾选

> 提示：若通知仅出现在通知中心但未弹出横幅，通常是因为上述第 3 步设置为了“通知中心”。

## 生成 VSIX（.vsix）

在仓库根目录执行：

```bash
npm run vscode:package
```

生成的 `.vsix` 文件会出现在 `packages/vscode/` 目录下。

> 说明：`.vsix` 属于构建产物（已在仓库 `.gitignore` 中忽略）。如果你频繁运行 `vscode:package` / `vscode:check`，想清理本地残留文件，可执行：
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
  - 确认服务端可访问（默认端口 8080 或按你的 `serverUrl` 设置）
  - VS Code → Help → Toggle Developer Tools 查看控制台错误

## 更新日志

- **VS Code 插件专属**（Open VSX 精选版）：[`CHANGELOG.md`](CHANGELOG.md)
- **全仓库**（含服务端 / Web UI / 文档）：[GitHub `CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/CHANGELOG.md)

## 项目地址

- 主仓库：[`XIADENGMA/ai-intervention-agent`](https://github.com/XIADENGMA/ai-intervention-agent)
