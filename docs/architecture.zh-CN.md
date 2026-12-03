# 架构

> English version: [`architecture.md`](architecture.md)

说明 AI Intervention Agent（AIIA）的 MCP 主机、Web UI、队列、持久化与
SSE 如何配合。集成新客户端或排查跨组件问题时查这一页。

## 架构总览

```mermaid
graph LR
    subgraph Clients["客户端 (任何 MCP 主机)"]
        A1[LLM Agent<br/>Cursor / Cline / Augment]
        A2[Web 浏览器<br/>多任务面板]
        A3[VS Code 扩展<br/>侧边栏 webview]
        A4[CLI<br/>--print-config / --version]
    end

    subgraph Backend["AIIA 后端 (MCP server 进程 + Web UI 子进程)"]
        B1[MCP server<br/>stdio + interactive_feedback]
        B2[Web UI server<br/>/api/* + SSE bus]
        B3[Task queue<br/>读写锁 + 持久化]
        B4[Notification manager<br/>系统 / Bark]
        B5[Config manager<br/>TOML + 环境变量覆盖]
    end

    subgraph External["外部"]
        E1[文件系统<br/>config.toml + tasks-PORT.json]
        E2[OS<br/>系统通知]
        E3[Bark API<br/>iOS 推送]
    end

    A1 -- MCP stdio --> B1
    A2 -- HTTP + SSE --> B2
    A3 -- HTTP + SSE --> B2
    A4 -- 读取 --> B5

    B1 -- "POST /api/tasks" --> B2
    B2 -- 读 / 改 --> B3
    B3 -- task_changed 事件 --> B2
    B2 -- "广播 SSE<br/>心跳 25s" --> A2
    B2 -- 广播 SSE --> A3
    B1 -- "任务添加后<br/>发通知" --> B4
    B4 -- 系统通知 --> E2
    B4 -- POST --> E3
    B5 -- 读 / 监听 mtime --> E1
    B3 -- 变更时持久化 --> E1
```

MCP server 进程走 stdio，用 `POST /api/tasks` 添加任务。Web UI 接受任务后，由
MCP server 自己通过通知管理器发出系统通知和 Bark 推送。Web UI 页面自己弹出浏览器通知、播放声音，MCP server 不发这两样。Web UI 子进程是同一个二进制文件，以 `ai-intervention-agent web` 启动。它持有
`TaskQueue`（`crates/ai-intervention-agent/src/tasks/queue.rs`，读写锁），并提供 HTTP 与 SSE（`/api/events`：
`task_changed`、`config_changed`、`log_level_changed` 和 `oversize_drop`，安静 25 s 就发一条
`heartbeat`）。变更写入配置目录里 `config.toml` 旁边的 `tasks-<port>.json`
（每个 Web UI 端口一个文件）；配置在 `config.toml`，可用环境变量覆盖。

HTTP 侧用 `network_security.allowed_networks`、`blocked_ips` 与写请求的
同源规则（见 [`configuration.zh-CN.md`](configuration.zh-CN.md)、
[`deployment.zh-CN.md`](deployment.zh-CN.md)）。Web UI 监听的地址不只是本机时，再加一道
令牌墙：不在本机的客户端要先出示 `network_security.api_token`，MCP 服务端用 `X-API-Token` 头
出示它（[`configuration.zh-CN.md`](configuration.zh-CN.md#令牌墙)）。MCP 服务端不监听任何端口：
只走 stdio，只提供 `interactive_feedback` 一个工具。

每个 IDE 窗口各有一个 MCP server 进程，它们共用同一个 Web UI 子进程。第一个需要它的进程把它
拉起来，并让它独立运行：在 macOS 和 Linux 上放进独立的进程组，在 Windows 上用 detached 进程。同一秒里都需要它的几个进程靠 `config.toml` 旁边的
锁文件（`.web-ui-start-<端口>.lock`）轮流启动：后到的先等，再用先到的那个起好的 Web UI。其余进程直接复用。
每个 MCP 进程都持有 Web UI 上的
一份租约（`POST /api/lease`，每 10 秒续一次，退出时用 `POST /api/lease/release` 还回去）。
没有租约时 Web UI 自己退出：一个进程退出或被杀，不会带走别的进程还在用的 Web UI，也不会留下
永远不退出的 Web UI。手动启动的 Web UI 不会自己退出。旧版本的 Web UI 没有任何任务时，会被第一个
发现它的新版本 MCP 进程停掉，由这个进程起一个自己版本的；有任务的、或在另一台电脑上的 Web UI
照常复用。见
[`troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md#1-web-ui-启动失败端口被占用)。

锁定的时序与 SSE schema：`contract/vectors/ui_wire.json` 和
`contract/vectors/sse_bus.json`，由 `cargo test --workspace` 重放。更多不变量见
[`contributor-guide-invariant-tests.zh-CN.md`](contributor-guide-invariant-tests.zh-CN.md)。
其他主题：[`README.zh-CN.md`](README.zh-CN.md)。

## Agent / Glass 模式工作流

面向长时间 agent 循环（Cursor Composer、Glass 模式、Cline、Augment、Trae）：
人类审阅者**每个任务 < 5 秒**完成决策，运行才不会被拖住。

### 单次交互流转

```mermaid
sequenceDiagram
    participant Agent as LLM Agent<br/>(Cursor / Cline)
    participant MCP as MCP server
    participant AIIA as Web UI 子进程<br/>(HTTP + SSE)
    participant UI as Web UI / VS Code
    participant Human as 人类审阅者

    Agent->>MCP: interactive_feedback(message,<br/>header_label, predefined_options, ...)
    MCP->>AIIA: POST /api/tasks
    AIIA->>UI: SSE task_changed（新任务）
    MCP->>Human: 系统通知和 Bark 推送<br/>（已启用时）
    UI->>Human: 浏览器或 VS Code 通知<br/>+ 倒计时
    Note over Human: 看标签页名称 + prompt，<br/>勾选选项或打字回复
    Human->>UI: Submit
    UI->>AIIA: POST /api/tasks/{id}/submit
    AIIA->>MCP: SSE task_changed（completed）
    MCP->>Agent: ctx.info "Received human feedback ..."
    MCP->>Agent: 返回 text + images + 已选选项
    Note over Agent: 带着人类输入<br/>继续执行
```

**每个任务只收一个答案。** 第一次提交为准。对同一任务再发
`POST /api/tasks/{id}/submit` 或 `POST /api/submit` 返回 `409`，
`"error": "task_already_answered"`。任务不存在则 `404`。

### 异常路径 & 恢复流程

```mermaid
sequenceDiagram
    autonumber
    participant Agent as LLM Agent
    participant AIIA as AIIA 后端
    participant UI as Web UI
    participant Human as 人类审阅者

    Note over Agent,Human: ① 自动回复，代码里叫 auto-resubmit（人离开了）
    Agent->>AIIA: interactive_feedback
    AIIA->>UI: SSE task_changed（新任务）<br/>倒计时 = feedback.frontend_countdown
    Note over UI: 倒计时归零<br/>（人未在输入；不在屏幕上的任务<br/>用为它保存的内容回答）
    UI->>AIIA: POST /api/tasks/{id}/submit<br/>（人输入的文字、贴的图片，以及和 AI 推荐不一样的勾选：<br/>AI 预勾而没人动过的选项不算回答，<br/>什么都没有时发配置的 resubmit_prompt）
    AIIA->>Agent: 工具返回结果：<br/>agent 收到 resubmit prompt

    Note over UI,AIIA: ② SSE 断流 → 降级 polling → 重连
    UI--xAIIA: SSE 断开（休眠/网络抖动）
    UI->>AIIA: GET /api/tasks（降级 polling：2s，<br/>出错时退避到 30s）
    UI->>AIIA: SSE 重连（指数退避：连不上服务时最长 5s，<br/>连上过又断开时最长 30s；标签页在后台时也照常重连）
    AIIA-->>UI: SSE 恢复
    UI->>AIIA: GET /api/tasks（流一恢复就读一次：<br/>先订阅、再读取列表）

    Note over Agent,Human: ③ typing-hold（人在输入，先不提交）
    Agent->>AIIA: interactive_feedback
    UI->>Human: 倒计时圆环
    Human->>UI: 开始输入反馈
    Note over UI: 剩余 ≤15s 且 10s 内有输入：<br/>POST /api/tasks/{id}/extend（+60s，reason=typing，每任务最多 30 次）<br/>归零时仍在输入：继续等待（typing-hold）<br/>被拒绝（到达上限）：提交已输入的内容
    Human->>UI: 停止输入 + 提交
    UI->>AIIA: POST /api/tasks/{id}/submit
    AIIA->>Agent: 工具返回结果（完整回复）
```

**第一个提问。** 第一次 `interactive_feedback` 才拉起 Web UI，首个提问常在
页面尚未就绪时到达。浏览器页面把最近一次展示的任务列表的 id 记在 `sessionStorage`，
VS Code 面板记在内存里。两者都会重连 SSE（退避规则见上图），只通知尚未展示过
的任务；别处已答完或倒计时已提交的不重复通知。

### Agent 端参数（LLM 通过 MCP 传入）

| 参数 | 作用 | 上限 | 来源 |
|---|---|---|---|
| `header_label` | 任务标签页上的短名称（`Auth`、`DB`、`i18n`） | 16 字符 | gemini-cli `ask_user.header` |
| `feedback_placeholder` | 每任务文本框 placeholder（覆盖全局 i18n） | 200 字符 | gemini-cli `ask_user` |
| `predefined_options` | 多选 checkbox，可选 `default: true` 标记推荐项 | 10000 字符/条 | AIIA + 上游 parity |
| `loop_id` + 4 个 loop 字段 | 把多轮反馈串成一个循环：目标、阶段、完成标准、轮次标签 | `loop_id` 64，阶段与轮次标签 32，目标与完成标准 500 字符 | AIIA loop 工程 |

完整说明：
[`mcp_tools.zh-CN.md#agent-模式专用参数cursor--composer--cline--augment--trae`](mcp_tools.zh-CN.md#agent-模式专用参数cursor--composer--cline--augment--trae)。

可选 `loop_*` 字段随任务保存；同一 `loop_id` 的已完成轮次由
`GET /api/loops` 提供。见
[`mcp_tools.zh-CN.md#loop-工程参数`](mcp_tools.zh-CN.md#loop-工程参数)。

### 用户端工作流特性（内置在 Web UI）

- **多任务标签页**：并发请求各自独立 tab + 独立倒计时圆环
- **每任务草稿自动保存**：切换 tab 不丢正在输入的回复
- **输入即延长（typing-hold）**：正在输入时倒计时自动延长，不会把
  答案发出去（每任务最多延长 30 次，与 3 次手动配额分开；到上限后会提交
  已输入的内容，不会丢）
- **自定义提示音**：上传一段短音频，替代默认的提示音
- **每任务图片**：粘贴截图一起回复，作为 MCP `ImageContent` 块返回
  给 agent
- **SSE 实时连接徽章**：角落 绿/橙/红 三态指示页面与后端是否同步

### 推荐 LLM 系统提示词

把[项目 README](../README.zh-CN.md#快速开始)里「提示词（可复制）」追加到
IDE 系统提示词或 `.cursorrules`，让 agent 持续调用 `interactive_feedback`。
