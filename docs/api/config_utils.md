# config_utils

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/config_utils.md`](../api.zh-CN/config_utils.md)

## Functions

### `clamp_value(value: int, min_val: int, max_val: int, field_name: str, log_warning: bool = True) -> int`

### `clamp_value(value: float, min_val: float, max_val: float, field_name: str, log_warning: bool = True) -> float`

### `clamp_value(value: Number, min_val: Number, max_val: Number, field_name: str, log_warning: bool = True) -> Number`

### `clamp_dataclass_field(obj: Any, field_name: str, min_val: Number, max_val: Number) -> None`

### `get_compat_config(config: Mapping[str, Any], new_key: str, old_key: str | None = None, default: Any = None) -> Any`

### `apply_legacy_key_aliases(config: dict[str, Any]) -> list[tuple[str, str, str]]`

### `get_typed_config(config: dict, key: str, default: T, value_type: type[T], min_val: Number | None = None, max_val: Number | None = None, old_key: str | None = None) -> T`

### `validate_enum_value(value: str, valid_values: tuple, field_name: str, default: str) -> str`

### `truncate_string(value: str | None, max_length: int, field_name: str, default: str | None = None, log_warning: bool = True) -> str`

### `restrict_to_owner(path: str | os.PathLike[str]) -> None`

### `_restrict_descriptor_to_owner(fd: int) -> bool`

### `write_text_owner_only(path: str | os.PathLike[str], text: str) -> None`

### `_windows_file_busy(error: OSError) -> bool`

### `atomic_write_text(path: str | os.PathLike[str], text: str) -> None`
