"""web / mDNS / network_security 异常路径须打 DEBUG 日志，不得静默 ``pass``。

本套件覆盖 4 处曾静默吞错的站点：

1. ``notification.py`` ``refresh_config_from_file()`` 失败（test-bark 用旧配置）；
2. ``web_ui_mdns.py`` hostname 冲突路径 ``zc.close()`` 失败；
3. 同文件 mDNS 发布失败路径 ``zc.close()`` 失败；
4. ``network_security.py`` ``_create_default_config_file()`` 失败。

另有 4 处 LOW 影响 ``except Exception: pass`` 故意保留（见 CHANGELOG）。

测试检查失败路径上的 debug 文案、无回归性 ``pass``，以及 CHANGELOG 与源码一致。
"""

from __future__ import annotations

import threading
import unittest
from unittest.mock import MagicMock


class TestNotificationTestBarkRefreshConfigR119(unittest.TestCase):
    """``/api/test-bark`` 在 ``refresh_config_from_file()`` 失败时须有 DEBUG 日志。

    源码扫描为主；不拉起完整 Flask 通知子系统。
    """

    def test_notification_test_bark_r119_marker_present(self) -> None:
        """源码须保留 refresh 失败相关的 debug 文案。

        ``refresh_config_from_file`` 与 ``失败`` 分 assert，因源码字面值可能跨行拼接。
        """
        from pathlib import Path

        path = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "web_ui_routes"
            / "notification.py"
        )
        content = path.read_text(encoding="utf-8")
        self.assertIn(
            "/api/notify-new-tasks refresh_config_from_file",
            content,
        )
        self.assertIn(
            "refresh_config_from_file",
            content,
            f"{path} 必须保留 refresh_config_from_file 关键字",
        )
        # "失败" + "in-memory config" 锁定该条 debug 日志
        self.assertIn(
            "失败",
            content,
            f"{path} 必须保留中文症状描述（含「失败」）",
        )
        self.assertIn(
            "in-memory config",
            content,
            f"{path} 必须保留 in-memory config fallback 说明",
        )
        # 不得回退为 ``except Exception: pass``
        self.assertNotIn(
            "                try:\n                    notification_manager.refresh_config_from_file()\n                except Exception:\n                    pass",
            content,
            "invariant 破坏：refresh_config_from_file 处的 ``pass`` "
            "块还在源码里——被回退了？",
        )


class TestWebUiMdnsZcCloseR119(unittest.TestCase):
    """``web_ui_mdns.py`` 两处 ``zc.close()`` 失败路径须有 DEBUG 日志。"""

    def test_web_ui_mdns_r119_marker_present(self) -> None:
        from pathlib import Path

        path = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "web_ui_mdns.py"
        )
        content = path.read_text(encoding="utf-8")
        self.assertIn("zc.close() 失败", content)
        self.assertIn("logger.debug", content)

    def test_web_ui_mdns_both_paths_have_debug_log(self) -> None:
        """``hostname 冲突`` 路径与 ``通用 mDNS 失败`` 路径都必须有 debug log。"""
        from pathlib import Path

        path = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "web_ui_mdns.py"
        )
        content = path.read_text(encoding="utf-8")
        # 两条 debug log 各自的特征字符串
        markers = [
            "hostname 冲突路径下 zc.close() 失败",
            "mDNS 发布失败路径下 zc.close() 失败",
        ]
        for marker in markers:
            with self.subTest(marker=marker):
                self.assertIn(
                    marker,
                    content,
                    f"invariant 破坏：marker {marker!r} 缺失（"
                    "可能被回退到 except Exception: pass）",
                )

    def test_web_ui_mdns_logger_debug_call_runtime(self) -> None:
        """源码层检查：debug 文案在 ``except`` 块附近，且含特征字符串。"""
        # 防御性断言：confirm 源码层 ``logger.debug`` 真的在 zc.close 段
        # 之后被调用（grep 距离断言）
        from pathlib import Path

        path = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "web_ui_mdns.py"
        )
        content = path.read_text(encoding="utf-8")
        # debug 文案前 30 行内应有 except
        for marker in (
            "hostname 冲突路径下 zc.close() 失败",
            "mDNS 发布失败路径下 zc.close() 失败",
        ):
            lines = content.split("\n")
            line_idx = next((i for i, line in enumerate(lines) if marker in line), -1)
            self.assertGreaterEqual(line_idx, 0, f"缺少 debug 文案: {marker!r}")
            window = "\n".join(lines[max(0, line_idx - 30) : line_idx])
            self.assertIn(
                "except Exception",
                window,
                f"debug 文案 {marker!r} 附近应有 except Exception",
            )


class TestNetworkSecurityCreateDefaultConfigR119(unittest.TestCase):
    """``network_security`` 中 ``_create_default_config_file`` 失败须有 DEBUG 日志。"""

    def test_network_security_create_failure_logged(self) -> None:
        from pathlib import Path

        path = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "config_modules"
            / "network_security.py"
        )
        content = path.read_text(encoding="utf-8")
        self.assertIn(
            "_save_network_security_config_immediate",
            content,
            f"{path} debug 日志应指明保存路径",
        )
        # 同 notification.py 的注意事项：源码字符串被拆成相邻字面量跨行，
        # 用关键字独立断言而不是合并字符串
        self.assertIn(
            "_create_default_config_file",
            content,
            f"{path} 必须保留 _create_default_config_file 关键字",
        )
        self.assertIn(
            "失败",
            content,
            f"{path} 必须保留中文症状描述（含「失败」）",
        )
        self.assertIn(
            "由后续 read 兜底",
            content,
            f"{path} 必须保留「由后续 read 兜底」fallback 说明",
        )

    def test_create_default_config_file_silences_exception(self) -> None:
        """`_create_default_config_file` 抛异常时，
        ``_save_network_security_config_immediate`` 不能扩散；
        下面 read 兜底处理 "config 文件不存在" 的逻辑还要继续跑。
        """
        from ai_intervention_agent.config_modules.network_security import (
            NetworkSecurityMixin,
        )

        # 构造一个最小 mixin host 实例
        class _Host(NetworkSecurityMixin):
            pass

        host = _Host()
        # 宿主持锁；未走 __init__ 时须自建 _lock
        host._lock = threading.RLock()
        host.config_file = MagicMock()
        host.config_file.exists = MagicMock(return_value=False)

        # mock _create_default_config_file 抛异常。ty 会把这条赋值视为
        # 类型违例（method bound method 类型 ≠ MagicMock instance 类型），
        # 但 unittest.mock 的 monkey-patch 是 Python testing 标准做法，
        # 显式 ignore 即可。
        host._create_default_config_file = MagicMock(  # ty: ignore[invalid-assignment]
            side_effect=PermissionError("read-only mount")
        )

        # read 失败会得到空 content；本测只关心创建失败被隔离且打日志
        host.config_file.read_text = MagicMock(side_effect=OSError("not found"))

        # 调用应该 graceful 完成（不扩散 PermissionError）
        # 注意：_save_network_security_config_immediate 后面还有大段
        # validation + atomic write 逻辑；可能因为 mock 不全而抛别的
        # 异常。我们只断言 PermissionError（来自 _create_default_config_file）
        # 不会扩散。
        try:
            host._save_network_security_config_immediate({})
        except PermissionError as exc:
            self.fail(
                f"invariant 破坏：_save_network_security_config_immediate "
                f"把 _create_default_config_file 的 PermissionError 扩散到了上层 "
                f"({exc})"
            )
        except Exception:
            # 后续未 mock 逻辑抛错可忽略；只关心创建失败不扩散
            pass

    def test_create_default_config_file_emits_r119_debug_log(self) -> None:
        """``_create_default_config_file`` 失败时 emit DEBUG 日志。"""
        from ai_intervention_agent.config_modules.network_security import (
            NetworkSecurityMixin,
        )

        class _Host(NetworkSecurityMixin):
            pass

        host = _Host()
        host._lock = threading.RLock()
        host.config_file = MagicMock()
        host.config_file.exists = MagicMock(return_value=False)
        # ty: 同上方注释，unittest.mock monkey-patch 的标准用法。
        host._create_default_config_file = MagicMock(  # ty: ignore[invalid-assignment]
            side_effect=OSError("disk full")
        )
        host.config_file.read_text = MagicMock(side_effect=OSError("not found"))

        with self.assertLogs(
            "ai_intervention_agent.config_modules.network_security", level="DEBUG"
        ) as cm:
            try:
                host._save_network_security_config_immediate({})
            except Exception:
                # 后续逻辑可能因 mock 不全抛异常；本测试只关心 debug log
                # 是否 emit
                pass

        joined = "\n".join(cm.output)
        self.assertIn(
            "_save_network_security_config_immediate",
            joined,
            f"debug 日志应指明函数: {joined!r}",
        )
        self.assertIn(
            "_create_default_config_file 失败",
            joined,
            f"日志应该指明哪一步失败: {joined!r}",
        )
        self.assertIn("OSError", joined, f"日志应该包含异常类型: {joined!r}")


class TestR119DocumentationContract(unittest.TestCase):
    """已修复站点有 debug 文案；CHANGELOG 记载的故意静默站点仍保留 pass。"""

    def test_owned_fix_sites_emit_debug_on_failure(self) -> None:
        """owned 源码在失败路径上必须保留 logger.debug 文案。"""
        from pathlib import Path

        repo_root = Path(__file__).resolve().parent.parent
        expectations = {
            str(
                repo_root
                / "src"
                / "ai_intervention_agent"
                / "web_ui_routes"
                / "notification.py"
            ): "refresh_config_from_file",
            str(repo_root / "src" / "ai_intervention_agent" / "web_ui_mdns.py"): (
                "zc.close() 失败"
            ),
        }
        for path_str, needle in expectations.items():
            with self.subTest(path=path_str):
                content = Path(path_str).read_text(encoding="utf-8")
                self.assertIn(needle, content)
                self.assertTrue(
                    "logger.debug" in content or "getLogger" in content,
                    f"{path_str} 必须在失败路径打 DEBUG 日志",
                )

    def test_intentionally_silenced_sites_remain_silenced(self) -> None:
        """CHANGELOG 记载为故意保留的 4 处 ``except Exception: pass`` 须仍在源码中。

        - i18n.py bootstrap fallback
        - config_manager.py isolation helper
        - server_feedback.py error_detail
        - server_config.py MIME detect
        """
        from pathlib import Path

        repo_root = Path(__file__).resolve().parent.parent
        intentional_silenced_files = [
            repo_root / "src" / "ai_intervention_agent" / "i18n.py",
            repo_root / "src" / "ai_intervention_agent" / "config_manager.py",
            repo_root / "src" / "ai_intervention_agent" / "server_feedback.py",
            repo_root / "src" / "ai_intervention_agent" / "server_config.py",
        ]
        for path in intentional_silenced_files:
            # subTest id 须可 pickle
            with self.subTest(path=str(path)):
                content = path.read_text(encoding="utf-8")
                # 须仍存在至少一处 ``except Exception: pass``（缩进可变）
                self.assertRegex(
                    content,
                    r"except\s+Exception\s*:\s*\n\s+pass",
                    f"{path} 失去了文档化的 'intentional silence' 模式。"
                    "如果是有意改的，请同步更新 CHANGELOG 的 'LOW impact "
                    "site' 列表",
                )


if __name__ == "__main__":
    unittest.main()
