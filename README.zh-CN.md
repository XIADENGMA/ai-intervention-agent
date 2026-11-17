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
    <a href="https://pypi.org/project/ai-intervention-agent/">
      <img src="https://img.shields.io/pypi/v/ai-intervention-agent?style=flat-square&logo=pypi&logoColor=white&label=PyPI" alt="PyPI" />
    </a>
    <a href="https://github.com/xiadengma/ai-intervention-agent/releases">
      <img src="https://img.shields.io/github/v/release/xiadengma/ai-intervention-agent?style=flat-square&color=brightgreen" alt="GitHub release" />
    </a>
    <a href="https://www.python.org/downloads/">
      <img src="https://img.shields.io/badge/Python-3.11%2B-3776AB?style=flat-square&logo=python&logoColor=white" alt="Python 3.11+" />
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
    <a href="#vs-code-插件可选">VS Code 插件</a> ·
    <a href="#配置说明">配置说明</a> ·
    <a href="#文档">文档</a>
  </p>
</div>

---

AI Intervention Agent 是一个带 Web UI 的 MCP 服务。智能体运行时可调用 `interactive_feedback` 暂停，把即将执行的操作展示给你，等你回复、贴图或选选项后再继续，无需结束当前会话。

适用于智能体擅自收尾、需求不清时猜错分支、或工具失败后不再询问等情况。支持 `Cursor`、`VS Code`、`Claude Code`、`Augment`、`Windsurf`、`Trae` 等 MCP 客户端。

## 快速开始

在你的 AI 工具中通过 `uvx` 启动 MCP 服务（自动安装并运行最新版本）：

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
<summary>备选：使用 pip 安装</summary>

先手动安装该包（需要 Python 3.11 及以上；请记得定期执行 `pip install --upgrade ai-intervention-agent` 获取更新）：

```bash
pip install ai-intervention-agent
```

然后在 AI 工具中配置已安装的入口：

```json
{
  "mcpServers": {
    "ai-intervention-agent": {
      "command": "ai-intervention-agent",
      "args": [],
      "timeout": 600,
      "autoApprove": ["interactive_feedback"]
    }
  }
}
```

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
> `interactive_feedback` 是长时间运行的工具，部分客户端有硬超时限制。为了尽量保持会话不断开，Web UI 提供倒计时与自动重调（`feedback.frontend_countdown`，默认 `240` 秒，范围 `0` 或 `[10, 3600]`）。默认值低于常见的 300 秒硬超时。

## 界面截图

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/desktop_dark_content.png">
    <img alt="桌面端 - 反馈页" src=".github/assets/desktop_light_content.png" width="600" height="795" />
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/mobile_dark_content.png">
    <img alt="移动端 - 反馈页" src=".github/assets/mobile_light_content.png" width="180" height="694" />
  </picture>
</p>

<p align="center"><sub>反馈页 · 多任务标签 · 消息内 Markdown 与代码</sub></p>

## 主要特性

- 实时介入：AI 在关键节点暂停，通过 `interactive_feedback` 等待你的指示
- Web UI：开箱即用 Markdown、代码高亮和数学公式
- 多任务标签页：每个任务有独立倒计时和草稿自动保存。归零时提交你输入的文本和贴的图片；勾选和 AI 推荐不一样时，连同勾选一起提交。你没动过的推荐项不会被当成你的回答
- 输入即延长（typing-hold）：正在输入时倒计时每次自动延长一分钟，不会把答案发出去；每个问题最多 30 次，不占 3 次手动延长；用完后会把已输入的内容发出（Web 页面与 VS Code 插件语义一致）
- 技能与命令选择器：在反馈输入框里输入 `/`，插入已安装的 Agent Skill 或自定义命令（兼容 Cursor、Claude Code、Codex 的目录布局，自动识别，也可用 `[feedback] skill_dirs` 指定）
- 提示词里的本地图片：在提示词里写 `![说明](图片路径)`，Web UI 与 VS Code 面板都会显示图片。只读取工作区目录和临时目录内的图片（可用 `[feedback] local_image_dirs` 调整）。点击消息里的图片可以看大图
- Agent 循环上下文：每个任务的 `header_label` 标签页名称、`feedback_placeholder` 占位提示，以及循环元数据 `loop_id`、`loop_phase`、`success_criteria`
- 提示语自动切换：连续几次超时没人回答时，AI 读到的那句话可以逐句升级或轮换（`[feedback] resubmit_followups`）；追加在回答后面的后缀可以跟随任务的 `loop_phase` 或 `header_label`（`[feedback] prompt_suffix_presets`）。两者都能在设置页和 VS Code 面板里编辑
- 通知：网页、声音、系统通知、Bark（iOS 推送，支持 Bark 的级别、铃声、分组等推送选项），可上传自定义提示音
- SSH 与局域网：支持 SSH 端口转发。默认只监听本机；把 `bind_interface` 改成非回环地址（`0.0.0.0` 或局域网地址）后，在网络支持时通过 mDNS 发布 `<host>.local` 入口
- 语言：Web UI 和 VS Code 插件提供 `en`、`zh-CN`、`zh-TW` 三种语言
- PWA、离线可用、WCAG 2.1 AA：可从浏览器安装；对比度、焦点管理和减弱动态效果由测试锁定
- 稳定安装：基于 Flask 3.x，依赖版本保守锁定，不受 2026 年初 [Starlette 1.0 breaking change](https://github.com/Minidoracat/mcp-feedback-enhanced/issues/213) 影响（该变更让若干同类项目安装后直接报错）

工具参数（`header_label`、`loop_id` 等）见 [`docs/mcp_tools.zh-CN.md`](docs/mcp_tools.zh-CN.md)。组件图见 [`docs/architecture.zh-CN.md`](docs/architecture.zh-CN.md)。

## 架构总览

每个 IDE 窗口各有一个 MCP stdio 服务，暴露 `interactive_feedback`；共享的 Flask 进程提供 Web UI 与 SSE 事件总线；任务队列驱动通知。VS Code 插件在侧边栏嵌入同一套界面。

组件图、时序流、MCP 参数表与部署说明见 [`docs/architecture.zh-CN.md`](docs/architecture.zh-CN.md) 与 [`docs/deployment.zh-CN.md`](docs/deployment.zh-CN.md)。

## VS Code 插件（可选）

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

设置 `ai-intervention-agent.serverUrl` 为 Web UI 地址（默认 `http://localhost:8080`；端口见 [`config.toml.default`](config.toml.default) 的 `web_ui.port`）。插件设置与 macOS 通知行为见 [`packages/vscode/README.zh-CN.md`](packages/vscode/README.zh-CN.md)。

## 配置说明

首次运行会以 [`config.toml.default`](config.toml.default) 为模板，在用户配置目录创建 `config.toml`：

| 操作系统 | 配置目录位置                                           |
| -------- | ------------------------------------------------------ |
| Linux    | `~/.config/ai-intervention-agent/`                     |
| macOS    | `~/Library/Application Support/ai-intervention-agent/` |
| Windows  | `%APPDATA%/ai-intervention-agent/`                     |

完整键与默认值：[`docs/configuration.zh-CN.md`](docs/configuration.zh-CN.md)。常用 `web_ui` 项可用环境变量覆盖（监听地址：`network_security.bind_interface` 或 `AI_INTERVENTION_AGENT_WEB_UI_HOST`）：

```bash
export AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0      # 监听地址，默认 127.0.0.1（只有本机）；0.0.0.0 = 所有网卡
export AI_INTERVENTION_AGENT_WEB_UI_PORT=8181         # 默认 8080，范围 [1, 65535]
export AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE=zh-CN    # auto / en / zh-CN / zh-TW
uvx ai-intervention-agent
```

CLI：`--version`、`--help`、`--print-config`（合并后的配置 JSON，敏感字段已脱敏）。iPhone + Bark：[`docs/configuration.zh-CN.md#iphone-推荐用法快捷指令--bark`](docs/configuration.zh-CN.md#iphone-推荐用法快捷指令--bark)。

## 文档

- 文档总索引：[`docs/README.zh-CN.md`](docs/README.zh-CN.md) · [`docs/README.md`](docs/README.md)
- 配置：[`docs/configuration.zh-CN.md`](docs/configuration.zh-CN.md)
- MCP 工具：[`docs/mcp_tools.zh-CN.md`](docs/mcp_tools.zh-CN.md)
- 架构：[`docs/architecture.zh-CN.md`](docs/architecture.zh-CN.md)
- 部署：[`docs/deployment.zh-CN.md`](docs/deployment.zh-CN.md)
- 故障排查：[`docs/troubleshooting.zh-CN.md`](docs/troubleshooting.zh-CN.md)
- 性能：[`docs/performance.zh-CN.md`](docs/performance.zh-CN.md)
- API 文档：[`docs/api.zh-CN/index.md`](docs/api.zh-CN/index.md)
- 发布说明：[`CHANGELOG.md`](CHANGELOG.md)；VS Code 插件（Open VSX 页面）的发布说明在 [`packages/vscode/CHANGELOG.md`](packages/vscode/CHANGELOG.md)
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

AIIA 在光谱中的位置：AIIA 在运维上做得最深。Web UI 与 VS Code 插件共用同一个后端；可观测性由 `/api/system/metrics` Prometheus 端点和[参考 Grafana 仪表盘](docs/observability/README.zh-CN.md)提供。Web UI 提供三种界面语言，文档提供中英两种。项目坚持不变量测试（21,000+ 测试和 3,600+ subtests），发布流水线有 4 个 job。只想要最轻量的即插即用，选 poliva 的 fork；想要桌面应用，选 mcp-feedback-enhanced；想要语音输入或多 tab 界面，看 Relay 或 Node.js 版本。

功能缺口（欢迎贡献）：语音转文字输入、原生置顶窗口、Cursor 用量监控、多 tab 会话合并界面。

> 上面的 stars 是粗略快照（最近核对：2026-10），请以各上游为准。欢迎通过 PR 补充其他同类项目。

## 致谢

`interactive_feedback` 工具形态源自 [`noopstudios/interactive-feedback-mcp`](https://github.com/noopstudios/interactive-feedback-mcp) 与 [`poliva/interactive-feedback-mcp`](https://github.com/poliva/interactive-feedback-mcp)。版权声明见 [`LICENSE`](LICENSE)。当前维护者：[@xiadengma](https://github.com/xiadengma)（PyPI / Open VSX 发布者）。

## 开源协议

MIT 许可证
