# service_manager

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/service_manager.md`](../api/service_manager.md)

Web 服务编排层 - 进程生命周期管理、HTTP 客户端、Web UI 启动与健康检查。

R25.2 性能注解：``httpx`` 的顶级导入被推迟到使用点
====================================================

``import httpx`` 在 macOS M1 / Python 3.11 上 cold-start 实测 ~55 ms（含 ``httpcore``
+ ``h11`` + ``rfc3986`` + ``anyio`` 整套传输层 + 状态机 + 异步 backend）。本模块在
MCP 主进程启动期就被 ``server.py`` 顶层 import，意味着这 55 ms 是**每个 MCP 进程冷
启动**都要付的固定代价——但 MCP 主进程在收到首个客户端请求前其实并不需要 httpx，所有
真正的 HTTP I/O 都发生在 ``interactive_feedback`` 工具被调用之后。

R25.2 把 ``import httpx`` 从模块顶层移到使用点（``get_async_client`` /
``get_sync_client`` / ``health_check_service`` / ``update_web_content``），让 MCP
主进程的 cold-start 提前 ~55 ms 完成 ``mcp.run(transport="stdio")`` 监听就绪，
首个工具调用一次性吃掉这 55 ms（``sys.modules`` cache 命中后续调用），整体
观感是「IDE 看到 MCP server ready 早 55 ms，第一次调用慢 55 ms，后续都不变」。

类型注解通过 ``from __future__ import annotations`` 转成 PEP 563 lazy strings，
``if TYPE_CHECKING: import httpx`` 让 ty / mypy 等静态检查器仍能解析 ``httpx.AsyncClient``
等符号；运行时 ``httpx`` 仅在使用点的函数体内导入，``sys.modules['httpx']`` 在 MCP
主进程**完全没**调用过 HTTP 时维持 unset 状态（可由
``tests/test_lazy_httpx_r25_2.py::test_module_top_import_does_not_load_httpx`` 验证）。

参考：R23.2（lazy ``psutil`` 同样思路，省 8 ms）、R23.3（lazy ``flasgger.Swagger``，省 75 ms）。

## 函数

### `_ensure_notification_system_loaded() -> tuple[Any, Any]`

首次调用时加载 ``notification_manager`` + ``notification_providers``，幂等。

Returns:
    ``(notification_manager_singleton, initialize_notification_system_fn)``，
    加载失败时返回 ``(None, None)``。

**R325 修复 (cycle-34 #E, R324 follow-up)**: 原来用 ``_notification_
initialized`` flag 控制 short-circuit, 这要求测试必须同时 patch
``_notification_initialized=True`` + ``_notification_manager_singleton``
才能 mock 成功。如果测试只 patch attribute 漏 patch flag, lazy load 会
覆盖 attribute mock (与 R324 web_ui_routes 同源问题)。

修复策略 (与 R324 对齐): **per-attribute null check** — 任一 attribute
已 non-None 就跳过对应赋值, mock 永远不会被 lazy import 覆盖。
``_notification_initialized`` flag 保留为 fast-path 入口, 但不再是 mock
safety 的唯一防线。

### `_coerce_env_str(env_name: str) -> str | None`

从环境变量读取非空字符串。未设置或仅空白时返回 None。

### `_coerce_env_int(env_name: str, lo: int, hi: int) -> int | None`

从环境变量读取 int（带边界校验）。

返回 None 的三种情形：env 未设置 / 解析失败 / 越界。后两种会记
``logger.warning`` 让运维能在日志反查，调用方按 None 走 fallback 路径。

### `_close_async_client_best_effort(client: httpx.AsyncClient | None, owner_loop: asyncio.AbstractEventLoop | None = None) -> None`

尽力关闭异步 HTTP 客户端的连接池。

R25.2: ``client`` 为 ``None`` 时（典型 cold-start：MCP 进程从未调用过 HTTP）直接
返回，避免触发 httpx 模块加载——``client`` 不为 None 意味着调用方早已通过
``get_async_client`` 把 httpx 导入过（``sys.modules`` 命中），此时调用 ``client.is_closed``
与 ``client.aclose()`` 都不会重复加载。

R766: 连接属于创建 client 的事件循环（``owner_loop``）。配置热重载回调在文件
监听线程里执行，此前直接 ``asyncio.run(client.aclose())``——transport 在别的线程
被关掉，拥有它的循环却没有被唤醒，正阻塞在 SSE 读上的 ``_sse_listener`` 要等到
循环因别的事件醒来（最长一个 30 s 轮询周期）才发现连接已断，期间提交的反馈
会因为任务被清理而丢失。``owner_loop`` 仍在运行时，把 ``aclose()`` 交给它
自己执行（``run_coroutine_threadsafe`` 会唤醒循环）。

### `_invalidate_runtime_caches_on_config_change() -> None`

配置变更回调：清空配置缓存 + 关闭 httpx 客户端以便下次重建。

**R118**：原两条 ``except Exception: pass`` 把 cache invalidation
与 http-client teardown 的失败完全静默——这是配置热重载链路上**唯一**
把"新 config 写入" 推到 "运行时实际生效"的入口：

- 第一段失败 → ``_config_cache`` 仍指向旧 config，``get_config()``
  返回 stale 值，热重载等于失效；
- 第二段失败 → ``_sync_client`` / ``_async_client`` 没被 close，
  新请求继续走老 client（老 base_url / 老 timeout / 老 headers），
  连接池资源也累积泄漏。

两种故障都没有任何日志信号，运维 / 维护者只能靠"用户 reload 后行为
没变"来反推。R118 跟 R114 / R117 同 spirit：保持 try/except（不让
callback 异常扩散给 ``ConfigManager`` 注册中心），但加 debug 级日志。

与项目 "fail-loud, no silent skips" 政策（cf. R107-R110 系列）一致。

### `reset_config_cache_for_testing() -> None`

R352 (cycle-39 #C2) · **Test-only**: 清空 ``_config_cache`` + bump
generation, 让下次 ``get_config()`` 重新从 disk 加载。

与 R352 其他 reset helper 同源 — 给 TTL-bound 进程级 cache 暴露测试
隔离 API。

注意: 不同于 ``_invalidate_runtime_caches_on_config_change()`` (生产
路径的 callback), 本函数**只**清 config cache, 不动 HTTP client (因
为后者关闭后会增加测试 fixture 复杂度)。

### `_ensure_config_change_callbacks_registered() -> None`

确保只注册一次配置变更回调

### `get_async_client(config: WebUIConfig) -> httpx.AsyncClient`

获取（或创建）模块级异步 HTTP 客户端，支持连接池复用和自动重试。

只访问本机的 Web UI，所以 ``trust_env=False``：不读 ``HTTP_PROXY`` 之类的环境代理
（httpx 不会自动绕过 localhost）。传了 ``transport`` 时 httpx 本来就不读，写明是为了
不依赖这条实现细节（R782）。

R25.2: ``import httpx`` 在函数体首行，首次调用时触发 ~55 ms 加载并写入
``sys.modules``，后续调用走 cache 几乎零成本；MCP 主进程在收到首个工具调用
前完全不会进入此函数，故 cold-start 不付这 55 ms。

R893: ``verify=False``：这个客户端只请求 ``server_config.get_target_base_url`` 给出的
地址，那是写死的 ``http://`` 本机回环，用不到 TLS。httpx 默认会为每个传输建一个装载
CA 证书包的 SSL 上下文（实测两个客户端合计约 3.2 MiB，异步客户端首次约 12 ms）；这样
改了之后约 1.5 MiB、8 ms。以后要是让它去请求 ``https://`` 地址，要先去掉这里的
``verify=False``。

### `get_sync_client(config: WebUIConfig) -> httpx.Client`

获取（或创建）模块级同步 HTTP 客户端。

R25.2: 与 ``get_async_client`` 同样的延迟加载策略——首次调用付 55 ms，
后续命中 ``sys.modules`` cache。

R893: 同 ``get_async_client``，只请求 ``http://`` 本机回环，``verify=False``（首次
建客户端约 2.9 ms → 0.13 ms）。

### `create_http_session(config: WebUIConfig) -> httpx.Client`

向后兼容：返回同步 httpx.Client。

R25.2: 实际加载延迟到 ``get_sync_client``。

### `is_web_service_running(host: str, port: int, timeout: float = 2.0) -> bool`

TCP 端口检查，验证服务是否在监听

### `_note_health_once(config: WebUIConfig, kind: str, message: str) -> None`

同一个 ``(host, port, kind)`` 只打一次 WARNING。

每次工具调用都会做一遍健康检查，同一个问题不能每次都刷一条日志。

### `_own_version() -> str`

本 MCP 进程所属包的版本号；读不到（源码直接运行）时返回空串。

### `_body_preview(response: Any) -> str`

响应体开头的几十个字符，写进日志帮人认出占着端口的是什么程序。

### `_warn_if_other_version(config: WebUIConfig, theirs: object) -> None`

连上的 Web UI 与本 MCP 进程不是同一个版本时，提醒一次，不拒绝。

多个 IDE 窗口共用一个 Web UI，升级之后旧窗口起的 Web UI 可能还在跑；
这种组合一直能用，所以只提醒。任何一边读不到版本号就不比较
（老版本的 ``/api/health`` 没有 ``version``）。

### `_is_this_web_ui(response: Any, config: WebUIConfig) -> bool`

``GET /api/health`` 的响应是不是本服务的：HTTP 200 且 JSON ``status == "ok"``。

只看 200 不够：别的程序占着这个端口时（8080 上常见的前端开发服务器对任何路径
都回 200 加一页 HTML），会被当成已经在运行的 Web UI，既不启动 Web UI，也看不到
“端口被占用”的提示，任务却发给了那个程序。本服务的每个版本都回
``{"status": "ok"}``，认这个形状不会误伤任何已能正常工作的组合。

永远不抛异常：响应读不出 JSON 也只是“不是本服务”。

### `health_check_service(config: WebUIConfig) -> bool`

HTTP /api/health 检查，验证服务是否正常。

“正常”指 HTTP 200 且响应是本服务的 ``{"status": "ok", ...}``，见
``_is_this_web_ui``；别的程序占着端口并回 200 不算。

R25.2: ``except httpx.HTTPError`` 在函数体内引用 ``httpx``，但走到这一步前
``create_http_session(config)`` 必然已通过 ``get_sync_client`` 把 httpx 加载好
并写入 ``sys.modules``——异常处理器读取 ``httpx.HTTPError`` 时模块全局命名空间
走 LEGB 查询，``httpx`` 是模块级名（来自 ``TYPE_CHECKING`` block 在运行期不存在），
所以这里需要再次本地 import 把 ``httpx`` 引入函数局部命名空间。

### `register_pre_shutdown_hook(hook: Callable[[], None]) -> None`

R905：登记一个在 ``ServiceManager.cleanup_all`` 终止任何服务进程**之前**运行的回调。

``cleanup_all`` 是 atexit、``server.cleanup_services``（Ctrl-C、异常重试）以及管理器自己
的信号处理（它在主线程创建时才装得上）共同经过的一步。需要在 Web UI 还活着的时候做点事
（关掉本进程还在等的任务）的模块把回调挂在这里，不用各自去抢 atexit 的先后顺序。
同一个回调只登记一次。

### `unregister_pre_shutdown_hook(hook: Callable[[], None]) -> None`

R905：``register_pre_shutdown_hook`` 的反操作；回调没登记过就什么也不做。

### `invalidate_web_ui_config_cache() -> None`

CR#16 F-5：清空 ``get_web_ui_config()`` 的 TTL 缓存（public helper）。

用途
----
* **测试**：单测里改了 env 或 config 后想立刻看到新值，调一次本函数比
  reach 到 ``_config_cache`` private dict 更稳——后者一旦改 shape
  （比如加新字段），所有测试都得改；
* **运行时**：custom hot-reload flow / 外部脚本写完 config.toml 后
  想强制 next call 重读，比起 ``_invalidate_runtime_caches_on_config_change``
  副作用面更小（不重置 http client / 不 ``_config_cache_generation += 1``，
  只是让下一次 ``get_web_ui_config()`` cache miss 重新 load）。

线程安全：仍走 ``_config_cache_lock``——与 ``get_web_ui_config()``
的写路径一致，绝不和并发读者打架。

向后兼容
----
本函数不替换 ``_invalidate_runtime_caches_on_config_change``；它是更
窄的工具，只动 web_ui config cache 一项。需要清空 http client / 触发
generation bump 时仍调原 helper。

### `get_web_ui_config() -> tuple[WebUIConfig, int]`

加载 Web UI 配置（带 10s TTL 缓存），返回 (WebUIConfig, auto_resubmit_timeout)。

并发模型：cache fetch 与 cache write 都在 ``_config_cache_lock`` 内，
但 load（含 toml 读 + Pydantic 校验）刻意不在锁内，避免 IO 阻塞所有
并发读。代价：两个 cache miss 的 thread 同时 load 时只是各 load 一次
（结果一致，最后写入谁都行），但要防一种更隐蔽的 race：

T1: cache miss → 拿到 ``gen_at_start = G``
T1: 释放锁，开始 load（耗时 IO）
T2: ``_invalidate_runtime_caches_on_config_change`` 触发（如 config.toml
    被外部编辑），cache 清空 + ``_config_cache_generation`` += 1（→ G+1）
T1: load 完毕（用的是新文件 *或* 旧文件，看 OS 调度），尝试写回缓存

如果 T1 用的是旧文件值，又写回缓存，则 T3 读取时拿到 stale value——
invalidate 被沉默地撤销。修复：T1 写回前 re-check
``_config_cache_generation == gen_at_start``；不匹配则丢弃 cache write
（仍正常返回 result 给 T1 自己，因为 T1 的语义只是"我现在需要值"）。

后续 T3 进来会再 cache miss → 拿到 G+1 → 重新 load 一次 → 拿到新值。

### `_web_ui_child_env() -> dict[str, str]`

Web UI 子进程的环境：继承当前环境，标准输出 / 错误固定成 UTF-8 且不会抛编码异常（R786）。

子进程的 stdout 是 ``DEVNULL``、stderr 是 UTF-8 的日志文件，但 Python 并不看这些：
``sys.stdout`` 的编码取自本机语言环境——Windows 上重定向后是 ANSI 代码页（cp1252、
cp936 ……），``LANG=C`` 的容器里是 ASCII——错误处理是 ``strict``。子进程启动时的中文和
emoji 提示编码不了就抛 ``UnicodeEncodeError``，进程在服务器起来之前退出，这边只看到
健康检查一直不通过。``backslashreplace`` 让任何字符都不会抛；stderr 写进的日志文件由父进程
以 UTF-8 打开，这样内容和编码也一致。

### `_get_web_ui_log_path(script_dir: Path) -> Path | None`

获取 Web UI 子进程日志文件路径，自动创建 logs 目录并截断过大文件。

logs 目录建不出来（例如包目录只读）时返回 ``None``，调用方丢弃子进程日志。

### `_is_port_available(host: str, port: int) -> bool`

检测 ``(host, port)`` 是否可被 bind（pre-flight check）。

why：
    ``start_web_service`` 历史上靠 15s health-check loop 间接发现
    端口冲突——如果用户的 8080 已被另一个进程占用，子进程会立刻
    因 ``OSError: [Errno 48] Address already in use`` 退出，但调用
    方要等满 ``max_wait = 15s`` 才看到 ``ServiceTimeoutError``，错
    误码也是不太精确的 ``"start_timeout"`` —— 用户搞不清是端口冲突
    还是 Flask 启动慢，文档里的 troubleshooting 章节专门写过这条。

    Pre-flight ``socket.bind`` 在子进程启动前先验证端口可用，命中
    EADDRINUSE 时立刻报 ``port_in_use``、错误码精确、用户体验
    从"等 15s 然后看 timeout"变成"立刻收到端口被占的明确提示"。

TOCTOU 说明：
    bind 后立刻关闭再交给子进程 bind，存在窗口被别的进程抢占的
    race，但这个 race 在用户实际场景几乎不存在（用户常态是"我
    前一个 Web UI 还在跑"，不是"我此刻刻意起两个互相竞争的
    binding"）。即使发生，子进程依然会 fail-fast 抛 OSError，
    然后 ``except Exception`` 分支会兜底转成 ``start_failed``，
    没有比 pre-flight 之前更糟。

返回：
    ``True``：端口可用；``False``：端口被占用 / 不可绑定（权限不足、
    非法 host 等）。

### `start_web_service(config: WebUIConfig, script_dir: Path) -> None`

启动 Flask Web UI 子进程，含健康检查。

进程内串行：几个 ``interactive_feedback`` 同时冷启动时，只有第一个会起子进程，
其余等它起完，在锁里重新判断服务是否已在运行，不重复起、也不会因为撞上别的线程
的端口探测而误报 ``port_in_use``。

等待健康检查期间子进程退出了（导入出错、端口在预检之后被抢走……）就不再等满 15 秒：
先再查一次健康（另一个 MCP 进程的 Web UI 可能已经在应答），仍不通就抛
``ServiceUnavailableError(code="process_exited")``，消息写明退出码和日志文件。

### `_start_web_service_locked(config: WebUIConfig, script_dir: Path) -> None`

### `update_web_content(summary: str, predefined_options: list[str] | None, task_id: str | None, auto_resubmit_timeout: int, config: WebUIConfig) -> None`

POST /api/update 更新 Web UI 内容。

R25.2: 函数体首行 ``import httpx`` 把 httpx 引入函数局部命名空间，
保证后续 ``except httpx.TimeoutException / ConnectError / HTTPError`` 可以
解析符号；首次调用与首个 interactive_feedback 工具调用同步发生，付一次性 ~55 ms。

### `async ensure_web_ui_running(config: WebUIConfig, client: Any | None = None) -> None`

检查并自动启动 Web UI 服务（异步）。

``client`` 允许 ``interactive_feedback`` 复用本次调用已取出的
AsyncClient，避免健康检查和后续 POST /api/tasks 分别做一次
singleton lookup；未传入时保持历史行为。

``/api/health`` 的响应必须是本服务的（见 ``_is_this_web_ui``）才算“已经在运行”；
别的程序占着端口并回 200 时走启动流程，``start_web_service`` 发现端口被占用后
抛 ``port_in_use``，而不是把任务发给那个程序。

R888：先做一次 TCP 预检（``health_check_service`` 同款），端口上没有任何进程在
听就不发 HTTP 探测，直接去启动。``get_async_client`` 的传输层带
``retries=max_retries``，对“连接被拒绝”httpcore 按固定退避（0 / 0.5 / 1.0 s）
重试，默认 3 次共白等 1.5 s；而真正起 Web UI 子进程到能连只要约 0.2 s，所以
冷启动后的第一次调用要 2.0 s 才看得到页面，预检后是 0.5 s 左右。

### `cleanup_http_clients() -> None`

清理 HTTP 客户端（供 server.cleanup_services 调用）。

**R118**：原 ``except Exception: pass`` 把 ``_sync_client.close()``
异常完全静默——这是 ``server.cleanup_services()`` 路径上**唯一**
清理同步 HTTP client 连接池的入口，静默失败意味着 TCP socket /
keep-alive 连接 / HTTP/2 stream 状态有可能泄漏却没有任何信号
（症状：进程退出后 FD 仍未释放、kernel TIME_WAIT 堆积）。

与 R117 ``BarkNotificationProvider.close()`` 同一 spirit：保持
try/except 不让异常打断 cleanup chain（异步 client 还要继续清），
但 debug 日志便于排查 "为什么我的 ai-intervention-agent 进程退出
后 FD 不释放"。

## 类

### `class ServiceManager`

服务进程生命周期管理器（线程安全单例）

#### 方法

##### `__init__(self)`

##### `register_process(self, name: str, process: subprocess.Popen, config: WebUIConfig) -> None`

##### `unregister_process(self, name: str) -> None`

##### `get_process(self, name: str) -> subprocess.Popen | None`

##### `is_process_running(self, name: str) -> bool`

##### `terminate_process(self, name: str, timeout: float = 5.0) -> bool`

##### `cleanup_all(self, shutdown_notification_manager: bool = True) -> None`

##### `get_status(self) -> dict[str, dict]`
