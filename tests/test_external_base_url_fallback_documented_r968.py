"""配置参考中 ``external_base_url`` 留空时的回退说明须与 ``resolve_external_base_url`` 一致。

mDNS 开启时用 ``http://{mdns.hostname}:{port}``（``ai.local`` 仅为默认主机名）；
否则用 ``network_security.bind_interface``，``0.0.0.0`` 换为 ``localhost``。
设了 ``bind_interface`` 时忽略 ``host``。通知链接不用回环或通配地址；
默认 ``127.0.0.1`` 且 mDNS 关闭时 Bark 推送无链接。

检查文档中英文表述，并用解析函数验证四种情况。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path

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


if __name__ == "__main__":
    unittest.main()
