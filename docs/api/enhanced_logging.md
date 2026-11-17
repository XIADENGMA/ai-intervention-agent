# enhanced_logging

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/enhanced_logging.md`](../api.zh-CN/enhanced_logging.md)

## Functions

### `sanitize_log_text(text: str) -> str`

### `_sanitize_and_escape(record: dict[str, Any]) -> None`

### `_record_message(record: logging.LogRecord) -> str`

### `_is_root_intercept_handler(handler: logging.Handler) -> bool`

### `_install_root_intercept_once() -> None`

### `get_log_level_from_config() -> int`

### `_apply_log_level(level: int) -> None`

### `configure_logging_from_config() -> None`

### `get_current_log_level() -> dict[str, str | list[str]]`

### `apply_runtime_log_level(level: str) -> dict[str, str]`

### `_record_to_ring(level_no: int, name: str, message: str) -> None`

### `get_recent_logs(limit: int | None = None) -> list[dict[str, Any]]`

### `get_recent_error_stats(cutoff_ts_unix: float) -> tuple[int, int]`

### `clear_recent_logs() -> None`

## Classes

### `class LogSanitizer`

#### Methods

##### `__init__(self) -> None`

##### `sanitize(self, message: str) -> str`

### `class LogDeduplicator`

#### Methods

##### `__init__(self, time_window: float = 5.0, max_cache_size: int = 1000) -> None`

##### `should_log(self, message: str) -> tuple[bool, str | None]`

### `class InterceptHandler`

#### Methods

##### `emit(self, record: logging.LogRecord) -> None`

### `class SanitizingFilter`

#### Methods

##### `filter(self, record: logging.LogRecord) -> bool`

### `class SingletonLogManager`

#### Methods

##### `setup_logger(self, name: str, level: int = logging.NOTSET) -> logging.Logger`

### `class EnhancedLogger`

#### Methods

##### `__init__(self, name: str) -> None`

##### `log(self, level: int, message: str) -> None`

##### `setLevel(self, level: int) -> None`

##### `debug(self, message: str) -> None`

##### `info(self, message: str) -> None`

##### `warning(self, message: str) -> None`

##### `warning_once(self, cause: str, message: str) -> None`

##### `error(self, message: str) -> None`

##### `event(self, name: str) -> None`
