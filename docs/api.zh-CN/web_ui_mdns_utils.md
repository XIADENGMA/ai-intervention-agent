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

### `_is_tunnel_or_system_interface(ifname: str) -> bool`

这块网卡的地址从不属于局域网：回环、隧道、macOS 的系统接口。

### `_is_probably_virtual_interface(ifname: str) -> bool`

启发式过滤虚拟网卡：隧道、macOS 系统接口，加上容器和虚拟机的网桥。

避免把 ``docker0``、``bridge100``（虚拟机）、``utun4``（VPN 或代理）的地址当成这台机器在
局域网里的地址发布出去。

### `_is_primary_interface(ifname: str) -> bool`

名字像一块真的有线或无线网卡：``en0``、``eth0``、``wlan0``、``Wi-Fi``。

### `_get_default_route_ipv4() -> str | None`

通过路由选择的方式获取"默认出口"IPv4（不实际发包）

### `_list_non_loopback_ipv4(prefer_physical: bool = True) -> list[str]`

枚举本机已启用的非回环 IPv4 地址，排好序：私有地址在前，像真网卡的在前，再按网卡名。

``prefer_physical`` 为真时只要物理网卡的地址：容器和虚拟机的网桥、隧道、macOS 系统接口都不要。
为假时多要网桥和虚拟交换机的地址，隧道和系统接口仍然不要。

两种情况下 ``198.18.0.0/15`` 里的地址都不要：代理软件的 TUN 和假 IP 用这个段，
局域网里的设备连不到。顺序只由网卡名和地址决定，不随系统枚举网卡的先后变。

### `_nic_listing_works() -> bool`

读得到本机的网卡列表吗。读不到时，``_list_non_loopback_ipv4`` 只会返回空列表。

### `detect_best_publish_ipv4(bind_interface: str) -> str | None`

自动探测适合对外发布的 IPv4 地址：局域网里的其他设备能连上的那个。

监听地址是一个具体的 IPv4 时直接用它。否则在物理网卡的地址里选：默认路由用的那个优先，
没有就取排在最前的。

没有物理网卡的地址时，返回 ``None``，不勉强凑一个。换网络的当口（Wi-Fi 刚断、DHCP 还没给
地址）、或者电脑只剩 VPN 和虚拟机的网卡时，常见的“凑法”是发布默认路由的地址：开着
Surge 的 Mac 上那是 ``198.18.0.1``（它的 TUN），发布出去，``ai.local`` 就指向一个谁也连不到的
地址，直到下一次网络变化。不发布，调用方过一会儿再试，有了地址就发布。

例外有两个：默认路由走在网桥或虚拟交换机上（Hyper-V 的 “vEthernet (External)” 就是这台
机器的真网络）时用它；读不到网卡列表时，路由选出的地址是唯一的线索，也用它。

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
