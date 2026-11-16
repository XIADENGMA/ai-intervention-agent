# bark_options

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/bark_options.md`](../api.zh-CN/bark_options.md)

## Functions

### `_text(value: Any) -> str`

### `_number(value: Any) -> float | None`

### `as_flag(value: Any) -> bool`

### `_parse_level(value: Any) -> str | None`

### `_parse_is_archive(value: Any) -> str | None`

### `_parse_sound(value: Any) -> str | None`

### `_parse_image(value: Any) -> str | None`

### `normalize_bark_level(value: Any) -> str`

### `normalize_bark_is_archive(value: Any) -> str`

### `normalize_bark_volume(value: Any) -> int`

### `normalize_bark_ttl(value: Any) -> int`

### `normalize_bark_line(value: Any, limit: int = BARK_LINE_MAX) -> str`

### `normalize_bark_sound(value: Any) -> str`

### `normalize_bark_image(value: Any) -> str`

### `camel_case_name(key: str) -> str`

### `_readable(name: str, value: Any) -> bool`

### `unusable_option_fields(values: Mapping[str, Any]) -> list[str]`

### `_wire_level(level: str) -> str | None`

### `_wire_archive(mode: str) -> str | None`

### `_wire_text(text: str) -> str | None`

### `_wire_flag(on: bool) -> str | None`

### `_wire_seconds(seconds: int) -> int | None`

### `_setting(config: Any, key: str) -> Any`

### `payload_options(config: Any) -> dict[str, Any]`

### `_encoded_size(value: Any) -> int`

### `_payload_size(bark_data: dict[str, Any]) -> int`

### `fit_to_bytes(text: str, limit: int) -> str`

### `finish_payload(bark_data: dict[str, Any], config: Any, metadata: Mapping[str, Any] | None) -> None`
