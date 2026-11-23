"""配置参考中 ``external_base_url`` 留空时的回退说明须与 ``resolve_external_base_url`` 一致。

mDNS 开启时用 ``http://{mdns.hostname}:{port}``（``ai.local`` 仅为默认主机名）；
否则用 ``network_security.bind_interface``，``0.0.0.0`` 换为 ``localhost``。
设了 ``bind_interface`` 时忽略 ``host``。通知链接不用回环或通配地址；
默认 ``127.0.0.1`` 且 mDNS 关闭时 Bark 推送无链接。

检查文档中英文表述，并用解析函数验证四种情况。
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

    def test_the_link_names_what_the_web_ui_publishes(self) -> None:
        """A name without a dot is published as ``<name>.local`` and an empty one as ``ai.local``;
        a link to ``http://ai:8080`` would point at nothing."""
        for setting, link in [
            ("ai", "http://ai.local:8080"),
            ("  ai  ", "http://ai.local:8080"),
            ("", "http://ai.local:8080"),
            ("aiia.local.", "http://aiia.local:8080"),
            ("aiia.local/", "http://aiia.local:8080"),
            ("home.example.com", "http://home.example.com:8080"),
        ]:
            with self.subTest(setting=setting):
                self.assertEqual(
                    _resolve(
                        bind="0.0.0.0", mdns="auto", hostname=setting, external_use=True
                    ),
                    link,
                )

    def test_a_url_where_a_name_belongs_is_not_used(self) -> None:
        self.assertEqual(
            _resolve(
                bind="0.0.0.0",
                mdns="auto",
                hostname="http://ai.local",
                external_use=False,
            ),
            "http://localhost:8080",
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
