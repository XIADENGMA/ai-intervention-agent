# web_ui_mdns_utils

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_mdns_utils.md`](../api/web_ui_mdns_utils.md)

mDNS / DNS-SD 辅助工具，从 web_ui.py 提取。

``psutil`` 在 ``_list_non_loopback_ipv4`` 内按需导入，主进程冷启动不加载；
导入失败时返回空列表并降级。

## 函数

### `mdns_enabled(value: Any, host: str) -> bool`

``mdns.enabled`` 要不要发布 mDNS。

布尔值照用。字符串不分大小写：``true`` / ``1`` / ``yes`` / ``on`` / ``enabled`` 为开，
``false`` / ``0`` / ``no`` / ``off`` / ``disabled`` 为关。其余取值（包括 ``"auto"`` 和没写）
看监听地址 ``host``：不是回环地址就开。

### `normalize_mdns_hostname(value: Any) -> str`

规范化 mDNS 主机名。

### `_is_probably_virtual_interface(ifname: str) -> bool`

启发式过滤虚拟网卡（避免优先选到 docker0 / veth 等）

### `_get_default_route_ipv4() -> str | None`

通过路由选择的方式获取"默认出口"IPv4（不实际发包）

### `_list_non_loopback_ipv4(prefer_physical: bool = True) -> list[str]`

枚举本机非回环 IPv4 地址（优先物理网卡）。

### `detect_best_publish_ipv4(bind_interface: str) -> str | None`

自动探测适合对外发布的 IPv4 地址。
