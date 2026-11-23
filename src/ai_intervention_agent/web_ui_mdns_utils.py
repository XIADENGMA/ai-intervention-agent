"""mDNS / DNS-SD 辅助工具，从 web_ui.py 提取。

``psutil`` 在 ``_list_non_loopback_ipv4`` 内按需导入，主进程冷启动不加载；
导入失败时返回空列表并降级。

换了网络之后 mDNS 要重新发布：Zeroconf 只在构造时绑定网卡，之后的网卡变化它不跟。
``NetworkSnapshot`` 描述“此刻的网络”，``watch_network`` 是盯着它的循环，
线程由 ``MdnsMixin`` 启动。
"""

from __future__ import annotations

import re
import socket
import threading
import time
from collections.abc import Callable
from ipaddress import AddressValueError, ip_address, ip_network
from typing import Any, Final, Literal, NamedTuple

from ai_intervention_agent.enhanced_logging import EnhancedLogger

logger = EnhancedLogger(__name__)


MDNS_DEFAULT_HOSTNAME = "ai.local"
MDNS_SERVICE_TYPE_HTTP = "_http._tcp.local."

MDNS_WATCH_INTERVAL_SECONDS: Final = 3.0
"""``watch_network`` 看一眼网络的间隔，单位秒。"""

MDNS_FROZEN_GAP_SECONDS: Final = 15.0
"""两次查看之间静默超过它，说明这台电脑睡过觉，不是网络没变。

查看间隔是 ``MDNS_WATCH_INTERVAL_SECONDS``，所以更长的静默只能是休眠。
RFC 6762 §8.3：从休眠醒来后必须重新探测、重新通告。"""

MDNS_MIN_REFRESH_SPACING_SECONDS: Final = 10.0
"""两次刷新之间至少隔多久：网络在抖的时候，刷新不会比它更勤。"""

MDNS_RETRY_FIRST_SECONDS: Final = 10.0
"""刷新失败后第一次重试等多久，单位秒；之后每次翻倍，翻到 ``MDNS_RETRY_MAX_SECONDS`` 为止。"""

MDNS_RETRY_MAX_SECONDS: Final = 600.0
"""重试间隔的上限，单位秒。翻倍翻到这里就不再长，之后每隔这么久试一次，直到发布成功。

重试没有次数上限。一台开着好几天的电脑，不该因为刚连上网的那几分钟里没发布成，
之后就一直没有 ``ai.local``，直到有人想起来重启服务。一次没成的尝试很便宜
（建一个 Zeroconf，注册，失败就关掉），十分钟一次不碍事。"""

MDNS_QUIET_AFTER_FAILURES: Final = 6
"""连续没发布成这么多次之后，每次失败只记 DEBUG、不再打印。重试照旧，只是不再每次都出声。

前几次失败要让人看到；之后的每隔十分钟一次，同一句话说下去只会把日志写满。"""

MdnsOutcome = Literal["published", "retry", "off"]
"""一次发布的结果：已发布；这次没成，以后再试；没什么可做（关着、没有 zeroconf、配置不对）。"""

MdnsPhase = Literal["published", "failed", "idle"]
"""发布的状态：发布着；试过没成、还要再试；什么都没发布过。"""

_MDNS_ON_WORDS = frozenset({"true", "1", "yes", "on", "enabled"})
_MDNS_OFF_WORDS = frozenset({"false", "0", "no", "off", "disabled"})
_LOOPBACK_BIND_HOSTS = frozenset({"127.0.0.1", "localhost", "::1", "[::1]"})


def mdns_enabled(value: Any, host: str) -> bool:
    """``mdns.enabled`` 要不要发布 mDNS。

    布尔值照用。字符串不分大小写：``true`` / ``1`` / ``yes`` / ``on`` / ``enabled`` 为开，
    ``false`` / ``0`` / ``no`` / ``off`` / ``disabled`` 为关。其余取值（包括 ``"auto"`` 和没写）
    看监听地址 ``host``：不是回环地址就开。
    """
    if isinstance(value, bool):
        return value
    word = str(value).strip().lower()
    if word in _MDNS_ON_WORDS:
        return True
    if word in _MDNS_OFF_WORDS:
        return False
    return str(host).strip().lower() not in _LOOPBACK_BIND_HOSTS


def normalize_mdns_hostname(value: Any) -> str:
    """规范化 mDNS 主机名。"""
    if not isinstance(value, str):
        return MDNS_DEFAULT_HOSTNAME

    hostname = value.strip()
    if not hostname:
        return MDNS_DEFAULT_HOSTNAME

    hostname = hostname.removesuffix(".")

    if "." not in hostname:
        hostname = f"{hostname}.local"

    return hostname


_BRIDGE_NAME_PREFIXES: Final = (
    # Linux 与容器：容器、虚拟机、Kubernetes 的网桥和虚拟对端
    "docker",
    "br-",
    "veth",
    "virbr",
    "vmnet",
    "cni",
    "flannel",
    "lxcbr",
    "lxdbr",
    "incusbr",
    "podman",
    "vboxnet",
    "cali",
    "kube",
    # macOS：虚拟机和“互联网共享”的网桥
    "bridge",
    "vmenet",
    "vnic",
    # Windows：Hyper-V 的虚拟交换机、VMware 和 VirtualBox 的虚拟网卡
    "vethernet",
    "vmware",
    "virtualbox",
)
"""名字以这些开头的网卡是网桥或虚拟交换机：地址在这台机器和它的虚拟机、容器之间有效。

局域网里的手机连不到这样的地址。但有的机器的真网络就在这样的网卡上（Hyper-V 的
“vEthernet (External)”），所以默认路由走在它上面时，仍然用它（见 ``detect_best_publish_ipv4``）。"""

_TUNNEL_NAME_TOKENS: Final = (
    "tun",
    "tap",
    "wg",
    "tailscale",
    "zerotier",
    "vpn",
    "ppp",
    "ipsec",
)
"""名字里带这些词的网卡是隧道（VPN，代理软件的 TUN 模式）：地址只在隧道里有意义。"""

_MACOS_SYSTEM_INTERFACE: Final = re.compile(
    r"^(awdl|llw|anpi|ap|gif|stf|pdp_ip|xhc)\d*$"
)
"""macOS 自己的接口：隔空投送（awdl）、低延迟无线（llw）、个人热点（ap）、隧道占位（gif、stf）……
它们不连局域网。"""

_LOOPBACK_NAME: Final = re.compile(r"^lo\d*$")

_FAKE_IP_NETWORK: Final = ip_network("198.18.0.0/15")
"""RFC 2544 留给网络测试的地址段。Surge、Clash 等代理软件的 TUN 模式和“假 IP”（fake-ip）用它：
隧道接口拿到这个段里的地址，域名解析出来的也是这个段里的假地址。局域网里的设备连不到。"""

_PRIMARY_NAME_PREFIXES: Final = ("en", "eth", "wlan", "wl", "wi-fi", "wifi")


def _is_tunnel_or_system_interface(ifname: str) -> bool:
    """这块网卡的地址从不属于局域网：回环、隧道、macOS 的系统接口。"""
    name = (ifname or "").lower()
    if _LOOPBACK_NAME.match(name) or _MACOS_SYSTEM_INTERFACE.match(name):
        return True
    return any(token in name for token in _TUNNEL_NAME_TOKENS)


def _is_probably_virtual_interface(ifname: str) -> bool:
    """启发式过滤虚拟网卡：隧道、macOS 系统接口，加上容器和虚拟机的网桥。

    避免把 ``docker0``、``bridge100``（虚拟机）、``utun4``（VPN 或代理）的地址当成这台机器在
    局域网里的地址发布出去。
    """
    name = (ifname or "").lower()
    return _is_tunnel_or_system_interface(name) or name.startswith(
        _BRIDGE_NAME_PREFIXES
    )


def _is_primary_interface(ifname: str) -> bool:
    """名字像一块真的有线或无线网卡：``en0``、``eth0``、``wlan0``、``Wi-Fi``。"""
    return (ifname or "").lower().startswith(_PRIMARY_NAME_PREFIXES)


def _get_default_route_ipv4() -> str | None:
    """通过路由选择的方式获取"默认出口"IPv4（不实际发包）"""
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("8.8.8.8", 80))
            ip = str(s.getsockname()[0])
        ip_obj = ip_address(ip)
        if ip_obj.is_loopback or ip_obj.is_link_local or ip_obj.is_unspecified:
            return None
        if ip_obj.version != 4:
            return None
        return ip
    except OSError:
        return None


def _list_non_loopback_ipv4(prefer_physical: bool = True) -> list[str]:
    """枚举本机已启用的非回环 IPv4 地址，排好序：私有地址在前，像真网卡的在前，再按网卡名。

    ``prefer_physical`` 为真时只要物理网卡的地址：容器和虚拟机的网桥、隧道、macOS 系统接口都不要。
    为假时多要网桥和虚拟交换机的地址，隧道和系统接口仍然不要。

    两种情况下 ``198.18.0.0/15`` 里的地址都不要：代理软件的 TUN 和假 IP 用这个段，
    局域网里的设备连不到。顺序只由网卡名和地址决定，不随系统枚举网卡的先后变。
    """
    try:
        import psutil

        addrs = psutil.net_if_addrs()
        stats = psutil.net_if_stats()
    except Exception:
        return []

    found: list[tuple[str, str]] = []

    for ifname, snics in addrs.items():
        skip = (
            _is_probably_virtual_interface(ifname)
            if prefer_physical
            else _is_tunnel_or_system_interface(ifname)
        )
        if skip:
            continue

        stat = stats.get(ifname)
        if stat is not None and not stat.isup:
            continue

        for snic in snics:
            if snic.family != socket.AF_INET:
                continue

            ip = snic.address
            try:
                ip_obj = ip_address(ip)
            except (AddressValueError, ValueError):
                continue

            if ip_obj.version != 4:
                continue
            if ip_obj.is_loopback or ip_obj.is_link_local or ip_obj.is_unspecified:
                continue
            if ip_obj in _FAKE_IP_NETWORK:
                continue

            found.append((ifname, ip))

    found.sort(
        key=lambda entry: (
            0 if ip_address(entry[1]).is_private else 1,
            0 if _is_primary_interface(entry[0]) else 1,
            entry[0],
            entry[1],
        )
    )
    return list(dict.fromkeys(ip for _name, ip in found))


def _nic_listing_works() -> bool:
    """读得到本机的网卡列表吗。读不到时，``_list_non_loopback_ipv4`` 只会返回空列表。"""
    try:
        import psutil

        psutil.net_if_addrs()
        psutil.net_if_stats()
    except Exception:
        return False
    return True


def detect_best_publish_ipv4(bind_interface: str) -> str | None:
    """自动探测适合对外发布的 IPv4 地址：局域网里的其他设备能连上的那个。

    监听地址是一个具体的 IPv4 时直接用它。否则在物理网卡的地址里选：默认路由用的那个优先，
    没有就取排在最前的。

    没有物理网卡的地址时，返回 ``None``，不勉强凑一个。换网络的当口（Wi-Fi 刚断、DHCP 还没给
    地址）、或者电脑只剩 VPN 和虚拟机的网卡时，常见的“凑法”是发布默认路由的地址：开着
    Surge 的 Mac 上那是 ``198.18.0.1``（它的 TUN），发布出去，``ai.local`` 就指向一个谁也连不到的
    地址，直到下一次网络变化。不发布，调用方过一会儿再试，有了地址就发布。

    例外有两个：默认路由走在网桥或虚拟交换机上（Hyper-V 的 “vEthernet (External)” 就是这台
    机器的真网络）时用它；读不到网卡列表时，路由选出的地址是唯一的线索，也用它。
    """
    try:
        bind_ip = ip_address(bind_interface)
        if (
            bind_ip.version == 4
            and not bind_ip.is_loopback
            and not bind_ip.is_unspecified
            and not bind_ip.is_link_local
        ):
            return bind_interface
    except (AddressValueError, ValueError):
        pass

    candidates = _list_non_loopback_ipv4(prefer_physical=True)
    route_ip = _get_default_route_ipv4()
    if route_ip and route_ip in candidates:
        return route_ip
    if candidates:
        return candidates[0]

    others = _list_non_loopback_ipv4(prefer_physical=False)
    if route_ip and route_ip in others:
        return route_ip
    if route_ip and not others and not _nic_listing_works():
        return route_ip

    return None


def mdns_auto_refresh(value: Any) -> bool:
    """``mdns.auto_refresh`` 要不要在网络变了之后重新发布 mDNS。

    只有明确写成假才关：布尔 ``False``，或 ``false`` / ``0`` / ``no`` / ``off`` / ``disabled``
    （字符串，不分大小写）。没写、写成别的，都按开处理。
    """
    if isinstance(value, bool):
        return value
    return str(value).strip().lower() not in _MDNS_OFF_WORDS


class NetworkSnapshot(NamedTuple):
    """此刻的网络，限于 mDNS 在乎的部分。两幅快照相等，就说明网络没变。"""

    publish_ip: str | None
    """会发布出去的那个 IPv4；探测不到时为 ``None``。"""

    addresses: tuple[str, ...]
    """本机能用的全部物理网卡 IPv4，排好序。多一块网卡、少一块网卡，Zeroconf 都得重建。"""


def network_addresses() -> tuple[str, ...]:
    """本机已启用的物理网卡上的非回环 IPv4，排好序。"""
    return tuple(sorted(_list_non_loopback_ipv4(prefer_physical=True)))


class _Backoff:
    """刷新失败之后的退避：下一次最早什么时候试，连着败了几次，是在哪幅网络上败的。"""

    retry_at: float
    delay: float
    failures: int
    failed_on: NetworkSnapshot | None

    def __init__(self) -> None:
        self.reset()

    def reset(self) -> None:
        self.retry_at = 0.0
        self.delay = MDNS_RETRY_FIRST_SECONDS
        self.failures = 0
        self.failed_on = None

    def failed(self, now: float, network: NetworkSnapshot) -> None:
        self.failures += 1
        self.failed_on = network
        self.retry_at = now + self.delay
        self.delay = min(self.delay * 2, MDNS_RETRY_MAX_SECONDS)

    def waiting(self, now: float) -> bool:
        """还在等下一次重试的时间。"""
        return now < self.retry_at


def watch_network(
    snapshot: Callable[[], NetworkSnapshot],
    phase: Callable[[], tuple[MdnsPhase, NetworkSnapshot | None]],
    refresh: Callable[[str], MdnsOutcome],
    stop: threading.Event,
    *,
    interval: float = MDNS_WATCH_INTERVAL_SECONDS,
    clock: Callable[[], float] = time.monotonic,
    wall_clock: Callable[[], float] = time.time,
) -> None:
    """盯着网络，变了就调 ``refresh(reason)``。在 daemon 线程里跑。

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
    """
    last_look = clock()
    last_wall = wall_clock()
    last_refresh = last_look - MDNS_MIN_REFRESH_SPACING_SECONDS
    backoff = _Backoff()
    seen: NetworkSnapshot | None = None
    woke = False

    while not stop.wait(interval):
        now = clock()
        wall = wall_clock()
        if max(now - last_look, wall - last_wall) > MDNS_FROZEN_GAP_SECONDS:
            woke = True
        last_look, last_wall = now, wall

        try:
            current = snapshot()
        except Exception as exc:
            logger.debug(f"读取网络快照失败，本轮跳过：{type(exc).__name__}: {exc}")
            continue

        kind, basis = phase()
        if kind == "idle" or (kind == "published" and basis is None):
            seen = None
            continue
        if woke or (backoff.failed_on is not None and current != backoff.failed_on):
            # 睡醒了，或者网络画面变了：之前的失败不再作数，从头来。
            backoff.reset()

        reason: str | None = None
        if not backoff.waiting(now):
            if woke and current.publish_ip is not None:
                reason = "wake"
            elif kind == "published":
                if current != basis:
                    reason = "network"
            elif current.publish_ip is not None:
                reason = "retry"

        if reason is None:
            seen = None
            continue
        if current != seen:
            seen = current
            continue
        if now - last_refresh < MDNS_MIN_REFRESH_SPACING_SECONDS:
            continue

        seen = None
        woke = False
        try:
            outcome = refresh(reason)
        except Exception as exc:
            said = (
                f"mDNS 刷新抛出异常（{reason}），稍后重试：{type(exc).__name__}: {exc}"
            )
            if backoff.failures >= MDNS_QUIET_AFTER_FAILURES:
                logger.debug(said)
            else:
                logger.warning(said)
            outcome = "retry"
        last_refresh = clock()
        # 刷新本身要几秒；这几秒不是休眠，别让下一轮把它当成睡过觉。
        last_look, last_wall = last_refresh, wall_clock()
        if outcome == "off":
            return
        if outcome == "published":
            backoff.reset()
            continue
        backoff.failed(last_refresh, current)
        if backoff.failures == MDNS_QUIET_AFTER_FAILURES:
            logger.warning(
                f"mDNS 连续 {backoff.failures} 次没发布成。还会继续试，间隔最长 "
                f"{MDNS_RETRY_MAX_SECONDS / 60:g} 分钟，直到发布成功；这期间不再提示。"
                "网络变了或电脑睡醒后会马上再试。"
            )
