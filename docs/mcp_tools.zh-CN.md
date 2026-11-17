## MCP 工具说明

本文档说明本 MCP 服务对外暴露的工具。

当前只注册一个静态核心工具：`interactive_feedback`。

### Server 级元数据（v1.5.21+）

`initialize` 响应包含：

| 字段 | 内容 | 用途 |
| --- | --- | --- |
| `name` | `AI Intervention Agent MCP` | 客户端工具列表显示名 |
| `version` | 从 `importlib.metadata` 读取的包版本（如 `1.6.0`；未安装时为 `0.0.0+local`） | 兼容性判断 |
| `instructions` | 中文使用指引（何时调用、行为约定等） | 初始化时交给 LLM 的元规则 |
| `website_url` | `https://github.com/xiadengma/ai-intervention-agent` | 项目主页 |
| `icons` | 4 个 base64 data URI（32/192/512 PNG + SVG），启动时嵌入 | 列表图标，不依赖 CDN |

### Tool 级注解

`interactive_feedback` 在 `tools/list` 中携带：

| 字段 | 值 | 含义 |
| --- | --- | --- |
| `title` | `Interactive Feedback (人机协作反馈)` | 客户端 UI 标题 |
| `readOnlyHint` | `false` | 会持久化任务并触发通知 |
| `destructiveHint` | `false` | 不修改源码、git 或数据库 |
| `idempotentHint` | `false` | 每次调用新建任务 |
| `openWorldHint` | `true` | 与真人和通知服务交互 |

字段遵循 MCP 规范（`2025-11-25`，最早 `2024-11-05`）。FastMCP 4.x 原生支持。见 [MCP changelog](https://modelcontextprotocol.io/specification/2025-11-25/changelog)。

### FastMCP 工具元数据

Tags：`human-in-the-loop`、`feedback`、`approval`。工具级 `version` 与包版本一致。未设置 FastMCP decorator `timeout`；等待策略见下文配置项。

### 动态工具注册

`interactive_feedback` 保持静态注册。FastMCP 4.1 虽支持运行时增删工具，但这不是主入口。未来可选工具须保持 `interactive_feedback` 可发现、使用稳定 ASCII 名（1–128 字符）、声明注解与 schema，且不能把“隐藏工具”当作鉴权。

---

### `interactive_feedback`

通过 Web UI 或 VS Code 面板向用户提问，把文本与图片返回给 MCP 调用方。

#### 参数

- `message`（string，必填）
  - 展示给用户的问题（Markdown）。原始 HTML 按文字显示，只有 `<br>` 会换行。
  - 最大 **1000000** 字符（超出截断；`task_queue` 仍有 10 MB 字节硬上限）。
  - 本地图片：agent 主机上的 Markdown 或 `file:` 路径，工作区或临时目录内的 png/jpg/gif/webp/bmp/avif 会读取展示（每条消息最多 8 张，单张不超过 8 MB，合计不超过 16 MB）；其余路径改为一行说明。见 [configuration.zh-CN.md](configuration.zh-CN.md) 的 `local_image_dirs`。`<img>` 标签会显示成一张只保留 `alt` 文本的 Markdown 图片。
  - 用户可点击或聚焦已加载图片查看大图（Web UI 查看窗；VS Code 适应/原始大小）。链接内图片仍打开链接。
- `predefined_options`（array，可选）
  - 与自由文本并列的多选 checkbox。两种形态（v1.6.0+）：
    1. `list[dict]`：`{ "label": str, "default": bool }`（别名：`label`/`text`/`value`，`default`/`selected`/`checked`）。`default: true` 表示推荐并预勾。
    2. `list[str]`：纯字符串，默认未勾。
  - 单项最长 **10000** 字符。非法元素忽略。`null` / 不传 / `[]` 表示无选项。
  - 推荐不等于回答：倒计时结束且勾选仍与推荐一致时，客户端收到 `resubmit_prompt`（用户输入了文字或贴了图时只收到这些），不把推荐项当作用户选择。只贴了图片也算回答：空文字加图片，不发 `resubmit_prompt`。勾选和推荐不一样时，自动回复才会把全部已勾选项连同文字和图片发送。手动提交发送当前勾选。每个未回答问题各有倒计时；别的问题在屏幕上时走完的倒计时按同样规则立刻作答。
  - v1.6.0+ 已移除 `predefined_options_defaults`。schema 是严格的（`additionalProperties: false`），仍传入会得到校验错误（`Unexpected keyword argument`）。

#### Agent 模式专用参数（Cursor / Composer / Cline / Augment / Trae）

面向 Agent 高频调用。LLM 在 `tools/list` JSON Schema 中也能看到这些字段；本节供人阅读。

- `header_label`（string，可选，**最长 16 字符**）
  - 任务标签页短标题（优先于任务 ID；完整 ID 在 tooltip）。示例：`"Auth"`、`"DB"`。借鉴 `gemini-cli` 的 `ask_user.header`。空则显示任务 ID。
- `feedback_placeholder`（string，可选，**最长 200 字符**）
  - 每任务 textarea placeholder（覆盖全局 `page.feedbackPlaceholder`）。仅单行；超长静默截断。借鉴 `gemini-cli` 的 `ask_user`。

没有按次倒计时参数。自动回复由 `feedback.frontend_countdown` 控制（默认 **240** 秒，范围 **[10, 3600]**，**0** 关闭）。`timeout` / `timeout_seconds` 接受但忽略。schema 外的参数名（如 `auto_resubmit_timeout=120`）触发 `additionalProperties: false`，不建任务。

#### Loop 工程参数

纯字符串元数据（出现在 `GET /api/tasks`、`GET /api/loops`、导出 API；页面只显示 `iteration_label` 徽标）。人必须阅读的内容写在 `message`。

- `loop_id`（string，可选，最长 **64** 字符）：循环台账分组 ID。
- `loop_objective`（string，可选，最长 **500** 字符）：总目标，首轮传入。
- `loop_phase`（string，可选，最长 **32** 字符）：如 `plan` / `implement` / `verify`。
- `success_criteria`（string，可选，最长 **500** 字符）：完成标准。
- `iteration_label`（string，可选，最长 **32** 字符）：标签页轮次徽标。

规范化同 `header_label`（去空白、空串归 `None`、截断、非字符串忽略）。台账最多 20 个 loop × 每 loop 50 轮（verdict 截断 200 字符）。

#### 兼容性参数

严格 schema：未知参数名直接报错。

- `summary`、`prompt`：`message` 别名；仅 `message` 缺失或空白时生效；三者都空 → `Invalid argument`，不建任务。
- `options`：`predefined_options` 别名；仅未提供 `predefined_options` 时生效。
- `project_directory`、`submit_button_text`、`feedback_type`、`priority`、`language`、`tags`、`user_id`、`task_id`：接受但忽略。
- `timeout`、`timeout_seconds`：接受但忽略（见[关于超时](#关于超时)）。

#### 返回值

MCP 内容块列表：

- `TextContent`：`{"type":"text","text":"..."}`：用户文本和/或勾选项。
- `ImageContent`：`{"type":"image","data":"<base64>","mimeType":"image/png"}`：每张上传图一块。`mimeType` 是上传图本身的类型（`image/png`、`image/jpeg`、`image/webp` 等）；上传图没写类型时是 `image/jpeg`。

#### 运行时行为

- 启动或复用 Web UI，再 `POST /api/tasks`。
- 以 SSE `GET /api/events` 为主，轮询 `GET /api/tasks/{task_id}` 为辅（SSE 正常时每 30s 一次，断线时每 2s 一次）。
- 在 stderr 记录 `task.created`、`task.notified`（Web UI 已接收任务）、`task.completed`、`task.failed`（带 `stage` 和 `reason` 字段）事件；用 `ctx.info(...)` 向 MCP 客户端发进度行（例如 `Created interactive feedback task <id>`、`Waiting for human feedback on task <id>`、`Received human feedback for task <id>`）。
- 中间件顺序：`ErrorHandlingMiddleware`、`RateLimitingMiddleware`（10 req/s，burst 20）、`ToolCallCounterMiddleware`、`DereferenceRefsMiddleware`、`TimingMiddleware`、`LoggingMiddleware`（实时列表见 `aiia://server/info` 的 `middleware`）。
- 超时返回 `feedback.resubmit_prompt`；连续多轮没人回答后，依次换成 `feedback.resubmit_followups` 里的句子（配置了才有；见[配置](configuration.zh-CN.md)）。调用失败时（Web UI 起不来、任务没建成、意外错误），连续前两次失败仍返回这条提示；连续第三次失败起，返回内容写明原因并让 AI 停下。

#### Server 自检 resource

`aiia://server/info`（`application/json`，tags `diagnostics` / `self-info`）无副作用。

| Key | 内容 |
| --- | --- |
| `name`、`version`、`transport` | 服务器名、版本、`"stdio"` |
| `error_stats` | 按 `type:method` 统计的 MCP 异常 |
| `build` | 源码检出的 `git_commit`、`git_branch`、`git_dirty`；安装包三项均为 "unknown" |
| `runtime` | `python_version`、`python_executable`、`platform`、`python_implementation`、`started_at_unix`、`uptime_seconds` |
| `process` | `pid`、`thread_count`、`peak_rss_bytes`、`user_cpu_seconds`、`sys_cpu_seconds`、`open_fds` |
| `fastmcp` | 库 `version` |
| `middleware` | 中间件类名（调用顺序） |
| `web_ui` | `host`、`port`、`running`（端口能建立 TCP 连接时为 true） |
| `task_queue` | `held_by`（"web_ui" 或 "this_process"），可读时的 `total`、`pending`、`active` |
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
