"""Behind a reverse proxy, client IP comes from ``trusted_proxy_hops`` on ``X-Forwarded-For``, not the leftmost entry.

The first list entry is trivially spoofable; access control and rate limiting must use the hop the proxy appended.
Default ``trusted_proxy_hops=1`` picks the entry one step from the right.

After the cutover the Python access code is gone. This file keeps the test of the default config and the guides, which stay.
"""

from __future__ import annotations

import tempfile
import tomllib
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
MAX_HOPS = 8


class TestTheSetting(unittest.TestCase):
    """``network_security.trusted_proxy_hops``: one rule, every reader."""

    VALID = list(range(MAX_HOPS + 1))
    INVALID: list[object] = [
        True,
        False,
        "2",
        "",
        2.0,
        -1,
        MAX_HOPS + 1,
        10**30,
        [1],
        {},
    ]

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.path = Path(self._tmp.name) / "config.toml"

    def test_the_template_and_the_guides_name_it(self) -> None:
        template = tomllib.loads(
            (REPO / "config.toml.default").read_text(encoding="utf-8")
        )
        self.assertEqual(template["network_security"]["trusted_proxy_hops"], 1)
        for name in (
            "configuration.md",
            "configuration.zh-CN.md",
            "deployment.md",
            "deployment.zh-CN.md",
        ):
            with self.subTest(guide=name):
                text = (REPO / "docs" / name).read_text(encoding="utf-8")
                self.assertIn("trusted_proxy_hops", text)
        for name in ("deployment.md", "deployment.zh-CN.md"):
            with self.subTest(guide=name):
                text = (REPO / "docs" / name).read_text(encoding="utf-8")
                self.assertIn("proxy_set_header X-Forwarded-For", text)
        # a number above the real count of proxies lets the visitor pick the address,
        # so the guides that tell how to set it say so
        for name, warning in (
            (
                "deployment.md",
                "an entry that the visitor wrote counts as the client",
            ),
            ("deployment.zh-CN.md", "填得比实际多时，访问者自己写的一项会被当成客户端"),
        ):
            with self.subTest(guide=name, warns="a number above the real count"):
                text = (REPO / "docs" / name).read_text(encoding="utf-8")
                self.assertIn(warning, " ".join(text.split()))


if __name__ == "__main__":
    unittest.main()
