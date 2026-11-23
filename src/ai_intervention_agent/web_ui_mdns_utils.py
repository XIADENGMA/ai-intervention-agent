"""mDNS / DNS-SD 辅助工具，从 web_ui.py 提取。

``psutil`` 在 ``_list_non_loopback_ipv4`` 内按需导入，主进程冷启动不加载；
导入失败时返回空列表并降级。

换了网络之后 mDNS 要重新发布：Zeroconf 只在构造时绑定网卡，之后的网卡变化它不跟。
``NetworkSnapshot`` 描述“此刻的网络”，``watch_network`` 是盯着它的循环，
线程由 ``MdnsMixin`` 启动。
"""

from __future__ import annotations

import socket
import threading
import time
from collections.abc import Callable
from ipaddress import AddressValueError, ip_address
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


def _is_probably_virtual_interface(ifname: str) -> bool:
    """启发式过滤虚拟网卡（避免优先选到 docker0 / veth 等）"""
    name = (ifname or "").lower()
    if name == "lo":
        return True

    if name.startswith(
        (
            "docker",
            "br-",
            "veth",
            "virbr",
            "vmnet",
            "cni",
            "flannel",
            "lxcbr",
            "podman",
        )
    ):
        return True

    return bool(
        any(
            token in name
            for token in ("tun", "tap", "wg", "tailscale", "zerotier", "vpn", "ppp")
        )
    )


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
    """枚举本机非回环 IPv4 地址（优先物理网卡）。"""
    try:
        import psutil

        addrs = psutil.net_if_addrs()
        stats = psutil.net_if_stats()
    except Exception:
        return []

    result: list[str] = []

    for ifname, snics in addrs.items():
        if prefer_physical and _is_probably_virtual_interface(ifname):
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

            result.append(ip)

    seen: set[str] = set()
    uniq: list[str] = []
    for ip in result:
        if ip in seen:
            continue
        seen.add(ip)
        uniq.append(ip)

    uniq.sort(key=lambda x: 0 if ip_address(x).is_private else 1)
    return uniq


def detect_best_publish_ipv4(bind_interface: str) -> str | None:
    """自动探测适合对外发布的 IPv4 地址。"""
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

    if route_ip:
        return route_ip

    candidates = _list_non_loopback_ipv4(prefer_physical=False)
    if candidates:
        return candidates[0]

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
