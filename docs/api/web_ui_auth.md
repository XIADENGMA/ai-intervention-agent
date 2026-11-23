# web_ui_auth

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/web_ui_auth.md`](../api.zh-CN/web_ui_auth.md)

## Functions

### `session_cookie_name(port: int) -> str`

### `is_loopback_address(value: str) -> bool`

### `bind_host_is_loopback(host: str) -> bool`

### `bind_host_is_wildcard(host: str) -> bool`

### `is_public_path(path: str) -> bool`

### `carries_forwarding_headers(names: Iterable[str]) -> bool`

### `extract_presented_token(headers: HeaderSource) -> str`

### `configured_api_token(get_config: Callable[[], Any]) -> str`

### `token_header_for(host: str, get_config: Callable[[], Any]) -> dict[str, str]`

### `token_header_for_host(host: str) -> dict[str, str]`

### `add_token_to_request(request: httpx.Request) -> None`

### `async add_token_to_request_async(request: httpx.Request) -> None`

### `_same_bytes(configured: str, presented: bytes) -> bool`

### `token_matches(configured: str, presented: str) -> bool`

### `typed_token_matches(configured: str, typed: str) -> bool`

### `session_cookie_value(token: str) -> str`

### `session_cookie_matches(token: str, cookie: str) -> bool`

### `credentials_match(configured: str, header_token: str, cookie: str) -> bool`

## Classes

### `class HeaderSource`

#### Methods

##### `get() -> str | None`

### `class SignInFailures`

#### Methods

##### `__init__(self) -> None`

##### `wait_seconds(self, client: str) -> float`

##### `record_failure(self, client: str) -> None`

##### `clear(self, client: str) -> None`
