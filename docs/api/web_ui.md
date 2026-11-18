# web_ui

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/web_ui.md`](../api.zh-CN/web_ui.md)

## Functions

### `get_config() -> Any`

### `_version_from_unparsable_pyproject(content: str) -> str | None`

### `get_project_version() -> str`

### `_read_inline_locale_json(locale_path_str: str) -> str | None`

### `_is_swagger_enabled_via_env() -> bool`

### `_task_predefined_options_defaults(task: Any) -> Any`

### `_task_remaining_time(task: Any, now_monotonic: float) -> int`

### `_render_plain_text_fallback(text: str) -> str`

### `_warn_plain_text(length: int, what: str, detail: str = '') -> None`

### `_compute_file_version(file_path_str: str) -> str`

### `_get_module_static_dir() -> Path`

### `_server_bind_without_reverse_dns(server: Any) -> None`

### `ensure_bind_without_reverse_dns() -> bool`

### `keep_stdio_from_raising() -> None`

### `web_feedback_ui(prompt: str, predefined_options: list[str] | None = None, task_id: str | None = None, auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT, output_file: str | None = None, host: str = DEFAULT_BIND_INTERFACE, port: int = 8080, external_base_url: str = '', mdns_hostname: str = MDNS_DEFAULT_HOSTNAME, trusted_hosts: list[str] | None = None) -> FeedbackResult | None`

## Classes

### `class WebFeedbackUI`

#### Methods

##### `__init__(self, prompt: str, predefined_options: list[str] | None = None, task_id: str | None = None, auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT, host: str = DEFAULT_BIND_INTERFACE, port: int = 8080, external_base_url: str = '', mdns_hostname: str = MDNS_DEFAULT_HOSTNAME, trusted_hosts: list[str] | None = None)`

##### `setup_markdown(self) -> None`

##### `render_markdown(self, text: str) -> str`

##### `setup_routes(self) -> None`

##### `shutdown_server(self) -> None`

##### `update_content(self, new_prompt: str, new_options: list[str] | None = None, new_task_id: str | None = None) -> None`

##### `run(self) -> FeedbackResult`
