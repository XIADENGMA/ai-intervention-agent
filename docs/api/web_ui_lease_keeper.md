# web_ui_lease_keeper

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/web_ui_lease_keeper.md`](../api.zh-CN/web_ui_lease_keeper.md)

## Functions

### `_web_ui_client() -> httpx.Client`

## Classes

### `class _Worker`

### `class LeaseKeeper`

#### Methods

##### `__init__(self) -> None`

##### `keep(self, url: str) -> None`

##### `release(self) -> dict[str, Any] | None`

##### `abandon(self) -> None`
