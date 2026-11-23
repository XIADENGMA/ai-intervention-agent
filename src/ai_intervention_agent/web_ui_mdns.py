"""mDNS 生命周期 Mixin，从 WebFeedbackUI 提取。

发布在 ``run()`` 起的 daemon 线程里做。发布之后，另一个 daemon 线程盯着网络
（``watch_network``）：网络变了、电脑睡醒了、或者上一次没发布成，就把 Zeroconf 整个重建一遍再发布。
重建而不是修补，是因为 Zeroconf 只在构造时绑定网卡和多播组，之后换了网络它不会跟着变。
"""

from __future__ import annotations

import inspect
import socket
import threading
from collections.abc import Callable
from types import MappingProxyType
from typing import TYPE_CHECKING, Any

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.web_ui_mdns_utils import (
    MDNS_DEFAULT_HOSTNAME,
    MDNS_QUIET_AFTER_FAILURES,
    MDNS_SERVICE_TYPE_HTTP,
    MdnsOutcome,
    MdnsPhase,
    NetworkSnapshot,
    detect_best_publish_ipv4,
    mdns_auto_refresh,
    mdns_enabled,
    network_addresses,
    normalize_mdns_hostname,
    watch_network,
)

if TYPE_CHECKING:
    from flask import Flask

logger = EnhancedLogger(__name__)

_WATCH_THREAD_JOIN_SECONDS = 4.0
"""``_stop_mdns`` 等监视线程结束的上限：它可能正在重新发布，重新发布要几秒。"""

_REFRESH_REASONS = MappingProxyType(
    {
        "network": "网络变了",
        "wake": "电脑睡醒了",
        "retry": "上一次没发布成",
    }
)
"""刷新原因写进日志的说法；只读查找表，运行中不会改。"""


def get_config() -> Any:
    """Lazy proxy kept patchable for tests and mixin callers."""
    from ai_intervention_agent.config_manager import get_config as _get_config

    return _get_config()


class MdnsMixin:
    """mDNS/Zeroconf 服务发布、注销，以及换了网络之后的重新发布。"""

    if TYPE_CHECKING:
        app: Flask
        host: str
        port: int
        _mdns_zeroconf: Any
        _mdns_service_info: Any
        _mdns_hostname: str | None
        _mdns_publish_ip: str | None
        _mdns_thread: threading.Thread | None

    # 下面几项只有这个 mixin 用，所以在这里给默认值：不经过 WebFeedbackUI.__init__ 的宿主也能用。
    _mdns_published_from: NetworkSnapshot | None = None
    """发布出去时的网络。不为 ``None`` 才说明发布着，重新发布与否就看网络和它还一不一样。"""

    _mdns_failed_on: NetworkSnapshot | None = None
    """上一次没发布成时的网络。只有以后值得再试的失败才记（配置不对的不记）。"""

    _mdns_failures: int = 0
    """连续没发布成的次数。发布成了、换了网络、电脑睡醒了、服务停下来，都从头数。
    到 ``MDNS_QUIET_AFTER_FAILURES`` 次之后，失败只记 DEBUG、不再打印（见 ``_mdns_say``）。"""

    _mdns_config_used: dict[str, Any] | None = None
    """第一次发布读到的 mdns 配置。重新发布沿用它：``mdns.*`` 的生效时机仍是重启。"""

    _mdns_stop: threading.Event | None = None
    """``_stop_mdns`` 设置它，监视线程看到就不再动。``_start_mdns_auto_refresh`` 创建。"""

    _mdns_watch_thread: threading.Thread | None = None

    def _get_mdns_config(self) -> dict[str, Any]:
        """读取 mdns 配置段（失败则返回空字典）"""
        try:
            cfg = get_config().get_section("mdns")
            return cfg if isinstance(cfg, dict) else {}
        except Exception as e:
            logger.warning(
                f"无法加载 mdns 配置，已降级为不发布 mDNS: {e}", exc_info=True
            )
            return {}

    def _should_enable_mdns(self, mdns_config: dict[str, Any]) -> bool:
        """判断当前是否应启用 mDNS：读 ``mdns.enabled``，``"auto"`` 看监听地址 ``host`` 是不是回环地址。"""
        return mdns_enabled(mdns_config.get("enabled"), self.host)

    def _mdns_network_now(self) -> NetworkSnapshot:
        """此刻的网络：会发布出去的 IPv4，加上本机全部物理网卡的 IPv4。"""
        addresses = network_addresses()
        return NetworkSnapshot(detect_best_publish_ipv4(self.host), addresses)

    def _mdns_phase(self) -> tuple[MdnsPhase, NetworkSnapshot | None]:
        """发布的状态，和它所依据的那幅网络快照：发布着、试过没成、什么都没发布过。"""
        published_from = self._mdns_published_from
        if self._mdns_zeroconf is not None and published_from is not None:
            return "published", published_from
        failed_on = self._mdns_failed_on
        if failed_on is not None:
            return "failed", failed_on
        return "idle", None

    def _start_mdns_if_needed(self) -> None:
        """启动 mDNS 发布（失败则降级，不影响 Web UI 启动）"""
        self._publish_mdns()

    def _publish_mdns(self, mdns_config: dict[str, Any] | None = None) -> MdnsOutcome:
        """发布一次 mDNS，返回结果：已发布；这次没成但以后值得再试；没什么可做。

        ``mdns_config`` 为 ``None`` 时读当前配置，并记下来给以后重新发布用。
        """
        if self._mdns_zeroconf is not None:
            return "published"

        failed_before = self._mdns_failed_on
        self._mdns_failed_on = None
        if mdns_config is None:
            mdns_config = self._get_mdns_config()
            self._mdns_config_used = mdns_config
        if not self._should_enable_mdns(mdns_config):
            return "off"

        if self.host in {"127.0.0.1", "localhost", "::1"}:
            logger.warning(
                "mDNS 已配置启用，但 bind_interface 为本地回环地址，外部设备无法访问，已跳过发布"
            )
            return "off"

        try:
            from zeroconf import NonUniqueNameException, ServiceInfo, Zeroconf
        except Exception as e:
            logger.error(f"mDNS 功能不可用：无法导入 zeroconf 依赖: {e}", exc_info=True)
            print("mDNS 功能不可用：缺少依赖 zeroconf（请更新依赖/重新安装）。")
            return "off"

        hostname = normalize_mdns_hostname(
            mdns_config.get("hostname", MDNS_DEFAULT_HOSTNAME)
        )
        service_name_raw = mdns_config.get("service_name", "AI Intervention Agent")
        service_name = (
            service_name_raw.strip()
            if isinstance(service_name_raw, str) and service_name_raw.strip()
            else "AI Intervention Agent"
        )

        network = self._mdns_network_now()
        if failed_before is not None and failed_before != network:
            self._mdns_failures = 0
        publish_ip = network.publish_ip
        if not publish_ip:
            # 换网络的当口、Wi-Fi 关着、只剩 VPN 和虚拟机的网卡：这台电脑现在没有局域网里别的
            # 设备能连上的地址。这不是故障，所以不记 ERROR；什么也不发布，留着旧地址才是错的。
            # 监视线程会在有地址的第一时间再发布。
            self._mdns_say(
                logger.info,
                "mDNS 暂不发布：这台电脑现在没有局域网里其他设备能连上的 IPv4 地址"
                "（没连上网络，或者只有 VPN、虚拟机的网卡）；有了之后会自动发布",
                (
                    "mDNS 暂不发布：现在没有可用的局域网 IPv4 地址，有网之后会自动发布"
                    "（暂时只能通过 IP/localhost 访问）。",
                ),
            )
            return self._mdns_retry_later(network)

        server_fqdn = f"{hostname}."
        service_fqdn = f"{service_name}.{MDNS_SERVICE_TYPE_HTTP}"
        properties = {
            "path": "/",
            "hostname": hostname,
            "publish_ip": publish_ip,
        }

        try:
            info = ServiceInfo(
                MDNS_SERVICE_TYPE_HTTP,
                service_fqdn,
                addresses=[socket.inet_aton(publish_ip)],
                port=self.port,
                properties=properties,
                server=server_fqdn,
            )
        except Exception as e:
            # zeroconf 对不合格的 service_name（UTF-8 超过 63 字节、含控制字符）抛的
            # BadTypeInNameException 既不是 OSError 也不是 ValueError；本函数跑在后台线程里，
            # 漏到 stderr 只会打出 traceback，不会降级也不会提示改哪项配置。
            logger.warning(
                f"mDNS ServiceInfo 构造失败（service_name={service_name!r}，"
                f"publish_ip={publish_ip!r}），已降级，不影响 Web UI 启动: {e}"
                "（mdns.service_name 按 UTF-8 计不能超过 63 字节，也不能含控制字符）",
                exc_info=True,
            )
            print(f"mDNS 发布失败：{e}（已降级为仅通过 IP/localhost 访问）。")
            return "off"

        try:
            zc = Zeroconf()
        except OSError as e:
            self._mdns_say(
                logger.warning,
                f"Zeroconf 构造失败（端口冲突、接口不可用、IPv6 回环接口不支持 "
                f"多播等），已降级为仅 IP/localhost 访问: {e}",
                (
                    f"mDNS 不可用：Zeroconf 端点初始化失败（{e}）。"
                    "已降级为仅通过 IP/localhost 访问。",
                ),
                exc_info=True,
            )
            return self._mdns_retry_later(network)

        try:
            kwargs: dict[str, Any] = {}
            try:
                params = inspect.signature(zc.register_service).parameters
                if "allow_name_change" in params:
                    kwargs["allow_name_change"] = True
                elif "allow_rename" in params:
                    kwargs["allow_rename"] = True
            except Exception:
                kwargs = {}

            zc.register_service(info, **kwargs)
        except NonUniqueNameException:
            config_path = None
            try:
                config_path = str(get_config().config_file)
            except Exception:
                config_path = None

            self._mdns_say(
                logger.error,
                f"mDNS 发布失败：主机名冲突（{hostname}）。请修改配置中的 mdns.hostname 后重试",
                (
                    f"mDNS 发布失败：主机名 {hostname} 可能已被局域网中其他设备占用。",
                    "请修改配置中的 mdns.hostname（例如 ai-mymac.local），然后重启服务。",
                    *((f"   配置文件: {config_path}",) if config_path else ()),
                ),
            )
            try:
                zc.close()
            except Exception as zc_err:
                logger.debug(
                    "hostname 冲突路径下 zc.close() 失败 "
                    f"(zeroconf UDP socket 可能泄漏): "
                    f"{type(zc_err).__name__}: {zc_err}"
                )
            # 换一个网络，占着这个名字的设备可能就不在了。
            return self._mdns_retry_later(network)
        except Exception as e:
            self._mdns_say(
                logger.warning,
                f"mDNS 发布失败（已降级，不影响 Web UI）：{e}",
                (f"mDNS 发布失败：{e}（已降级为仅通过 IP/localhost 访问）。",),
                exc_info=True,
            )
            try:
                zc.close()
            except Exception as zc_err:
                logger.debug(
                    "mDNS 发布失败路径下 zc.close() 失败 "
                    f"(zeroconf UDP socket 可能泄漏): "
                    f"{type(zc_err).__name__}: {zc_err}"
                )
            return self._mdns_retry_later(network)

        self._mdns_zeroconf = zc
        self._mdns_service_info = info
        self._mdns_hostname = hostname
        self._mdns_publish_ip = publish_ip
        self._mdns_published_from = network
        self._mdns_failures = 0

        logger.info(f"mDNS 已发布: http://{hostname}:{self.port} (IP: {publish_ip})")
        print(f"mDNS 已发布: http://{hostname}:{self.port} (IP: {publish_ip})")

        stop = self._mdns_stop
        if stop is not None and stop.is_set():
            # 服务正在退出：刚发布的这份没人会再撤，自己撤掉。
            self._teardown_mdns()
            return "off"
        return "published"

    def _mdns_retry_later(self, network: NetworkSnapshot) -> MdnsOutcome:
        """这次没发布成，记下是在哪幅网络上失败的；网络变了、过一会儿都会再试。"""
        self._mdns_failed_on = network
        self._mdns_failures += 1
        return "retry"

    def _mdns_say(
        self,
        log: Callable[..., None],
        text: str,
        lines: tuple[str, ...] = (),
        *,
        exc_info: bool = False,
    ) -> None:
        """说一句这次为什么没发布成：``log`` 记一条日志，``lines`` 各打印一行。

        连续失败到了 ``MDNS_QUIET_AFTER_FAILURES`` 次之后，只记一条 DEBUG、不打印：重试还在继续
        （最长十分钟一次），同一句话说下去只会把日志写满。成功发布时的那一句不走这里，照常说。
        """
        if self._mdns_failures >= MDNS_QUIET_AFTER_FAILURES:
            logger.debug(text)
            return
        log(text, exc_info=exc_info)
        for line in lines:
            print(line)

    def _teardown_mdns(self) -> None:
        """注销服务、关掉 Zeroconf，清空发布状态（尽力而为）。没发布着就什么都不做。"""
        zeroconf = self._mdns_zeroconf
        service_info = self._mdns_service_info

        self._mdns_zeroconf = None
        self._mdns_service_info = None
        self._mdns_hostname = None
        self._mdns_publish_ip = None
        self._mdns_published_from = None

        if zeroconf is None:
            return

        try:
            if service_info is not None:
                zeroconf.unregister_service(service_info)
        except Exception as e:
            logger.debug(f"注销 mDNS 服务失败（忽略）：{e}")

        try:
            zeroconf.close()
        except Exception as e:
            logger.debug(f"关闭 mDNS Zeroconf 失败（忽略）：{e}")

    def _refresh_mdns(self, reason: str) -> MdnsOutcome:
        """重新发布：撤掉旧的，按此刻的网络再发布一次。``reason`` 是 ``watch_network`` 给的原因。"""
        logger.info(f"mDNS 重新发布（{_REFRESH_REASONS.get(reason, reason)}）")
        if reason == "wake":
            # 睡醒了：之前的失败不再作数，和 watch_network 的退避一起从头来。
            self._mdns_failures = 0
        self._teardown_mdns()
        return self._publish_mdns(self._mdns_config_used)

    def _start_mdns_auto_refresh(self) -> None:
        """后台盯着网络，变了就重新发布 mDNS；``mdns.auto_refresh`` 为假、mDNS 没开时什么都不做。"""
        thread = self._mdns_watch_thread
        if thread is not None and thread.is_alive():
            return

        mdns_config = self._get_mdns_config()
        if not mdns_auto_refresh(mdns_config.get("auto_refresh")):
            return
        if not self._should_enable_mdns(mdns_config):
            return
        if self.host in {"127.0.0.1", "localhost", "::1"}:
            return

        self._mdns_stop = threading.Event()
        self._mdns_watch_thread = threading.Thread(
            target=self._watch_mdns_network,
            name="ai-agent-mdns-watch",
            daemon=True,
        )
        self._mdns_watch_thread.start()

    def _watch_mdns_network(self) -> None:
        """监视线程的主体：等第一次发布做完，发布着（或还要再试）才盯网络。"""
        stop = self._mdns_stop
        if stop is None:
            return

        publisher = self._mdns_thread
        while publisher is not None and publisher.is_alive() and not stop.is_set():
            publisher.join(timeout=0.5)
        if stop.is_set():
            return
        if self._mdns_phase()[0] == "idle":
            return

        watch_network(
            self._mdns_network_now, self._mdns_phase, self._refresh_mdns, stop
        )

    def _stop_mdns(self) -> None:
        """停止 mDNS 发布（尽力而为）"""
        stop = getattr(self, "_mdns_stop", None)
        if stop is not None:
            stop.set()

        thread = getattr(self, "_mdns_thread", None)
        if thread is not None and thread.is_alive():
            try:
                thread.join(timeout=2.0)
            except Exception as e:
                logger.debug(f"等待 mDNS 注册线程完成失败（忽略）：{e}")

        self._mdns_thread = None

        watcher = getattr(self, "_mdns_watch_thread", None)
        if (
            watcher is not None
            and watcher is not threading.current_thread()
            and watcher.is_alive()
        ):
            try:
                watcher.join(timeout=_WATCH_THREAD_JOIN_SECONDS)
            except Exception as e:
                logger.debug(f"等待 mDNS 监视线程结束失败（忽略）：{e}")
        self._mdns_watch_thread = None
        # 这个 Event 已经设过了；留着的话，下一次 run() 的第一次发布会把自己撤掉。
        self._mdns_stop = None
        # 下一次 run() 是新的一轮：它的头几次失败要让人看到。
        self._mdns_failures = 0

        self._teardown_mdns()
