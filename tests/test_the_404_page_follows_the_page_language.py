"""The 404 page speaks the language of the main page.

``not_found.html`` is English HTML that works without a script.  A small inline script then swaps
in the Chinese text when the person reads the Web UI in Chinese.  It picks the language the same
way ``offline.html`` does: the language the main page saved in ``localStorage``, else the language
of the browser, else English.

The checks:

* the inline script carries the nonce of the Content-Security-Policy header, so the browser runs it;
* every element the script changes exists in the HTML;
* the script picks the right language and replaces every text, and survives blocked storage, a
  missing ``navigator`` and missing elements (these run the script in Node ``vm``).
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import unittest
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "not_found.html"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

HAS_CJK = re.compile(r"[\u3400-\u9fff]")

ELEMENT_IDS = [
    "title",
    "subtitle",
    "requested-path",
    "hint-1",
    "hint-2",
    "hint-3",
    "home-btn",
]

_HARNESS = r"""
const fs = require('fs');
const vm = require('vm');
const SCENARIO = __SCENARIO__;
const html = fs.readFileSync(__TEMPLATE__, 'utf8');
const match = /<script nonce="\{\{ csp_nonce \}\}">([\s\S]*?)<\/script>/.exec(html);
if (!match) { throw new Error('the inline script was not found'); }

const IDS = SCENARIO.missingElements ? [] : __IDS__;
const elements = {};
for (const id of IDS) {
  elements[id] = {
    textContent: 'English text of ' + id,
    attributes: { 'aria-label': 'English label of ' + id },
    setAttribute(name, value) { this.attributes[name] = value; },
  };
}
const document = {
  documentElement: { lang: 'en' },
  title: 'English title',
  getElementById(id) { return elements[id] || null; },
};
const store = SCENARIO.saved === null ? {} : { 'aiia-page-language': SCENARIO.saved };
const localStorage = SCENARIO.storageBlocked
  ? { getItem() { throw new Error('the storage is blocked'); } }
  : { getItem(key) { return Object.prototype.hasOwnProperty.call(store, key) ? store[key] : null; } };
const sandbox = { document, window: { localStorage } };
if (SCENARIO.browser !== null) { sandbox.navigator = { language: SCENARIO.browser }; }
vm.createContext(sandbox);
vm.runInContext(match[1], sandbox);

const result = { lang: document.documentElement.lang, title: document.title, texts: {}, labels: {} };
for (const id of IDS) {
  result.texts[id] = elements[id].textContent;
  result.labels[id] = elements[id].attributes['aria-label'];
}
console.log(JSON.stringify(result));
"""


def _run_script(
    *,
    saved: str | None = None,
    browser: str | None = "en-US",
    storage_blocked: bool = False,
    missing_elements: bool = False,
) -> dict[str, Any]:
    """Run the inline script of the 404 page in Node with a stand-in page."""
    scenario = {
        "saved": saved,
        "browser": browser,
        "storageBlocked": storage_blocked,
        "missingElements": missing_elements,
    }
    harness = (
        _HARNESS.replace("__SCENARIO__", json.dumps(scenario))
        .replace("__TEMPLATE__", json.dumps(str(TEMPLATE)))
        .replace("__IDS__", json.dumps(ELEMENT_IDS))
    )
    completed = subprocess.run(
        ["node", "-e", harness],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    assert completed.returncode == 0, completed.stderr
    assert completed.stderr == ""
    return json.loads(completed.stdout)


class TestTheScriptIsAllowedToRun(unittest.TestCase):
    """The browser runs an inline script only when its nonce is in the CSP header."""

    _client: Any = None

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="the 404 page", task_id="the-404-page", port=19602)
        ui.app.config["TESTING"] = True
        ui.limiter.enabled = False
        cls._client = ui.app.test_client()

    def test_the_script_nonce_is_the_nonce_of_the_csp_header(self) -> None:
        response = self._client.get("/no-such-page", headers={"Accept": "text/html"})
        try:
            self.assertEqual(response.status_code, 404)
            page = response.get_data(as_text=True)
            policy = response.headers.get("Content-Security-Policy", "")
        finally:
            response.close()

        header_nonce = re.search(r"'nonce-([^']+)'", policy)
        script_nonce = re.search(r'<script nonce="([^"]+)"', page)
        self.assertIsNotNone(header_nonce, policy)
        self.assertIsNotNone(script_nonce, page)
        assert header_nonce is not None and script_nonce is not None
        self.assertEqual(script_nonce.group(1), header_nonce.group(1))

    def test_the_page_loads_no_other_script(self) -> None:
        response = self._client.get("/no-such-page", headers={"Accept": "text/html"})
        try:
            page = response.get_data(as_text=True)
        finally:
            response.close()

        self.assertEqual(len(re.findall(r"<script\b", page)), 1)
        self.assertNotRegex(page, r"<script[^>]*\bsrc=")

    def test_the_page_stays_english_without_the_script(self) -> None:
        response = self._client.get("/no-such-page", headers={"Accept": "text/html"})
        try:
            page = response.get_data(as_text=True)
        finally:
            response.close()

        self.assertIn("404 — Task or page not found", page)
        self.assertIn("The task may have already completed or been removed.", page)
        self.assertIn('<html lang="en">', page)

    def test_the_requested_path_is_shown_and_escaped(self) -> None:
        response = self._client.get(
            "/missing/<b>x</b>", headers={"Accept": "text/html"}
        )
        try:
            page = response.get_data(as_text=True)
        finally:
            response.close()

        self.assertIn("&lt;b&gt;x&lt;/b&gt;", page)
        self.assertNotIn("<b>x</b>", page)


class TestTheScriptFindsItsElements(unittest.TestCase):
    def test_every_element_the_script_changes_is_in_the_html(self) -> None:
        source = TEMPLATE.read_text(encoding="utf-8")
        script = re.search(r"<script nonce=[^>]*>([\s\S]*?)</script>", source)
        assert script is not None
        html = source[: script.start()]

        ids_in_script = set(re.findall(r'getElementById\("([^"]+)"\)', script.group(1)))
        ids_in_script |= set(re.findall(r'setText\("([^"]+)"', script.group(1)))
        self.assertEqual(ids_in_script, set(ELEMENT_IDS))
        for element_id in ELEMENT_IDS:
            self.assertIn(f'id="{element_id}"', html)


@needs_node
class TestTheScriptPicksTheLanguage:
    @pytest.mark.parametrize(
        ("saved", "browser", "expected"),
        [
            # The language the main page saved wins over the language of the browser.
            ("zh-CN", "en-US", "zh-CN"),
            ("zh-TW", "zh-CN", "zh-TW"),
            ("en", "zh-CN", "en"),
            # Nothing saved: the browser decides.
            (None, "zh-CN", "zh-CN"),
            (None, "zh", "zh-CN"),
            (None, "zh-SG", "zh-CN"),
            (None, "zh-Hans-CN", "zh-CN"),
            (None, "zh-TW", "zh-TW"),
            (None, "zh-HK", "zh-TW"),
            (None, "zh-MO", "zh-TW"),
            (None, "zh-Hant", "zh-TW"),
            (None, "zh-Hant-HK", "zh-TW"),
            (None, "ZH-tw", "zh-TW"),
            (None, "en-GB", "en"),
            (None, "ja-JP", "en"),
            (None, "", "en"),
            # A saved value that the main page never writes is ignored.
            ("xx-YY", "zh-CN", "zh-CN"),
            ("pseudo", "zh-TW", "zh-TW"),
        ],
    )
    def test_the_language_follows_the_rules(
        self, saved: str | None, browser: str, expected: str
    ) -> None:
        result = _run_script(saved=saved, browser=browser)

        assert result["lang"] == expected
        if expected == "en":
            assert result["title"] == "English title"
            assert result["texts"]["title"] == "English text of title"
        else:
            assert result["title"].startswith("404 — ")
            assert result["title"].endswith(" · AI Intervention Agent")

    @pytest.mark.parametrize("language", ["zh-CN", "zh-TW"])
    def test_every_text_is_replaced_with_chinese(self, language: str) -> None:
        result = _run_script(saved=language)

        for element_id in ELEMENT_IDS:
            if element_id == "requested-path":
                continue
            assert HAS_CJK.search(result["texts"][element_id]), element_id
            assert "undefined" not in result["texts"][element_id], element_id
        assert HAS_CJK.search(result["labels"]["requested-path"])
        assert HAS_CJK.search(result["labels"]["home-btn"])
        # The page text of the path itself is not touched: the server wrote it.
        assert result["texts"]["requested-path"] == "English text of requested-path"

    def test_the_two_chinese_pages_differ_where_the_scripts_differ(self) -> None:
        simplified = _run_script(saved="zh-CN")
        traditional = _run_script(saved="zh-TW")

        assert simplified["texts"]["title"] == "404 — 找不到任务或页面"
        assert traditional["texts"]["title"] == "404 — 找不到任務或頁面"
        assert simplified["texts"]["home-btn"] == "返回首页"
        assert traditional["texts"]["home-btn"] == "返回首頁"
        assert simplified["labels"]["home-btn"] == simplified["texts"]["home-btn"]
        assert traditional["labels"]["home-btn"] == traditional["texts"]["home-btn"]

    def test_the_english_page_is_left_alone(self) -> None:
        result = _run_script(saved="en", browser="zh-CN")

        assert result["lang"] == "en"
        assert result["texts"]["home-btn"] == "English text of home-btn"
        assert result["labels"]["home-btn"] == "English label of home-btn"


@needs_node
class TestTheScriptSurvivesABrokenPage:
    def test_blocked_storage_falls_back_to_the_browser_language(self) -> None:
        result = _run_script(browser="zh-TW", storage_blocked=True)

        assert result["lang"] == "zh-TW"

    def test_no_navigator_and_no_storage_leave_the_page_english(self) -> None:
        result = _run_script(browser=None, storage_blocked=True)

        assert result["lang"] == "en"
        assert result["title"] == "English title"

    def test_missing_elements_do_not_stop_the_script(self) -> None:
        result = _run_script(saved="zh-CN", missing_elements=True)

        assert result["lang"] == "zh-CN"
        assert result["title"].startswith("404 — ")


if __name__ == "__main__":
    unittest.main()
