# web_ui_mdns_utils

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_mdns_utils.md`](../api/web_ui_mdns_utils.md)

mDNS / DNS-SD 辅助工具，从 web_ui.py 提取。

``psutil`` 在 ``_list_non_loopback_ipv4`` 内按需导入，主进程冷启动不加载；
导入失败时返回空列表并降级。

换了网络之后 mDNS 要重新发布：Zeroconf 只在构造时绑定网卡，之后的网卡变化它不跟。
``NetworkSnapshot`` 描述“此刻的网络”，``watch_network`` 是盯着它的循环，
线程由 ``MdnsMixin`` 启动。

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

### `mdns_auto_refresh(value: Any) -> bool`

``mdns.auto_refresh`` 要不要在网络变了之后重新发布 mDNS。

只有明确写成假才关：布尔 ``False``，或 ``false`` / ``0`` / ``no`` / ``off`` / ``disabled``
（字符串，不分大小写）。没写、写成别的，都按开处理。

### `network_addresses() -> tuple[str, ...]`

本机已启用的物理网卡上的非回环 IPv4，排好序。

### `watch_network(snapshot: Callable[[], NetworkSnapshot], phase: Callable[[], tuple[MdnsPhase, NetworkSnapshot | None]], refresh: Callable[[str], MdnsOutcome], stop: threading.Event) -> None`

盯着网络，变了就调 ``refresh(reason)``。在 daemon 线程里跑。

每隔 ``interval`` 秒看一眼：``snapshot()`` 是此刻的网络，``phase()`` 是发布的状态和它所依据
的那幅快照。``reason`` 是下面三个词之一：

- ``"network"``：发布着，但此刻的网络和发布时不一样（换了 Wi-Fi、插了网线、IP 变了）。
- ``"wake"``：两次查看之间静默超过 ``MDNS_FROZEN_GAP_SECONDS``，电脑睡过觉。睡眠中邻居缓存里的
  记录会过期，网卡也可能重连过；要等到有 IPv4 才动手，网络还没回来时刷新只会白白撤掉发布。
- ``"retry"``：上一次没发布成，此刻有 IPv4 了，且已过了退避时间。

几条守则，都是为了不在网络抖动时反复重建 Zeroconf，也不在发布不成时刷屏：

- 同一幅快照要连续看到两次才动手：网卡还在拉起来的时候，两次之间画面会变。
- 两次刷新之间至少隔 ``MDNS_MIN_REFRESH_SPACING_SECONDS``。
- 刷新没成（返回 ``"retry"``）后，重试间隔从 ``MDNS_RETRY_FIRST_SECONDS`` 起每次翻倍，
  最长 ``MDNS_RETRY_MAX_SECONDS``。重试没有次数上限：之后每隔这么久试一次，直到发布成功。
- 连续失败 ``MDNS_QUIET_AFTER_FAILURES`` 次时，警告一次，说明还会继续试；这之后失败不再提示。
- 网络画面变了，或者电脑睡醒了，之前的失败不再作数：退避和失败次数从头算，马上再试。

``refresh`` 返回 ``"off"`` 时循环结束；``stop`` 被设置时也结束。``phase()`` 说 ``"idle"``
（什么都没发布过）时什么都不做。``clock`` 须单调；``wall_clock`` 用来发现休眠：单调时钟在
macOS 和 Linux 上睡眠时停走，墙上时钟不停。

## 类

### `class NetworkSnapshot`

此刻的网络，限于 mDNS 在乎的部分。两幅快照相等，就说明网络没变。

### `class _Backoff`

刷新失败之后的退避：下一次最早什么时候试，连着败了几次，是在哪幅网络上败的。

#### 方法

##### `__init__(self) -> None`

##### `reset(self) -> None`

##### `failed(self, now: float, network: NetworkSnapshot) -> None`

##### `waiting(self, now: float) -> bool`

还在等下一次重试的时间。
