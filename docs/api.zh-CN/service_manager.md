# service_manager

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/service_manager.md`](../api/service_manager.md)

Web 服务编排层：进程生命周期、HTTP 客户端、Web UI 启动与健康检查。

``httpx`` 只在 ``get_async_client``、``get_sync_client``、``health_check_service``、
``update_web_content`` 等函数体内导入，不在模块顶层。MCP 主进程在首个工具调用前通常
不需要 HTTP；冷启动可省掉 httpx 及依赖的一次加载（macOS M1 / Python 3.11 上约 55 ms）。
类型注解用 ``from __future__ import annotations``；静态检查用 ``if TYPE_CHECKING: import httpx``。
见 ``tests/test_lazy_httpx_r25_2.py``。

## 函数

### `_ensure_notification_system_loaded() -> tuple[Any, Any]`

首次调用时加载 ``notification_manager`` + ``notification_providers``，幂等。

Returns:
    ``(notification_manager_singleton, initialize_notification_system_fn)``，
    加载失败时，没被 patch 的那一项是 ``None``。

任一模块级属性已有非 ``None`` 值时不再覆盖，测试里只 patch 属性、不改初始化标记时，
懒加载不会冲掉 mock。``_notification_initialized`` 仍作快速路径，但不是 mock 的唯一保障。

### `_coerce_env_str(env_name: str) -> str | None`

从环境变量读取非空字符串。未设置或仅空白时返回 None。

### `_coerce_env_int(env_name: str, lo: int, hi: int) -> int | None`

从环境变量读取 int（带边界校验）。

返回 None 的三种情形：env 未设置 / 解析失败 / 越界。后两种会记
``logger.warning`` 让运维能在日志反查，调用方按 None 走 fallback 路径。

### `_close_async_client_best_effort(client: httpx.AsyncClient | None, owner_loop: asyncio.AbstractEventLoop | None = None) -> None`

尽力关闭异步 HTTP 客户端的连接池。

``client`` 为 ``None`` 时直接返回，避免为关连接去加载 httpx。

异步客户端属于创建它的事件循环（``owner_loop``）。配置热重载可能在别的线程里关连接；
若用 ``asyncio.run`` 在错误循环上 ``aclose()``，SSE 读可能长时间不知道连接已断。
``owner_loop`` 仍在跑时，用 ``run_coroutine_threadsafe`` 在该循环上关闭。

### `_invalidate_runtime_caches_on_config_change() -> None`

配置变更回调：清空配置缓存 + 关闭 httpx 客户端以便下次重建。

配置热重载后要清空 TTL 缓存并重建 httpx 客户端。任一步失败只记 DEBUG，不让异常冒回
``ConfigManager``：缓存段失败时 ``get_config()`` 可能仍返回旧值；客户端段失败时新请求
可能仍走旧连接池。

### `reset_config_cache_for_testing() -> None`

仅供测试：清空 ``_config_cache`` 并增加 generation，使下次 ``get_web_ui_config()`` 不用缓存。

与 ``_invalidate_runtime_caches_on_config_change()`` 不同：不关 HTTP 客户端，免得测试夹具变复杂。

### `_ensure_config_change_callbacks_registered() -> None`

确保只注册一次配置变更回调

### `get_async_client(config: WebUIConfig) -> httpx.AsyncClient`

获取（或创建）模块级异步 HTTP 客户端，支持连接池复用和自动重试。

只访问 Web UI（默认在本机；``network_security.bind_interface`` 设成具体地址时就是那个
地址），所以 ``trust_env=False``：不读 ``HTTP_PROXY`` 之类的环境代理（httpx 不会自动绕过
localhost）。传了 ``transport`` 时 httpx 本来就不读，写明是为了不依赖这条实现细节。

请求钩子 ``add_token_to_request_async``：Web UI 不在回环地址时，每个请求带上
``network_security.api_token``（Web UI 监听本机以外的地址时它要求这个令牌）；
回环地址不带，见 ``web_ui_auth``。

首次调用时在函数体内 ``import httpx``。

``verify=False``：只请求 ``server_config.get_target_base_url`` 给出的
``http://`` 地址，用不到 TLS。httpx 默认会为每个传输建一个装载
CA 证书包的 SSL 上下文（实测两个客户端合计约 3.2 MiB，异步客户端首次约 12 ms）；这样
改了之后约 1.5 MiB、8 ms。以后要是让它去请求 ``https://`` 地址，要先去掉这里的
``verify=False``。

### `get_sync_client(config: WebUIConfig) -> httpx.Client`

获取（或创建）模块级同步 HTTP 客户端。

与 ``get_async_client`` 一样在函数体内导入 httpx，只访问 Web UI 的 ``http://`` 地址
（``verify=False``），并在 Web UI 不在回环地址时带上 ``network_security.api_token``。

### `create_http_session(config: WebUIConfig) -> httpx.Client`

向后兼容：返回同步 httpx.Client。

实际客户端由 ``get_sync_client`` 创建。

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
（老版本的 ``/api/health`` 没有 ``version``）。``kept`` 说明为什么没有换掉它。

### `_switch_is_on(value: object) -> bool`

A switch of ``config.toml`` that is on unless the file clearly says it is off.

Off are ``False``, ``0`` and the words ``false``, ``0``, ``no``, ``n``, ``off`` and
``disabled`` in any case. A missing key, ``None`` or a value that means nothing leaves the
switch on, so a typo never turns a feature off, and a bad value never raises.

### `reset_web_ui_check_memory_for_testing() -> None`

Forget which Web UI notes were logged and which ports were tried for a replacement.

Both lists live as long as the process. A test that left a port in them would change what the
next test sees on the same port number.

### `_release_numbers(text: object) -> tuple[int, ...] | None`

The release part of a version such as ``1.10.0`` as numbers, without trailing zeros.

``1.9.1rc1``, ``1.9.1.dev0`` and ``1.9.1+local`` all give ``(1, 9, 1)``: the comparison is
about releases, so a pre-release of a version counts as that version. Anything that does not
start with a number gives ``None``.

### `_is_older_than_this_process(theirs: object) -> bool`

Does ``theirs`` name a release that is older than the one this process runs?

``False`` when either side has no version that can be read: a Web UI that does not say what it
is (an old release, or another program) is never replaced.

### `_reported_version(response: Any) -> object`

The ``version`` of an ``/api/health`` answer; ``None`` when there is none.

### `_no_task_is_open(session: httpx.Client, base_url: str) -> bool | None`

Does the Web UI at ``base_url`` hold no task at all? ``None`` when it cannot be told.

A task that is waiting, shown or just answered (the Web UI forgets an answered task after about
ten seconds) belongs to a person or to an MCP process that has not picked up the answer yet.
Only an empty list means that stopping the Web UI takes nothing from anybody.

### `_web_ui_now(config: WebUIConfig, session: httpx.Client, base_url: str) -> tuple[str, object]`

What is on the port now: ``("up", version)``, ``("gone", None)`` or ``("error", None)``.

Only a refused connection says that nothing listens. A timeout or an error status does not: the
Web UI may be slow, and a slow Web UI must not be treated as one that is gone.

### `_replace_older_web_ui(config: WebUIConfig, theirs: str) -> str`

Stop the Web UI on the port when it is older than this process and nobody uses it.

Why: the Web UI outlives the MCP process that started it, and every IDE window reuses it. After
an upgrade, the old Web UI answered for as long as it ran, and nothing of the new release
reached the person: the sign-in page, the lease that ends a Web UI nobody uses, the fixes of
the page. The only way out was to find the process and stop it by hand.

The rules, each one a reason not to touch a program:

* ``theirs`` is an older release than this process (``_is_older_than_this_process``);
* the Web UI is on this computer (a loopback or wildcard ``host``): a Web UI on another
  computer is not ours to stop;
* ``/api/health`` still says ``theirs`` just before the stop. A Web UI that is gone, or that
  says another release, was replaced in the meantime by another call: there is nothing left to
  stop, and the caller carries on as if no Web UI was there;
* ``GET /api/tasks`` answers in the shape of this Web UI and lists no task at all
  (``_no_task_is_open``), so nobody loses a question or an answer. This is the last look
  before the stop. Between the look and the stop, a few milliseconds long, another MCP process
  could still add a task. The new Web UI does not take it over: a Web UI saves its tasks in its
  own package directory (``data/tasks-<port>.json``), and a new release runs from another
  directory. A process of the new release that waits for the task gets "not found" and tells
  the agent to call the tool again (``_fetch_result`` in ``server_feedback``). A waiting
  process of the old release starts a Web UI of its own after about ten seconds
  (``_WebUILossWatch``), and that one reads the file;
* this process stops a Web UI on this port once, so a Web UI that does not go away is not asked
  again with every tool call.

One replacement runs at a time in a process: a call that arrives while another one stops the
Web UI waits, and then finds the Web UI gone.

Return ``"replaced"`` when there is nothing left to stop (the caller starts a Web UI of this
release, or finds the one that another call started), ``"busy"`` when a task keeps the old one
for now (the caller asks again at the next call), and ``"kept"`` for every other case: the
caller reuses the Web UI as before. Never raises.

### `_is_this_web_ui(response: Any, config: WebUIConfig) -> bool`

``GET /api/health`` 的响应是不是本服务的：HTTP 200 且 JSON ``status == "ok"``。

只看 200 不够：别的程序占着这个端口时（8080 上常见的前端开发服务器对任何路径
都回 200 加一页 HTML），会被当成已经在运行的 Web UI，既不启动 Web UI，也看不到
“端口被占用”的提示，任务却发给了那个程序。本服务的每个版本都回
``{"status": "ok"}``，认这个形状不会误伤任何已能正常工作的组合。

``warn_about_version`` 为假时不提醒版本不同：调用方要先决定是不是换掉它
（``_replace_older_web_ui``），再自己提醒。

永远不抛异常：响应读不出 JSON 也只是“不是本服务”。

### `health_check_service(config: WebUIConfig) -> bool`

HTTP /api/health 检查，验证服务是否正常。

“正常”指 HTTP 200 且响应是本服务的 ``{"status": "ok", ...}``，见
``_is_this_web_ui``；别的程序占着端口并回 200 不算。

本函数体内再 ``import httpx``，以便 ``except httpx.HTTPError`` 能解析类型（模块顶层运行时不导入 httpx）。

### `register_pre_shutdown_hook(hook: Callable[[], None]) -> None`

登记在 ``ServiceManager.cleanup_all`` 终止子进程之前执行的回调。

``cleanup_all`` 是 atexit、``server.cleanup_services``（Ctrl-C、异常重试）以及管理器自己
的信号处理（它在主线程创建时才装得上）共同经过的一步。需要在 Web UI 还活着的时候做点事
（关掉本进程还在等的任务）的模块把回调挂在这里，不用各自去抢 atexit 的先后顺序。
同一个回调只登记一次。

### `unregister_pre_shutdown_hook(hook: Callable[[], None]) -> None`

取消 ``register_pre_shutdown_hook`` 登记的回调；未登记则不做任何事。

### `keep_web_ui_lease(config: WebUIConfig) -> None`

告诉 ``config`` 指向的 Web UI“本进程在用你”，并在后台持续续租。立即返回。

``ensure_web_ui_running`` 每次确认 Web UI 在运行时调用。失败只记日志，不影响调用方。

### `release_web_ui_lease() -> dict[str, Any] | None`

停止续租并释放租约，返回 Web UI 的答复（``{"leases": 还有效的租约数, "exiting": …}``）。

本进程没持有租约、或 Web UI 没答复时返回 ``None``。退出路径（``cleanup_all``、SIGTERM 收尾）
调用；重复调用什么都不做。

### `_others_still_use_web_ui(answer: dict[str, Any] | None) -> bool`

``release_web_ui_lease`` 的答复是否说明还有别的进程持有有效租约。

### `invalidate_web_ui_config_cache() -> None`

清空 ``get_web_ui_config()`` 的 TTL 缓存（公开 helper）。

测试里改环境变量或配置后可立刻重读。运行时若只需强制下次调用重载 Web UI 配置、
不关 HTTP 客户端、不增加 ``_config_cache_generation``，可用本函数；完整热重载仍用
``_invalidate_runtime_caches_on_config_change``。在 ``_config_cache_lock`` 内执行，与
``get_web_ui_config()`` 写路径一致。

### `get_web_ui_config() -> tuple[WebUIConfig, int]`

加载 Web UI 配置（带 10s TTL 缓存），返回 (WebUIConfig, auto_resubmit_timeout)。

并发模型：cache fetch 与 cache write 都在 ``_config_cache_lock`` 内，
但 load（读各配置段并做 Pydantic 校验）刻意不在锁内，避免它占着锁阻塞所有
并发读。代价：两个 cache miss 的 thread 同时 load 时只是各 load 一次
（结果一致，最后写入谁都行），但要防一种更隐蔽的 race：

T1: cache miss → 拿到 ``gen_at_start = G``
T1: 释放锁，开始 load（耗时 IO）
T2: ``_invalidate_runtime_caches_on_config_change`` 触发（如 config.toml
    被外部编辑），cache 清空 + ``_config_cache_generation`` += 1（→ G+1）
T1: load 完毕（用的是新文件 *或* 旧文件，看 OS 调度），尝试写回缓存

如果 T1 用的是旧文件值，又写回缓存，则 T3 读取时拿到 stale value。
invalidate 被沉默地撤销。修复：T1 写回前 re-check
``_config_cache_generation == gen_at_start``；不匹配则丢弃 cache write
（仍正常返回 result 给 T1 自己，因为 T1 的语义只是"我现在需要值"）。

后续 T3 进来会再 cache miss → 拿到 G+1 → 重新 load 一次 → 拿到新值。

### `_web_ui_child_env() -> dict[str, str]`

Web UI 子进程的环境：继承当前环境，标准输出 / 错误固定成 UTF-8 且不会因编码抛错。

子进程的 stdout 是 ``DEVNULL``、stderr 是 UTF-8 的日志文件，但 Python 并不看这些：
``sys.stdout`` 的编码取自本机语言环境（Windows 上重定向后是 ANSI 代码页（cp1252、
cp936 ……），``LANG=C`` 的容器里是 ASCII）；错误处理是 ``strict``。子进程启动时的中文和
emoji 提示编码不了就抛 ``UnicodeEncodeError``，进程在服务器起来之前退出，这边只看到
健康检查一直不通过。``backslashreplace`` 让任何字符都不会抛；stderr 写进的日志文件由父进程
以 UTF-8 打开，这样内容和编码也一致。

### `_get_web_ui_log_path(script_dir: Path) -> Path | None`

获取 Web UI 子进程日志文件路径，自动创建 logs 目录并截断过大文件。

logs 目录建不出来（例如包目录只读）时返回 ``None``，调用方丢弃子进程日志。

### `_detached_spawn_kwargs(platform: str = sys.platform) -> dict[str, Any]`

``Popen`` 的参数：让 Web UI 进到自己的会话里（只在 POSIX 上）。

不这样做，Web UI 和启动它的 MCP 进程同属一个进程组；宿主对进程组发的信号（关窗口、
Ctrl-C）会连它一起带走，别的窗口正在用它。Windows 没有这个参数，行为不变。

### `_is_port_available(host: str, port: int) -> bool`

检测 ``(host, port)`` 是否可被 bind（pre-flight check）。

启动子进程前用 ``socket.bind`` 探测端口是否可用；已占用时立刻报 ``port_in_use``，
不必等满健康检查超时。bind 后马上关闭 socket，存在极短的抢占窗口；子进程若仍
bind 失败会按启动失败处理。

返回 ``True`` 表示可绑定；``False`` 表示占用、权限不足或 host 非法等。

### `_start_lock_file(config: WebUIConfig) -> Path | None`

The file that the MCP processes of this user lock while one of them starts the Web UI.

It sits next to ``config.toml``, a directory that belongs to the user and that every one of
their MCP processes (and every release) shares, with the port in its name: a Web UI on
another port is another Web UI. ``None`` when the directory cannot be told.

### `_try_lock(fd: int) -> bool`

Take the exclusive lock on the open file ``fd`` if nobody holds it; ``True`` if taken.

Raises ``OSError`` when the file system cannot lock at all (a network share): the caller then
goes on without a lock and does not wait for one.

### `_take_file_lock(path: Path, seconds: float) -> int | None`

Wait up to ``seconds`` for the exclusive lock on ``path``; the open file, or ``None``.

The lock belongs to the process, not to a file name: when the process ends, even with
``kill -9``, the system lets it go, so a crashed process never leaves a lock behind. The file
is not inherited by a child process (``os.open`` makes it non-inheritable, and the Web UI is
started with ``close_fds=True``): a Web UI that lives for hours must not keep the lock.

### `_release_file_lock(fd: int) -> None`

Let go of the lock taken by ``_take_file_lock`` (closing the file does it).

### `_one_mcp_process_starts_the_web_ui(config: WebUIConfig) -> Generator[None]`

Hold, for the ``with`` block, the lock that makes MCP processes start the Web UI one by one.

Two IDE windows can ask for a Web UI in the same second while none runs. Without this lock
both started one: the second one's port probe collided with the first one's (``port_in_use``),
or its Web UI lost the port and exited while the first was not answering yet
(``process_exited``). The caller got "call the tool again" for a start that was fine, in
about one of four starts at the same moment. With the lock, the second process waits, then
finds the Web UI that the first one started, and uses it.

It is a help and not a requirement: when the file cannot be locked (no such directory, a
file system without locks) or the other start takes longer than ``_START_LOCK_WAIT_SECONDS``,
the block runs without the lock, as it did before.

### `start_web_service(config: WebUIConfig, script_dir: Path) -> None`

启动 Flask Web UI 子进程，含健康检查。

进程内串行：几个 ``interactive_feedback`` 同时冷启动时，只有第一个会起子进程，
其余等它起完，在锁里重新判断服务是否已在运行，不重复起、也不会因为撞上别的线程
的端口探测而误报 ``port_in_use``。

进程之间也串行（``_one_mcp_process_starts_the_web_ui``）：两个 IDE 窗口的 MCP 进程在
同一秒里冷启动时，后到的先等先到的起完，再用它起的 Web UI。

等待健康检查期间子进程退出了（导入出错、端口在预检之后被抢走……）就不再等满 15 秒：
先再查一次健康（另一个 MCP 进程的 Web UI 可能已经在应答），仍不通就抛
``ServiceUnavailableError(code="process_exited")``，消息写明退出码和日志文件。

### `_start_web_service_locked(config: WebUIConfig, script_dir: Path) -> None`

### `update_web_content(summary: str, predefined_options: list[str] | None, task_id: str | None, auto_resubmit_timeout: int, config: WebUIConfig) -> None`

POST /api/update 更新 Web UI 内容。

函数体内 ``import httpx``，供 ``except httpx.*`` 使用。

### `async ensure_web_ui_running(config: WebUIConfig, client: Any | None = None) -> None`

检查并自动启动 Web UI 服务（异步）。

``client`` 允许 ``interactive_feedback`` 复用本次调用已取出的
AsyncClient，避免健康检查和后续 POST /api/tasks 分别做一次
singleton lookup；未传入时保持历史行为。

``/api/health`` 的响应必须是本服务的（见 ``_is_this_web_ui``）才算“已经在运行”；
别的程序占着端口并回 200 时走启动流程，``start_web_service`` 发现端口被占用后
抛 ``port_in_use``，而不是把任务发给那个程序。

已在运行的 Web UI 比本 MCP 服务旧、在本机、又没有任何任务时，会被停掉并换成当前版本
（``_replace_older_web_ui``）。``web_ui.replace_older_web_ui`` 为 false 时不换：继续复用它，
并提醒一次。

端口上没有监听进程时不发 HTTP 健康检查，直接尝试启动 Web UI，避免 httpx 对
“连接被拒绝”的多轮重试拖长冷启动等待。

### `cleanup_http_clients() -> None`

关闭同步和异步 HTTP 客户端（供 ``server.cleanup_services`` 调用）。

同步客户端的 ``close()`` 失败只记 DEBUG，不打断后面的异步客户端清理。

## 类

### `class ServiceManager`

服务进程生命周期管理器（线程安全单例）

#### 方法

##### `__init__(self)`

##### `register_process(self, name: str, process: subprocess.Popen, config: WebUIConfig) -> None`

##### `unregister_process(self, name: str) -> None`

##### `forget_process(self, name: str) -> None`

不再管这个进程：既不发信号也不等它退出，只关掉本进程这一侧的管道并注销。

别的 MCP 进程还在用这个 Web UI 时调用。Web UI 在自己的会话里，本进程退出后由
init 接管；最后一个持有者走后它自己退出。

##### `get_process(self, name: str) -> subprocess.Popen | None`

##### `is_process_running(self, name: str) -> bool`

##### `terminate_process(self, name: str, timeout: float = 5.0) -> bool`

##### `cleanup_all(self, shutdown_notification_manager: bool = True) -> None`

##### `get_status(self) -> dict[str, dict]`
