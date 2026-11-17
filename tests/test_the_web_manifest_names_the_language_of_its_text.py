"""The web app manifest has one ``lang`` for all of its text.

Per the Web App Manifest standard, ``lang`` is the language of ``name``, ``short_name`` and
``description``.  Those three texts are English, so ``lang`` must be ``en``.  A ``lang`` of
``zh-CN`` over English text tells the browser and a screen reader to treat the text as Chinese.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "src" / "ai_intervention_agent" / "icons" / "manifest.webmanifest"

TEXT_MEMBERS = ("name", "short_name", "description")


@pytest.fixture(scope="module")
def manifest() -> dict[str, object]:
    data = json.loads(MANIFEST.read_text(encoding="utf-8"))
    assert isinstance(data, dict)
    return data


@pytest.mark.parametrize("member", TEXT_MEMBERS)
def test_the_text_members_are_english(manifest: dict[str, object], member: str) -> None:
    text = manifest[member]
    assert isinstance(text, str) and text.strip(), (
        f"`{member}` must be a non-empty text"
    )
    assert text.isascii(), (
        f"`{member}` is {text!r}.  The manifest has one `lang` for all of its text, and it says "
        "`en`.  Keep the text in English, or change `lang` together with the text."
    )


def test_lang_says_english_like_the_text(manifest: dict[str, object]) -> None:
    assert manifest["lang"] == "en", (
        f"`lang` is {manifest['lang']!r}, but `name`, `short_name` and `description` are English."
    )
