# 架构

> English version: [`architecture.md`](architecture.md)

从组件与工作流两个视角俯瞰 AI Intervention Agent（AIIA）各部分如何
拼接——在集成新客户端（自定义 MCP 主机、其他 IDE 插件）或定位跨组件
问题时特别有用。

## 架构总览

```mermaid
graph LR
    subgraph Clients["客户端 (任何 MCP 主机)"]
        A1[LLM Agent<br/>Cursor / Cline / Augment]
        A2[Web 浏览器<br/>多任务面板]
        A3[VS Code 插件<br/>侧边栏 webview]
        A4[CLI<br/>--print-config / --version]
    end

    subgraph Backend["AIIA 后端 (MCP server 进程 + Web UI 子进程)"]
        B1[MCP server<br/>stdio + interactive_feedback]
        B2[Flask web server<br/>/api/* + SSE bus]
        B3[Task queue<br/>读写锁 + 持久化]
        B4[Notification manager<br/>浏览器 / 系统 / Bark]
        B5[Config manager<br/>TOML + 环境变量覆盖]
    end

    subgraph External["外部"]
        E1[文件系统<br/>config.toml + tasks.json]
        E2[浏览器 / OS<br/>系统通知]
        E3[Bark API<br/>iOS 推送]
    end

    A1 -- MCP stdio --> B1
    A2 -- HTTP + SSE --> B2
    A3 -- HTTP + SSE --> B2
    A4 -- 模块导入 --> B5

    B1 -- 入队任务 --> B3
    B2 -- 读 / 改 --> B3
    B3 -- task_changed 事件 --> B2
    B2 -- "广播 SSE<br/>(R51-B 心跳 25s)" --> A2
    B2 -- 广播 SSE --> A3
    B3 -- on add_task --> B4
    B4 -- Web Notification API --> E2
    B4 -- POST --> E3
    B5 -- 读 / 监听 mtime --> E1
    B3 -- 变更时持久化 --> E1
```

**关键不变量**（由 `tests/` 中的测试锁定）：

- `task_changed` SSE payload schema 跨语言强制
  （Python ↔ JS, `test_feat_sse_cross_language_schema_r297.py`）
- SSE 心跳 = 25s，清理间隔 = 5s，热路径节流 = 30s，JS 健康检查 = 30s
  —— 全 source 文件统一锁定
  （`test_feat_perf_baseline_const_r296.py`）
- 另有单一 MCP 工具接口、AST-based 锁获取顺序契约（静态证明无死锁环）、
  lazy-init 审计等——完整目录见
  [`contributor-guide-invariant-tests.zh-CN.md`](contributor-guide-invariant-tests.zh-CN.md)。

更深入的子系统细节（配置 schema、MCP 工具参考、i18n 策略、故障排查），
请从文档索引 [`README.zh-CN.md`](README.zh-CN.md) 进入。

## Agent / Glass 模式工作流

AIIA 专为**长时间运行的自主 agent 循环**（Cursor Composer、Cursor Glass
模式、Cline、Augment、Trae）设计——LLM 在单次运行内会反复调用
`interactive_feedback`。下面 agent 端参数 + 用户端 UX 特性组合在一起，
让人类审阅者**每个任务 < 5 秒**就能决策完，agent 永远不会被阻塞太久。

### 单次交互流转

```mermaid
sequenceDiagram
    participant Agent as LLM Agent<br/>(Cursor / Cline)
    participant MCP as MCP transport
    participant AIIA as AIIA 后端<br/>(Flask + SSE)
    participant UI as Web UI / VS Code
    participant Human as 人类审阅者

    Agent->>MCP: interactive_feedback(message,<br/>header_label, predefined_options, ...)
    MCP->>AIIA: POST /api/tasks
    AIIA->>UI: SSE task_changed（新任务）
    UI->>Human: 浏览器/系统通知<br/>+ 倒计时
    Note over Human: 看标签页名称 + prompt，<br/>点 Yes/No 或打字回复
    Human->>UI: Submit
    UI->>AIIA: POST /api/tasks/{id}/submit
    AIIA->>MCP: SSE task_changed（completed） (+ ctx.info)
    MCP->>Agent: 返回 text + images + 已选选项
    Note over Agent: 带着人类输入<br/>继续执行
```

**每个任务只收一个答案。** 任务收到的第一个答案就是智能体拿到的那个，之后不再改动：
对同一任务再发一次 `POST /api/tasks/{id}/submit`（或带该任务 `task_id` 的
`POST /api/submit`）不会改任何东西，答 `409`，其中 `"error": "task_already_answered"`。
第二个浏览器标签页、双击、自动重提倒计时恰好在手动提交之后走到 0，发出的都是这第二个
请求。页面据此报告失败并保留草稿，而不是宣布一次没有人收到的提交。任务已经不在了则答
`404`。

### 异常路径 & 恢复流程

除了上面的正常路径外，三个边界场景让长时间 Agent / Glass 模式会话保持
韧性：**auto-resubmit**（人离开）、**SSE 重连**（网络断开）、
**typing-hold**（人在输入，先不提交）。

```mermaid
sequenceDiagram
    autonumber
    participant Agent as LLM Agent
    participant AIIA as AIIA 后端
    participant UI as Web UI
    participant Human as 人类审阅者

    Note over Agent,Human: ① Auto-resubmit（人离开了）
    Agent->>AIIA: interactive_feedback
    AIIA->>UI: SSE task_changed（新任务）<br/>倒计时 = feedback.frontend_countdown
    Note over UI: 倒计时归零<br/>（人未在输入；不在屏幕上的任务<br/>用为它保存的内容回答）
    UI->>AIIA: POST /api/tasks/{id}/submit<br/>（人输入的文字、贴的图片，以及和 AI 推荐不一样的勾选：<br/>AI 预勾而没人动过的选项不算回答，<br/>什么都没有时发配置的 resubmit_prompt）
    AIIA->>Agent: SSE task_changed（completed）<br/>agent 收到 resubmit prompt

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
    AIIA->>Agent: SSE task_changed（completed）（完整回复）
```

**第一个问题。** Web UI 是第一次调用 `interactive_feedback` 时才启动的，所以每个会话的
第一个问题到来时，网页和 VS Code 面板通常还连不上服务。服务一起来：后台标签页里的离线页
每隔 5s 探测一次服务，探测成功就在 `sessionStorage` 里留一个标记再重新加载页面，重新加载出来的
页面据此把第一份任务列表里、这个标签页断开之前没显示过的未完成任务当作新任务通知（页面也把上一份
列表的任务 id 记在 `sessionStorage` 里，重启后的 Web UI 恢复回来的任务不会再通知一遍）；已经打开的页面（在后台也一样）在
5s 内重连上 SSE，连上就重读一次任务列表；VS Code 面板在第一次读到列表之前连不上服务时，
同样通知第一份列表里没完成的任务。面板不在视图里时（包括这个窗口里从没打开过面板）由 VS Code
扩展宿主通知：它在服务不可达之后的第一份列表同样通知没完成的任务，事件流一打开就重读一次列表。
三者都不会通知一个第一次看到时就已经答完的问题（在别的客户端里答了，或者倒计时到了），
第一份列表里如此，之后的列表里也如此。

### Agent 端参数（LLM 通过 MCP 传入）

| 参数 | 作用 | 上限 | 来源 |
|---|---|---|---|
| `header_label` | 任务标签页上的短名称（`Auth`、`DB`、`i18n`） | 16 字符 | gemini-cli `ask_user.header` |
| `feedback_placeholder` | 每任务文本框 placeholder（覆盖全局 i18n） | 200 字符 | gemini-cli `ask_user` |
| `predefined_options` | 多选 chip，可选 `default: true` 标记推荐项 | 10000 字符/条 | AIIA + 上游 parity |
| `loop_id` + 4 个 loop 字段 | 把多轮反馈串成一个循环：目标、阶段、完成标准、轮次标签 | 32–500 字符 | AIIA loop 工程 |

完整参数参考 + 综合调用示例见
[`mcp_tools.zh-CN.md#agent-模式专用参数cursor--composer--cline--augment--trae`](mcp_tools.zh-CN.md#agent-模式专用参数cursor--composer--cline--augment--trae)。

**Loop 工程**（长程自主循环）：5 个可选的 `loop_*` 字段随任务存储；
`iteration_label` 以小徽标显示在任务标签上；携带同一 `loop_id` 的已完成
轮次记入有界台账，由 `GET /api/loops` 提供。页面没有 loop 面板。详见
[`mcp_tools.zh-CN.md#loop-工程参数长程自主循环`](mcp_tools.zh-CN.md#loop-工程参数长程自主循环)。

### 用户端工作流特性（内置在 Web UI）

- **多任务标签页** — 并发请求各自独立 tab + 独立倒计时圆环
- **每任务草稿自动保存** — 切换 tab 不丢正在输入的回复
- **输入即延长（typing-hold）** — 正在输入时倒计时自动延长，不会把
  答案发出去（每任务最多延长 30 次，与手动配额分开；到上限后会提交
  已输入的内容，不会丢）
- **自定义通知音效** — 上传短音频，让 Agent 模式任务有独特提示音
- **每任务图片** — 粘贴截图一起回复，作为 MCP `ImageContent` 块返回
  给 agent
- **SSE 实时连接徽章** — 角落 绿/橙/红 三态指示页面与后端是否同步

### 推荐 LLM 系统提示词

要让 agent 真的用这个工具而不是"自顾自结束任务"，把
[项目 README](../README.zh-CN.md#快速开始) 里「提示词（可复制）」整段
追加到你的 IDE 系统提示词 / `.cursorrules`。
