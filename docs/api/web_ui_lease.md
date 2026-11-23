# web_ui_lease

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/web_ui_lease.md`](../api.zh-CN/web_ui_lease.md)

## Functions

### `watch_until_unused(book: LeaseBook, stop: threading.Event, on_unused: Callable[[], bool | None]) -> None`

## Classes

### `class TooManyLeases`

### `class LeaseBook`

#### Methods

##### `__init__(self) -> None`

##### `renew(self, holder: str) -> int`

##### `release(self, holder: str) -> tuple[bool, int]`

##### `live_count(self) -> int`

##### `forgive_a_frozen_gap(self) -> bool`

##### `should_exit(self) -> bool`
