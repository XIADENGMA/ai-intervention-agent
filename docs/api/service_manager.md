# service_manager

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/service_manager.md`](../api.zh-CN/service_manager.md)

## Functions

### `_ensure_notification_system_loaded() -> tuple[Any, Any]`

### `_coerce_env_str(env_name: str) -> str | None`

### `_coerce_env_int(env_name: str, lo: int, hi: int) -> int | None`

### `_close_async_client_best_effort(client: httpx.AsyncClient | None, owner_loop: asyncio.AbstractEventLoop | None = None) -> None`

### `_invalidate_runtime_caches_on_config_change() -> None`

### `reset_config_cache_for_testing() -> None`

### `_ensure_config_change_callbacks_registered() -> None`

### `get_async_client(config: WebUIConfig) -> httpx.AsyncClient`

### `get_sync_client(config: WebUIConfig) -> httpx.Client`

### `create_http_session(config: WebUIConfig) -> httpx.Client`

### `is_web_service_running(host: str, port: int, timeout: float = 2.0) -> bool`

### `_note_health_once(config: WebUIConfig, kind: str, message: str) -> None`

### `_own_version() -> str`

### `_body_preview(response: Any) -> str`

### `_warn_if_other_version(config: WebUIConfig, theirs: object) -> None`

### `_switch_is_on(value: object) -> bool`

### `reset_web_ui_check_memory_for_testing() -> None`

### `_release_numbers(text: object) -> tuple[int, ...] | None`

### `_is_older_than_this_process(theirs: object) -> bool`

### `_reported_version(response: Any) -> object`

### `_no_task_is_open(session: httpx.Client, base_url: str) -> bool | None`

### `_web_ui_now(config: WebUIConfig, session: httpx.Client, base_url: str) -> tuple[str, object]`

### `_replace_older_web_ui(config: WebUIConfig, theirs: str) -> str`

### `_is_this_web_ui(response: Any, config: WebUIConfig) -> bool`

### `health_check_service(config: WebUIConfig) -> bool`

### `register_pre_shutdown_hook(hook: Callable[[], None]) -> None`

### `unregister_pre_shutdown_hook(hook: Callable[[], None]) -> None`

### `keep_web_ui_lease(config: WebUIConfig) -> None`

### `release_web_ui_lease() -> dict[str, Any] | None`

### `_others_still_use_web_ui(answer: dict[str, Any] | None) -> bool`

### `invalidate_web_ui_config_cache() -> None`

### `get_web_ui_config() -> tuple[WebUIConfig, int]`

### `_web_ui_child_env() -> dict[str, str]`

### `_get_web_ui_log_path(script_dir: Path) -> Path | None`

### `_detached_spawn_kwargs(platform: str = sys.platform) -> dict[str, Any]`

### `_is_port_available(host: str, port: int) -> bool`

### `_start_lock_file(config: WebUIConfig) -> Path | None`

### `_try_lock(fd: int) -> bool`

### `_take_file_lock(path: Path, seconds: float) -> int | None`

### `_release_file_lock(fd: int) -> None`

### `_one_mcp_process_starts_the_web_ui(config: WebUIConfig) -> Generator[None]`

### `start_web_service(config: WebUIConfig, script_dir: Path) -> None`

### `_start_web_service_locked(config: WebUIConfig, script_dir: Path) -> None`

### `update_web_content(summary: str, predefined_options: list[str] | None, task_id: str | None, auto_resubmit_timeout: int, config: WebUIConfig) -> None`

### `async ensure_web_ui_running(config: WebUIConfig, client: Any | None = None) -> None`

### `cleanup_http_clients() -> None`

## Classes

### `class ServiceManager`

#### Methods

##### `__init__(self)`

##### `register_process(self, name: str, process: subprocess.Popen, config: WebUIConfig) -> None`

##### `unregister_process(self, name: str) -> None`

##### `forget_process(self, name: str) -> None`

##### `get_process(self, name: str) -> subprocess.Popen | None`

##### `is_process_running(self, name: str) -> bool`

##### `terminate_process(self, name: str, timeout: float = 5.0) -> bool`

##### `cleanup_all(self, shutdown_notification_manager: bool = True) -> None`

##### `get_status(self) -> dict[str, dict]`
