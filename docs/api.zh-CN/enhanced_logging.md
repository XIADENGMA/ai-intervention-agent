# enhanced_logging

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/enhanced_logging.md`](../api/enhanced_logging.md)

增强日志模块 - 基于 Loguru，提供脱敏、防注入、去重，全部输出到 stderr（MCP 友好）。

## 函数

### `sanitize_log_text(text: str) -> str`

一条日志的正文该写成什么样：先脱敏，再把 NUL、换行、回车写成转义序列。

换行和回车转义之后，一条消息伪造不出第二行日志；脱敏把密钥、密码和 URL 里的凭据换成
``***REDACTED***``。Loguru 的 patcher（``_sanitize_and_escape``）和标准库路径上的
``SanitizingFilter`` 都调用它，两条路径写出来的是同一个东西。

先脱敏，后转义：转义之后换行成了两个字符 ``\n``，紧跟其后的 ``sk-…``、``ghp_…`` 前面是
字母 ``n``，密钥规则开头的 ``\b`` 不再成立，一行开头的密钥会原样写出去。

### `_sanitize_and_escape(record: dict[str, Any]) -> None`

Loguru patcher: 防注入转义 + 敏感信息脱敏

### `_record_message(record: logging.LogRecord) -> str`

``record`` 写出去的那句话；参数代入不了时是模板加上错误的类型，不带原始参数。

标准库 handler 遇到填不进去的参数只会打一份错误报告，不会让 logging 调用抛出；
这里也一样，并且不输出原始参数，保证脱敏。

### `_is_root_intercept_handler(handler: logging.Handler) -> bool`

Return whether *handler* is this module's root logging bridge.

### `_install_root_intercept_once() -> None`

在 root logger 上安装 ``InterceptHandler``（幂等，模块加载时调用一次）。

### `get_log_level_from_config() -> int`

从环境变量 / 配置文件读取日志级别。

### `_apply_log_level(level: int) -> None`

把 root logger、它的所有 handler 和 werkzeug 切到 ``level``。

werkzeug 首次写日志时会把自己的 logger 固定为 INFO；root handler 不接受 INFO
时它还会自带一个不经过脱敏的 stderr handler，所以它必须跟着全局级别走。

### `configure_logging_from_config() -> None`

按环境变量 / 配置文件设置 root logger、所有 handler 和 werkzeug 的级别

### `get_current_log_level() -> dict[str, str | list[str]]`

返回当前运行时日志级别快照（root + ai_intervention_agent 命名空间）。

### `apply_runtime_log_level(level: str) -> dict[str, str]`

运行时把 root logger、所有 handler 和 werkzeug 的级别切到 ``level``。

### `_record_to_ring(level_no: int, name: str, message: str) -> None`

把一条日志推入 ring buffer，自带 level 过滤 + 脱敏 + 长度截断。

### `get_recent_logs(limit: int | None = None) -> list[dict[str, Any]]`

返回最近 N 条 WARNING 及以上的日志，按时间正序（旧 → 新）。

``limit`` 为 ``None`` 或不大于 0 时，返回缓冲里的全部条目。

### `get_recent_error_stats(cutoff_ts_unix: float) -> tuple[int, int]`

Return ``(error_count, buffer_total)`` for entries newer than ``cutoff``.

### `clear_recent_logs() -> None`

清空 ring buffer，主要供测试 setUp 隔离用。

## 类

### `class LogSanitizer`

日志脱敏：检测并替换密码、API key 等敏感信息为 ``***REDACTED***``。

#### 方法

##### `__init__(self) -> None`

##### `sanitize(self, message: str) -> str`

脱敏消息中的敏感信息。

### `class LogDeduplicator`

日志去重器 - 时间窗口内相同消息只记录一次，使用 hash() 高效判重。

#### 方法

##### `__init__(self, time_window: float = 5.0, max_cache_size: int = 1000) -> None`

初始化时间窗口和缓存

##### `should_log(self, message: str) -> tuple[bool, str | None]`

检查是否应记录，返回 (should_log, duplicate_info)

### `class InterceptHandler`

将 stdlib logging 路由到 Loguru（用于第三方库的 logging 输出）。

#### 方法

##### `emit(self, record: logging.LogRecord) -> None`

### `class SanitizingFilter`

handler 上的过滤器：把记录的消息换成 ``sanitize_log_text`` 清理过的样子。

不经过 ``InterceptHandler`` 的标准库 handler（``server.py`` 在 MCP 进程里装的 stderr
handler）看不到 loguru 的 patcher；没有这个过滤器，标准库 logger 的消息里的换行会伪造出
第二行日志，密钥会原样写出去。只改消息：``exc_info`` 的 traceback 照旧由 formatter 写出。
参数先代入再清理，``record.args`` 随后置空，消息里的 ``%`` 不会再被当成格式符。

#### 方法

##### `filter(self, record: logging.LogRecord) -> bool`

### `class SingletonLogManager`

单例日志管理器 - 配置 stdlib logger 路由到 Loguru，线程安全。

#### 方法

##### `setup_logger(self, name: str, level: int = logging.NOTSET) -> logging.Logger`

返回已配置的 logger，首次调用时安装 InterceptHandler 路由到 Loguru。

### `class EnhancedLogger`

增强日志记录器 - 基于 Loguru 输出，集成去重和级别映射，API 与原版兼容。

#### 方法

##### `__init__(self, name: str) -> None`

初始化 logger、去重器和级别映射

##### `log(self, level: int, message: str) -> None`

记录日志，带去重和级别映射

##### `setLevel(self, level: int) -> None`

兼容标准 logging.Logger API：设置底层 logger 的级别。

##### `debug(self, message: str) -> None`

##### `info(self, message: str) -> None`

##### `warning(self, message: str) -> None`

##### `warning_once(self, cause: str, message: str) -> None`

同一 ``cause`` 首次记 WARNING，之后记 DEBUG。

给"环境本身的问题"用：包目录只读、日志目录建不出来这类，运行中的服务改不了它，
而同一个 Web UI 每次重启都会再撞上一次。每次都写 WARNING 只会让 MCP 客户端把
服务器的 stderr 一次次显示成错误；第一次要让人看到，之后留在 DEBUG 里备查。

``cause`` 由调用方决定粒度，写成"哪一类失败 + 哪个路径"：换了路径或换了失败方式
就是新的原因，会重新警告一次。已警告的原因记在 logger 实例上，活到进程结束；
个数由调用点决定（每个路径至多一两条），不会无界增长。重复窗口（5 秒）管的是
"短时间内完全相同的一行"，和这里互不相干。

##### `error(self, message: str) -> None`

##### `event(self, name: str) -> None`

Emit a single grep-friendly event log line.
