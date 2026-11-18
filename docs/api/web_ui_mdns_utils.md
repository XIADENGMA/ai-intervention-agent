# web_ui_mdns_utils

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/web_ui_mdns_utils.md`](../api.zh-CN/web_ui_mdns_utils.md)

## Functions

### `mdns_enabled(value: Any, host: str) -> bool`

### `normalize_mdns_hostname(value: Any) -> str`

### `_is_probably_virtual_interface(ifname: str) -> bool`

### `_get_default_route_ipv4() -> str | None`

### `_list_non_loopback_ipv4(prefer_physical: bool = True) -> list[str]`

### `detect_best_publish_ipv4(bind_interface: str) -> str | None`
