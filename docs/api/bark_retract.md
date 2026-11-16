# bark_retract

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/bark_retract.md`](../api.zh-CN/bark_retract.md)

## Functions

### `push_id(task_id: str) -> str`

## Classes

### `class Target`

### `class _Sent`

#### Methods

##### `targets_to_delete(self) -> tuple[Target, ...]`

### `class RetractionLedger`

#### Methods

##### `__init__(self, clock: Callable[[], float] = time.monotonic) -> None`

##### `begin(self, task_id: str, target: Target) -> bool`

##### `finish(self, task_id: str, target: Target) -> tuple[Target, ...]`

##### `retract(self, task_id: str) -> tuple[Target, ...]`
