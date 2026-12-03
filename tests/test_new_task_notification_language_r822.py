"""New-task desktop notification uses the page language and states the event.

When the page is hidden, ``notifyNewTasks`` must use i18n strings (not fixed English) and,
on insecure origins, pass the real title and message to the fallback toast.

Tests load ``notification-manager.js`` in Node with ``AIIA_I18N.t`` returning
``<<key|params>>``.

The Rust cutover removed the Python code that this file tested. Only the locale tables stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import shutil
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
LOCALES = STATIC / "locales"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


class TestTheLocaleTables:
    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_the_named_request_sentence_exists_and_takes_the_id(
        self, locale: str
    ) -> None:
        table = json.loads((LOCALES / f"{locale}.json").read_text(encoding="utf-8"))
        text = table["notify"]["newTask"]
        assert isinstance(text, str) and text.strip()
        assert "{id}" in text

    @pytest.mark.parametrize("locale", ["zh-CN", "zh-TW"])
    def test_the_sentence_is_translated(self, locale: str) -> None:
        en = json.loads((LOCALES / "en.json").read_text(encoding="utf-8"))
        other = json.loads((LOCALES / f"{locale}.json").read_text(encoding="utf-8"))
        assert en["notify"]["newTask"] == "New question: {id}"
        assert other["notify"]["newTask"] != en["notify"]["newTask"]
