"""Local-only system routes must judge the real visitor, not the reverse proxy hop.

These routes used ``request.remote_addr``, which is loopback behind a same-machine proxy.
They now use ``SecurityMixin._current_client_ip`` (``g.client_ip`` from access control).

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]


class TestTheGuidesSayIt(unittest.TestCase):
    def test_the_deployment_guides_name_the_routes_and_what_to_do(self) -> None:
        for name in ("deployment.md", "deployment.zh-CN.md"):
            with self.subTest(guide=name):
                text = (REPO / "docs" / name).read_text(encoding="utf-8")
                for route in (
                    "/api/system/rotate-api-token",
                    "/api/system/api-token-info",
                    "/api/system/log-level",
                    "/api/system/open-config-file",
                ):
                    self.assertIn(route, text)
                self.assertIn("curl http://127.0.0.1:8080/api/system/", text)


if __name__ == "__main__":
    unittest.main()
