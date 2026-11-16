# notification_manager

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/notification_manager.md`](../api.zh-CN/notification_manager.md)

## Functions

### `_new_provider_stats() -> dict[str, Any]`

### `_get_or_create_provider_stats(stats_root: dict[str, Any], provider_name: str) -> dict[str, Any]`

### `_get_inflight_file_dir() -> Path | None`

### `_interpreter_is_exiting() -> bool`

### `_deciding_types(types: list[NotificationType]) -> list[NotificationType]`

### `_shutdown_global_notification_manager()`

## Classes

### `class NotificationConfig`

#### Methods

##### `clamp_sound_volume(cls, v: float) -> float`

##### `coerce_retry_count(cls, v: Any) -> int`

##### `coerce_retry_delay(cls, v: Any) -> int`

##### `coerce_bark_timeout(cls, v: Any) -> int`

##### `strip_bark_text(cls, v: Any) -> Any`

##### `normalize_bark_option(cls, v: Any, info: ValidationInfo) -> Any`

##### `validate_bark_action(cls, v: str) -> str`

##### `warn_bark_config(self) -> 'NotificationConfig'`

##### `from_config_file(cls) -> 'NotificationConfig'`

### `class NotificationManager`

#### Methods

##### `__init__(self)`

##### `reset_for_testing(self) -> None`

##### `register_provider(self, notification_type: NotificationType, provider: Any) -> None`

##### `get_provider_latency_histograms_snapshot(self) -> dict[str, dict[str, Any]]`

##### `add_callback(self, event_name: str, callback: Callable) -> None`

##### `trigger_callbacks(self, event_name: str) -> None`

##### `send_notification(self, title: str, message: str, trigger: NotificationTrigger = NotificationTrigger.IMMEDIATE, types: list[NotificationType] | None = None, metadata: dict[str, Any] | None = None, priority: NotificationPriority | str = NotificationPriority.NORMAL, skip_unavailable: bool = False) -> str`

##### `retract_task(self, task_id: str, timeout: float | None = None) -> None`

##### `wait_for_retractions(self, timeout: float) -> bool`

##### `shutdown(self, wait: bool = False, grace_period: float = 0.0) -> None`

##### `restart(self) -> None`

##### `get_config(self) -> NotificationConfig`

##### `refresh_config_from_file(self, force: bool = False) -> None`

##### `update_config(self) -> None`

##### `update_config_without_save(self) -> None`

##### `get_status(self) -> dict[str, Any]`
