## MCP 工具说明

本文档说明本 MCP 服务对外暴露的工具。

当前只注册一个静态核心工具：`interactive_feedback`。

### Server 级元数据（v1.5.21+）

`initialize` 响应包含：

| 字段 | 内容 | 用途 |
| --- | --- | --- |
| `name` | `AI Intervention Agent MCP` | 客户端工具列表显示名 |
| `version` | 二进制文件的版本（`ai-intervention-agent --version` 打印同一个值） | 兼容性判断 |
| `instructions` | 中文使用指引（何时调用、何时不调用、行为约定等） | 初始化时交给 LLM 的元规则 |
| `websiteUrl` | `https://github.com/xiadengma/ai-intervention-agent` | 项目主页 |
| `icons` | 4 个 base64 data URI（32/192/512 PNG + SVG），编进二进制文件 | 列表图标，不依赖 CDN |

### Tool 级注解

`interactive_feedback` 在 `tools/list` 中携带：

| 字段 | 值 | 含义 |
| --- | --- | --- |
| `title` | `Interactive Feedback (人机协作反馈)` | 客户端 UI 标题 |
| `readOnlyHint` | `false` | 会持久化任务并触发通知 |
| `destructiveHint` | `false` | 不修改源码、git 或数据库 |
| `idempotentHint` | `false` | 每次调用新建任务 |
| `openWorldHint` | `true` | 与真人和通知服务交互 |

字段遵循 MCP 规范（`2025-11-25`，最早 `2024-11-05`）。见 [MCP changelog](https://modelcontextprotocol.io/specification/2025-11-25/changelog)。服务端支持协议版本 `2024-11-05`、`2025-03-26`、`2025-06-18` 和 `2025-11-25`。`initialize` 时客户端要哪个版本就回哪个版本；客户端要别的版本时回 `2025-11-25`。

### 工具元数据

`tools/list` 里的工具条目还带 `_meta.fastmcp`：tags 是 `human-in-the-loop`、`feedback`、`approval`，`version` 与二进制文件的版本一致。工具没有 `timeout` 字段；等待策略见下文配置项。

### 动态工具注册

`interactive_feedback` 保持静态注册，没有运行时增删工具的机制；`tools` 能力报告 `listChanged: true`。未来可选工具须保持 `interactive_feedback` 可发现、使用稳定 ASCII 名（1–128 字符）、声明注解与 schema，且不能把“隐藏工具”当作鉴权。

---

### `interactive_feedback`

通过 Web UI 或 VS Code 面板向用户提问，把文本与图片返回给 MCP 调用方。

#### 参数

- `message`（string，必填）
  - 展示给用户的提问、摘要或方案（Markdown）。原始 HTML 按文字显示，只有 `<br>` 会换行。
  - 最大 **1000000** 字符（超出截断；任务队列仍有 10 MB 字节硬上限）。
  - 本地图片：agent 主机上的 Markdown 或 `file:` 路径，工作区或临时目录内的 png/jpg/gif/webp/bmp/avif 会读取展示（每条消息最多 8 张，单张不超过 8 MB，合计不超过 16 MB）；其余路径改为一行说明。见 [configuration.zh-CN.md](configuration.zh-CN.md) 的 `local_image_dirs`。`<img>` 标签会显示成一张只保留 `alt` 文本的 Markdown 图片。
  - 用户可点击或聚焦已加载图片查看大图（Web UI 查看窗；VS Code 适应/原始大小）。链接内图片仍打开链接。
- `predefined_options`（array，可选）
  - 与自由文本并列的多选 checkbox。两种形态（v1.6.0+）：
    1. `list[dict]`：`{ "label": str, "default": bool }`（别名：`label`/`text`/`value`，`default`/`selected`/`checked`）。`default: true` 表示推荐并预勾。
    2. `list[str]`：纯字符串，默认未勾。
  - `[label, default]` 二元组也可以作为一项。
  - 超过 **10000** 字符的选项只保留前 10000 个字符，并以 `...` 结尾。没有文本 label 的元素（类型不对或为空）会被丢弃。`null` / 不传 / `[]` 表示无选项。
  - 推荐不等于回答：倒计时结束且勾选仍与推荐一致时，客户端收到 `resubmit_prompt`（用户输入了文字或贴了图时只收到这些），不把推荐项当作用户选择。只贴了图片也算回答：空文字加图片，不发 `resubmit_prompt`。勾选和推荐不一样时，自动回复才会把全部已勾选项连同文字和图片发送。手动提交发送当前勾选。每个未回答的提问各有倒计时；别的提问在屏幕上时走完的倒计时按同样规则立刻作答。
  - v1.6.0+ 已移除 `predefined_options_defaults`。schema 是严格的（`additionalProperties: false`），仍传入会得到校验错误（`Unexpected keyword argument`）。

#### Agent 模式专用参数（Cursor / Composer / Cline / Augment / Trae）

面向 Agent 高频调用。LLM 在 `tools/list` JSON Schema 中也能看到这些字段；本节供人阅读。

- `header_label`（string，可选，**最长 16 字符**）
  - 标签页上的短标题，代替任务 ID；完整 ID 显示在鼠标悬停提示里。示例：`"Auth"`、`"DB"`。这个做法借鉴 `gemini-cli` 的 `ask_user.header`。值为空时，标签页显示任务 ID。
- `feedback_placeholder`（string，可选，**最长 200 字符**）
  - 这个任务的输入框占位文字，覆盖全局的 `page.feedbackPlaceholder`。只写一行：更长的文字会被服务端悄悄截断。这个做法借鉴 `gemini-cli` 的 `ask_user`。

没有按次倒计时参数。自动回复由 `feedback.frontend_countdown` 控制（默认 **240** 秒，范围 **[10, 3600]**，**0** 关闭）。`timeout` / `timeout_seconds` 接受但忽略。schema 外的参数名（例如 `auto_resubmit_timeout=120`）触发 `additionalProperties: false`，不建任务。

#### Loop 工程参数

这些是存在任务上的纯字符串。它们出现在 `GET /api/tasks`、`GET /api/loops` 和导出 API 里；标签页徽标上只显示 `iteration_label`。人必须阅读的内容写在 `message` 里。

- `loop_id`（string，可选，最长 **64** 字符）：循环台账分组 ID。
- `loop_objective`（string，可选，最长 **500** 字符）：总目标，首轮传入。
- `loop_phase`（string，可选，最长 **32** 字符）：例如 `plan`、`implement` 或 `verify`。
- `success_criteria`（string，可选，最长 **500** 字符）：完成标准。
- `iteration_label`（string，可选，最长 **32** 字符）：标签页轮次徽标。

这些值的清理方式和 `header_label` 相同：去掉首尾空白，空字符串变成 `None`，超长的值按最大长度截断，不是字符串的值被忽略。循环台账最多保留 20 个 loop，每个 loop 最多 50 轮，verdict 截断为 200 字符。

#### 兼容性参数

schema 是严格的：这里没列出的参数名会直接报错。

- `summary`、`prompt`：`message` 的别名，只在 `message` 缺失或空白时生效。三者都为空时，调用以 `Invalid argument` 失败，不建任务。
- `options`：`predefined_options` 的别名，只在没有提供 `predefined_options` 时生效。
- `project_directory`、`submit_button_text`、`feedback_type`、`priority`、`language`、`tags`、`user_id`、`task_id`：接受但忽略（界面和 ID 由 Web UI 决定）。
- `timeout`、`timeout_seconds`：接受但忽略（见[关于超时](#关于超时)）。

#### 返回值

MCP 内容块列表：

- `TextContent`：`{"type":"text","text":"..."}`：用户文本和/或勾选项。
- `ImageContent`：`{"type":"image","data":"<base64>","mimeType":"image/png"}`：每张上传图一块。`mimeType` 是上传图本身的类型（`image/png`、`image/jpeg`、`image/webp` 等）；上传图没写类型时是 `image/jpeg`。

#### 运行时行为

- 启动或复用 Web UI，再 `POST /api/tasks`。
- 以 SSE `GET /api/events` 为主，轮询 `GET /api/tasks/{task_id}` 为辅（SSE 正常时每 30s 一次，断线时每 2s 一次）。
- 在 stderr 记录 `task.created`、`task.notified`（Web UI 已接收任务）、`task.completed` 和 `task.failed` 事件，其中 `task.failed` 带 `stage` 和 `reason` 字段；以 `info` 级别的 `notifications/message` 向 MCP 客户端发进度行（例如 `Created interactive feedback task <id>`、`Waiting for human feedback on task <id>`、`Received human feedback for task <id> (took <n> ms)`）。客户端带了 progress token 时，还会每 20 秒发一条 `notifications/progress`。
- 服务端把请求限制在每秒 10 个、突发 20 个（被拒绝的请求得到 JSON-RPC 错误 `-32000`）。`aiia://server/info` 的 `middleware` 按调用顺序列出六个环节：`ErrorHandlingMiddleware`、`RateLimitingMiddleware`、`ToolCallCounterMiddleware`、`DereferenceRefsMiddleware`、`TimingMiddleware`、`LoggingMiddleware`。
- 超时返回 `feedback.resubmit_prompt`；连续多轮没人回答后，依次换成 `feedback.resubmit_followups` 里的句子（配置了才有；见[配置](configuration.zh-CN.md)）。调用失败时（Web UI 起不来、任务没建成、意外错误），连续前两次失败仍返回这条提示；连续第三次失败起，返回内容写明原因并让 AI 停下。

#### Server 自检 resource

`aiia://server/info`（`application/json`，tags `diagnostics` / `self-info`）无副作用。

| Key | 内容 |
| --- | --- |
| `name`、`version`、`transport` | 服务器名、版本、`"stdio"` |
| `error_stats` | 按 `type:method` 统计的 MCP 异常 |
| `build` | 构建这个二进制文件的源码检出的 `git_commit`、`git_branch`、`git_dirty`，第一次读取这个 resource 时用 git 程序读；那个目录已不在、或不是 git 检出时三项均为 "unknown" |
| `runtime` | `python_version`、`python_executable`、`platform`、`python_implementation`、`started_at_unix`、`uptime_seconds`。这些名字来自 Python 版本，服务端保留它们：`python_version` 是 `n/a`，`python_executable` 是二进制文件的路径，`python_implementation` 是 `Rust` |
| `process` | `pid`、`thread_count`、`peak_rss_bytes`、`user_cpu_seconds`、`sys_cpu_seconds`、`open_fds`。三个资源数字来自 getrusage 系统调用，所以每个 Unix 系统都会报。没有它的系统上，三个数字换成 `resource_error`。只有 Linux 会报 `thread_count` 和 `open_fds`（从 `/proc` 读）。其他系统上，`thread_count` 是 `1`，`open_fds` 是 `-1` |
| `fastmcp` | `version`，始终是 `"unknown"`（服务端不用 FastMCP 库） |
| `middleware` | 中间件名（调用顺序） |
| `web_ui` | `host`、`port`、`running`（端口能建立 TCP 连接时为 true） |
| `task_queue` | `held_by`（始终是 "web_ui"），以及 Web UI 有应答时的 `total`、`pending`、`active`（没有应答时是 `probe_error`） |
| `interactive_feedback` | `created_total`、`completed_total`、`failed_total` |
| `sse_bus` | 与 `GET /api/system/sse-stats` 一致的总线计数，或 `available` / `reason` |
| `recent_logs` | MCP 与 Web UI 最近 WARNING/ERROR：`entries`、`count`、`mcp_count`、`web_ui_count`、可选 `web_ui_meta` |

#### 关于超时

- `feedback.frontend_countdown`：默认 **240s**，范围 **[10, 3600]s**；**0** 或非正数关闭 UI 倒计时。
- `feedback.backend_max_wait`：默认 **600s**，范围 **[10, 7200]s**；它限制后端的第一次等待，这次等待是前端倒计时加 40 秒，且至少 260 秒（见 [configuration.zh-CN.md](configuration.zh-CN.md)）。

#### 示例

```text
interactive_feedback(
  message="请选择发布策略：",
  predefined_options=["Rebase", "Merge", "暂不处理"]
)
```

带推荐项：

```text
interactive_feedback(
  message="请选择发布策略：",
  predefined_options=[
    {"label": "Rebase", "default": true},
    {"label": "Merge"},
    {"label": "暂不处理"}
  ]
)
```

```text
interactive_feedback(message="请确认下一步怎么做。")
```

#### Agent 模式示例（Cursor / Glass）

```text
interactive_feedback(
  message=(
    "我重构了 `auth/session.py::renew_token()`，迁移到 PyJWT 2.x 新 API：\n"
    "- 移除老的 `algorithms` kwarg fallback\n"
    "- 把 `jwt.PyJWTError` 换成 `jwt.InvalidTokenError`\n"
    "- 新增 30s 时钟漂移容忍\n\n"
    "**是否同意运行 auth 集成测试套件？**"
  ),
  header_label="Auth",
  predefined_options=[
    {"label": "同意跑测试", "default": True},
    {"label": "回滚变更"},
  ],
  feedback_placeholder=
    "回复 'ok' 跑测试，或 'no' + 原因 回滚",
)
```

用户看到名为 `Auth` 的任务标签页，以及预选 checkbox 与 placeholder。用户离开后，`feedback.frontend_countdown`（默认 4 分钟）会发送配置好的自动回复文字，而不是一直阻塞。
