"""404 响应：按 Accept 返回 HTML 模板或 JSON，状态码均为 404。

- ``text/html`` → ``not_found.html``，展示 ``request_path`` 和 Home 链接
- JSON → ``jsonify(error=not_found)``

After the cutover the page script of this feature is gone. This file keeps the tests of the files that stay.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "not_found.html"


class TestTemplateExists(unittest.TestCase):
    def test_template_file_exists(self) -> None:
        self.assertTrue(TEMPLATE.exists())

    def test_template_renders_request_path_var(self) -> None:
        src = TEMPLATE.read_text(encoding="utf-8")
        self.assertIn("{{ request_path }}", src)

    def test_template_has_home_link(self) -> None:
        src = TEMPLATE.read_text(encoding="utf-8")
        self.assertIn('href="/"', src)

    def test_template_uses_inline_styles(self) -> None:
        """no <link rel=stylesheet>; survives even when static asset
        routes are also broken (which is why we render this page)."""
        src = TEMPLATE.read_text(encoding="utf-8")
        self.assertNotIn('rel="stylesheet"', src)
        self.assertIn("<style>", src)

    def test_template_has_prefers_color_scheme(self) -> None:
        """dark mode support inline."""
        src = TEMPLATE.read_text(encoding="utf-8")
        self.assertIn("prefers-color-scheme: dark", src)


if __name__ == "__main__":
    unittest.main()
