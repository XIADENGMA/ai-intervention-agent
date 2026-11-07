"""R968 回归护栏：配置参考里 ``external_base_url`` 留空时的回退说法，与解析代码一致。

背景：配置参考写着“留空时优先回退到 mDNS（``http://ai.local:{port}``），再回退到
``http://{host}:{port}``”。``resolve_external_base_url`` 实际是：mDNS 开着就用
``http://{mdns.hostname}:{port}``（主机名可配，``ai.local`` 只是默认值）；否则用监听地址
``network_security.bind_interface``——同一张表里 ``host`` 一行刚说过，设了 ``bind_interface``
时 ``host`` 被忽略——``0.0.0.0`` 换成 ``localhost``；而给通知点击链接用时，回环或通配结果一律
不用，所以默认配置（``127.0.0.1``、mDNS 自动即关闭）下 Bark 推送根本没有链接。

现在两种语言都照代码写。这个模块检查那一格的文字，并用真实的 ``resolve_external_base_url``
走一遍它说的四种情况。
"""

from __future__ import annotations

import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

from ai_intervention_agent.server_config import resolve_external_base_url

REPO_ROOT = Path(__file__).resolve().parents[1]


def _cell(name: str) -> str:
    text = (REPO_ROOT / "docs" / name).read_text("utf-8")
    row = next(
        line for line in text.splitlines() if line.startswith("| `external_base_url`")
    )
    return row.split("|")[4]


class TestTheDocumentedFallback(unittest.TestCase):
    def test_both_languages_name_the_hostname_and_the_listen_address(self) -> None:
        for name in ("configuration.md", "configuration.zh-CN.md"):
            cell = _cell(name)
            with self.subTest(doc=name):
                self.assertIn("`http://{mdns.hostname}:{port}`", cell)
                self.assertIn("`http://{bind_interface}:{port}`", cell)
                self.assertNotIn("http://{host}:{port}", cell)
                self.assertIn("`localhost`", cell)
                self.assertIn("Bark", cell)


def _resolve(
    *, bind: str, mdns: object, hostname: str = "ai.local", external_use: bool
) -> str:
    sections = {
        "web_ui": {"external_base_url": "", "host": "127.0.0.1", "port": 8080},
        "mdns": {"enabled": mdns, "hostname": hostname},
        "network_security": {"bind_interface": bind},
    }
    cfg = MagicMock()
    cfg.get_section.side_effect = lambda section: sections.get(section, {})
    with patch("ai_intervention_agent.server_config.get_config", return_value=cfg):
        return resolve_external_base_url(for_external_use=external_use)


class TestTheCodeTakesThatRoute(unittest.TestCase):
    def test_mdns_on_uses_the_configured_hostname(self) -> None:
        self.assertEqual(
            _resolve(
                bind="0.0.0.0", mdns="auto", hostname="aiia.local", external_use=True
            ),
            "http://aiia.local:8080",
        )

    def test_mdns_off_uses_the_listen_address_not_the_host_key(self) -> None:
        self.assertEqual(
            _resolve(bind="192.168.1.42", mdns=False, external_use=True),
            "http://192.168.1.42:8080",
        )

    def test_the_defaults_give_no_link(self) -> None:
        self.assertEqual(
            _resolve(bind="127.0.0.1", mdns="auto", external_use=False),
            "http://127.0.0.1:8080",
        )
        self.assertEqual(_resolve(bind="127.0.0.1", mdns="auto", external_use=True), "")

    def test_the_wildcard_is_read_as_localhost_and_gives_no_link(self) -> None:
        self.assertEqual(
            _resolve(bind="0.0.0.0", mdns=False, external_use=False),
            "http://localhost:8080",
        )
        self.assertEqual(_resolve(bind="0.0.0.0", mdns=False, external_use=True), "")


if __name__ == "__main__":
    unittest.main()
