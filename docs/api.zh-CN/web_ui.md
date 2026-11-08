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

``tomllib`` 读不了的 ``pyproject.toml``：只在 ``[project]`` 表里按行找名字和版本（R1083）。

名字不是本项目的、没有 ``[project]`` 表、或表里缺名字 / 版本都返回 ``None``。
不看别的表：``[tool.ruff]`` 的 ``target-version``、``[tool.commitizen]`` 的
``version`` 都不是本项目的版本号。

### `get_project_version() -> str`

读取本包版本号，结果用 ``lru_cache`` 缓存。

BUG3 修复 — 历史实现把 ``pyproject.toml`` 拼成
``src/ai_intervention_agent/pyproject.toml``（与 ``__file__`` 同目录），
但仓库实际只有 ``<repo-root>/pyproject.toml``；开发模式 / pip 安装下都
找不到文件，函数永远返回 ``"unknown"``，前端拼 ``v`` 前缀后渲染为
``vunknown``。

新实现的多层兜底：
    1. ``importlib.metadata.version("ai-intervention-agent")`` — 标准
       PEP 566 dist-info 元数据读取，pip / uv / editable install 全
       覆盖；这是 Python 3.8+ 唯一稳定的运行时版本号获取方式。
    2. ``<repo-root>/pyproject.toml`` 解析 — 开发模式下若包还没安装
       dist-info（罕见，但 ``python -m`` 直接跑源码会命中）的兜底。
       ``Path(__file__).parents[2]`` 才是仓库根（parent 是 module
       dir、parent.parent 是 src/、parent.parent.parent 是 repo root）。
       只认本项目自己的文件（R1083）：``project.name`` 不是本项目的（比如
       本包被收进别的项目的目录，旁边是那个项目的 ``pyproject.toml``）就当它
       不存在，不去报别人的版本号。
    3. 返回 ``"unknown"`` — 上述两层全失败时的最终兜底，前端会自行
       隐藏版本号或显示为 ``vunknown``（仍可用，但代表上游真异常）。

### `_read_inline_locale_json(locale_path_str: str) -> str | None`

读取 locale JSON 文件并返回已序列化的字符串（R20.12-B 内联首屏 locale）。

返回值约定：
    - 成功：JSON 序列化后的紧凑字符串（``json.dumps(data, ensure_ascii=False, separators=(",", ":"))``），
      模板用 Jinja2 ``|safe`` 注入到 ``window._AIIA_INLINE_LOCALE``；
    - 失败：``None``，模板会跳过 inline 注入，前端 ``i18n.init`` 走原 fetch 兜底路径。

设计要点：
    - **缓存**：``lru_cache(maxsize=8)`` 让每次 ``GET /`` 请求只读 1 次磁盘（首请求 ~3 ms 解析+
      序列化，命中后 <1 μs）。8 条容量足够覆盖 ``en`` / ``zh-CN`` / ``_pseudo/pseudo`` 等
      所有 locale 同时被多 Web UI 实例调用的场景；
    - **入参 str 而非 Path**：``Path`` 虽然可哈希，但 ``Path("a/b") == Path("./a/b")`` 不成立，
      可能造成同一文件被缓存为两条；接受 ``str`` 让调用方先 ``str(path.resolve())`` 归一化；
    - **紧凑序列化**：``separators=(",", ":")`` 删空格让 inline 体积比直接传 dict 给
      Jinja ``|tojson`` 小 ~15%（zh-CN.json 11 KB → 9.4 KB），HTML 体积更友好；
    - **ensure_ascii=False**：中文/日文等 BMP 外字符直接保留 UTF-8，避免 ``\uXXXX`` 转义把
      字节数翻倍。模板已声明 ``<meta charset="UTF-8">``，安全；
    - **失败默认 None**：磁盘损坏 / 权限问题 / JSON 解析失败均不影响 Web UI 正常启动，
      前端 ``i18n.init`` 检测到 ``window._AIIA_INLINE_LOCALE === undefined`` 后走旧 fetch 路径。

安全：
    locale 文件来自项目内置 ``static/locales/``，**非用户输入**，不存在注入风险。Jinja2 的
    ``|safe`` filter 在这里安全 —— 我们已经 ``json.dumps`` 把所有特殊字符转义。但仍要在
    模板中用 ``</script>`` 字符串截断防御（``<`` 替换为 ``\u003c``），见 ``templates/web_ui.html``。

### `_is_swagger_enabled_via_env() -> bool`

检查 ``AI_AGENT_ENABLE_SWAGGER`` 环境变量是否启用 Swagger UI。

R23.3：这个 helper 故意写成模块级函数（不放进 ``WebFeedbackUI`` 类），
便于测试时直接 ``patch.object(web_ui, "_is_swagger_enabled_via_env",
return_value=True)``，且支持子进程在 ``__init__`` 之前的早期路径
（未来如果有别的 module-level setup 也要看这个 flag，可以共用同一函数）。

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

### `_compute_file_version(file_path_str: str) -> str`

根据文件 mtime 生成 8 位版本字符串，按 ``file_path_str`` 缓存。

使用 ``str`` 而不是 ``Path`` 作为 cache key，因为 ``Path`` 的 ``__hash__`` 比
``str`` 的更慢；外层调用方传 ``str(path)`` 即可。

缓存语义与 ``_read_inline_locale_json`` 一致：进程级缓存，文件改动需重启进程
才能反映新 mtime——dev 重启 web_ui subprocess 已是日常操作，prod 部署后文件
不变所以缓存命中率 100%。

### `_get_module_static_dir() -> Path`

返回 ``web_ui.py`` 同目录下的 ``static/`` 路径，模块级 lru_cache 一次。

R26.2 引入：``WebFeedbackUI._get_template_context`` 优先使用 ``self._static_dir``
（由 ``__init__`` 填充），但部分单元测试通过 ``object.__new__(WebFeedbackUI)``
跳过 ``__init__`` 直接构造裸对象，此时 ``self._static_dir`` 不存在；这条
fallback 路径让那些测试继续工作而不必显式设置 ``_static_dir``。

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

让往 ``stdout`` / ``stderr`` 打印的东西永远不会因为字符编码不了而抛异常（R786）。

``run()`` 在启动服务器之前用 ``print`` 输出中文提示和 emoji。标准输出的编码取自本机语言
环境，错误处理是 ``strict``：Windows 上重定向后是 ANSI 代码页（cp1252、cp936 ……），
``LANG=C`` 的容器里是 ASCII，编码不了就抛 ``UnicodeEncodeError``，进程在服务器起来之前
退出。提示只是给人看的，不该决定服务器起不起得来：编码不了的字符改成转义序列。

只改错误处理，不动编码，所以在 UTF-8 的终端里输出和以前完全一样。流不支持
``reconfigure``（被替换成别的对象，或者是 ``None``）时什么都不做。

### `web_feedback_ui(prompt: str, predefined_options: list[str] | None = None, task_id: str | None = None, auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT, output_file: str | None = None, host: str = DEFAULT_BIND_INTERFACE, port: int = 8080, external_base_url: str = '', mdns_hostname: str = MDNS_DEFAULT_HOSTNAME, trusted_hosts: list[str] | None = None) -> FeedbackResult | None`

启动 Web UI（交互反馈界面）的便捷函数

功能说明：
    创建 WebFeedbackUI 实例并启动服务，收集用户反馈。可选地将结果保存到文件。

参数说明：
    prompt: 提示文本（Markdown 格式）
    predefined_options: 预定义选项列表（可选）
    task_id: 任务 ID（可选）
    auto_resubmit_timeout: 自动重调倒计时（秒，默认 240；范围 [10, 3600]；0=禁用）
    output_file: 输出文件路径（可选；若指定则将结果保存为 JSON 文件）
    host: 绑定主机地址（默认 "127.0.0.1"，只监听本机）
    port: 绑定端口（默认8080）
    external_base_url: 反向代理或自定义域名的外部基地址（可选）
    mdns_hostname: mDNS 主机名（默认 ai.local）
    trusted_hosts: 额外允许的 Host 头（可选）

返回值：
    FeedbackResult | None: 用户反馈结果字典，包含：
        - user_input: 用户输入文本
        - selected_options: 选中的选项数组
        - images: 图片数组（Base64编码）
    若指定output_file，则返回None（结果已保存到文件）

处理逻辑：
    1. 创建WebFeedbackUI实例
    2. 调用ui.run()启动服务器并等待反馈
    3. 若指定output_file：
       - 确保输出目录存在
       - 将反馈结果保存为JSON文件（UTF-8编码，格式化缩进）
       - 返回None
    4. 否则直接返回反馈结果

使用场景：
    - 命令行工具快速启动反馈界面
    - 自动化脚本收集用户输入
    - 测试和开发环境

注意事项：
    - 服务器会阻塞当前线程，直到用户提交反馈或关闭服务器
    - output_file路径的父目录会被自动创建
    - JSON文件使用ensure_ascii=False保留中文字符

## 类

### `class WebFeedbackUI`

Web 反馈界面核心类 - Flask 应用、安全策略、API 路由、任务管理。

功能通过 Mixin 组织：
- SecurityMixin          — IP 访问控制、CSP、安全头（web_ui_security.py）
- MdnsMixin              — mDNS/Zeroconf 服务发布（web_ui_mdns.py）
- TaskRoutesMixin        — 任务 CRUD（5 个路由）
- FeedbackRoutesMixin    — 反馈提交/查询（3 个路由）
- NotificationRoutesMixin — 通知配置/触发（5 个路由）
- SkillRoutesMixin       — 反馈输入框 ``/`` 选择器的 skill 目录（1 个路由）
- StaticRoutesMixin      — 静态资源（8 个路由）
- SystemRoutesMixin      — 系统集成（用 IDE 打开配置文件等）
核心路由（index / config / health / close）保留在本类。

#### 方法

##### `__init__(self, prompt: str, predefined_options: list[str] | None = None, task_id: str | None = None, auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT, host: str = DEFAULT_BIND_INTERFACE, port: int = 8080, external_base_url: str = '', mdns_hostname: str = MDNS_DEFAULT_HOSTNAME, trusted_hosts: list[str] | None = None)`

初始化 Flask 应用、安全策略、路由

##### `setup_markdown(self) -> None`

设置Markdown渲染器和扩展

功能说明：
    初始化Python-Markdown实例，配置渲染扩展和代码高亮样式。

启用的扩展：
    - fenced_code：围栏代码块（```语法）
    - codehilite：代码语法高亮（基于Pygments）
    - tables：表格支持（GFM风格）
    - toc：自动生成目录
    - nl2br：换行符转<br>标签
    - attr_list：元素属性语法
    - def_list：定义列表
    - abbr：缩写词
    - footnotes：脚注支持
    - web_ui_markdown.RawHtmlAsTextExtension：原始 HTML 一律当文字显示，
      只有 ``<br>`` 是换行（R1058；取代 ``md_in_html``）

代码高亮配置：
    - css_class: highlight（用于CSS样式）
    - use_pygments: True（使用Pygments进行语法高亮）
    - noclasses: True（内联样式，无需外部CSS）
    - pygments_style: monokai（Monokai配色方案）
    - guess_lang: True（自动检测代码语言）
    - linenums: False（禁用行号）

副作用：
    - 创建 ``self._md_lock``（线程安全锁）+ ``self._md_cache``（LRU 缓存）
    - **不**立即创建 ``self.md`` 实例——见 R26.3 lazy-init 注释

R26.3 lazy-init 行为：
    - ``self.md`` 初始化为 ``None`` sentinel（类型是 ``Any``，因为 ``markdown``
      不在模块级 import）
    - 真正的 ``markdown.Markdown(extensions=..., extension_configs=...)``
      实例化推迟到首次 ``render_markdown(text)`` 调用
    - ``self._md_lock`` 守住双重检查 lazy-init 的 race：第一个进入临界区的
      线程负责构造 ``self.md``，后续线程看到非 None 直接走 reset/convert 流程
    - 单元测试如果想直接访问 ``self.ui.md.convert``，必须先调用一次
      ``render_markdown(...)`` 触发懒初始化（已有测试 ``tests/test_render_markdown_cache.py``
      都符合这条调用顺序，无需改测试）

注意事项：
    - Pygments需要额外安装（pip install pygments）
    - 内联样式会增加HTML体积，但避免CSP问题
    - 扩展顺序可能影响渲染结果

##### `render_markdown(self, text: str) -> str`

渲染Markdown文本为HTML

功能说明：
    将Markdown格式的文本转换为HTML，应用代码高亮、表格、LaTeX等扩展。
    **R20.7：附带 LRU 缓存**——同一 ``text`` 重复调用直接命中 cache。

参数说明：
    text: Markdown格式的文本字符串（支持GFM风格）

返回值：
    str: 渲染后的HTML字符串（已应用语法高亮和格式化）

处理流程：
    1. 检查文本是否为空
    2. **缓存查表**：命中则 LRU touch（pop + 重新插入末尾）后直接返回
    3. **缓存未命中**：重置 Markdown 实例 → convert → 写入 cache
       （超过容量时 evict 最旧条目）

缓存语义
--------
- **key**：完整 prompt 字符串（避免 hash 冲突；prompt 长度受
  ``MAX_MESSAGE_LENGTH`` 上限保护，单条最多 1,000,000 个字符；
  ``PROMPT_MAX_LENGTH``（100,000）只限制 ``resubmit_prompt`` 和
  ``prompt_suffix``，不管任务消息）。
- **value**：渲染后的 HTML 字符串。
- **容量**：16 条（远大于 ``max_tasks=10``，合理场景命中率 ~100%）。
- **LRU 实现**：``dict`` 插入顺序保证（Python 3.7+），命中时
  ``pop`` + 重新插入把热条目移到末尾，逐出时
  ``next(iter(...))`` 是最旧的 key。

线程安全
--------
- 共享 ``self._md_lock``：``markdown.Markdown`` 实例非线程安全，
  ``reset() + convert()`` 必须串行执行；缓存读写也在同一锁内，
  避免 cache write 与 markdown convert race。
- 没用 ``RLock`` 因为方法内部不会递归 acquire 自己。

注意事项：
    - 空文本返回空字符串（避免None错误）
    - 原始 HTML 的标签、注释在这里就被转义成文字，只有 ``<br>`` 变成换行（R1058；
      以前 Python-Markdown 会把 ``<script>`` / ``<img onerror>`` 原样放行，只靠面板的
      ``sanitizePromptHtml`` 兜底）。这不是净化器：``attr_list`` 仍允许 Markdown
      语法给元素加属性，消费这份 HTML 的一方仍要自己净化
    - cache 不在 ``/api/update`` 时显式失效——新 prompt 会作为新 key
      进入 cache，旧 key 自然 LRU evict，简化逻辑且无正确性问题。
    - R892：超过 ``_MD_RENDER_MAX_CHARS``（200,000 个字符）的文本不渲染，直接
      返回转义后的 ``<pre><code>`` 纯文本（见 ``_render_plain_text_fallback``），
      也不进 cache：``markdown`` 处理一大段不含空行的文本是超线性的，100 万字符
      （MCP 工具的上限）要约 2 s；直接 ``POST /api/tasks`` 的任务只受任务队列
      10 MB 的硬上限约束，500 万字符 45 s 都没渲染完，期间 Web UI 的一个线程被占满。

##### `setup_routes(self) -> None`

注册所有API路由和静态资源路由

功能说明：
    注册Flask路由处理器，包括主页面、API端点、静态资源服务。

路由分类：
    **页面路由**：
        - GET / - 主页面HTML

    **任务管理API**：
        - GET  /api/config              - 获取当前任务配置
        - GET  /api/tasks               - 获取所有任务列表
        - POST /api/tasks               - 创建新任务
        - GET  /api/tasks/<id>          - 获取单个任务详情
        - POST /api/tasks/<id>/activate - 激活指定任务
        - POST /api/tasks/<id>/submit   - 提交任务反馈

    **反馈API**：
        - POST /api/submit              - 提交反馈（通用端点）
        - POST /api/update              - 更新页面内容
        - GET  /api/feedback            - 获取反馈结果

    **系统API**：
        - GET  /api/health              - 健康检查
        - POST /api/close               - 关闭服务器

    **通知API**：
        - POST /api/test-bark                - 测试Bark通知
        - POST /api/notify-new-tasks         - 新任务 Bark 触发（兼容第三方外部调用；内部 UI 不再调用，由 MCP 主进程统一推送）
        - POST /api/update-notification-config - 更新通知配置
        - GET  /api/get-notification-config  - 获取通知配置

    **静态资源**：
        - /static/css/<filename>        - CSS文件
        - /static/js/<filename>         - JavaScript文件
        - /fonts/<filename>             - 字体文件
        - /icons/<filename>             - 图标文件
        - /sounds/<filename>            - 音频文件
        - /favicon.ico                  - 网站图标

频率限制：
    - 默认：60次/分钟，10次/秒（全局）
    - /api/config：300次/分钟（轮询高频场景）
    - /api/tasks（GET）：300次/分钟（轮询高频场景）
    - /api/submit：60次/分钟（防止恶意提交）
    - /api/tasks（POST）：60次/分钟（防止任务创建滥用）

注意事项：
    - 所有路由处理器定义为内部函数，通过闭包访问self
    - limiter装饰器需要放在路由装饰器之后
    - 静态资源路由使用send_from_directory安全地提供文件

##### `shutdown_server(self) -> None`

优雅关闭Flask服务器

功能说明：
    向当前进程发送SIGINT信号，触发Flask服务器的优雅关闭流程。

处理逻辑：
    1. 获取当前进程PID（os.getpid()）
    2. 发送SIGINT信号（os.kill()）
    3. Flask接收信号后执行关闭流程

副作用：
    - 当前进程收到SIGINT信号
    - Flask服务器停止接受新请求
    - 等待现有请求处理完毕后退出

注意事项：
    - SIGINT相当于Ctrl+C信号
    - 关闭是全局的，影响所有客户端连接
    - 适用于单次任务完成后的自动关闭场景
    - 多任务模式下应避免调用此方法

##### `update_content(self, new_prompt: str, new_options: list[str] | None = None, new_task_id: str | None = None) -> None`

更新页面内容（单任务模式，实例方法）

功能说明：
    更新当前任务的prompt、选项、任务ID，用于单任务模式下的内容动态更新。

参数说明：
    new_prompt: 新的提示文本（Markdown格式）
    new_options: 新的预定义选项列表（可选，默认为空列表）
    new_task_id: 新的任务ID（可选）

处理逻辑：
    1. 更新self.current_prompt
    2. 更新self.current_options（None转为空列表）
    3. 更新self.current_task_id
    4. 更新self.has_content标志
    5. 记录日志（INFO级别；只记提示词的长度，不记内容，R832）

副作用：
    - 修改self.current_prompt、current_options、current_task_id
    - 更新self.has_content标志
    - 记录日志到enhanced_logging

注意事项：
    - 仅更新实例属性，不修改self.feedback_result
    - 适用于单任务模式，多任务模式请使用TaskQueue API
    - 前端需通过/api/config轮询获取更新后的内容

##### `run(self) -> FeedbackResult`

启动Flask Web服务器并等待用户反馈

功能说明：
    启动Flask开发服务器，监听指定的host和port，等待用户提交反馈。

返回值：
    FeedbackResult: 用户反馈结果，包含以下字段：
        - user_input: 用户输入文本
        - selected_options: 选中的选项数组
        - images: 图片数组（Base64编码）

处理逻辑：
    1. 打印启动信息（访问URL、SSH端口转发命令等）
    2. 调用Flask的app.run()启动服务器
    3. 服务器运行直到收到SIGINT信号或调用shutdown_server()
    4. 返回self.feedback_result（若无反馈则返回空字典）

启动参数：
    - host: self.host（默认 "127.0.0.1"，只监听本机）
    - port: self.port（默认8080）
    - debug: False（禁用调试模式）
    - use_reloader: False（禁用自动重载）

异常处理：
    - KeyboardInterrupt: 捕获Ctrl+C信号，正常退出

副作用：
    - 阻塞当前线程，直到服务器关闭
    - 打印启动信息到标准输出

注意事项：
    - 使用Flask开发服务器，不适合生产环境
    - 生产环境建议使用Gunicorn或uWSGI
    - 若self.feedback_result为None，返回空反馈字典
    - 服务器关闭后才返回，适用于单次任务模式
