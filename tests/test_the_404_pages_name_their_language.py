"""The 404 pages of the Web UI say which language their text is in.

The page ``not_found.html`` and the short page the server writes when that template cannot be
rendered are both in English.  The fallback page once said ``lang="zh-CN"`` over its English
text, so a browser or a screen reader was told that the text was Chinese.
"""

from __future__ import annotations

import re
import unittest
from typing import Any
from unittest.mock import patch

HTML_LANG = re.compile(r"<html[^>]*\blang=\"([^\"]+)\"")


class TestThe404PagesNameTheirLanguage(unittest.TestCase):
    _ui: Any = None
    _client: Any = None

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls._ui = WebFeedbackUI(
            prompt="the 404 pages", task_id="the-404-pages", port=19601
        )
        cls._ui.app.config["TESTING"] = True
        cls._ui.limiter.enabled = False
        cls._client = cls._ui.app.test_client()

    def _get_page(self, path: str) -> str:
        response = self._client.get(path, headers={"Accept": "text/html"})
        try:
            self.assertEqual(response.status_code, 404)
            return response.get_data(as_text=True)
        finally:
            response.close()

    def test_the_template_page_is_english(self) -> None:
        page = self._get_page("/no-such-page")

        self.assertIn("Task or page not found", page)
        match = HTML_LANG.search(page)
        self.assertIsNotNone(match)
        assert match is not None
        self.assertEqual(match.group(1), "en")

    def test_the_fallback_page_is_english(self) -> None:
        """The template cannot be rendered: the server writes a short page itself."""
        with patch("flask.render_template", side_effect=RuntimeError("no template")):
            page = self._get_page("/no-such-page")

        self.assertIn("page or task not found", page)
        match = HTML_LANG.search(page)
        self.assertIsNotNone(match)
        assert match is not None
        self.assertEqual(match.group(1), "en")

    def test_the_fallback_page_escapes_the_path(self) -> None:
        with patch("flask.render_template", side_effect=RuntimeError("no template")):
            page = self._get_page("/<script>alert(1)</script>")

        self.assertNotIn("<script>alert(1)</script>", page)
        self.assertIn("&lt;script&gt;", page)


if __name__ == "__main__":
    unittest.main()
