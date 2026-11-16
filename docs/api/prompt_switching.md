# prompt_switching

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/prompt_switching.md`](../api.zh-CN/prompt_switching.md)

## Functions

### `normalize_resubmit_mode(value: Any) -> str`

### `normalize_resubmit_followups(value: Any) -> list[str]`

### `_condition(value: Any, max_length: int) -> str`

### `normalize_suffix_presets(value: Any) -> list[dict[str, str]]`

### `_readable_followups(value: Any) -> bool`

### `_readable_mode(value: Any) -> bool`

### `_readable_presets(value: Any) -> bool`

### `unusable_fields(values: Mapping[str, Any]) -> list[str]`

### `pick_resubmit_prompt(attempt: int, first: str, followups: Sequence[str], mode: str) -> str`

### `_match_key(value: Any, max_length: int) -> str`

### `pick_prompt_suffix(default: str, presets: Sequence[Mapping[str, str]], phase: Any, label: Any) -> str`
