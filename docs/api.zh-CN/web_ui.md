# web_ui

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui.md`](../api/web_ui.md)

Web 反馈界面 - Flask Web UI，支持多任务、文件上传、通知、安全机制。

## 函数

### `get_config() -> Any`

Lazy proxy for the global ConfigManager.

``config_manager`` constructs its global ``ConfigManager()`` at module import
time, and that path imports ``shared_types`` / Pydantic section models.
``web_ui`` only needs configuration once an instance is rendering or handling
a route, so keep the public ``web_ui.get_config`` patch surface but defer the
heavy import until first use.

### `_version_from_unparsable_pyproject(content: str) -> str | None`

``tomllib`` 读不了的 ``pyproject.toml``：只在 ``[project]`` 表里按行找名字和版本。

名字不是本项目的、没有 ``[project]`` 表、或表里缺名字 / 版本都返回 ``None``。
不看别的表：``[tool.ruff]`` 的 ``target-version``、``[tool.commitizen]`` 的
``version`` 都不是本项目的版本号。

### `get_project_version() -> str`

读取本包版本号，结果用 ``lru_cache`` 缓存。

依次尝试：``importlib.metadata.version``（已安装包）、仓库根目录的
``pyproject.toml``（``Path(__file__).parents[2]``，且 ``project.name`` 须
为本项目）。都失败则返回 ``"unknown"``。

### `_read_inline_locale_json(locale_path_str: str) -> str | None`

读取 locale JSON 并返回紧凑 JSON 字符串，供首屏 ``window._AIIA_INLINE_LOCALE`` 内联。

成功返回 ``json.dumps(..., ensure_ascii=False, separators=(",", ":"))``；失败返回 ``None``，
前端改走 fetch。路径用 ``str`` 入参以便 ``lru_cache`` 键稳定。文件来自内置 ``static/locales/``，
非用户输入。模板侧仍需防 ``</script>`` 截断（见 ``web_ui.html``）。

### `_is_swagger_enabled_via_env() -> bool`

检查 ``AI_AGENT_ENABLE_SWAGGER`` 环境变量是否启用 Swagger UI。

模块级函数，便于测试 patch 和在 ``__init__`` 之前读取环境变量。

取值约定：
- 设置为 ``"1"`` / ``"true"`` / ``"yes"`` / ``"on"``（大小写不敏感、首
  尾空白 strip）→ 启用，``__init__`` 同步 import flasgger + 实例化 Swagger，
  cold start +75 ms 但 ``/apidocs/`` 真实可用。
- 其它任何取值（空串 / 未设置 / ``"0"`` / ``"false"`` / 其它字符串）→ 禁
  用，``__init__`` 跳过 flasgger 完全，注册 fallback ``/apidocs/`` 路由
  返回轻量级 HTML 提示页面。

Returns:
    bool: 是否启用 Swagger UI。

### `_task_predefined_options_defaults(task: Any) -> Any`

Return task option defaults without eager fallback allocation.

### `_task_remaining_time(task: Any, now_monotonic: float) -> int`

Return task remaining time, reusing a caller-provided monotonic snapshot.

### `_render_plain_text_fallback(text: str) -> str`

把消息原样放进一个 ``<pre><code>``（已转义），不做任何 Markdown 处理。

只用 ``pre`` / ``code`` 和 ``pre`` 上的 ``class``：VS Code webview 的
``sanitizePromptHtml`` 会删掉 ``style``，所以换行靠 ``webview.css`` 里已有的
``.markdown-content pre code { white-space: pre-wrap }``，不靠内联样式。

### `_warn_plain_text(length: int, what: str, detail: str = '') -> None`

记一行日志：这条消息改用纯文本显示。只记长度，不记消息内容。

### `_compute_file_version(file_path_str: str) -> str`

根据文件 mtime 生成 8 位版本字符串，按 ``file_path_str`` 缓存。

使用 ``str`` 而不是 ``Path`` 作为 cache key，因为 ``Path`` 的 ``__hash__`` 比
``str`` 的更慢；外层调用方传 ``str(path)`` 即可。

缓存语义与 ``_read_inline_locale_json`` 一致：进程级缓存，文件改动需重启进程
才能反映新 mtime；dev 重启 web_ui subprocess 已是日常操作，prod 部署后文件
不变所以缓存命中率 100%。

### `_get_module_static_dir() -> Path`

返回 ``web_ui.py`` 同目录下的 ``static/`` 路径，模块级 lru_cache 一次。

``__init__`` 会设置 ``self._static_dir``；未走 ``__init__`` 的测试对象走此 fallback。

### `_server_bind_without_reverse_dns(server: Any) -> None`

``HTTPServer.server_bind`` without the reverse lookup of the bind address.

### `ensure_bind_without_reverse_dns() -> bool`

Keep Werkzeug's dev server from reverse-resolving its bind address; ``True`` if patched.

``HTTPServer.server_bind`` stores ``socket.getfqdn(host)`` as ``server_name``, a
name nothing here reads. On macOS 15 and later that lookup of ``127.0.0.1`` blocks
for about 35 s in every process whose Python is not uv's (Homebrew, python.org,
pyenv), so the Web UI started listening after the 15 s wait of
``start_web_service`` had given up. A Werkzeug that overrides ``server_bind``
itself is left alone, and so is our own override: calling this again is a no-op.

### `keep_stdio_from_raising() -> None`

让 ``stdout`` / ``stderr`` 在无法编码字符时不抛 ``UnicodeEncodeError``。

``run()`` 在启动服务器之前用 ``print`` 输出中文提示和 emoji。标准输出的编码取自本机语言
环境，错误处理是 ``strict``：Windows 上重定向后是 ANSI 代码页（cp1252、cp936 ……），
``LANG=C`` 的容器里是 ASCII，编码不了就抛 ``UnicodeEncodeError``，进程在服务器起来之前
退出。提示只是给人看的，不该决定服务器起不起得来：编码不了的字符改成转义序列。

只改错误处理，不动编码，所以在 UTF-8 的终端里输出和以前完全一样。流不支持
``reconfigure``（被替换成别的对象，或者是 ``None``）时什么都不做。

### `web_feedback_ui(prompt: str, predefined_options: list[str] | None = None, task_id: str | None = None, auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT, output_file: str | None = None, host: str = DEFAULT_BIND_INTERFACE, port: int = 8080, external_base_url: str = '', mdns_hostname: str = MDNS_DEFAULT_HOSTNAME, trusted_hosts: list[str] | None = None) -> FeedbackResult | None`

创建 ``WebFeedbackUI`` 并 ``run()``；可选把结果写入 ``output_file``（JSON）。

``output_file`` 非空时写盘后返回 ``None``，否则返回 ``FeedbackResult``。

## 类

### `class WebFeedbackUI`

Flask Web 反馈界面：安全头、任务与反馈 API、静态资源、系统端点。

行为由 ``SecurityMixin``、``MdnsMixin`` 与各 ``*RoutesMixin`` 组合；``index`` /
``/api/config`` / health / close 等路由在本类 ``setup_routes`` 内注册。

#### 方法

##### `__init__(self, prompt: str, predefined_options: list[str] | None = None, task_id: str | None = None, auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT, host: str = DEFAULT_BIND_INTERFACE, port: int = 8080, external_base_url: str = '', mdns_hostname: str = MDNS_DEFAULT_HOSTNAME, trusted_hosts: list[str] | None = None)`

初始化 Flask 应用、安全策略、路由

##### `setup_markdown(self) -> None`

初始化 Markdown 渲染状态（扩展列表见 ``_MD_EXTENSIONS``）。

创建 ``_md_lock`` 与容量 16 的 LRU ``_md_cache``；``self.md`` 在首次
``render_markdown`` 时才构造，避免冷启动 import ``markdown``。
``_md_sandbox_lock`` 让子进程一次只跑一个。

##### `render_markdown(self, text: str) -> str`

把 Markdown 转成 HTML；空串返回 ``""``。

同一条 ``text`` 走 LRU 缓存（key 为全文，容量 16）。``_md_lock`` 串行
``reset`` + ``convert``。超过 ``_MD_RENDER_MAX_CHARS`` 时返回转义后的
``<pre><code>``，不进缓存。``needs_sandbox`` 选中的文本交给子进程渲染，
见 ``_render_markdown_in_sandbox``。库抛出异常时也返回纯文本，并进缓存：
调用方不会收到异常。原始 HTML 标签当文字，仅 ``<br>`` 为换行。

##### `setup_routes(self) -> None`

注册页面、REST API、静态资源与 Mixin 路由。

具体路径见各 Mixin；限流见 ``@self.limiter.limit`` 及构造时的 default_limits。

##### `shutdown_server(self) -> None`

向本进程发送 SIGINT，触发 Flask 优雅退出。

##### `update_content(self, new_prompt: str, new_options: list[str] | None = None, new_task_id: str | None = None) -> None`

单任务模式：更新 ``current_prompt`` / 选项 / ``task_id`` 等实例字段。

不修改 ``feedback_result``。前端通过 ``/api/config`` 轮询获取变化。日志只记长度。

##### `run(self) -> FeedbackResult`

用 Flask 开发服务器阻塞运行，直到关闭后返回 ``feedback_result``。

生产环境请用 WSGI（``web_ui_wsgi``）。``debug`` 与 ``use_reloader`` 均为 False。
