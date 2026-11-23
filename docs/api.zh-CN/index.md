# AI Intervention Agent API 文档

中文 API 参考（含完整 docstring 叙述）。

- English version: [`docs/api/index.md`](../api/index.md)

## 工作原理

1. AI 客户端调用 MCP 工具 `interactive_feedback`。
2. MCP 服务进程确认 Web UI 子进程在线后，通过 HTTP（`POST /api/tasks`）创建一个任务。
3. 浏览器或 VS Code Webview 通过 **双通道** 渲染任务：SSE
   （`GET /api/events`，支持 `Last-Event-ID` 续传）做实时更新，HTTP 轮询做兜底。
4. 用户在 UI 中提交反馈后，Web UI 在任务队列里把任务标记为完成。
5. MCP 服务通过 SSE + 低频 HTTP 轮询（`GET /api/tasks/{task_id}`）等待，
   再把反馈（文本 + 图片）回传给 AI 客户端。
6. 同时根据用户配置触发通知（Bark / 系统通知 / 提示音 / Web 提示）。
   指向回环地址的 Bark URL 会被自动过滤，并由设置面板推荐对应的局域网 IP。

## 架构

```mermaid
flowchart TD
  subgraph CLIENTS["AI 客户端"]
    AI_CLIENT["AI CLI / IDE<br/>(Cursor, VS Code, Claude Code, ...)"]
  end

  subgraph MCP_PROC["MCP 服务进程（Python）"]
    MCP_SRV["ai-intervention-agent<br/>(server.py / FastMCP)"]
    MCP_TOOL["MCP 工具<br/>interactive_feedback"]
    SVC_MGR["服务管理器<br/>(ServiceManager)"]
    CFG_MGR_MCP["配置管理器<br/>(config_manager.py)"]
    NOTIF_MGR["通知管理器<br/>(notification_manager.py)"]
    NOTIF_PROVIDERS["通知提供者<br/>(notification_providers.py)"]
    MCP_SRV --> MCP_TOOL
    MCP_SRV --> CFG_MGR_MCP
    MCP_SRV --> NOTIF_MGR
    NOTIF_MGR --> NOTIF_PROVIDERS
  end

  subgraph WEB_PROC["Web UI 进程（Python / Flask）"]
    WEB_SRV["Web UI 服务<br/>(web_ui.py / Flask)"]
    WEB_CFG_MGR["配置管理器<br/>(config_manager.py)"]
    HTTP_API["HTTP API<br/>(/api/*)"]
    TASK_Q["任务队列<br/>(task_queue.py)"]
    WEB_FRONTEND["浏览器前端<br/>(static/js/app.js + multi_task.js)"]
    WEB_SRV --> HTTP_API
    WEB_SRV --> TASK_Q
    WEB_SRV --> WEB_CFG_MGR
    WEB_FRONTEND <-->|"SSE /api/events + 轮询 /api/tasks"| HTTP_API
    WEB_FRONTEND -->|提交反馈| HTTP_API
  end

  subgraph VSCODE_PROC["VS Code 插件（Node）"]
    VSCODE_EXT["扩展宿主进程<br/>(packages/vscode/extension.ts)"]
    VSCODE_WEBVIEW["Webview 前端<br/>(webview.ts + webview-ui.js<br/>+ webview-notify-core.js + webview-settings-ui.js<br/>+ tri-state-panel.js)"]
    VSCODE_EXT --> VSCODE_WEBVIEW
    VSCODE_WEBVIEW <-->|"SSE /api/events + 轮询 /api/tasks"| HTTP_API
    VSCODE_WEBVIEW -->|提交反馈| HTTP_API
  end

  subgraph USER_UI["用户界面"]
    BROWSER["浏览器<br/>（桌面 / 移动）"]
    VSCODE["VS Code<br/>（侧边栏面板）"]
    USER["用户"]
  end

  CFG_FILE["config.toml<br/>（用户配置目录）"]

  AI_CLIENT -->|MCP 调用| MCP_TOOL
  MCP_TOOL -->|启动 / 健康检查 Web UI| SVC_MGR
  SVC_MGR -->|拉起 / 监控| WEB_SRV

  USER -->|输入 / 点击| WEB_FRONTEND
  USER -->|输入 / 点击| VSCODE_WEBVIEW
  BROWSER -->|加载 UI| WEB_FRONTEND
  VSCODE -->|渲染 UI| VSCODE_WEBVIEW

  MCP_TOOL -->|"HTTP POST /api/tasks"| HTTP_API
  MCP_TOOL -->|"HTTP GET /api/tasks/{task_id}"| HTTP_API

  WEB_CFG_MGR <-->|读写 + 监听| CFG_FILE
  CFG_MGR_MCP <-->|读写 + 监听| CFG_FILE

  MCP_TOOL -->|触发通知| NOTIF_MGR
  NOTIF_PROVIDERS -->|系统 / 提示音 / Bark / Web 通知| USER
```

> 架构图只展示了顶层进程与可见度最高的模块。`state_machine.py`
> （每任务生命周期）、`web_ui_mdns.py`（局域网 mDNS 服务发布）、
> `web_ui_security.py`（CSRF / 来源校验 / 鉴权）、`task_queue_singleton.py`
> （单进程任务队列访问器）、`server_feedback.py`（`interactive_feedback`
> 工具实现）、`enhanced_logging.py`、`protocol.py` 等内部模块都在同
> 两个进程内，每个模块的详细 API 都在下方的模块列表里。

## 生产级中间件

工具调用依次经过这些中间件：`ErrorHandling`、`RateLimiting`（10 req/s，突发
20）、`ToolCallCounter`、`DereferenceRefs`、`Timing`、`Logging`。实时列表在
`aiia://server/info` 的 `middleware` 字段。服务端在 stderr 记录结构化事件
`task.created`、`task.notified`、`task.completed`，并用 `ctx.info` 向 MCP
客户端发进度行，会显示 MCP 日志消息的客户端因此能展示任务进度。

## Server 自检 resource

客户端可读 `aiia://server/info`（MIME `application/json`，tag
`diagnostics` / `self-info`）来获取服务运行快照：`name` / `version` /
`transport` / `runtime`（Python 版本 + 解释器路径 + 平台）/
`fastmcp.version` / `middleware` 链 / `error_stats` /
`web_ui`（host + port + 可达性） / `task_queue`（是否已初始化 + 大小 +
pending）。该 resource 无副作用，状态面板可以放心轮询。

## MCP 协议规范支持（2025-11-25 协议）

`interactive_feedback` 暴露了完整的 MCP 工具注解
（`title` / `readOnlyHint=false` / `destructiveHint=false` /
`idempotentHint=false` / `openWorldHint=true`），并通过 FastMCP 的 tag
体系（`human-in-the-loop` / `feedback` / `approval`）以及 server 身份元数据
（`name` / `version` / `instructions` / `website_url` / `icons`）让
ChatGPT Desktop / Claude Desktop / Cursor 等客户端原生渲染，避免在用户
工具栏里出现"会执行破坏性操作"的强警告。完整的 annotation 表见
[`docs/mcp_tools.zh-CN.md`](../mcp_tools.zh-CN.md)。

`interactive_feedback` 保持静态注册的核心工具。动态 MCP 工具注册仅作为未来
可选/条件性扩展点记录，前提是先证明目标 client 支持
`notifications/tools/list_changed` 刷新。

## 模块列表

- [bark_options](bark_options.md)
- [bark_retract](bark_retract.md)
- [config_manager](config_manager.md)
- [config_utils](config_utils.md)
- [dir_settings](dir_settings.md)
- [exceptions](exceptions.md)
- [feedback_types](feedback_types.md)
- [i18n](i18n.md)
- [local_images](local_images.md)
- [mcp_tool_call_metrics](mcp_tool_call_metrics.md)
- [process_meta](process_meta.md)
- [prompt_switching](prompt_switching.md)
- [protocol](protocol.md)
- [remote_environment](remote_environment.md)
- [runtime_constants](runtime_constants.md)
- [rw_lock](rw_lock.md)
- [state_machine](state_machine.md)
- [server](server.md)
- [server_feedback](server_feedback.md)
- [server_config](server_config.md)
- [service_manager](service_manager.md)
- [shared_types](shared_types.md)
- [skill_catalog](skill_catalog.md)
- [sse_event_schemas](sse_event_schemas.md)
- [notification_manager](notification_manager.md)
- [notification_models](notification_models.md)
- [notification_providers](notification_providers.md)
- [task_constants](task_constants.md)
- [task_queue](task_queue.md)
- [task_queue_singleton](task_queue_singleton.md)
- [text_safety](text_safety.md)
- [web_ui](web_ui.md)
- [web_ui_auth](web_ui_auth.md)
- [web_ui_config_sync](web_ui_config_sync.md)
- [web_ui_http](web_ui_http.md)
- [web_ui_lease](web_ui_lease.md)
- [web_ui_lease_keeper](web_ui_lease_keeper.md)
- [web_ui_mdns](web_ui_mdns.md)
- [web_ui_mdns_utils](web_ui_mdns_utils.md)
- [web_ui_rate_limiter](web_ui_rate_limiter.md)
- [web_ui_security](web_ui_security.md)
- [web_ui_validators](web_ui_validators.md)
- [web_ui_wsgi](web_ui_wsgi.md)
- [file_validator](file_validator.md)
- [enhanced_logging](enhanced_logging.md)

## 快速导航

### 核心模块

- **config_manager**: 配置管理
- **exceptions**: 统一异常定义与错误响应
- **notification_manager**: 通知管理
- **protocol**: 协议版本、Capabilities、服务器时钟，是前后端契约的单一事实来源
- **state_machine**: 连接 / 内容 / 交互状态机（与前端 `state.js` 常量一一对应）
- **server**: MCP 服务器入口：`interactive_feedback` 工具注册、多任务队列生命周期、通知集成与 `main()` 事件循环
- **server_feedback**: 从 `server.py` 抽出的 `interactive_feedback` 工具实现：任务轮询、上下文管理、未装饰的工具函数本体（注册仍在 `server.mcp`）
- **server_config**: MCP 服务器配置与工具函数（数据类、常量、输入验证、响应解析）
- **service_manager**: Web 服务编排层：进程生命周期管理、HTTP 客户端、Web UI 启动与健康检查
- **task_queue**: 任务队列
- **task_queue_singleton**: 轻量级 `TaskQueue` 单例访问器（与 `server.py` 解耦）。Web UI 子进程为了拿一个 task queue，不会再加载 `fastmcp` / `mcp` 整条依赖链
- **web_ui**: Flask Web UI 主类：多任务面板、文件上传、通知、mDNS 发布、安全中间件与浏览器引导
- **web_ui_auth**: 令牌墙的规则：哪些客户端在本机、哪些路径保持公开、令牌与会话 cookie 的检查、错误令牌的计数，以及让 MCP 服务向另一个地址上的 Web UI 出示令牌的 `httpx` 钩子
- **web_ui_security**: 安全策略 Mixin：IP 访问控制、CSP 安全头注入、网络安全配置加载（通过 MRO 注入 `WebFeedbackUI`）
- **web_ui_validators**: 网络安全配置 / 超时校验的纯函数（从 `web_ui.py` 抽出；测试 / CLI / 配置热更新均可安全复用）

### 工具模块

- **bark_options**: Bark 推送的可选参数：级别、音量、铃声、响铃、分组、存档、保留时间、副标题、图片、Markdown 这些设置的取值范围与规范化函数，以及把它们写进请求体的唯一入口（含 4096 字节推送上限内的截断）。只依赖标准库，Web UI 路由导入它时不会加载通知栈
- **bark_retract**: 任务结束时把 Bark 推送从手机上撤下来所依赖的账本：哪个任务向哪个服务器发过推送、任务是否已经结束、还欠哪几条删除。只管状态，不发请求，只依赖标准库
- **config_utils**: 配置工具函数
- **dir_settings**: 目录列表类配置（`skill_dirs`、`local_image_dirs`）的共用处理：`auto` 令牌、规范化与 `~` 展开
- **feedback_types**: Web UI 路由使用的轻量反馈结果类型，避免为了类型导入 Pydantic 较重的配置模块
- **i18n**: 后端轻量 i18n（请求语言检测 + 本地化消息查表）
- **local_images**: 提示词里的本地图片：识别 Markdown / HTML 图片引用，只在允许的目录内读取（realpath、符号链接、类型与大小检查），并改写成按任务提供的图片 URL
- **mcp_tool_call_metrics**: MCP 工具调用计数器中间件，为 `/api/system/metrics` 的 `aiia_mcp_tool_calls_total{tool,status}` Prometheus 指标提供数据
- **process_meta**: 进程启动时间与 git 构建信息（只依赖标准库）。MCP 服务器与 Web UI 的 `/api/system/health`、`/api/system/metrics` 共用，Web UI 进程回答这两个端点时不必 import `server`（整个 MCP 栈）
- **prompt_switching**: 提示语的自动切换：没人回答时 AI 读到哪一句重调提示语（按连续没人回答的轮数），回答后面追加哪一个后缀（按任务的 `loop_phase` 与 `header_label`）。含 `resubmit_followups`、`resubmit_mode`、`prompt_suffix_presets` 背后的规范化函数与选择函数，只依赖标准库
- **runtime_constants**: 低成本导入的运行时超时常量，供 Web UI、任务队列与 server config 共享
- **rw_lock**: 轻量读写锁原语，供队列与兼容性测试复用
- **shared_types**: 共享 TypedDict 类型定义
- **skill_catalog**: 回复框 `/` 选择器背后的技能与命令目录：front matter 读取、有界目录扫描、只输出展示元数据（不含绝对路径与文件正文）、缓存 30 秒
- **sse_event_schemas**: SSE 事件 schema 注册表：集中定义每种已知 SSE `event_type` 及其 payload 字段集。测试确保 `_sse_bus.emit("<literal>", ...)` 的每个调用点都有匹配的 schema 项
- **notification_models**: 通知数据模型
- **notification_providers**: 具体通知后端实现（Web Push / 系统声音 / Bark / 移动振动 / macOS 原生）
- **task_constants**: 低成本导入的任务常量，供任务队列与 Web UI 冷启动路径使用
- **text_safety**: 孤立代理项修复：把来自不受信任 JSON 的未配对 UTF-16 代理项替换成 U+FFFD，避免请求里一个转义就让 MCP 服务器进程退出
- **file_validator**: 文件验证
- **enhanced_logging**: 日志增强
- **remote_environment**: SSH / WSL 远程环境探测：纯函数探针。Web UI 启动横幅据此在 host 为回环且检测到远程会话时，给出可操作的端口转发提示
- **web_ui_config_sync**: 配置热更新回调：把 `feedback.frontend_countdown` 与网络安全配置变更同步到运行中的任务 / Web UI 实例
- **web_ui_http**: Web UI 自带 HTTP 服务器的请求处理器：浏览器对纯 HTTP 端口试 `https://` 时，直接关掉这条 TLS 握手连接，不再写 ERROR 日志
- **web_ui_lease**: Web UI 上的租约：MCP 进程持有的租约簿，以及用 `--exit-when-unused` 启动的 Web UI 何时退出的规则（只依赖标准库）
- **web_ui_lease_keeper**: 租约的 MCP 进程一侧：后台线程替本进程在 Web UI 上续租，退出时把租约还回去
- **web_ui_mdns**: mDNS / DNS-SD 生命周期 Mixin：服务发现、注册、注销，以及换了网络之后重新发布
- **web_ui_mdns_utils**: mDNS 辅助：主机名规范化、虚拟网卡过滤、IPv4 探测，以及盯着网络变化的循环
- **web_ui_rate_limiter**: Web UI 轻量内存限流器：保留 Flask-Limiter 的装饰器接口（`limit`、`exempt`），不依赖任何第三方包
- **web_ui_wsgi**: 可选 WSGI app factory，用于生产风格 runner，同时保留本地 Flask dev-server 默认路径

---

_文档自动生成于 `docs/api.zh-CN/`_
