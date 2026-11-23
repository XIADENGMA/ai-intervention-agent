# web_ui_mdns_utils

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/web_ui_mdns_utils.md`](../api.zh-CN/web_ui_mdns_utils.md)

## Functions

### `mdns_enabled(value: Any, host: str) -> bool`

### `normalize_mdns_hostname(value: Any) -> str`

### `_is_tunnel_or_system_interface(ifname: str) -> bool`

### `_is_probably_virtual_interface(ifname: str) -> bool`

### `_is_primary_interface(ifname: str) -> bool`

### `_get_default_route_ipv4() -> str | None`

### `_list_non_loopback_ipv4(prefer_physical: bool = True) -> list[str]`

### `_nic_listing_works() -> bool`

### `detect_best_publish_ipv4(bind_interface: str) -> str | None`

### `mdns_auto_refresh(value: Any) -> bool`

### `network_addresses() -> tuple[str, ...]`

### `watch_network(snapshot: Callable[[], NetworkSnapshot], phase: Callable[[], tuple[MdnsPhase, NetworkSnapshot | None]], refresh: Callable[[str], MdnsOutcome], stop: threading.Event) -> None`

## Classes

### `class NetworkSnapshot`

### `class _Backoff`

#### Methods

##### `__init__(self) -> None`

##### `reset(self) -> None`

##### `failed(self, now: float, network: NetworkSnapshot) -> None`

##### `waiting(self, now: float) -> bool`
