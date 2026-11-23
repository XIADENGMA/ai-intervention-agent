# AI Intervention Agent（VS Code 扩展）

[English](https://github.com/XIADENGMA/ai-intervention-agent/blob/main/packages/vscode/README.md) | 简体中文

这个扩展在 VS Code 侧边栏里显示 AI 智能体的提问，让你不离开编辑器就能回答。它需要一个正在运行的 AI Intervention Agent 服务。

## 功能特性

- 在活动栏提供侧边栏入口
- 每条提问一个标签页，可以同时等待多条提问
- 倒计时圆环和自动回复，AI 不会一直干等
- 通知：VS Code 通知、macOS 横幅，以及发到手机的 Bark 推送
- 跟随 VS Code 的明暗主题
- 连不上服务时自动重试，并给出清楚的提示

## 环境要求

- VS Code `>= 1.105.0`
- 可访问的 AI Intervention Agent 服务端（默认 `http://localhost:8080`）

## 安装

> Open VSX 扩展页：`https://open-vsx.org/extension/xiadengma/ai-intervention-agent`
>
> 扩展只发布在 Open VSX。以 Open VSX 为扩展库的编辑器（Cursor、VSCodium、Windsurf 等）可在扩展视图中按名称安装。微软 VS Code 不搜索 Open VSX：请从 Open VSX 或 [GitHub Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) 下载 `.vsix`，再按方式一安装。

### 方式一：安装 VSIX（推荐离线/内网环境）

1. 生成或下载 `.vsix`
2. VS Code → `Ctrl+Shift+P`（macOS 是 `Cmd+Shift+P`）→ 选择 **Extensions: Install from VSIX...**

### 方式二：从源码调试/开发（monorepo）

1. 在仓库根目录安装依赖并编译扩展：

```bash
npm install
npm -w ai-intervention-agent run compile    # 生成 dist/extension.js
```

2. 在 VS Code 中打开 `packages/vscode` 目录（扩展根目录，不是仓库根目录）
3. 按 `F5` 启动 Extension Development Host。仓库里没有 `launch.json`：VS Code 询问环境时，选 **VS Code Extension Development**

## 配置

- `ai-intervention-agent.serverUrl`：服务端地址（默认 `http://localhost:8080`）。请用本机的地址：监听局域网地址的 Web UI 会要 token，而扩展发不了 token。别的电脑上的 Web UI 请用 SSH 隧道。
- `ai-intervention-agent.logLevel`：日志级别（默认 `info`；Output → AI Intervention Agent）
- `ai-intervention-agent.i18n.pseudoLocale` _（实验性）_：开启后用伪本地化文案（如 `[!! Šé·ŧŧ·íñ·ğš· !!]`）渲染 webview，便于看出硬编码字符串、拼接 bug 和布局溢出。仅限开发者，日常使用请保持关闭。改动后需重新加载窗口。默认 `false`。
- `ai-intervention-agent.webview.retainContextWhenHidden` _（诊断用）_：隐藏侧边栏时仍保留 webview。日常请关闭：面板用 `getState`/`setState` 保存文字与勾选，扩展保存附加图片；保留 webview 占用更多内存。改动后需重新加载窗口。默认 `false`。

> 面板 **设置** 页的 **通知** 部分有总开关（**接收通知**）、**macOS 通知横幅**（仅 macOS 宿主）和 Bark。浏览器和声音通知在 Web UI 设置页里设置；系统通知用 `config.toml` 中的 `system_enabled`。这些设置都保存在服务端的 `config.toml`，不在 VS Code 的 `settings.json`。Bark 有 **更多选项** 折叠区，里面是服务器地址、点击推送后的动作、提醒级别、铃声、分组、图片、Markdown、历史和撤回；Web UI 设置页有同样的折叠区。

> 同一页的 **回复** 部分有自动回复的倒计时、没人回答时 AI 读到的内容，以及加在每条回复末尾的附加语。下面有 **第 2 次起换一种说法**（一个模式，加上第 2 次及之后每次自动回复的句子）和 **特定提问换一种附加语**（每条规则包含任务阶段、标签名和附加语）。每一行都可以上移、下移或删除，列表自动保存。Web UI 设置页有同样的折叠区；配置项见配置指南。

> **新提问如何提醒。** **接收通知** 是总开关：关闭时不发任何提醒。开启时，每条新提问都会在 VS Code 右下角弹出通知。在 macOS 上打开 **macOS 通知横幅** 时，改用 macOS 横幅，编辑器里只留一条安静的状态栏消息。横幅发送失败（脚本出错、超时，或被系统隐藏）时，仍会弹出 VS Code 通知。非 macOS 的宿主（例如 Linux 或 Windows 远程机）始终用 VS Code 通知，也不显示 **macOS 通知横幅**。**测试通知** 走同样的路径。**接收通知** 关闭时，下面的选项会变暗，但仍可编辑。

> **哪些窗口会提醒，何时提醒。** VS Code 只在有东西要用到它时才会在窗口里启动扩展：该窗口里第一次显示 **AI Intervention Agent** 视图，或其中一个命令运行时（**AI Intervention Agent: 打开面板**、**AI Intervention Agent: 设置服务地址**）。在此之前，该窗口不会提醒新提问；Web UI 的浏览器与声音通知、系统通知和 Bark 不受影响。每个已启动扩展的窗口会各自提醒，所以开着多个窗口就会有多条通知（打开 **macOS 通知横幅** 时还会有多条横幅）；在任何一个窗口里回答即可。横幅提醒时若窗口不在前台，30 秒内回到该窗口，面板会自动打开。

## AppleScript executor（仅 macOS）· 安全模型

内置 `applescript-executor.ts` 仅服务 macOS 通知横幅。它**不是**让用户运行任意 AppleScript 的命令，命令面板没有把用户输入交给 `osascript` 的入口。约束如下：

- 非 `darwin` 返回 `PLATFORM_NOT_SUPPORTED`（`process.platform !== 'darwin'`）。
- 使用绝对路径调用 `/usr/bin/osascript`，不走 `PATH`。
- 脚本经 stdin 传给 `osascript -`，不作为命令行参数。
- 硬超时默认 8 秒（超时抛 `APPLE_SCRIPT_TIMEOUT`），子进程 SIGTERM/SIGKILL 结束。
- stdout/stderr 各上限 1 MiB。
- 调试日志前经 `sanitizeForLog()` 折行并截断（默认 160 字符，`osascript` 预览 240 字符）。
- 调用点仅用常量与 `toAppleScriptStringLiteral()` 转义后的通知字段拼装脚本。

在面板 **设置** → **通知** 中关闭 **macOS 通知横幅** 即可不调用执行器。

> 该路径上的安全问题请按 [`SECURITY.zh-CN.md`](../../.github/SECURITY.zh-CN.md) 通过私有 GitHub Security Advisory 上报，勿用公开 issue。

## macOS 通知横幅

- 优先用内置 `terminal-notifier`，失败时回退 `osascript display notification`。
- 每条横幅显示提问的简短摘要（与 Bark 推送一致），不只是 ID。
- 内置通知程序的横幅在 macOS 中记在 **AI Intervention Agent** 名下；点击可把编辑器（VS Code / Cursor）带到前台。`osascript` 回退会尽量把横幅归属到编辑器，否则显示默认发送方。
- 开关：侧边栏面板 → **设置** → **通知** → **macOS 通知横幅**（默认开启；只有 macOS 上才显示这一行）。关闭后，新提问改用 VS Code 通知（见上）。

### macOS 通知展示方式设置

横幅或仅通知中心由 **系统设置** 控制，非扩展可调：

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

如果面板里看不到提问：

- 确认服务端可访问（默认 8080，或你的 `serverUrl`）。
- 打开**输出**面板，选择 **AI Intervention Agent**，查看扩展日志。
- 运行 **Developer: Open Webview Developer Tools**，在控制台里看有没有报错。

[排错指南](https://github.com/XIADENGMA/ai-intervention-agent/blob/main/docs/troubleshooting.zh-CN.md)里有面板空白（第 2 节）、提问迟迟不到（第 3 节），以及服务端、面板和通知的其他问题。

## 更新日志

- **VS Code 扩展专属**（Open VSX）：[`CHANGELOG.md`](CHANGELOG.md)
- **全仓库**（服务端 / Web UI / 文档）：[GitHub `CHANGELOG.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/CHANGELOG.md)

## 项目地址

- [`XIADENGMA/ai-intervention-agent`](https://github.com/XIADENGMA/ai-intervention-agent)
