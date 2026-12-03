r""" "Test notification sent" only when a channel actually showed or played.

Settings and ``Ctrl/Cmd+Shift+N`` used to toast success after ``sendNotification`` even when the
browser denied permission, HTTP hid the API, or the master switch was off. Warnings could be replaced
by the success toast in the same tick.

``describeTestResult`` maps per-channel answers to ``{ok, hint}``. UI entry points use ``ok`` before
``status.testNotifySent``. Tests run source and minified ``notification-manager.js`` and both
``testNotification`` handlers in Node across twelve cases.

The Rust cutover removed the Python code that this file tested. Only the locale words stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import shutil
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
LOCALES = STATIC / "locales"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


# --- the words -----------------------------------------------------------------------------


def _status(language: str) -> dict[str, str]:
    data = json.loads((LOCALES / f"{language}.json").read_text(encoding="utf-8"))
    return data["status"]


CJK = re.compile(r"[\u3400-\u9fff]")


class TestTheWords:
    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_every_language_has_the_sentence(self, language: str) -> None:
        text = _status(language)["testNotifyNotShown"]
        assert isinstance(text, str)
        assert len(text) > 20

    def test_the_english_sentence_is_english_and_the_others_are_not(self) -> None:
        assert not CJK.search(_status("en")["testNotifyNotShown"])
        assert CJK.search(_status("zh-CN")["testNotifyNotShown"])
        assert CJK.search(_status("zh-TW")["testNotifyNotShown"])

    def test_traditional_is_not_a_copy_of_simplified(self) -> None:
        assert (
            _status("zh-TW")["testNotifyNotShown"]
            != _status("zh-CN")["testNotifyNotShown"]
        )

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_sentence_has_no_placeholder_to_fill(self, language: str) -> None:
        text = _status(language)["testNotifyNotShown"]
        assert "{" not in text
        assert "}" not in text

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_sentence_says_what_to_check(self, language: str) -> None:
        # copy names Settings and what the browser decided, not only "failed"
        text = _status(language)["testNotifyNotShown"]
        needles = {
            "en": ("Settings", "browser"),
            "zh-CN": ("设置", "浏览器"),
            "zh-TW": ("設定", "瀏覽器"),
        }[language]
        for needle in needles:
            assert needle in text

    def test_the_old_words_are_still_there_for_the_path_that_throws(self) -> None:
        for language in ("en", "zh-CN", "zh-TW"):
            status = _status(language)
            assert "testNotifySent" in status
            assert "testNotifyFailed" in status
